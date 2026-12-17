//! The XPath 1.0 core function library (section 4).

use crate::ast::{Expr, Func};
use crate::error::Error;
use crate::eval::{Ctx, Eval, Str, Val};
use crate::lexer::is_xml_space;
use crate::namespaces::XML_NAMESPACE;
use crate::node::{NodeType, XPathNode};
use crate::value::string_to_number;

type R<T> = Result<T, Error>;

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

/// `substring()`: the characters at positions `p` (counted from 1) with
/// `round(start) <= p < round(start) + round(len)`, with IEEE comparisons so
/// that NaN and infinities behave as the Recommendation's examples require.
pub(crate) fn substring(s: &str, start: f64, len: Option<f64>) -> String {
    let first = round(start);
    let end = len.map_or(f64::INFINITY, |l| first + round(l));
    let mut out = String::new();
    let mut p = 1.0;
    for c in s.chars() {
        if p >= first && p < end {
            out.push(c);
        } else if p >= end {
            break;
        }
        p += 1.0;
    }
    out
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

pub(crate) fn translate(s: &str, from: &str, to: &str) -> String {
    let from: Vec<char> = from.chars().collect();
    let to: Vec<char> = to.chars().collect();
    s.chars()
        .filter_map(|c| match from.iter().position(|&f| f == c) {
            Some(i) => to.get(i).copied(),
            None => Some(c),
        })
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

impl<'a, 'input> Eval<'_, 'a, 'input> {
    fn arg_str(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<Str<'a>> {
        let v = self.eval(e, c)?;
        self.string_of(v)
    }

    fn arg_num(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<f64> {
        let v = self.eval(e, c)?;
        self.number_of(v)
    }

    /// The string argument, or the context node's string-value if absent.
    fn arg_str_or_context(&mut self, args: &[Expr], c: Ctx<'a, 'input>) -> R<Str<'a>> {
        match args.first() {
            Some(e) => self.arg_str(e, c),
            None => self.string_value(c.node),
        }
    }

    /// First node of the node-set argument, or the context node if absent.
    fn arg_first_node(
        &mut self,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Option<XPathNode<'a, 'input>>> {
        match args.first() {
            Some(e) => {
                let v = self.eval(e, c)?;
                Ok(Self::node_set(v, arg_pos[0], "the argument")?
                    .first()
                    .copied())
            }
            None => Ok(Some(c.node)),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn call(
        &mut self,
        func: Func,
        args: &[Expr],
        arg_pos: &[usize],
        c: Ctx<'a, 'input>,
    ) -> R<Val<'a, 'input>> {
        #[allow(clippy::cast_precision_loss)]
        Ok(match func {
            Func::Last => Val::Num(c.size as f64),
            Func::Position => Val::Num(c.pos as f64),
            Func::Count => {
                let v = self.eval(&args[0], c)?;
                Val::Num(Self::node_set(v, arg_pos[0], "the argument of count()")?.len() as f64)
            }
            Func::Id => {
                // Without a DTD (and roxmltree exposes no attribute types even
                // with one) no attribute is of type ID, so id() selects nothing.
                // The argument is still evaluated, for its errors.
                self.eval(&args[0], c)?;
                Val::Nodes(Vec::new())
            }
            Func::LocalName => Val::Str(
                self.arg_first_node(args, arg_pos, c)?
                    .map_or(Str::Borrowed(""), |n| Str::Borrowed(n.local_name())),
            ),
            Func::NamespaceUri => Val::Str(
                self.arg_first_node(args, arg_pos, c)?
                    .map_or(Str::Borrowed(""), |n| Str::Borrowed(n.namespace_uri())),
            ),
            Func::Name => Val::Str(
                self.arg_first_node(args, arg_pos, c)?
                    .map_or(Str::Borrowed(""), |n| n.name().into()),
            ),
            Func::String => Val::Str(self.arg_str_or_context(args, c)?),
            Func::Concat => {
                let mut out = String::new();
                for a in args {
                    out.push_str(&self.arg_str(a, c)?);
                }
                Val::Str(Str::Owned(out))
            }
            Func::StartsWith => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Val::Bool(s.starts_with(&*p))
            }
            Func::Contains => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Val::Bool(s.contains(&*p))
            }
            Func::SubstringBefore => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Val::Str(Str::Owned(
                    s.find(&*p).map_or_else(String::new, |i| s[..i].to_string()),
                ))
            }
            Func::SubstringAfter => {
                let s = self.arg_str(&args[0], c)?;
                let p = self.arg_str(&args[1], c)?;
                Val::Str(Str::Owned(
                    s.find(&*p)
                        .map_or_else(String::new, |i| s[i + p.len()..].to_string()),
                ))
            }
            Func::Substring => {
                let s = self.arg_str(&args[0], c)?;
                let start = self.arg_num(&args[1], c)?;
                let len = match args.get(2) {
                    Some(e) => Some(self.arg_num(e, c)?),
                    None => None,
                };
                Val::Str(Str::Owned(substring(&s, start, len)))
            }
            Func::StringLength => {
                Val::Num(self.arg_str_or_context(args, c)?.chars().count() as f64)
            }
            Func::NormalizeSpace => Val::Str(Str::Owned(normalize_space(
                &self.arg_str_or_context(args, c)?,
            ))),
            Func::Translate => {
                let s = self.arg_str(&args[0], c)?;
                let from = self.arg_str(&args[1], c)?;
                let to = self.arg_str(&args[2], c)?;
                Val::Str(Str::Owned(translate(&s, &from, &to)))
            }
            Func::Boolean => Val::Bool(Self::boolean_of(&self.eval(&args[0], c)?)),
            Func::Not => Val::Bool(!Self::boolean_of(&self.eval(&args[0], c)?)),
            Func::True => Val::Bool(true),
            Func::False => Val::Bool(false),
            Func::Lang => {
                let wanted = self.arg_str(&args[0], c)?;
                let mut n = if c.node.node_type() == NodeType::Element || !c.node.is_tree() {
                    Some(c.node.tree_node())
                } else {
                    c.node.tree_node().parent()
                };
                let mut found = None;
                while let Some(e) = n {
                    if let Some(l) = e.attribute((XML_NAMESPACE, "lang")) {
                        found = Some(l);
                        break;
                    }
                    n = e.parent();
                }
                Val::Bool(found.is_some_and(|tag| lang_matches(tag, &wanted)))
            }
            Func::Number => match args.first() {
                Some(e) => Val::Num(self.arg_num(e, c)?),
                None => Val::Num(string_to_number(&self.string_value(c.node)?)),
            },
            Func::Sum => {
                let v = self.eval(&args[0], c)?;
                let mut total = 0.0;
                for n in Self::node_set(v, arg_pos[0], "the argument of sum()")? {
                    total += string_to_number(&self.string_value(n)?);
                }
                Val::Num(total)
            }
            Func::Floor => Val::Num(self.arg_num(&args[0], c)?.floor()),
            Func::Ceiling => Val::Num(self.arg_num(&args[0], c)?.ceil()),
            Func::Round => Val::Num(round(self.arg_num(&args[0], c)?)),
        })
    }
}
