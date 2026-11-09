//! Checking a combinational chip against a rule, for every input combination.
//!
//! A rule is an integer relation over pin names, e.g.
//! `S + 256*COUT == X + Y + CIN`. Several rules are separated by `;` or new
//! lines; all must hold. Pin values are unsigned integers.
//!
//! Operators, loosest first: `|`, `^`, `&`, `<< >>`, `+ -`, `* / %`, then
//! unary `- ~ !`; parentheses group. A rule compares two sides with `==`,
//! `!=`, `<`, `<=`, `>` or `>=`; inside parentheses a comparison is a value,
//! 1 or 0: `BORROW == (X < Y)`. Functions:
//!
//! | Function | Value |
//! | --- | --- |
//! | `wrap(x, n)` | `x` modulo `2^n` (overflow, as the hardware does) |
//! | `bit(x, i)` | bit `i` of `x` (0 = least significant) |
//! | `bits(x, lo, n)` | `n` bits of `x` starting at bit `lo` |
//! | `signed(x, n)` | `x` read as an `n`-bit two's-complement number |
//! | `ones(x)` | number of 1 bits |
//! | `select(c, a, b)` | `a` if `c` is not 0, else `b` |
//! | `min(a, b, ..)`, `max(a, b, ..)`, `abs(x)` | as usual |

use std::collections::BTreeMap;
use std::fmt;

use crate::analysis::{combination, evaluate, input_bits};
use crate::description::ChipDescription;
use crate::library::ChipLibrary;
use crate::sim::Simulator;

/// Most input bits checked (2^20 = 1 048 576 combinations).
pub const MAX_VERIFY_BITS: u32 = 20;
/// Longest rule text accepted.
pub const MAX_RULE_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Num(i64),
    Pin(String),
    Unary(char, Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
struct Rule {
    text: String,
    left: Expr,
    right: Expr,
    op: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(i64),
    Name(String),
    Sym(&'static str),
}

const SYMBOLS: [&str; 22] = [
    "==", "!=", "<=", ">=", "<<", ">>", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "~", "!", "(", ")", ",", "=",
];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') {
                i += 1;
            }
            let text: String = chars.get(start..i).unwrap_or_default().iter().collect();
            let clean = text.replace('_', "").to_ascii_lowercase();
            let v = if let Some(h) = clean.strip_prefix("0x") {
                i64::from_str_radix(h, 16)
            } else if let Some(b) = clean.strip_prefix("0b") {
                i64::from_str_radix(b, 2)
            } else {
                clean.parse()
            };
            out.push(Tok::Num(v.map_err(|_| format!("'{text}' is not a number"))?));
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                i += 1;
            }
            out.push(Tok::Name(chars.get(start..i).unwrap_or_default().iter().collect()));
            continue;
        }
        if c == '"' {
            let start = i + 1;
            i += 1;
            while chars.get(i).is_some_and(|&c| c != '"') {
                i += 1;
            }
            if chars.get(i).is_none() {
                return Err("unterminated quoted pin name".into());
            }
            out.push(Tok::Name(chars.get(start..i).unwrap_or_default().iter().collect()));
            i += 1;
            continue;
        }
        let rest: String = chars
            .get(i..(i + 2).min(chars.len()))
            .unwrap_or_default()
            .iter()
            .collect();
        let Some(sym) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
            return Err(format!("unexpected character '{c}' at column {}", i + 1));
        };
        if *sym == "=" {
            return Err(format!("single '=' at column {}: use '==' to compare", i + 1));
        }
        out.push(Tok::Sym(sym));
        i += sym.len();
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

/// Binary operator levels, loosest first.
const LEVELS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, sym: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Sym(s)) if *s == sym) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_any(&mut self, syms: &[&'static str]) -> Option<&'static str> {
        let found = syms
            .iter()
            .copied()
            .find(|s| matches!(self.peek(), Some(Tok::Sym(t)) if t == s))?;
        self.pos += 1;
        Some(found)
    }

    fn expr(&mut self, depth: usize) -> Result<Expr, String> {
        self.level(0, depth)
    }

    fn level(&mut self, level: usize, depth: usize) -> Result<Expr, String> {
        if depth > 64 {
            return Err("expression is nested too deeply".into());
        }
        let Some(ops) = LEVELS.get(level) else {
            return self.unary(depth);
        };
        let mut e = self.level(level + 1, depth)?;
        while let Some(op) = self.eat_any(ops) {
            e = Expr::Bin(op, Box::new(e), Box::new(self.level(level + 1, depth)?));
        }
        Ok(e)
    }

    fn unary(&mut self, depth: usize) -> Result<Expr, String> {
        for (sym, op) in [("-", '-'), ("~", '~'), ("!", '!')] {
            if self.eat(sym) {
                return Ok(Expr::Unary(op, Box::new(self.unary(depth + 1)?)));
            }
        }
        if self.eat("+") {
            return self.unary(depth + 1);
        }
        match self.toks.get(self.pos).cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Name(n)) => {
                self.pos += 1;
                if self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr(depth + 1)?);
                            if self.eat(")") {
                                break;
                            }
                            if !self.eat(",") {
                                return Err(format!("expected ',' or ')' in {n}(...)"));
                            }
                        }
                    }
                    Ok(Expr::Call(n.to_ascii_lowercase(), args))
                } else {
                    Ok(Expr::Pin(n))
                }
            }
            Some(Tok::Sym("(")) => {
                self.pos += 1;
                let mut e = self.expr(depth + 1)?;
                // Inside parentheses a comparison is a value: 1 if true, else 0.
                if let Some(op) = self.eat_any(&COMPARISONS) {
                    e = Expr::Bin(op, Box::new(e), Box::new(self.expr(depth + 1)?));
                }
                if !self.eat(")") {
                    return Err("missing ')'".into());
                }
                Ok(e)
            }
            Some(Tok::Sym(s)) => Err(format!("unexpected '{s}'")),
            None => Err("unexpected end of rule".into()),
        }
    }
}

const COMPARISONS: [&str; 6] = ["==", "!=", "<=", ">=", "<", ">"];

fn parse_rules(text: &str) -> Result<Vec<Rule>, String> {
    if text.len() > MAX_RULE_BYTES {
        return Err(format!("rules are longer than {MAX_RULE_BYTES} bytes"));
    }
    let mut rules = Vec::new();
    for part in text.split([';', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let toks = lex(part).map_err(|e| format!("in '{part}': {e}"))?;
        let mut p = Parser { toks, pos: 0 };
        let left = p.expr(0).map_err(|e| format!("in '{part}': {e}"))?;
        let Some(op) = p.eat_any(&COMPARISONS) else {
            return Err(format!("'{part}' needs '==', '!=', '<', '<=', '>' or '>='"));
        };
        let right = p.expr(0).map_err(|e| format!("in '{part}': {e}"))?;
        if p.pos != p.toks.len() {
            return Err(format!("unexpected text at the end of '{part}'"));
        }
        rules.push(Rule {
            text: part.to_string(),
            left,
            right,
            op,
        });
    }
    if rules.is_empty() {
        return Err("give at least one rule, e.g. 'OUT == A & B'".into());
    }
    Ok(rules)
}

fn low_bits(x: i64, n: i64) -> i64 {
    let n = n.clamp(0, 62);
    x.rem_euclid(1i64 << n)
}

fn eval(e: &Expr, vars: &BTreeMap<String, i64>) -> Result<i64, String> {
    Ok(match e {
        Expr::Num(n) => *n,
        Expr::Pin(n) => *vars
            .get(&n.to_ascii_uppercase())
            .ok_or_else(|| format!("unknown pin '{n}'"))?,
        Expr::Unary(op, x) => {
            let v = eval(x, vars)?;
            match op {
                '-' => v.saturating_neg(),
                '~' => !v,
                _ => i64::from(v == 0),
            }
        }
        Expr::Bin(op, a, b) => {
            let (a, b) = (eval(a, vars)?, eval(b, vars)?);
            match *op {
                "+" => a.saturating_add(b),
                "-" => a.saturating_sub(b),
                "*" => a.saturating_mul(b),
                "/" => a.checked_div(b).ok_or("division by zero")?,
                "%" => a.checked_rem(b).ok_or("division by zero")?,
                "&" => a & b,
                "|" => a | b,
                "^" => a ^ b,
                "<<" => a.checked_shl(b.clamp(0, 63) as u32).unwrap_or(0),
                ">>" => a >> b.clamp(0, 63),
                cmp => i64::from(holds(cmp, a, b)),
            }
        }
        Expr::Call(f, args) => {
            let v: Vec<i64> = args.iter().map(|a| eval(a, vars)).collect::<Result<_, _>>()?;
            let arg = |i: usize| v.get(i).copied().unwrap_or(0);
            let arity = |n: usize| {
                if v.len() == n {
                    Ok(())
                } else {
                    Err(format!("{f}() takes {n} argument(s)"))
                }
            };
            match f.as_str() {
                "min" => v.iter().copied().min().ok_or("min() needs arguments")?,
                "max" => v.iter().copied().max().ok_or("max() needs arguments")?,
                "abs" => {
                    arity(1)?;
                    arg(0).saturating_abs()
                }
                "wrap" => {
                    arity(2)?;
                    low_bits(arg(0), arg(1))
                }
                "bit" => {
                    arity(2)?;
                    (arg(0) >> arg(1).clamp(0, 63)) & 1
                }
                "bits" => {
                    arity(3)?;
                    low_bits(arg(0) >> arg(1).clamp(0, 63), arg(2))
                }
                "signed" => {
                    arity(2)?;
                    let n = arg(1).clamp(1, 62);
                    let x = low_bits(arg(0), n);
                    if x >> (n - 1) == 1 { x - (1i64 << n) } else { x }
                }
                "ones" => {
                    arity(1)?;
                    i64::from(arg(0).count_ones())
                }
                "select" => {
                    arity(3)?;
                    if arg(0) != 0 { arg(1) } else { arg(2) }
                }
                other => {
                    return Err(format!(
                        "unknown function '{other}'; use wrap, bit, bits, signed, ones, select, min, max or abs"
                    ));
                }
            }
        }
    })
}

fn holds(op: &str, l: i64, r: i64) -> bool {
    match op {
        "==" => l == r,
        "!=" => l != r,
        "<" => l < r,
        "<=" => l <= r,
        ">" => l > r,
        _ => l >= r,
    }
}

/// One input combination that broke a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Every pin value (inputs and outputs); `None` for a disconnected output.
    pub values: BTreeMap<String, Option<i64>>,
    /// The rule that failed, with both sides evaluated.
    pub message: String,
}

/// Result of [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Combinations checked.
    pub combinations: usize,
    /// Combinations that met every rule.
    pub passed: usize,
    /// Combinations that broke a rule.
    pub failed: usize,
    /// Example failures (up to the limit given), spread over all of them.
    pub failures: Vec<Failure>,
}

/// Why verification could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError(pub String);

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for VerifyError {}

/// Checks `rules` for every input combination of a combinational chip.
/// Reports up to `max_failures` failures, spread evenly over all the
/// failing combinations (not just the first ones).
pub fn verify(
    chip: &ChipDescription,
    lib: &ChipLibrary,
    rules: &str,
    max_failures: usize,
) -> Result<Report, VerifyError> {
    let rules = parse_rules(rules).map_err(VerifyError)?;
    let bits = input_bits(chip);
    if bits > MAX_VERIFY_BITS {
        return Err(VerifyError(format!(
            "{} has {bits} input bits; verify handles up to {MAX_VERIFY_BITS}. Use test cases instead",
            chip.name
        )));
    }
    // Check pin names before running anything.
    let known: Vec<String> = chip
        .input_pins
        .iter()
        .chain(&chip.output_pins)
        .map(|p| p.name.to_ascii_uppercase())
        .collect();
    let probe: BTreeMap<String, i64> = known.iter().map(|n| (n.clone(), 1)).collect();
    for r in &rules {
        for side in [&r.left, &r.right] {
            if let Err(e) = eval(side, &probe)
                && e.starts_with("unknown")
            {
                return Err(VerifyError(format!(
                    "in '{}': {e} (pins of {}: {})",
                    r.text,
                    chip.name,
                    known.join(", ")
                )));
            }
        }
    }

    let mut sim = Simulator::build(chip, lib, 1).map_err(|e| VerifyError(e.to_string()))?;
    sim.steps_per_clock_transition = 0;
    let rows = 1usize << bits;
    let mut report = Report {
        combinations: rows,
        passed: 0,
        failed: 0,
        failures: Vec::new(),
    };
    let mut failures: Vec<Failure> = Vec::new();
    for n in 0..rows {
        let inputs = combination(chip, n as u64);
        let (outs, _) = evaluate(&mut sim, chip, &inputs);
        let mut values: BTreeMap<String, Option<i64>> = BTreeMap::new();
        for (p, &v) in chip.input_pins.iter().zip(&inputs) {
            values.insert(p.name.to_ascii_uppercase(), Some(i64::from(v)));
        }
        for (p, s) in chip.output_pins.iter().zip(&outs) {
            let w = p.bit_count.get();
            let v = (!s.any_disconnected(w)).then(|| i64::from(s.value(w)));
            values.insert(p.name.to_ascii_uppercase(), v);
        }
        let disconnected: Vec<&String> = values.iter().filter(|(_, v)| v.is_none()).map(|(k, _)| k).collect();
        let message = if !disconnected.is_empty() {
            Some(format!(
                "output(s) disconnected: {}",
                disconnected.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ))
        } else {
            let vars: BTreeMap<String, i64> = values.iter().filter_map(|(k, v)| v.map(|v| (k.clone(), v))).collect();
            rules.iter().find_map(|r| {
                let (l, rv) = match (eval(&r.left, &vars), eval(&r.right, &vars)) {
                    (Ok(l), Ok(rv)) => (l, rv),
                    (Err(e), _) | (_, Err(e)) => return Some(e),
                };
                (!holds(r.op, l, rv)).then(|| format!("{} is false: left side = {l}, right side = {rv}", r.text))
            })
        };
        match message {
            None => report.passed += 1,
            Some(message) => {
                report.failed += 1;
                failures.push(Failure { values, message });
            }
        }
    }
    // Pick examples spread over the failures, first and last included.
    let n = failures.len();
    let shown = n.min(max_failures);
    let picks: Vec<usize> = match shown {
        0 => Vec::new(),
        1 => vec![0],
        k => (0..k).map(|i| i * (n - 1) / (k - 1)).collect(),
    };
    report.failures = picks.into_iter().filter_map(|i| failures.get(i).cloned()).collect();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    fn value(s: &str) -> i64 {
        let r = parse_rules(&format!("{s} == 0")).expect("parse");
        eval(&r[0].left, &vars(&[])).expect("eval")
    }

    #[test]
    fn parses_and_evaluates() {
        let rules = parse_rules("S + 256*COUT == X + Y + CIN; COUT <= 1").expect("parse");
        assert_eq!(rules.len(), 2);
        let v = vars(&[("S", 0xFE), ("COUT", 1), ("X", 0xFF), ("Y", 0xFF), ("CIN", 0)]);
        let r = &rules[0];
        assert_eq!(eval(&r.left, &v), eval(&r.right, &v));
    }

    #[test]
    fn precedence_is_c_like() {
        assert_eq!(value("1 + 2 * 3"), 7);
        assert_eq!(value("1 | 2 & 3"), 3);
        assert_eq!(value("1 << 2 + 1"), 8);
        assert_eq!(value("0xF0 ^ 0xFF"), 0x0F);
        assert_eq!(value("-(2 - 5) * 2"), 6);
        assert_eq!(value("~0 & 0xF"), 15);
        assert_eq!(value("!5 + !0"), 1);
        assert_eq!(value("(3 < 5) + (2 == 2) + (1 > 4)"), 2);
    }

    #[test]
    fn functions() {
        assert_eq!(value("wrap(256 + 3, 8)"), 3);
        assert_eq!(value("wrap(-1, 8)"), 255);
        assert_eq!(value("bit(0b100, 2)"), 1);
        assert_eq!(value("bits(0xABCD, 4, 8)"), 0xBC);
        assert_eq!(value("signed(0xFF, 8)"), -1);
        assert_eq!(value("signed(0x7F, 8)"), 127);
        assert_eq!(value("ones(0b1011)"), 3);
        assert_eq!(value("select(2, 10, 20) + select(0, 1, 2)"), 12);
        assert_eq!(value("min(3, 2, 7) + max(1, 4)"), 6);
    }

    #[test]
    fn single_equals_gets_a_hint() {
        let e = parse_rules("Y = X").expect_err("single =");
        assert!(e.contains("use '=='"), "{e}");
        assert!(e.contains("column 3"), "{e}");
    }

    #[test]
    fn bad_rules_are_explained() {
        assert!(parse_rules("X + 1").is_err());
        assert!(parse_rules("X == (1").is_err());
        assert!(parse_rules("").is_err());
        let r = parse_rules("foo(X) == 1").expect("parse");
        assert!(eval(&r[0].left, &vars(&[("X", 1)])).is_err());
        let r = parse_rules("X / 0 == 1").expect("parse");
        assert!(eval(&r[0].left, &vars(&[("X", 1)])).is_err());
    }
}
