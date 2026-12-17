//! Arithmetic and the comparison rules of XPath 1.0, section 3.4.

use std::collections::HashSet;

use crate::ast::BinOp;
use crate::eval::{Eval, R, Str, Val};
use crate::node::XPathNode;

/// Mirror image of a relational operator, for `a op b` written as `b op' a`.
fn flip(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        other => other,
    }
}

/// `a op b` for a comparison operator. Only comparisons are passed here;
/// the arithmetic arm exists to keep the match exhaustive without a panic.
fn compare_numbers(op: BinOp, a: f64, b: f64) -> bool {
    match op {
        BinOp::Eq => a == b,
        BinOp::Ne => a != b,
        BinOp::Lt => a < b,
        BinOp::Le => a <= b,
        BinOp::Gt => a > b,
        BinOp::Ge => a >= b,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => false,
    }
}

fn is_equality(op: BinOp) -> bool {
    matches!(op, BinOp::Eq | BinOp::Ne)
}

impl<'a, 'input> Eval<'_, 'a, 'input> {
    pub(crate) fn binary(
        &mut self,
        op: BinOp,
        lhs: Val<'a, 'input>,
        rhs: Val<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        let f: fn(f64, f64) -> f64 = match op {
            BinOp::Add => |a, b| a + b,
            BinOp::Sub => |a, b| a - b,
            BinOp::Mul => |a, b| a * b,
            BinOp::Div => |a, b| a / b,
            // Truncating remainder, like Java's `%` and C's fmod.
            BinOp::Mod => |a, b| a % b,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                return self.compare(op, lhs, rhs).map(Val::Bool);
            }
        };
        let a = self.number_of(lhs)?;
        let b = self.number_of(rhs)?;
        Ok(Val::Num(f(a, b)))
    }

    fn compare(&mut self, op: BinOp, l: Val<'a, 'input>, r: Val<'a, 'input>) -> R<bool> {
        match (l, r) {
            (Val::Nodes(a), Val::Nodes(b)) => self.compare_node_sets(op, &a, &b),
            (Val::Nodes(a), Val::Bool(b)) => Ok(compare_booleans(op, !a.is_empty(), b)),
            (Val::Bool(a), Val::Nodes(b)) => Ok(compare_booleans(op, a, !b.is_empty())),
            (Val::Nodes(a), Val::Num(x)) => self.some_node_number(op, &a, x),
            (Val::Num(x), Val::Nodes(b)) => self.some_node_number(flip(op), &b, x),
            (Val::Nodes(a), Val::Str(s)) => self.some_node_string(op, &a, &s),
            (Val::Str(s), Val::Nodes(b)) => self.some_node_string(flip(op), &b, &s),
            (l, r) => {
                if !is_equality(op) {
                    let (a, b) = (self.number_of(l)?, self.number_of(r)?);
                    return Ok(compare_numbers(op, a, b));
                }
                if matches!(l, Val::Bool(_)) || matches!(r, Val::Bool(_)) {
                    let (a, b) = (Self::boolean_of(&l), Self::boolean_of(&r));
                    return Ok(compare_booleans(op, a, b));
                }
                if matches!(l, Val::Num(_)) || matches!(r, Val::Num(_)) {
                    let (a, b) = (self.number_of(l)?, self.number_of(r)?);
                    return Ok(compare_numbers(op, a, b));
                }
                let (a, b) = (self.string_of(l)?, self.string_of(r)?);
                self.charge_bytes(a.len().min(b.len()))?;
                Ok((*a == *b) == (op == BinOp::Eq))
            }
        }
    }

    /// `nodes op x`: some node's number compares.
    fn some_node_number(&mut self, op: BinOp, nodes: &[XPathNode<'a, 'input>], x: f64) -> R<bool> {
        for &n in nodes {
            let s = self.string_value(n)?;
            if compare_numbers(op, self.parse_number(&s)?, x) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `nodes op s`: string-values for `=` and `!=`, numbers otherwise.
    fn some_node_string(&mut self, op: BinOp, nodes: &[XPathNode<'a, 'input>], s: &str) -> R<bool> {
        if !is_equality(op) {
            let x = self.parse_number(s)?;
            return self.some_node_number(op, nodes, x);
        }
        for &n in nodes {
            let v = self.string_value(n)?;
            self.charge_bytes(v.len().min(s.len()))?;
            if (*v == *s) == (op == BinOp::Eq) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn compare_node_sets(
        &mut self,
        op: BinOp,
        a: &[XPathNode<'a, 'input>],
        b: &[XPathNode<'a, 'input>],
    ) -> R<bool> {
        if a.is_empty() || b.is_empty() {
            return Ok(false);
        }
        match op {
            BinOp::Eq => {
                // Hash the smaller side; a single node needs no set at all.
                let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
                if let [one] = small {
                    let s = self.string_value(*one)?;
                    return self.some_node_string(BinOp::Eq, large, &s);
                }
                let mut set: HashSet<Str<'a>> = HashSet::with_capacity(small.len());
                for &n in small {
                    let s = self.string_value(n)?;
                    self.charge_bytes(s.len())?;
                    set.insert(s);
                }
                for &n in large {
                    let s = self.string_value(n)?;
                    self.charge_bytes(s.len())?;
                    if set.contains(&s) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            BinOp::Ne => {
                // True unless every string-value on both sides is the same.
                let first = self.string_value(a[0])?;
                for &n in a.iter().chain(b) {
                    let s = self.string_value(n)?;
                    self.charge_bytes(s.len().min(first.len()))?;
                    if *s != *first {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => {
                // Some pair satisfies `x op y` iff the extreme values do.
                let (amin, amax) = self.number_range(a)?;
                let (bmin, bmax) = self.number_range(b)?;
                Ok(match op {
                    BinOp::Lt => amin < bmax,
                    BinOp::Le => amin <= bmax,
                    BinOp::Gt => amax > bmin,
                    _ => amax >= bmin,
                })
            }
        }
    }

    /// Minimum and maximum of the numeric string-values, NaNs ignored
    /// (NaN, NaN when all are NaN, which makes every comparison false).
    fn number_range(&mut self, nodes: &[XPathNode<'a, 'input>]) -> R<(f64, f64)> {
        let (mut lo, mut hi) = (f64::NAN, f64::NAN);
        for &n in nodes {
            let s = self.string_value(n)?;
            let x = self.parse_number(&s)?;
            if !x.is_nan() {
                lo = if lo.is_nan() { x } else { lo.min(x) };
                hi = if hi.is_nan() { x } else { hi.max(x) };
            }
        }
        Ok((lo, hi))
    }
}

/// Booleans: `=` and `!=` directly, the others as the numbers 0 and 1.
fn compare_booleans(op: BinOp, a: bool, b: bool) -> bool {
    if is_equality(op) {
        (a == b) == (op == BinOp::Eq)
    } else {
        compare_numbers(op, f64::from(u8::from(a)), f64::from(u8::from(b)))
    }
}
