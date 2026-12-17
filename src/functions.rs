//! The XPath 1.0 core function library (section 4). Every function charges
//! the strings it reads or produces to the step budget.

use std::collections::HashMap;

use crate::ast::{Expr, Func};
use crate::eval::{Ctx, Eval, R, Str, Val};
use crate::lexer::is_xml_space;
use crate::namespaces::XML_NAMESPACE;
use crate::node::{NodeType, XPathNode};

/// `round()`: the closest integer, ties towards positive infinity, keeping
/// negative zero for arguments in [-0.5, -0].
pub(crate) fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 && x.is_sign_negative() {
        -0.0
    } else {
        r
    }
}

/// Byte range of `substring()`: the characters at positions `p` (counted
/// from 1) with `round(start) <= p < round(start) + round(len)`, compared as
/// IEEE doubles so that NaN and infinities behave as the Recommendation's
/// examples require.
pub(crate) fn substring_range(s: &str, start: f64, len: Option<f64>) -> std::ops::Range<usize> {
    let first = round(start);
    let end = len.map_or(f64::INFINITY, |l| first + round(l));
    let mut from = None;
    let mut to = s.len();
    let mut p = 1.0;
    for (i, _) in s.char_indices() {
        let inside = p >= first && p < end;
        match (inside, from) {
            (true, None) => from = Some(i),
            (false, Some(_)) => {
                to = i;
                break;
            }
            _ => {}
        }
        if from.is_none() && p >= end {
            break;
        }
        p += 1.0;
    }
    from.map_or(0..0, |f| f..to)
}

pub(crate) fn normalize_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split(is_xml_space).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `translate()` in one pass over each string: the first occurrence of a
/// character in `from` decides its replacement, or its removal when `to` is
/// shorter.
pub(crate) fn translate(s: &str, from: &str, to: &str) -> String {
    let mut map: HashMap<char, Option<char>> = HashMap::new();
    let mut replacements = to.chars();
    for f in from.chars() {
        let r = replacements.next();
        map.entry(f).or_insert(r);
    }
    s.chars()
        .filter_map(|c| map.get(&c).copied().unwrap_or(Some(c)))
        .collect()
}

/// `lang()`: whether `tag` equals `wanted` or starts with it followed by `-`,
/// ignoring case.
fn lang_matches(tag: &str, wanted: &str) -> bool {
    let mut t = tag.chars().flat_map(char::to_lowercase);
    for w in wanted.chars().flat_map(char::to_lowercase) {
        if t.next() != Some(w) {
            return false;
        }
    }
    matches!(t.next(), None | Some('-'))
}

#[allow(clippy::cast_precision_loss)]
fn count(n: usize) -> f64 {
    n as f64
}

impl<'a, 'input> Eval<'_, 'a, 'input> {
    /// A string argument, charged for its length (functions read it whole).
    fn arg_str(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<Str<'a>> {
        let v = self.eval(e, c)?;
        let s = self.string_of(v)?;
        self.charge_bytes(s.len())?;
        Ok(s)
    }

    fn arg_num(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<f64> {
        let v = self.eval(e, c)?;
        self.number_of(v)
    }

    /// The string argument, or the context node's string-value if absent.
    fn arg_str_or_context(&mut self, args: &[Expr], c: Ctx<'a, 'input>) -> R<Str<'a>> {
        if let Some(e) = args.first() {
            self.arg_str(e, c)
        } else {
            let s = self.string_value(c.node)?;
            self.charge_bytes(s.len())?;
            Ok(s)
        }
    }

    /// First node of the node-set argument, or the context node if absent.
    fn arg_first_node(
        &mut self,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Option<XPathNode<'a, 'input>>> {
        match (args.first(), arg_pos.first()) {
            (Some(e), Some(&pos)) => {
                let v = self.eval(e, c)?;
                Ok(Self::node_set(v, pos, "the argument")?.first().copied())
            }
            _ => Ok(Some(c.node)),
        }
    }

    /// A string produced by a function, charged for its length.
    fn produced(&mut self, s: String) -> R<Val<'a, 'input>> {
        self.charge_bytes(s.len())?;
        Ok(Val::Str(Str::Owned(s)))
    }

    pub(crate) fn call(
        &mut self,
        func: Func,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        match func {
            Func::Last | Func::Position | Func::Count | Func::Id => {
                self.node_set_function(func, args, arg_pos, c)
            }
            Func::LocalName | Func::NamespaceUri | Func::Name => {
                let Some(n) = self.arg_first_node(args, arg_pos, c)? else {
                    return Ok(Val::Str(Str::Borrowed("")));
                };
                Ok(Val::Str(match func {
                    Func::LocalName => Str::Borrowed(n.local_name()),
                    Func::NamespaceUri => Str::Borrowed(n.namespace_uri()),
                    _ => {
                        // name() looks the prefix up among the bindings in
                        // scope, which can be many.
                        if !n.namespace_uri().is_empty() {
                            self.charge(n.tree_node().namespaces().len() as u64)?;
                        }
                        n.name().into()
                    }
                }))
            }
            Func::Boolean => self.truth(&args[0], c).map(Val::Bool),
            Func::Not => self.truth(&args[0], c).map(|b| Val::Bool(!b)),
            Func::True => Ok(Val::Bool(true)),
            Func::False => Ok(Val::Bool(false)),
            Func::Lang => self.lang(&args[0], c),
            Func::Number | Func::Sum | Func::Floor | Func::Ceiling | Func::Round => {
                self.number_function(func, args, arg_pos, c)
            }
            Func::String
            | Func::Concat
            | Func::StartsWith
            | Func::Contains
            | Func::SubstringBefore
            | Func::SubstringAfter
            | Func::Substring
            | Func::StringLength
            | Func::NormalizeSpace
            | Func::Translate => self.string_function(func, args, c),
        }
    }

    fn node_set_function(
        &mut self,
        func: Func,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        Ok(match func {
            Func::Last => Val::Num(count(c.size)),
            Func::Position => Val::Num(count(c.pos)),
            Func::Count => {
                let v = self.eval(&args[0], c)?;
                Val::Num(count(
                    Self::node_set(v, arg_pos[0], "the argument of count()")?.len(),
                ))
            }
            Func::Id => {
                // id(): without a DTD (and roxmltree exposes no attribute
                // types even with one) no attribute is of type ID, so it
                // selects nothing. The argument is still evaluated, for its
                // errors.
                self.eval(&args[0], c)?;
                Val::Nodes(Vec::new())
            }
            _ => Val::Nodes(Vec::new()), // only the four functions above come here
        })
    }

    fn string_function(
        &mut self,
        func: Func,
        args: &[Expr],
        c: Ctx<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        match func {
            Func::String => self.arg_str_or_context(args, c).map(Val::Str),
            Func::Concat => {
                let mut out = String::new();
                for a in args {
                    out.push_str(&self.arg_str(a, c)?);
                }
                Ok(Val::Str(Str::Owned(out)))
            }
            Func::StartsWith | Func::Contains => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Ok(Val::Bool(if func == Func::StartsWith {
                    s.starts_with(&*p)
                } else {
                    s.contains(&*p)
                }))
            }
            Func::SubstringBefore | Func::SubstringAfter => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Ok(Val::Str(match s.find(&*p) {
                    Some(i) if func == Func::SubstringBefore => s.slice(0..i),
                    Some(i) => s.slice(i + p.len()..s.len()),
                    None => Str::Borrowed(""),
                }))
            }
            Func::Substring => {
                let s = self.arg_str(&args[0], c)?;
                let start = self.arg_num(&args[1], c)?;
                let len = match args.get(2) {
                    Some(e) => Some(self.arg_num(e, c)?),
                    None => None,
                };
                Ok(Val::Str(s.slice(substring_range(&s, start, len))))
            }
            Func::StringLength => {
                let s = self.arg_str_or_context(args, c)?;
                Ok(Val::Num(count(s.chars().count())))
            }
            Func::NormalizeSpace => {
                let s = self.arg_str_or_context(args, c)?;
                self.produced(normalize_space(&s))
            }
            _ => {
                // translate() (the dispatch in call() sends no other function).
                let s = self.arg_str(&args[0], c)?;
                let from = self.arg_str(&args[1], c)?;
                let to = self.arg_str(&args[2], c)?;
                self.produced(translate(&s, &from, &to))
            }
        }
    }

    fn number_function(
        &mut self,
        func: Func,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        let x = match func {
            Func::Number => {
                if let Some(e) = args.first() {
                    self.arg_num(e, c)?
                } else {
                    let s = self.string_value(c.node)?;
                    self.parse_number(&s)?
                }
            }
            Func::Sum => {
                let v = self.eval(&args[0], c)?;
                let mut total = 0.0;
                for n in Self::node_set(v, arg_pos[0], "the argument of sum()")? {
                    let s = self.string_value(n)?;
                    total += self.parse_number(&s)?;
                }
                total
            }
            Func::Floor => self.arg_num(&args[0], c)?.floor(),
            Func::Ceiling => self.arg_num(&args[0], c)?.ceil(),
            _ => round(self.arg_num(&args[0], c)?),
        };
        Ok(Val::Num(x))
    }

    /// `lang()`: the `xml:lang` of the context node or of its nearest
    /// ancestor (the owner element for an attribute or namespace node).
    fn lang(&mut self, arg: &Expr, c: Ctx<'a, 'input>) -> R<Val<'a, 'input>> {
        let wanted = self.arg_str(arg, c)?;
        let mut n = if c.node.node_type() == NodeType::Element || !c.node.is_tree() {
            Some(c.node.tree_node())
        } else {
            c.node.tree_node().parent()
        };
        while let Some(e) = n {
            self.tick()?;
            // Scanned here rather than with attribute(), to charge every
            // attribute looked at.
            for a in e.attributes() {
                self.tick()?;
                if a.name() == "lang" && a.namespace() == Some(XML_NAMESPACE) {
                    self.charge_bytes(a.value().len())?;
                    return Ok(Val::Bool(lang_matches(a.value(), &wanted)));
                }
            }
            n = e.parent();
        }
        Ok(Val::Bool(false))
    }
}
