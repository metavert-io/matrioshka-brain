use super::{Rng, same};
use crate::expr::{CompileError, MAX_NESTING, MAX_STACK, Program, compile, compile_with_width};

const NAMES: [&str; 6] = ["a", "b", "c", "x.y_2", "ret_5m", "buy_share_5m"];

fn resolve(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| *n == name)
}

fn prog(src: &str) -> Program {
    compile(src, &resolve).unwrap_or_else(|e| panic!("{}", e.render(src)))
}

fn ev(src: &str, x: &[f64]) -> f64 {
    prog(src).eval(x)
}

fn err(src: &str) -> CompileError {
    match compile(src, &resolve) {
        Ok(p) => panic!("{src:?} compiled to {p:?}"),
        Err(e) => e,
    }
}

const NAN: f64 = f64::NAN;

#[test]
fn numbers() {
    assert_eq!(ev("3", &[]), 3.0);
    assert_eq!(ev("0.25", &[]), 0.25);
    assert_eq!(ev(".5", &[]), 0.5);
    assert_eq!(ev("1e-3", &[]), 1e-3);
    assert_eq!(ev("2.5E+2", &[]), 250.0);
    assert_eq!(ev("1e3", &[]), 1000.0);
    assert_eq!(ev("0.1", &[]).to_bits(), 0.1f64.to_bits());
}

#[test]
fn precedence() {
    let x = [2.0, 3.0, 4.0];
    let cases: &[(&str, f64)] = &[
        ("1 + 2 * 3", 7.0),
        ("(1 + 2) * 3", 9.0),
        ("2 - 3 - 4", -5.0),
        ("8 / 4 / 2", 1.0),
        ("-2 * 3", -6.0),
        ("2 * -3", -6.0),
        ("- -3", 3.0),
        ("-a * b", -6.0),
        ("a + b * c", 14.0),
        ("a * b + c", 10.0),
        ("a - b * c / 2", -4.0),
        ("1 + 2 < 4", 1.0),
        ("1 + 2 < 3", 0.0),
        ("a * 2 == c", 1.0),
        ("not 1 < 0", 1.0),
        ("not a > 1", 0.0),
        ("not 0 and 0", 0.0),
        ("not (0 and 0)", 1.0),
        ("1 or 0 and 0", 1.0),
        ("(1 or 0) and 0", 0.0),
        ("0 and 1 or 1", 1.0),
        ("a < b and b < c", 1.0),
        ("a > b or b > c", 0.0),
        ("not not a", 1.0),
    ];
    for &(src, want) in cases {
        let got = ev(src, &x);
        assert!(same(got, want), "{src}: got {got}, want {want}");
    }
}

#[test]
fn comparisons() {
    let x = [1.0, 2.0];
    for (src, want) in [
        ("a < b", 1.0),
        ("a <= b", 1.0),
        ("a > b", 0.0),
        ("a >= b", 0.0),
        ("a == b", 0.0),
        ("a != b", 1.0),
        ("a <= a", 1.0),
        ("a >= a", 1.0),
        ("a == a", 1.0),
        ("a != a", 0.0),
    ] {
        assert_eq!(ev(src, &x), want, "{src}");
    }
}

#[test]
fn nan_semantics() {
    let x = [NAN, 1.0, 0.0];
    let cases: &[(&str, f64)] = &[
        ("a < 1", 0.0),
        ("a <= 1", 0.0),
        ("a > 1", 0.0),
        ("a >= 1", 0.0),
        ("a == a", 0.0),
        ("a != 1", 0.0),
        ("a != a", 0.0),
        ("a + 1", NAN),
        ("a - 1", NAN),
        ("a * 0", NAN),
        ("a / 1", NAN),
        ("-a", NAN),
        ("a and 1", 0.0),
        ("1 and a", 0.0),
        ("a or 1", 1.0),
        ("a or 0", 0.0),
        ("a or a", 0.0),
        ("not a", 1.0),
        ("not (a > 1)", 1.0),
        ("min(a, 1)", NAN),
        ("min(1, a)", NAN),
        ("max(a, 1)", NAN),
        ("max(1, a)", NAN),
        ("abs(a)", NAN),
        ("missing(a)", 1.0),
        ("missing(b)", 0.0),
        ("missing(a + 1)", 1.0),
        ("coalesce(a, 5)", 5.0),
        ("coalesce(b, 5)", 1.0),
        ("coalesce(a, a)", NAN),
        ("b and c", 0.0),
        ("b or c", 1.0),
        ("1 / c", f64::INFINITY),
        ("-1 / c", f64::NEG_INFINITY),
        ("c / c", NAN),
    ];
    for &(src, want) in cases {
        let got = ev(src, &x);
        assert!(same(got, want), "{src}: got {got}, want {want}");
    }
}

#[test]
fn functions() {
    let x = [-2.5, 4.0];
    assert_eq!(ev("min(a, b)", &x), -2.5);
    assert_eq!(ev("max(a, b)", &x), 4.0);
    assert_eq!(ev("abs(a)", &x), 2.5);
    assert_eq!(ev("abs(b)", &x), 4.0);
    assert_eq!(ev("missing(a)", &x), 0.0);
    assert_eq!(ev("coalesce(a, b)", &x), -2.5);
    assert_eq!(ev("min(max(a, 0), 1)", &x), 0.0);
    assert_eq!(ev("max(min(b, 10), -10) * 2", &x), 8.0);
    assert_eq!(ev("abs(a - b)", &x), 6.5);
    assert_eq!(ev("min( a , b )", &x), -2.5);
}

#[test]
fn names_offsets_width_display() {
    let src = "ret_5m > 0.02 and x.y_2 < 1 and ret_5m < 1";
    let p = prog(src);
    assert_eq!(p.names(), ["ret_5m", "x.y_2"]);
    assert_eq!(p.offsets(), [4, 3]);
    assert_eq!(p.width(), 5);
    assert_eq!(p.to_string(), src);
    assert_eq!(p.source(), src);
    assert_eq!(prog("1 + 2").width(), 0);
    assert!(!p.is_empty());
}

#[test]
fn constants_fold() {
    assert_eq!(prog("1 + 2 * 3").len(), 1);
    assert_eq!(prog("-(4 - 1) / 3 < min(1, 2)").len(), 1);
    // Only all-constant subtrees fold: `a * 0` must stay NaN for missing `a`.
    let p = prog("a * 0 + (2 * 3)");
    assert_eq!(p.len(), 5);
    assert!(p.eval(&[NAN]).is_nan());
    assert_eq!(p.eval(&[1.0]), 6.0);
    // The constants the program uses, after folding.
    assert_eq!(p.constants(), [0.0, 6.0]);
    assert_eq!(prog("a > 0.02 and a < 1").constants(), [0.02, 1.0]);
}

#[test]
fn short_input_reads_missing() {
    let far = |n: &str| (n == "z").then_some(100);
    let p = compile("missing(z)", &far).unwrap();
    assert_eq!(p.eval(&[1.0, 2.0]), 1.0);
    assert_eq!(p.width(), 101);
    let mut x = vec![0.0; 101];
    x[100] = 3.0;
    assert_eq!(p.eval(&x), 0.0);
}

#[test]
fn width_is_enforced() {
    assert!(compile_with_width("a + b", 2, &resolve).is_ok());
    let e = compile_with_width("a + ret_5m", 2, &resolve).unwrap_err();
    assert_eq!(e.pos, 4);
    assert!(e.message.contains("beyond the input width 2"), "{e}");
}

#[test]
fn errors_have_positions() {
    let cases: &[(&str, usize, &str)] = &[
        ("", 0, "expected a number, name or '('"),
        ("a + ", 4, "found end of expression"),
        ("a + nope", 4, "unknown feature 'nope'"),
        ("foo(1)", 0, "unknown function 'foo'"),
        ("1 + min(1)", 4, "min() takes 2 arguments, got 1"),
        ("abs(1, 2)", 0, "abs() takes 1 argument, got 2"),
        ("max()", 0, "max() takes 2 arguments, got 0"),
        ("a = 1", 2, "use '=='"),
        ("a < b < c", 6, "cannot be chained"),
        ("a < b == 1", 6, "cannot be chained"),
        ("(a + b", 6, "expected ')'"),
        ("min(a b)", 6, "expected ')' or ','"),
        ("a b", 2, "unexpected name 'b'"),
        ("a)", 1, "unexpected ')'"),
        ("1e", 1, "exponent"),
        ("1e+", 1, "exponent"),
        ("12abc", 2, "invalid number"),
        ("1.2.3", 3, "invalid number"),
        ("a.", 1, "cannot end with '.'"),
        ("a # b", 2, "unexpected character '#'"),
        ("a && b", 2, "use 'and'"),
        ("a || b", 2, "use 'or'"),
        ("!a", 0, "use 'not'"),
        ("a and", 5, "found end of expression"),
        ("not", 3, "found end of expression"),
        ("()", 1, "found ')'"),
        ("a + é", 4, "unexpected character 'é'"),
    ];
    for &(src, pos, msg) in cases {
        let e = err(src);
        assert_eq!(e.pos, pos, "{src:?}: {e}");
        assert!(e.message.contains(msg), "{src:?}: {e}");
    }
}

#[test]
fn render_points_at_the_error() {
    let src = "ret_5m > 0.02 and nope";
    let e = err(src);
    assert_eq!(e.pos, 18);
    let r = e.render(src);
    assert_eq!(
        r,
        "at byte 18: unknown feature 'nope'\nret_5m > 0.02 and nope\n                  ^"
    );
}

/// `a + (a + (a + … a))` needs one stack slot per `+` plus one.
fn right_nested(plus: usize) -> String {
    let mut s = "a".to_string();
    for _ in 0..plus {
        s = format!("a + ({s})");
    }
    s
}

#[test]
fn stack_depth_is_enforced() {
    let ok = prog(&right_nested(MAX_STACK - 1));
    assert_eq!(ok.depth(), MAX_STACK);
    assert_eq!(ok.eval(&[1.0]), MAX_STACK as f64);
    let e = err(&right_nested(MAX_STACK));
    assert!(e.message.contains("stack slots"), "{e}");
    // Left-associative chains stay shallow however long they are.
    let long = vec!["a"; 1000].join(" + ");
    let p = prog(&long);
    assert_eq!(p.depth(), 2);
    assert_eq!(p.eval(&[1.0]), 1000.0);
}

#[test]
fn nesting_is_enforced() {
    let deep = format!("{}a{}", "(".repeat(MAX_NESTING), ")".repeat(MAX_NESTING));
    assert_eq!(prog(&deep).eval(&[2.0]), 2.0);
    let too_deep = format!("{}a{}", "(".repeat(100_000), ")".repeat(100_000));
    let e = err(&too_deep);
    assert_eq!(e.pos, MAX_NESTING);
    assert!(e.message.contains("nested"), "{e}");
    let e = err(&"not ".repeat(10_000));
    assert!(e.message.contains("nested"), "{e}");
    let e = err(&format!("{}1", "-".repeat(10_000)));
    assert!(e.message.contains("nested"), "{e}");
}

#[test]
fn realistic_condition() {
    let names = ["ret_5m", "buy_share_5m", "liquidity_usd", "vol_15m"];
    let r = |n: &str| names.iter().position(|m| *m == n).map(|i| i * 3);
    let p = compile(
        "ret_5m > 0.02 and buy_share_5m > 0.6 and liquidity_usd > 20000 and not missing(vol_15m)",
        &r,
    )
    .unwrap();
    let mut x = [0.0; 12];
    x[0] = 0.03;
    x[3] = 0.7;
    x[6] = 25_000.0;
    x[9] = 0.1;
    assert_eq!(p.eval(&x), 1.0);
    x[9] = NAN;
    assert_eq!(p.eval(&x), 0.0);
    x[9] = 0.1;
    x[0] = NAN;
    assert_eq!(p.eval(&x), 0.0);
}

// ------------------------------------------------------------ property test

/// A reference expression tree with its own evaluator, written from the spec
/// independently of the compiler.
enum E {
    Num(f64),
    Var(usize),
    Un(&'static str, Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
}

const UN: [&str; 4] = ["-", "not", "abs", "missing"];
const BIN: [&str; 15] = [
    "+", "-", "*", "/", "<", "<=", ">", ">=", "==", "!=", "and", "or", "min", "max", "coalesce",
];

fn random_expr(r: &mut Rng, depth: u32) -> E {
    if depth == 0 || r.below(4) == 0 {
        return if r.below(2) == 0 {
            // Small values so comparisons and equality hit often.
            E::Num([0.0, 1.0, -1.0, 0.5, 2.0, 1e-3][r.below(6) as usize])
        } else {
            E::Var(r.below(3) as usize)
        };
    }
    if r.below(4) == 0 {
        E::Un(UN[r.below(4) as usize], Box::new(random_expr(r, depth - 1)))
    } else {
        E::Bin(
            BIN[r.below(15) as usize],
            Box::new(random_expr(r, depth - 1)),
            Box::new(random_expr(r, depth - 1)),
        )
    }
}

fn show(e: &E) -> String {
    match e {
        E::Num(v) => format!("{v:?}"),
        E::Var(i) => NAMES[*i].to_string(),
        E::Un(op @ ("abs" | "missing"), a) => format!("{op}({})", show(a)),
        E::Un(op, a) => format!("({op} {})", show(a)),
        E::Bin(op @ ("min" | "max" | "coalesce"), a, b) => {
            format!("{op}({}, {})", show(a), show(b))
        }
        E::Bin(op, a, b) => format!("({} {op} {})", show(a), show(b)),
    }
}

fn reference(e: &E, x: &[f64]) -> f64 {
    let t = |v: f64| !v.is_nan() && v != 0.0;
    let f = |v: bool| if v { 1.0 } else { 0.0 };
    match e {
        E::Num(v) => *v,
        E::Var(i) => x[*i],
        E::Un(op, a) => {
            let a = reference(a, x);
            match *op {
                "-" => -a,
                "not" => f(!t(a)),
                "abs" => a.abs(),
                _ => f(a.is_nan()),
            }
        }
        E::Bin(op, a, b) => {
            let (a, b) = (reference(a, x), reference(b, x));
            let any_nan = a.is_nan() || b.is_nan();
            match *op {
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                "/" => a / b,
                "<" => f(!any_nan && a < b),
                "<=" => f(!any_nan && a <= b),
                ">" => f(!any_nan && a > b),
                ">=" => f(!any_nan && a >= b),
                "==" => f(!any_nan && a == b),
                "!=" => f(!any_nan && a != b),
                "and" => f(t(a) && t(b)),
                "or" => f(t(a) || t(b)),
                "min" if any_nan => f64::NAN,
                "max" if any_nan => f64::NAN,
                "min" => a.min(b),
                "max" => a.max(b),
                _ => {
                    if a.is_nan() {
                        b
                    } else {
                        a
                    }
                }
            }
        }
    }
}

#[test]
fn random_expressions_match_reference() {
    let mut r = Rng::new(7);
    let inputs = [
        [0.0, 1.0, -1.0],
        [NAN, 0.5, 2.0],
        [1e-3, NAN, NAN],
        [2.0, 2.0, 0.0],
    ];
    for _ in 0..3000 {
        let e = random_expr(&mut r, 5);
        let src = show(&e);
        let p = match compile(&src, &resolve) {
            Ok(p) => p,
            // Deep right-nesting can exceed the stack; that is checked elsewhere.
            Err(err) if err.message.contains("stack slots") => continue,
            Err(err) => panic!("{}", err.render(&src)),
        };
        for x in &inputs {
            let (got, want) = (p.eval(x), reference(&e, x));
            assert!(same(got, want), "{src} at {x:?}: got {got}, want {want}");
        }
    }
}

#[test]
fn eval_is_deterministic() {
    let p = prog("abs(ret_5m - a) / max(b, 1e-9) * 3 + coalesce(c, -1)");
    let x = [0.1, 0.3, NAN, 0.0, 0.7];
    let first = p.eval(&x).to_bits();
    for _ in 0..1000 {
        assert_eq!(p.eval(&x).to_bits(), first);
    }
}

#[test]
fn huge_inputs_are_refused_without_overflowing_the_stack() {
    // A flat chain builds a tree as deep as it is long: refused with a
    // normal error, never a stack overflow, however long it is.
    for op in [" + ", " * ", " and ", " or ", " - ", " / "] {
        let long = vec!["a"; 200_000].join(op);
        let e = err(&long);
        assert!(
            e.message.contains("too long") || e.message.contains("too deep"),
            "{op}: {e}"
        );
    }
    // Within the operator limit but too deep once parsed.
    let deep = vec!["1"; crate::expr::MAX_DEPTH + 2].join("+");
    let e = err(&deep);
    assert!(e.message.contains("too deep"), "{e}");
    // Too many operators: stopped while parsing, at the first one too many.
    let many = vec!["a"; crate::expr::MAX_OPERATORS + 2].join("+");
    let e = err(&many);
    assert!(e.message.contains("too long"), "{e}");
    assert_eq!(e.pos, 2 * crate::expr::MAX_OPERATORS + 1);
    // Too long to read at all.
    let e = err(&"1".repeat(crate::expr::MAX_SOURCE + 1));
    assert!(e.message.contains("too long"), "{e}");
    // 100k nested parentheses: still the nesting error.
    let parens = format!("{}a{}", "(".repeat(100_000), ")".repeat(100_000));
    assert!(err(&parens).message.contains("nested"));
    // Nothing realistic is near the limits.
    assert_eq!(prog(&vec!["a"; 1000].join(" + ")).eval(&[1.0]), 1000.0);
}
