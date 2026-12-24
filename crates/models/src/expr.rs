//! A small expression language compiled to stack bytecode, used for model
//! rules, policy entry and exit conditions and invalidation conditions.
//!
//! # Syntax
//!
//! From loosest to tightest binding:
//!
//! | level | forms |
//! |---|---|
//! | `or` | `a or b` |
//! | `and` | `a and b` |
//! | `not` | `not a` (prefix, as in Python: `not x > 1` is `not (x > 1)`) |
//! | comparison | `a < b`, `<=`, `>`, `>=`, `==`, `!=` (not chainable: `a < b < c` is an error) |
//! | additive | `a + b`, `a - b` |
//! | multiplicative | `a * b`, `a / b` |
//! | unary minus | `-a` |
//! | primary | numbers (`3`, `0.5`, `.5`, `1e-3`), feature names, `( … )`, function calls |
//!
//! Feature names start with a letter or `_` and continue with letters,
//! digits, `_` and `.` (`vol.15m`). `and`, `or` and `not` are reserved.
//! Functions: `min(a, b)`, `max(a, b)`, `abs(a)`, `missing(a)`,
//! `coalesce(a, b)`.
//!
//! # Semantics
//!
//! Values are `f64`; missing features are NaN. Booleans are `1.0` / `0.0`.
//! - Arithmetic is IEEE 754 and propagates NaN (`x / 0` is ±inf).
//! - Comparisons involving NaN are false, `!=` included.
//! - A value is *true* when it is neither `0.0` nor NaN. `and`, `or` and
//!   `not` use that, so NaN counts as false (`not missing_feature` is `1.0`).
//!   Both sides are always evaluated; there are no side effects to skip.
//! - `min` and `max` propagate NaN (use `coalesce` to choose a fallback).
//! - `abs(NaN)` is NaN; `missing(a)` is `1.0` when `a` is NaN, else `0.0`;
//!   `coalesce(a, b)` is `a` unless `a` is NaN, else `b`.
//!
//! # Evaluation
//!
//! Names are resolved to feature offsets when compiling. [`Program::eval`]
//! runs a flat list of ops over a fixed `[f64; MAX_STACK]` array on the Rust
//! stack: no allocation, no I/O, no locking. The stack depth a program needs
//! is computed when compiling and programs needing more than [`MAX_STACK`]
//! slots are rejected, so the interpreter cannot overflow. An offset past the
//! end of the input slice reads as NaN (missing) instead of panicking.
//! Sub-expressions made only of constants are folded at compile time with the
//! same functions the interpreter uses, so folding cannot change a result.
//! A source longer than [`MAX_SOURCE`] bytes, with more than
//! [`MAX_OPERATORS`] operators or a tree deeper than [`MAX_DEPTH`] is refused
//! with a compile error before anything recursive runs over it.

use std::fmt;

/// Most stack slots a program may need.
pub const MAX_STACK: usize = 32;
/// Deepest nesting of parentheses, `not`, unary minus and calls the parser
/// accepts (keeps the recursive parser far from overflowing the thread stack).
pub const MAX_NESTING: usize = 128;
/// Longest source the compiler reads, in bytes.
pub const MAX_SOURCE: usize = 256 * 1024;
/// Most operators (and two-argument calls) one expression may have: a chain
/// like `a + a + …` builds a tree as deep as it is long, so this keeps any
/// tree small enough to build and drop safely.
pub const MAX_OPERATORS: usize = 2048;
/// Deepest expression tree accepted (folding and emitting recurse this deep).
pub const MAX_DEPTH: usize = 1024;

/// A compile error with the byte offset in the source where it was found.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("at byte {pos}: {message}")]
pub struct CompileError {
    /// Byte offset into the source.
    pub pos: usize,
    pub message: String,
}

impl CompileError {
    fn new(pos: usize, message: impl Into<String>) -> Self {
        Self {
            pos,
            message: message.into(),
        }
    }

    /// The error with the offending line of `src` and a caret under the
    /// position, for showing to people.
    pub fn render(&self, src: &str) -> String {
        let pos = self.pos.min(src.len());
        let start = src[..pos].rfind('\n').map_or(0, |i| i + 1);
        let end = src[pos..].find('\n').map_or(src.len(), |i| pos + i);
        let col = src[start..pos].chars().count();
        format!("{}\n{}\n{}^", self, &src[start..end], " ".repeat(col))
    }
}

/// A compiled expression.
#[derive(Clone)]
pub struct Program {
    source: String,
    ops: Box<[Op]>,
    names: Vec<String>,
    offsets: Vec<usize>,
    width: usize,
    depth: usize,
}

/// One bytecode instruction. Flat (one level of dispatch): operators are
/// their own variants rather than `Un(UnOp)` / `Bin(BinOp)`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Const(f64),
    Load(u32),
    Neg,
    Not,
    Abs,
    Missing,
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Min,
    Max,
    Coalesce,
}

impl Op {
    fn un(op: UnOp) -> Op {
        match op {
            UnOp::Neg => Op::Neg,
            UnOp::Not => Op::Not,
            UnOp::Abs => Op::Abs,
            UnOp::Missing => Op::Missing,
        }
    }

    fn bin(op: BinOp) -> Op {
        match op {
            BinOp::Add => Op::Add,
            BinOp::Sub => Op::Sub,
            BinOp::Mul => Op::Mul,
            BinOp::Div => Op::Div,
            BinOp::Lt => Op::Lt,
            BinOp::Le => Op::Le,
            BinOp::Gt => Op::Gt,
            BinOp::Ge => Op::Ge,
            BinOp::Eq => Op::Eq,
            BinOp::Ne => Op::Ne,
            BinOp::And => Op::And,
            BinOp::Or => Op::Or,
            BinOp::Min => Op::Min,
            BinOp::Max => Op::Max,
            BinOp::Coalesce => Op::Coalesce,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnOp {
    Neg,
    Not,
    Abs,
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Min,
    Max,
    Coalesce,
}

#[inline(always)]
fn truth(v: f64) -> bool {
    // NaN != 0.0 is true, so exclude it explicitly. Bitwise `&` keeps the
    // interpreter free of data-dependent branches.
    (v != 0.0) & !v.is_nan()
}

#[inline(always)]
fn b(v: bool) -> f64 {
    if v { 1.0 } else { 0.0 }
}

#[inline(always)]
fn apply_un(op: UnOp, a: f64) -> f64 {
    match op {
        UnOp::Neg => -a,
        UnOp::Not => b(!truth(a)),
        UnOp::Abs => a.abs(),
        UnOp::Missing => b(a.is_nan()),
    }
}

#[inline(always)]
fn apply_bin(op: BinOp, a: f64, c: f64) -> f64 {
    match op {
        BinOp::Add => a + c,
        BinOp::Sub => a - c,
        BinOp::Mul => a * c,
        BinOp::Div => a / c,
        // IEEE ordered comparisons are already false with NaN.
        BinOp::Lt => b(a < c),
        BinOp::Le => b(a <= c),
        BinOp::Gt => b(a > c),
        BinOp::Ge => b(a >= c),
        BinOp::Eq => b(a == c),
        // IEEE `!=` is true with NaN; ours is false.
        BinOp::Ne => b((a < c) | (a > c)),
        BinOp::And => b(truth(a) & truth(c)),
        BinOp::Or => b(truth(a) | truth(c)),
        BinOp::Min => {
            if a.is_nan() | c.is_nan() {
                f64::NAN
            } else {
                a.min(c)
            }
        }
        BinOp::Max => {
            if a.is_nan() | c.is_nan() {
                f64::NAN
            } else {
                a.max(c)
            }
        }
        BinOp::Coalesce => {
            if a.is_nan() {
                c
            } else {
                a
            }
        }
    }
}

impl Program {
    /// Evaluates the program over a feature vector. Offsets past the end of
    /// `x` read as NaN. Never allocates or panics.
    #[inline]
    pub fn eval(&self, x: &[f64]) -> f64 {
        let mut st = [0.0f64; MAX_STACK];
        let mut sp = 0usize;
        macro_rules! un {
            ($op:expr) => {
                st[sp - 1] = apply_un($op, st[sp - 1])
            };
        }
        macro_rules! bin {
            ($op:expr) => {{
                sp -= 1;
                st[sp - 1] = apply_bin($op, st[sp - 1], st[sp]);
            }};
        }
        for op in self.ops.iter() {
            match *op {
                Op::Const(c) => {
                    st[sp] = c;
                    sp += 1;
                }
                Op::Load(i) => {
                    st[sp] = x.get(i as usize).copied().unwrap_or(f64::NAN);
                    sp += 1;
                }
                Op::Neg => un!(UnOp::Neg),
                Op::Not => un!(UnOp::Not),
                Op::Abs => un!(UnOp::Abs),
                Op::Missing => un!(UnOp::Missing),
                Op::Add => bin!(BinOp::Add),
                Op::Sub => bin!(BinOp::Sub),
                Op::Mul => bin!(BinOp::Mul),
                Op::Div => bin!(BinOp::Div),
                Op::Lt => bin!(BinOp::Lt),
                Op::Le => bin!(BinOp::Le),
                Op::Gt => bin!(BinOp::Gt),
                Op::Ge => bin!(BinOp::Ge),
                Op::Eq => bin!(BinOp::Eq),
                Op::Ne => bin!(BinOp::Ne),
                Op::And => bin!(BinOp::And),
                Op::Or => bin!(BinOp::Or),
                Op::Min => bin!(BinOp::Min),
                Op::Max => bin!(BinOp::Max),
                Op::Coalesce => bin!(BinOp::Coalesce),
            }
        }
        st[0]
    }

    /// The source text as compiled.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Distinct feature names the program reads, in order of first use.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The numbers the program compares and computes with (after constant
    /// folding), in order, repeats included.
    pub fn constants(&self) -> Vec<f64> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::Const(c) => Some(*c),
                _ => None,
            })
            .collect()
    }

    /// The offset each of [`names`](Self::names) resolved to.
    pub fn offsets(&self) -> &[usize] {
        &self.offsets
    }

    /// The shortest input slice that holds every offset read (largest offset
    /// plus one; 0 when no feature is read).
    pub fn width(&self) -> usize {
        self.width
    }

    /// Stack slots the program needs (at most [`MAX_STACK`]).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Number of bytecode instructions.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Never true: every program has at least one instruction.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl fmt::Debug for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("source", &self.source)
            .field("ops", &self.ops)
            .field("depth", &self.depth)
            .finish()
    }
}

/// Programs are equal when they were compiled from the same source to the
/// same bytecode.
impl PartialEq for Program {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.ops.len() == other.ops.len()
            && self
                .ops
                .iter()
                .zip(other.ops.iter())
                .all(|(a, b)| match (a, b) {
                    (Op::Const(x), Op::Const(y)) => x.to_bits() == y.to_bits(),
                    _ => a == b,
                })
    }
}

/// Compiles `src`, resolving each feature name to an offset with `resolve`
/// (an unknown name is an error at the name's position).
pub fn compile(
    src: &str,
    resolve: &dyn Fn(&str) -> Option<usize>,
) -> Result<Program, CompileError> {
    compile_inner(src, None, resolve)
}

/// Like [`compile`], and also rejects any name resolving to an offset
/// `>= width`, so the program is known to fit an input of that width.
pub fn compile_with_width(
    src: &str,
    width: usize,
    resolve: &dyn Fn(&str) -> Option<usize>,
) -> Result<Program, CompileError> {
    compile_inner(src, Some(width), resolve)
}

fn compile_inner(
    src: &str,
    width: Option<usize>,
    resolve: &dyn Fn(&str) -> Option<usize>,
) -> Result<Program, CompileError> {
    if src.len() > MAX_SOURCE {
        return Err(CompileError::new(
            MAX_SOURCE,
            format!("expression too long (more than {MAX_SOURCE} bytes)"),
        ));
    }
    let toks = lex(src)?;
    let mut p = Parser {
        toks: &toks,
        i: 0,
        nesting: 0,
        operators: 0,
        resolve,
        width,
        names: Vec::new(),
        offsets: Vec::new(),
    };
    let ast = p.expr()?;
    let t = p.peek();
    if t.kind != Tok::Eof {
        return Err(CompileError::new(
            t.pos,
            format!(
                "unexpected {} after a complete expression",
                t.kind.describe()
            ),
        ));
    }
    if let Some(pos) = too_deep(&ast) {
        return Err(CompileError::new(
            pos,
            format!("expression too deep (more than {MAX_DEPTH} operations inside each other)"),
        ));
    }
    let ast = fold(ast);
    let mut ops = Vec::new();
    let mut depth = 0;
    emit(&ast, 0, &mut depth, &mut ops)?;
    let width = p.offsets.iter().map(|o| o + 1).max().unwrap_or(0);
    Ok(Program {
        source: src.to_string(),
        ops: ops.into_boxed_slice(),
        names: p.names,
        offsets: p.offsets,
        width,
        depth,
    })
}

// ---------------------------------------------------------------- lexer

#[derive(Debug, Clone, PartialEq)]
enum Tok<'a> {
    Num(f64),
    Ident(&'a str),
    LParen,
    RParen,
    Comma,
    Plus,
    Minus,
    Star,
    Slash,
    Lt,
    Le,
    Gt,
    Ge,
    EqEq,
    Ne,
    And,
    Or,
    Not,
    Eof,
}

impl Tok<'_> {
    fn describe(&self) -> String {
        match self {
            Tok::Num(n) => format!("number {n}"),
            Tok::Ident(s) => format!("name '{s}'"),
            Tok::LParen => "'('".into(),
            Tok::RParen => "')'".into(),
            Tok::Comma => "','".into(),
            Tok::Plus => "'+'".into(),
            Tok::Minus => "'-'".into(),
            Tok::Star => "'*'".into(),
            Tok::Slash => "'/'".into(),
            Tok::Lt => "'<'".into(),
            Tok::Le => "'<='".into(),
            Tok::Gt => "'>'".into(),
            Tok::Ge => "'>='".into(),
            Tok::EqEq => "'=='".into(),
            Tok::Ne => "'!='".into(),
            Tok::And => "'and'".into(),
            Tok::Or => "'or'".into(),
            Tok::Not => "'not'".into(),
            Tok::Eof => "end of expression".into(),
        }
    }
}

#[derive(Debug, Clone)]
struct Token<'a> {
    kind: Tok<'a>,
    pos: usize,
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_continue(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.'
}

fn lex(src: &str) -> Result<Vec<Token<'_>>, CompileError> {
    let s = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let start = i;
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let two = |a: u8, b: u8| c == a && s.get(i + 1) == Some(&b);
        let (kind, len) =
            if c.is_ascii_digit() || (c == b'.' && s.get(i + 1).is_some_and(u8::is_ascii_digit)) {
                let len = number_len(s, i)?;
                let text = &src[i..i + len];
                let v: f64 = text
                    .parse()
                    .map_err(|_| CompileError::new(i, format!("invalid number '{text}'")))?;
                (Tok::Num(v), len)
            } else if is_ident_start(c) {
                let mut j = i + 1;
                while j < s.len() && is_ident_continue(s[j]) {
                    j += 1;
                }
                let word = &src[i..j];
                if word.ends_with('.') {
                    return Err(CompileError::new(
                        j - 1,
                        format!("a name cannot end with '.': '{word}'"),
                    ));
                }
                let kind = match word {
                    "and" => Tok::And,
                    "or" => Tok::Or,
                    "not" => Tok::Not,
                    _ => Tok::Ident(word),
                };
                (kind, j - i)
            } else if two(b'<', b'=') {
                (Tok::Le, 2)
            } else if two(b'>', b'=') {
                (Tok::Ge, 2)
            } else if two(b'=', b'=') {
                (Tok::EqEq, 2)
            } else if two(b'!', b'=') {
                (Tok::Ne, 2)
            } else if two(b'&', b'&') {
                return Err(CompileError::new(i, "use 'and' instead of '&&'"));
            } else if two(b'|', b'|') {
                return Err(CompileError::new(i, "use 'or' instead of '||'"));
            } else {
                let kind = match c {
                    b'(' => Tok::LParen,
                    b')' => Tok::RParen,
                    b',' => Tok::Comma,
                    b'+' => Tok::Plus,
                    b'-' => Tok::Minus,
                    b'*' => Tok::Star,
                    b'/' => Tok::Slash,
                    b'<' => Tok::Lt,
                    b'>' => Tok::Gt,
                    b'=' => {
                        return Err(CompileError::new(
                            i,
                            "use '==' to compare; '=' is not an operator",
                        ));
                    }
                    b'!' => return Err(CompileError::new(i, "use 'not' instead of '!'")),
                    _ => {
                        let ch = src[i..].chars().next().unwrap_or('?');
                        return Err(CompileError::new(i, format!("unexpected character '{ch}'")));
                    }
                };
                (kind, 1)
            };
        out.push(Token { kind, pos: start });
        i += len;
    }
    out.push(Token {
        kind: Tok::Eof,
        pos: s.len(),
    });
    Ok(out)
}

/// Length of the number starting at `i`: digits, optional fraction, optional
/// exponent, and not followed by a name character.
fn number_len(s: &[u8], i: usize) -> Result<usize, CompileError> {
    let digits = |mut j: usize| {
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        j
    };
    let mut j = digits(i);
    if j < s.len() && s[j] == b'.' {
        j = digits(j + 1);
    }
    if j < s.len() && (s[j] == b'e' || s[j] == b'E') {
        let mut k = j + 1;
        if k < s.len() && (s[k] == b'+' || s[k] == b'-') {
            k += 1;
        }
        let end = digits(k);
        if end == k {
            return Err(CompileError::new(
                j,
                "the exponent of a number needs digits",
            ));
        }
        j = end;
    }
    if j < s.len() && (is_ident_continue(s[j])) {
        return Err(CompileError::new(
            j,
            "invalid number: unexpected character after it",
        ));
    }
    Ok(j - i)
}

// ---------------------------------------------------------------- parser

#[derive(Debug)]
enum Node {
    Num(f64, usize),
    Var { off: u32, pos: usize },
    Un(UnOp, Box<Node>),
    Bin(BinOp, Box<Node>, Box<Node>, usize),
}

struct Parser<'t, 'a, 'r> {
    toks: &'t [Token<'a>],
    i: usize,
    nesting: usize,
    operators: usize,
    resolve: &'r dyn Fn(&str) -> Option<usize>,
    width: Option<usize>,
    names: Vec<String>,
    offsets: Vec<usize>,
}

impl<'a> Parser<'_, 'a, '_> {
    fn peek(&self) -> &Token<'a> {
        &self.toks[self.i]
    }

    fn bump(&mut self) -> Token<'a> {
        let t = self.toks[self.i].clone();
        if t.kind != Tok::Eof {
            self.i += 1;
        }
        t
    }

    fn enter(&mut self, pos: usize) -> Result<(), CompileError> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return Err(CompileError::new(
                pos,
                format!("expression nested more than {MAX_NESTING} levels deep"),
            ));
        }
        Ok(())
    }

    /// Counts one more operator at `pos`; past [`MAX_OPERATORS`] an error.
    fn operator(&mut self, pos: usize) -> Result<(), CompileError> {
        self.operators += 1;
        if self.operators > MAX_OPERATORS {
            return Err(CompileError::new(
                pos,
                format!("expression too long (more than {MAX_OPERATORS} operators)"),
            ));
        }
        Ok(())
    }

    fn expr(&mut self) -> Result<Node, CompileError> {
        self.or()
    }

    fn or(&mut self) -> Result<Node, CompileError> {
        let mut l = self.and()?;
        while self.peek().kind == Tok::Or {
            let pos = self.bump().pos;
            self.operator(pos)?;
            let r = self.and()?;
            l = Node::Bin(BinOp::Or, Box::new(l), Box::new(r), pos);
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<Node, CompileError> {
        let mut l = self.not()?;
        while self.peek().kind == Tok::And {
            let pos = self.bump().pos;
            self.operator(pos)?;
            let r = self.not()?;
            l = Node::Bin(BinOp::And, Box::new(l), Box::new(r), pos);
        }
        Ok(l)
    }

    fn not(&mut self) -> Result<Node, CompileError> {
        if self.peek().kind == Tok::Not {
            let pos = self.bump().pos;
            self.enter(pos)?;
            let a = self.not()?;
            self.nesting -= 1;
            return Ok(Node::Un(UnOp::Not, Box::new(a)));
        }
        self.cmp()
    }

    fn cmp_op(t: &Tok) -> Option<BinOp> {
        Some(match t {
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            Tok::EqEq => BinOp::Eq,
            Tok::Ne => BinOp::Ne,
            _ => return None,
        })
    }

    fn cmp(&mut self) -> Result<Node, CompileError> {
        let l = self.add()?;
        let Some(op) = Self::cmp_op(&self.peek().kind) else {
            return Ok(l);
        };
        let pos = self.bump().pos;
        self.operator(pos)?;
        let r = self.add()?;
        if Self::cmp_op(&self.peek().kind).is_some() {
            return Err(CompileError::new(
                self.peek().pos,
                "comparisons cannot be chained; join them with 'and'",
            ));
        }
        Ok(Node::Bin(op, Box::new(l), Box::new(r), pos))
    }

    fn add(&mut self) -> Result<Node, CompileError> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek().kind {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => return Ok(l),
            };
            let pos = self.bump().pos;
            self.operator(pos)?;
            let r = self.mul()?;
            l = Node::Bin(op, Box::new(l), Box::new(r), pos);
        }
    }

    fn mul(&mut self) -> Result<Node, CompileError> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek().kind {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                _ => return Ok(l),
            };
            let pos = self.bump().pos;
            self.operator(pos)?;
            let r = self.unary()?;
            l = Node::Bin(op, Box::new(l), Box::new(r), pos);
        }
    }

    fn unary(&mut self) -> Result<Node, CompileError> {
        if self.peek().kind == Tok::Minus {
            let pos = self.bump().pos;
            self.enter(pos)?;
            let a = self.unary()?;
            self.nesting -= 1;
            return Ok(Node::Un(UnOp::Neg, Box::new(a)));
        }
        self.primary()
    }

    fn expect(&mut self, kind: Tok, what: &str) -> Result<(), CompileError> {
        let t = self.peek();
        if t.kind == kind {
            self.bump();
            Ok(())
        } else {
            Err(CompileError::new(
                t.pos,
                format!("expected {what}, found {}", t.kind.describe()),
            ))
        }
    }

    fn primary(&mut self) -> Result<Node, CompileError> {
        let t = self.bump();
        match t.kind {
            Tok::Num(v) => Ok(Node::Num(v, t.pos)),
            Tok::LParen => {
                self.enter(t.pos)?;
                let e = self.expr()?;
                self.expect(Tok::RParen, "')'")?;
                self.nesting -= 1;
                Ok(e)
            }
            Tok::Ident(name) if self.peek().kind == Tok::LParen => self.call(name, t.pos),
            Tok::Ident(name) => self.var(name, t.pos),
            other => Err(CompileError::new(
                t.pos,
                format!("expected a number, name or '(', found {}", other.describe()),
            )),
        }
    }

    fn call(&mut self, name: &str, pos: usize) -> Result<Node, CompileError> {
        let arity = match name {
            "abs" | "missing" => 1,
            "min" | "max" | "coalesce" => 2,
            _ => {
                return Err(CompileError::new(
                    pos,
                    format!("unknown function '{name}' (known: min, max, abs, missing, coalesce)"),
                ));
            }
        };
        self.enter(pos)?;
        if arity == 2 {
            self.operator(pos)?;
        }
        self.bump(); // '('
        let mut args = Vec::with_capacity(2);
        if self.peek().kind != Tok::RParen {
            loop {
                args.push(self.expr()?);
                if self.peek().kind == Tok::Comma {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "')' or ','")?;
        self.nesting -= 1;
        if args.len() != arity {
            return Err(CompileError::new(
                pos,
                format!(
                    "{name}() takes {arity} argument{}, got {}",
                    if arity == 1 { "" } else { "s" },
                    args.len()
                ),
            ));
        }
        let mut args = args.into_iter();
        let a = Box::new(args.next().expect("arity checked"));
        Ok(match name {
            "abs" => Node::Un(UnOp::Abs, a),
            "missing" => Node::Un(UnOp::Missing, a),
            _ => {
                let c = Box::new(args.next().expect("arity checked"));
                let op = match name {
                    "min" => BinOp::Min,
                    "max" => BinOp::Max,
                    _ => BinOp::Coalesce,
                };
                Node::Bin(op, a, c, pos)
            }
        })
    }

    fn var(&mut self, name: &str, pos: usize) -> Result<Node, CompileError> {
        let off = (self.resolve)(name)
            .ok_or_else(|| CompileError::new(pos, format!("unknown feature '{name}'")))?;
        if let Some(w) = self.width
            && off >= w
        {
            return Err(CompileError::new(
                pos,
                format!("feature '{name}' resolves to offset {off}, beyond the input width {w}"),
            ));
        }
        let off32 = u32::try_from(off).map_err(|_| {
            CompileError::new(pos, format!("feature '{name}' offset {off} is too large"))
        })?;
        if !self.names.iter().any(|n| n == name) {
            self.names.push(name.to_string());
            self.offsets.push(off);
        }
        Ok(Node::Var { off: off32, pos })
    }
}

// ---------------------------------------------------------------- folding and emission

fn fold(n: Node) -> Node {
    match n {
        Node::Un(op, a) => match fold(*a) {
            Node::Num(v, pos) => Node::Num(apply_un(op, v), pos),
            a => Node::Un(op, Box::new(a)),
        },
        Node::Bin(op, l, r, pos) => match (fold(*l), fold(*r)) {
            (Node::Num(a, _), Node::Num(c, _)) => Node::Num(apply_bin(op, a, c), pos),
            (l, r) => Node::Bin(op, Box::new(l), Box::new(r), pos),
        },
        n => n,
    }
}

/// Where the tree first goes deeper than [`MAX_DEPTH`], if it does
/// (walked without recursion, so any tree can be measured).
fn too_deep(root: &Node) -> Option<usize> {
    let mut todo = vec![(root, 1usize)];
    while let Some((n, d)) = todo.pop() {
        if d > MAX_DEPTH {
            return Some(node_pos(n));
        }
        match n {
            Node::Num(..) | Node::Var { .. } => {}
            Node::Un(_, a) => todo.push((a, d + 1)),
            Node::Bin(_, l, r, _) => {
                todo.push((l, d + 1));
                todo.push((r, d + 1));
            }
        }
    }
    None
}

fn node_pos(n: &Node) -> usize {
    match n {
        Node::Num(_, pos) | Node::Var { pos, .. } => *pos,
        Node::Un(_, a) => node_pos(a),
        Node::Bin(_, _, _, pos) => *pos,
    }
}

/// Emits `n` with `sp` values already on the stack, tracking the deepest
/// stack reached in `depth`.
fn emit(n: &Node, sp: usize, depth: &mut usize, ops: &mut Vec<Op>) -> Result<(), CompileError> {
    let push = |depth: &mut usize, n: &Node| {
        if sp + 1 > MAX_STACK {
            return Err(CompileError::new(
                node_pos(n),
                format!(
                    "expression needs more than {MAX_STACK} stack slots; reduce nesting on the right-hand side"
                ),
            ));
        }
        *depth = (*depth).max(sp + 1);
        Ok(())
    };
    match n {
        Node::Num(v, _) => {
            push(depth, n)?;
            ops.push(Op::Const(*v));
        }
        Node::Var { off, .. } => {
            push(depth, n)?;
            ops.push(Op::Load(*off));
        }
        Node::Un(op, a) => {
            emit(a, sp, depth, ops)?;
            ops.push(Op::un(*op));
        }
        Node::Bin(op, l, r, _) => {
            emit(l, sp, depth, ops)?;
            emit(r, sp + 1, depth, ops)?;
            ops.push(Op::bin(*op));
        }
    }
    Ok(())
}
