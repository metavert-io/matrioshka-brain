//! The label registry (`ownership/1`): holders that aren't people, set aside
//! before anything is measured. A holder is labelled by its own address (the
//! coin's pump.fun bonding curve, the incinerator) or by the program that
//! owns its account (a pool, a locker, any other program). Every label says
//! where it comes from, and each rule reads only Solana: another system can
//! label the same holders from the same accounts.
//!
//! Kinds: `pool` (an AMM's pool or vault authority), `bonding_curve`
//! (pump.fun's curve for the coin), `burn` (an address nobody can sign for),
//! `locker` (a vesting or lock program's escrow), `program` (an account any
//! other program owns: its state, so a program, not a key, holds the tokens;
//! or an address off the ed25519 curve, which no key can sign for, even
//! with no account of its own or only SOL in it: a program's authority).

use super::model::Label;

/// The System Program: plain wallets' accounts belong to it.
pub const SYSTEM_PROGRAM: &str = "11111111111111111111111111111111";
/// Solana's incinerator: tokens sent to its accounts can never move again.
pub const INCINERATOR: &str = "1nc1nerator11111111111111111111111111111111";
/// pump.fun's bonding-curve program.
pub const PUMP_PROGRAM: &str = crate::community::check::PUMP_PROGRAM;
/// PumpSwap, where pump.fun coins graduate.
pub const PUMPSWAP_PROGRAM: &str = crate::community::live::PUMPSWAP_PROGRAM;

/// A program whose accounts hold tokens for others: its address, the kind
/// of holder it makes, its name and where the address comes from.
pub struct Program {
    pub id: &'static str,
    pub kind: &'static str,
    pub name: &'static str,
    pub source: &'static str,
}

/// The programs the registry knows. An account owned by any other program
/// (not the System Program) is labelled `program` with that program's id.
pub const PROGRAMS: &[Program] = &[
    Program {
        id: PUMP_PROGRAM,
        kind: "bonding_curve",
        name: "pump.fun bonding curve",
        source: "pump.fun's program (6EF8…F6P), whose curve accounts hold a coin until it graduates",
    },
    Program {
        id: PUMPSWAP_PROGRAM,
        kind: "pool",
        name: "PumpSwap pool",
        source: "PumpSwap's program (pAMM…EXA), where pump.fun coins graduate",
    },
    Program {
        id: "675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8",
        kind: "pool",
        name: "Raydium AMM pool",
        source: "Raydium's AMM v4 program, as Raydium documents it",
    },
    Program {
        id: "CPMMoo8L3F4NbTegBCKVNunggL7H1ZpdTHKxQB5qKP1C",
        kind: "pool",
        name: "Raydium CPMM pool",
        source: "Raydium's CPMM program, as Raydium documents it",
    },
    Program {
        id: "CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK",
        kind: "pool",
        name: "Raydium CLMM pool",
        source: "Raydium's CLMM program, as Raydium documents it",
    },
    Program {
        id: "LanMV9sAd7wArD4vJFi2qDdfnVhFxYSUg6eADduJ3uj",
        kind: "bonding_curve",
        name: "Raydium LaunchLab curve",
        source: "Raydium's LaunchLab program, as Raydium documents it",
    },
    Program {
        id: "LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo",
        kind: "pool",
        name: "Meteora DLMM pool",
        source: "Meteora's DLMM program, as Meteora documents it",
    },
    Program {
        id: "Eo7WjKq67rjJQSZxS6z3YkapzY3eMj6Xy8X5EQVn5UaB",
        kind: "pool",
        name: "Meteora pool",
        source: "Meteora's dynamic AMM (DAMM v1) program, as Meteora documents it",
    },
    Program {
        id: "cpamdpZCGKUy5JxQXB4dcpGPiikHawvSWAd6mEn1sGG",
        kind: "pool",
        name: "Meteora DAMM v2 pool",
        source: "Meteora's DAMM v2 program, as Meteora documents it",
    },
    Program {
        id: "dbcij3LWUppWqq96dh6gJWwBifmcGfLSB5D4DuSMaqN",
        kind: "bonding_curve",
        name: "Meteora bonding curve",
        source: "Meteora's dynamic bonding curve program, as Meteora documents it",
    },
    Program {
        id: "whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc",
        kind: "pool",
        name: "Orca Whirlpool",
        source: "Orca's Whirlpool program, as Orca documents it",
    },
    Program {
        id: "LocpQgucEQHbqNABEYvBvwoxCPsSbG91A1QaQhQQqjn",
        kind: "locker",
        name: "Jupiter Lock",
        source: "Jupiter's lock program, as Jupiter documents it",
    },
    Program {
        id: "strmRqUCoQUgGUan5YhzUZa6KqdzwX5L6FpUxfmKg5m",
        kind: "locker",
        name: "Streamflow lock",
        source: "Streamflow's vesting program, as Streamflow documents it",
    },
    Program {
        id: crate::community::STAKE_PROGRAM,
        kind: "locker",
        name: "Streamflow staking pool",
        source: "Streamflow's stake-pool program, as Streamflow documents it",
    },
];

/// Every kind a label may have, in the order the document lists them.
pub const KINDS: [&str; 5] = ["pool", "bonding_curve", "burn", "locker", "program"];

/// What the brain read of a holder's own account (the wallet, not its token
/// account): the program that owns it, and whether it is a program itself.
/// `None` when the account doesn't exist (a key with no SOL left).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerAccount {
    pub program: String,
    pub executable: bool,
}

/// The label of a holder, or `None` for a person (a key someone signs
/// with). `curve` is the coin's own pump.fun bonding curve, `pool` its
/// canonical PumpSwap pool, when known.
pub fn label(
    wallet: &str,
    account: Option<&OwnerAccount>,
    curve: Option<&str>,
    pool: Option<&str>,
) -> Option<Label> {
    if Some(wallet) == curve {
        return Some(Label::new(
            "bonding_curve",
            "pump.fun bonding curve",
            "the coin's own pump.fun bonding curve (the address its program derives from the mint)",
        ));
    }
    if Some(wallet) == pool {
        return Some(Label::new(
            "pool",
            "PumpSwap pool",
            "the coin's canonical PumpSwap pool (the address PumpSwap derives for pump.fun's graduates)",
        ));
    }
    if wallet == INCINERATOR || wallet == SYSTEM_PROGRAM {
        return Some(Label::new(
            "burn",
            "burned",
            "an address no one can sign for (Solana's incinerator or the System Program)",
        ));
    }
    let Some(a) = account else {
        return off_curve(wallet);
    };
    if a.executable {
        return Some(Label::new(
            "program",
            "a program",
            &format!(
                "the holder is a program itself (owned by {})",
                crate::community::ask::viral::short(&a.program)
            ),
        ));
    }
    if a.program == SYSTEM_PROGRAM {
        return off_curve(wallet);
    }
    if let Some(p) = PROGRAMS.iter().find(|p| p.id == a.program) {
        return Some(Label::new(p.kind, p.name, p.source));
    }
    Some(Label::new(
        "program",
        "a program's account",
        &format!(
            "the holder's account belongs to program {} (not in the registry), so a program holds these tokens, not a key",
            a.program
        ),
    ))
}

/// A holder with no account of its own, or one only the System Program owns
/// (SOL only): a person when a key can sign for its address, else a
/// program's address (off the ed25519 curve: an AMM's or locker's
/// authority, a vault), labelled `program`.
fn off_curve(wallet: &str) -> Option<Label> {
    wallet
        .parse::<solana_address::Address>()
        .is_ok_and(|a| !a.is_on_curve())
        .then(|| {
            Label::new(
                "program",
                "a program's address",
                "the holder's address is off the ed25519 curve, so no key can sign for it: a program controls these tokens",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registry_address_is_a_solana_address_and_known_once() {
        let mut seen = std::collections::HashSet::new();
        for p in PROGRAMS {
            assert!(p.id.parse::<mb_types::Pubkey>().is_ok(), "{}", p.id);
            assert!(KINDS.contains(&p.kind), "{}", p.kind);
            assert!(seen.insert(p.id), "{} twice", p.id);
            assert!(!p.source.is_empty());
        }
        assert!(INCINERATOR.parse::<mb_types::Pubkey>().is_ok());
    }

    #[test]
    fn holders_are_labelled_by_address_then_by_their_accounts_program() {
        let sys = OwnerAccount {
            program: SYSTEM_PROGRAM.into(),
            executable: false,
        };
        // A wallet (System-owned) or a key with no account: a person.
        assert_eq!(label("W", Some(&sys), None, None), None);
        assert_eq!(label("W", None, None, None), None);
        assert_eq!(
            label("C", None, Some("C"), None).unwrap().kind,
            "bonding_curve"
        );
        assert_eq!(
            label("P", Some(&sys), None, Some("P")).unwrap().kind,
            "pool"
        );
        assert_eq!(label(INCINERATOR, None, None, None).unwrap().kind, "burn");
        let amm = OwnerAccount {
            program: "675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8".into(),
            executable: false,
        };
        assert_eq!(
            label("X", Some(&amm), None, None).unwrap().name,
            "Raydium AMM pool"
        );
        let lock = OwnerAccount {
            program: "LocpQgucEQHbqNABEYvBvwoxCPsSbG91A1QaQhQQqjn".into(),
            executable: false,
        };
        assert_eq!(label("X", Some(&lock), None, None).unwrap().kind, "locker");
        let other = OwnerAccount {
            program: "SomeProgram1111111111111111111111111111111".into(),
            executable: false,
        };
        let l = label("X", Some(&other), None, None).unwrap();
        assert_eq!(l.kind, "program");
        assert!(
            l.source
                .contains("SomeProgram1111111111111111111111111111111")
        );
        let exe = OwnerAccount {
            program: "BPFLoaderUpgradeab1e11111111111111111111111".into(),
            executable: true,
        };
        assert_eq!(label("X", Some(&exe), None, None).unwrap().kind, "program");
    }

    #[test]
    fn an_address_no_key_signs_for_is_a_programs_even_without_an_account() {
        // A PDA (the bonding curve's address for some mint): off the curve.
        let pda =
            crate::community::check::bonding_curve("So11111111111111111111111111111111111111112")
                .unwrap();
        assert!(
            !pda.parse::<solana_address::Address>()
                .unwrap()
                .is_on_curve()
        );
        let sys = OwnerAccount {
            program: SYSTEM_PROGRAM.into(),
            executable: false,
        };
        // No account of its own (an AMM's authority) or SOL only: a program.
        for acct in [None, Some(&sys)] {
            let l = label(&pda, acct, None, None).unwrap();
            assert_eq!(l.kind, "program", "{acct:?}");
            assert!(l.source.contains("off the ed25519 curve"));
        }
        // A key's address with the same accounts: a person.
        use solana_signer::Signer;
        let key = solana_keypair::Keypair::new_from_array([7; 32])
            .pubkey()
            .to_string();
        assert!(
            key.parse::<solana_address::Address>()
                .unwrap()
                .is_on_curve()
        );
        assert_eq!(label(&key, None, None, None), None);
        assert_eq!(label(&key, Some(&sys), None, None), None);
        // A registry program's account keeps its own label.
        let amm = OwnerAccount {
            program: "675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8".into(),
            executable: false,
        };
        assert_eq!(label(&pda, Some(&amm), None, None).unwrap().kind, "pool");
    }
}
