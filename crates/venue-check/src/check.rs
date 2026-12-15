//! The comparison: the engine's `Swap` against what the program moved,
//! field by field, to the raw unit. No tolerance.

use std::fmt;

use mb_engine::amm::Swap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub field: &'static str,
    pub ours: u64,
    pub program: u64,
}

/// Every field that differs, or `Ok`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatches(pub Vec<Mismatch>);

impl fmt::Display for Mismatches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for m in &self.0 {
            writeln!(
                f,
                "{}: ours {} program {} (diff {})",
                m.field,
                m.ours,
                m.program,
                m.ours as i128 - m.program as i128
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Mismatches {}

pub fn compare(ours: &Swap, program: &Swap) -> Result<(), Mismatches> {
    let fields = [
        ("amount_in", ours.amount_in, program.amount_in),
        ("amount_out", ours.amount_out, program.amount_out),
        ("fees_quote", ours.fees_quote, program.fees_quote),
        ("base_after", ours.base_after, program.base_after),
        ("quote_after", ours.quote_after, program.quote_after),
    ];
    let v: Vec<Mismatch> = fields
        .into_iter()
        .filter(|(_, a, b)| a != b)
        .map(|(field, ours, program)| Mismatch {
            field,
            ours,
            program,
        })
        .collect();
    if v.is_empty() {
        Ok(())
    } else {
        Err(Mismatches(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Swap = Swap {
        amount_in: 1_000_000,
        amount_out: 123_456_789,
        fees_quote: 3_000,
        base_after: 9_000_000_000,
        quote_after: 50_000_000_000,
    };

    /// A planted one-unit difference in any field is reported, with the
    /// field named.
    #[test]
    fn one_unit_off_in_any_field_fails() {
        assert_eq!(compare(&S, &S), Ok(()));
        let planted: [fn(&mut Swap); 5] = [
            |s| s.amount_in += 1,
            |s| s.amount_out -= 1,
            |s| s.fees_quote += 1,
            |s| s.base_after -= 1,
            |s| s.quote_after += 1,
        ];
        let names = [
            "amount_in",
            "amount_out",
            "fees_quote",
            "base_after",
            "quote_after",
        ];
        for (plant, name) in planted.iter().zip(names) {
            let mut ours = S;
            plant(&mut ours);
            let err = compare(&ours, &S).unwrap_err();
            assert_eq!(err.0.len(), 1);
            assert_eq!(err.0[0].field, name);
            assert_eq!((err.0[0].ours as i128 - err.0[0].program as i128).abs(), 1);
        }
    }
}
