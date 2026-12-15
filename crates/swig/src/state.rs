//! Reading a Swig config account: its roles, their authorities and actions,
//! and how much of each recurring limit is left.
//!
//! Layout (Swig 3.0.0): a 48-byte header (`discriminator u8` = 1, `bump u8`,
//! `id [32]`, `roles u16`, `role_counter u32`, `wallet_bump u8`, pad [3],
//! `sub_account_counter u32`), then `roles` roles, each a 16-byte position
//! (`authority_type u16, authority_len u16, num_actions u16, pad u16,
//! id u32, boundary u32`; the boundary is the role's end, counted from the
//! end of the header), the authority, and its actions (`kind u16, len u16,
//! boundary u32`, then `len` bytes each). Anything after the last role is
//! Swig's tail (locks, rent claimer), which this reader skips.

use solana_address::Address;

use crate::ix::action;

const HEADER: usize = 48;
const POSITION: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionView {
    All,
    Program(Address),
    SolRecurringLimit {
        amount: u64,
        window: u64,
        last_reset: u64,
        current: u64,
    },
    TokenRecurringLimit {
        mint: Address,
        window: u64,
        limit: u64,
        current: u64,
        last_reset: u64,
    },
    Other {
        kind: u16,
        data: Vec<u8>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleView {
    pub id: u32,
    pub authority_type: u16,
    pub authority: Vec<u8>,
    pub actions: Vec<ActionView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigView {
    pub id: [u8; 32],
    pub role_counter: u32,
    pub wallet_bump: u8,
    pub roles: Vec<RoleView>,
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}
fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}
fn addr_at(d: &[u8], o: usize) -> Option<Address> {
    Some(Address::new_from_array(d.get(o..o + 32)?.try_into().ok()?))
}

fn decode_action(kind: u16, d: &[u8]) -> Option<ActionView> {
    Some(match kind {
        action::ALL => ActionView::All,
        action::PROGRAM => ActionView::Program(addr_at(d, 0)?),
        action::SOL_RECURRING_LIMIT => ActionView::SolRecurringLimit {
            amount: u64_at(d, 0)?,
            window: u64_at(d, 8)?,
            last_reset: u64_at(d, 16)?,
            current: u64_at(d, 24)?,
        },
        action::TOKEN_RECURRING_LIMIT => ActionView::TokenRecurringLimit {
            mint: addr_at(d, 0)?,
            window: u64_at(d, 32)?,
            limit: u64_at(d, 40)?,
            current: u64_at(d, 48)?,
            last_reset: u64_at(d, 56)?,
        },
        kind => ActionView::Other {
            kind,
            data: d.to_vec(),
        },
    })
}

impl ConfigView {
    /// Decodes a config account's data; `None` if it isn't one.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if *data.first()? != 1 {
            return None;
        }
        let id: [u8; 32] = data.get(2..34)?.try_into().ok()?;
        let n_roles = u16_at(data, 34)?;
        let role_counter = u32_at(data, 36)?;
        let wallet_bump = *data.get(40)?;
        let region = data.get(HEADER..)?;
        let mut roles = Vec::new();
        let mut at = 0usize;
        for _ in 0..n_roles {
            let authority_type = u16_at(region, at)?;
            let authority_len = u16_at(region, at + 2)? as usize;
            let num_actions = u16_at(region, at + 4)?;
            let id = u32_at(region, at + 8)?;
            let boundary = u32_at(region, at + 12)? as usize;
            if boundary < at + POSITION || boundary > region.len() {
                return None;
            }
            let auth_start = at + POSITION;
            let authority = region.get(auth_start..auth_start + authority_len)?.to_vec();
            let mut a = auth_start + authority_len;
            let mut actions = Vec::new();
            for _ in 0..num_actions {
                let kind = u16_at(region, a)?;
                let len = u16_at(region, a + 2)? as usize;
                let body = region.get(a + 8..a + 8 + len)?;
                actions.push(decode_action(kind, body)?);
                a += 8 + len;
                if a > boundary {
                    return None;
                }
            }
            roles.push(RoleView {
                id,
                authority_type,
                authority,
                actions,
            });
            at = boundary;
        }
        Some(Self {
            id,
            role_counter,
            wallet_bump,
            roles,
        })
    }

    pub fn role(&self, id: u32) -> Option<&RoleView> {
        self.roles.iter().find(|r| r.id == id)
    }

    /// The id of the role whose Ed25519 authority is `key`.
    pub fn role_for(&self, key: &Address) -> Option<u32> {
        self.roles
            .iter()
            .find(|r| {
                r.authority_type == crate::ix::AUTHORITY_ED25519 && r.authority == key.as_ref()
            })
            .map(|r| r.id)
    }
}

impl RoleView {
    pub fn programs(&self) -> Vec<Address> {
        self.actions
            .iter()
            .filter_map(|a| match a {
                ActionView::Program(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    /// Lamports left in the SOL limit's current window, as of the last
    /// time Swig charged it (a new window refills it at its next use).
    pub fn sol_left(&self) -> Option<u64> {
        self.actions.iter().find_map(|a| match a {
            ActionView::SolRecurringLimit { current, .. } => Some(*current),
            _ => None,
        })
    }

    pub fn token_left(&self, mint: &Address) -> Option<u64> {
        self.actions.iter().find_map(|a| match a {
            ActionView::TokenRecurringLimit {
                mint: m, current, ..
            } if m == mint => Some(*current),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ix::mandate_actions;
    use crate::mandate::Mandate;
    use crate::programs;

    /// A config built by hand the way Swig lays it out: root with `All`,
    /// then the brain's role with the mandate's actions.
    #[test]
    fn decodes_a_hand_built_config() {
        let m = Mandate::c2_default();
        let owner = Address::new_from_array([1; 32]);
        let session = Address::new_from_array([2; 32]);
        let mut d = vec![1u8, 254];
        d.extend([7; 32]);
        d.extend(2u16.to_le_bytes());
        d.extend(2u32.to_le_bytes());
        d.push(253);
        d.extend([0; 7]);
        let role = |id: u32, key: &Address, actions: &[u8], n: u16, start: usize| {
            let mut r = Vec::new();
            r.extend(1u16.to_le_bytes());
            r.extend(32u16.to_le_bytes());
            r.extend(n.to_le_bytes());
            r.extend(0u16.to_le_bytes());
            r.extend(id.to_le_bytes());
            r.extend(((start + 16 + 32 + actions.len()) as u32).to_le_bytes());
            r.extend(key.as_ref());
            r.extend(actions);
            r
        };
        let all = [7u8, 0, 0, 0, 8, 0, 0, 0];
        let r0 = role(0, &owner, &all, 1, 0);
        let (acts, n) = mandate_actions(&m);
        let r1 = role(1, &session, &acts, n as u16, r0.len());
        d.extend(&r0);
        d.extend(&r1);
        d.extend([0xee; 24]); // a tail
        let c = ConfigView::decode(&d).unwrap();
        assert_eq!(c.role_counter, 2);
        assert_eq!(c.wallet_bump, 253);
        assert_eq!(c.roles.len(), 2);
        assert_eq!(c.roles[0].actions, vec![ActionView::All]);
        assert_eq!(c.role_for(&session), Some(1));
        assert_eq!(c.role_for(&Address::new_from_array([3; 32])), None);
        let r = c.role(1).unwrap();
        assert_eq!(r.programs().len(), 7);
        assert_eq!(r.sol_left(), Some(500_000_000));
        assert_eq!(r.token_left(&programs::WSOL_MINT), Some(500_000_000));
        assert_eq!(r.token_left(&programs::USDC_MINT), Some(75_000_000));
        assert!(ConfigView::decode(&d[..60]).is_none());
        assert!(ConfigView::decode(&[0u8; 64]).is_none());
    }
}
