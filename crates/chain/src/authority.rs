//! Who owns the tokens a route trades and who pays for the transaction.
//!
//! `build` writes the owner's instructions (token accounts, swaps) as if
//! the owner signed them and passes them through [`Authority::wrap`]. The
//! compute budget and the tip stay outside, paid by [`Authority::payer`].
//! A Swig authority (`mb-swig`, another crate) wraps them in its sign
//! instruction, so the Swig wallet owns the tokens and the session key
//! signs; [`Direct`] leaves them as they are.

use solana_address::Address;
use solana_instruction::Instruction;

pub trait Authority: Send + Sync {
    /// The fee payer (signs the transaction).
    fn payer(&self) -> Address;
    /// Owns the token accounts, pays their rent and gets it back.
    fn owner(&self) -> Address;
    /// The owner's instructions as the transaction carries them.
    fn wrap(&self, ixs: Vec<Instruction>) -> Vec<Instruction>;
}

/// The session key owns the tokens and pays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Direct(pub Address);

impl Authority for Direct {
    fn payer(&self) -> Address {
        self.0
    }
    fn owner(&self) -> Address {
        self.0
    }
    fn wrap(&self, ixs: Vec<Instruction>) -> Vec<Instruction> {
        ixs
    }
}
