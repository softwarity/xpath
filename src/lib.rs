//! A complete XPath 1.0 evaluator over [`roxmltree`].
//!
//! This crate implements the [XPath 1.0 Recommendation] of 16 November 1999,
//! and only it: the full grammar (13 axes, abbreviated syntax, predicates,
//! every operator, variables), the four data types with their conversion and
//! comparison rules, and the 27 functions of the core library.
//!
//! ```
//! use xpath::{Document, XPath};
//!
//! // Compile once; the compiled expression is cheap to clone and share.
//! let selector = XPath::compile("/order[@type = 'express']/total > 100")?;
//!
//! let doc = Document::parse(r#"<order type="express"><total>120.50</total></order>"#)?;
//! assert!(selector.matches(&doc)?);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Conformance notes
//!
//! - **Numbers** are IEEE 754 doubles. `string()` of a number follows
//!   section 4.2 exactly: no exponent, and the shortest decimal that
//!   round-trips (`0.1 + 0.2` is `0.30000000000000004`).
//! - **Names** follow XML 1.0 (Fifth Edition) `NameStartChar`/`NameChar`.
//! - **`id()`** always returns an empty node-set: IDs are declared by a DTD,
//!   and roxmltree exposes no attribute types. `xml:id` is not part of
//!   XPath 1.0 and is not considered.
//! - **Namespace nodes**: each element has one per in-scope binding,
//!   including the implicit `xml` binding; their relative order is
//!   unspecified by XPath and is stable here.
//! - **Text nodes** are maximal: CDATA sections are merged with adjacent
//!   text, as the data model requires.
//! - **Extension functions** are not supported: a prefixed function name is
//!   an [`ErrorKind::UnknownFunction`] error.
//!
//! [XPath 1.0 Recommendation]: https://www.w3.org/TR/1999/REC-xpath-19991116/

#![forbid(unsafe_code)]

mod ast;
mod axes;
mod compare;
mod document;
mod error;
mod eval;
mod functions;
mod lexer;
mod namespaces;
mod node;
mod parser;
mod value;

use core::fmt;
use core::str::FromStr;
use std::sync::Arc;

pub use crate::document::{Document, DocumentError, ParseOptions};
pub use crate::error::{Error, ErrorKind};
pub use crate::eval::{Context, Limits};
pub use crate::namespaces::{Namespaces, XML_NAMESPACE};
pub use crate::node::{NodeType, XPathNode};
pub use crate::parser::MAX_NESTING;
pub use crate::value::{Value, Variables};
pub use roxmltree;

use crate::ast::Expr;
use crate::eval::{Ctx, Eval, Val};

struct Inner {
    source: String,
    expr: Expr,
}

/// A compiled XPath 1.0 expression.
///
/// Compilation parses the expression, resolves its namespace prefixes and
/// checks its static types, so that it can then be evaluated any number of
/// times. `XPath` is `Send + Sync`, and cloning it only bumps a reference
/// count.
///
/// ```
/// use xpath::{Document, XPath};
///
/// let xpath = XPath::compile("count(//item[price > 10])")?;
/// let doc = Document::parse("<cart><item><price>5</price></item><item><price>15</price></item></cart>")?;
/// assert_eq!(xpath.number(&doc)?, 1.0);
///
/// // Share it between threads.
/// let shared = xpath.clone();
/// std::thread::spawn(move || shared.source().len()).join().unwrap();
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
pub struct XPath {
    inner: Arc<Inner>,
}

impl XPath {
    /// Compiles an expression without namespace bindings (other than `xml`).
    ///
    /// # Errors
    ///
    /// An [`Error`] with the byte position of the problem if the expression
    /// is not valid XPath 1.0, calls an unknown function or with the wrong
    /// number of arguments, uses an undeclared prefix, applies a node-set
    /// operation to a value that can never be a node-set, or nests deeper
    /// than [`MAX_NESTING`].
    ///
    /// ```
    /// # use xpath::{ErrorKind, XPath};
    /// assert!(XPath::compile("//a[@b = 'c']").is_ok());
    /// let err = XPath::compile("//a[@b = ]").unwrap_err();
    /// assert_eq!((err.kind(), err.position()), (ErrorKind::Syntax, Some(9)));
    /// assert_eq!(XPath::compile("'a'/b").unwrap_err().kind(), ErrorKind::Type);
    /// ```
    pub fn compile(expression: &str) -> Result<XPath, Error> {
        Self::compile_with(expression, &Namespaces::new())
    }

    /// Compiles an expression, resolving its prefixes through `namespaces`.
    ///
    /// # Errors
    ///
    /// As [`compile`](Self::compile); an unbound prefix is an
    /// [`ErrorKind::UnknownPrefix`] error.
    ///
    /// ```
    /// # use xpath::{ErrorKind, Namespaces, XPath};
    /// let ns = Namespaces::new().with("s", "http://schemas.xmlsoap.org/soap/envelope/");
    /// assert!(XPath::compile_with("/s:Envelope/s:Body", &ns).is_ok());
    /// assert_eq!(XPath::compile("/s:Envelope").unwrap_err().kind(), ErrorKind::UnknownPrefix);
    /// ```
    pub fn compile_with(expression: &str, namespaces: &Namespaces) -> Result<XPath, Error> {
        let expr = parser::parse(expression, namespaces)?;
        Ok(XPath {
            inner: Arc::new(Inner {
                source: expression.to_string(),
                expr,
            }),
        })
    }

    /// The expression text this was compiled from.
    ///
    /// ```
    /// # use xpath::XPath;
    /// assert_eq!(XPath::compile("1 + 1")?.source(), "1 + 1");
    /// # Ok::<(), xpath::Error>(())
    /// ```
    pub fn source(&self) -> &str {
        &self.inner.source
    }

    /// The evaluator and the context of an evaluation at `context`.
    fn start<'c, 'a: 'c, 'input: 'a>(
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> (Eval<'c, 'a, 'input>, Ctx<'a, 'input>) {
        let context = context.into();
        let ctx = Ctx {
            node: context.node(),
            pos: 1,
            size: 1,
        };
        (Eval::new(&context), ctx)
    }

    fn run<'c, 'a: 'c, 'input: 'a, T>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
        finish: impl FnOnce(&mut Eval<'c, 'a, 'input>, Val<'a, 'input>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (mut eval, ctx) = Self::start(context);
        let v = eval.eval(&self.inner.expr, ctx)?;
        finish(&mut eval, v)
    }

    /// Evaluates the expression.
    ///
    /// The context node is the node given (for a document, its root node);
    /// the context position and size are 1.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::UnknownVariable`] for a variable missing from the
    /// context, [`ErrorKind::Type`] when a variable used as a node-set holds
    /// another type, [`ErrorKind::LimitExceeded`] when the step budget runs
    /// out. An expression without variables can fail only on the budget.
    ///
    /// ```
    /// # use xpath::{Document, Value, XPath};
    /// let doc = Document::parse("<a>1</a>")?;
    /// assert_eq!(XPath::compile("string(/a)")?.evaluate(&doc)?, Value::String("1".into()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn evaluate<'c, 'a: 'c, 'input: 'a>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> Result<Value<'a, 'input>, Error> {
        self.run(context, |_, v| Ok(v.into_value()))
    }

    /// Evaluates the expression and converts the result as `boolean()` does:
    /// a node-set matches if it is not empty. This is the selector use case.
    ///
    /// # Errors
    ///
    /// As [`evaluate`](Self::evaluate).
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<msg priority="high"/>"#)?;
    /// assert!(XPath::compile("/msg[@priority = 'high']")?.matches(&doc)?);
    /// assert!(!XPath::compile("/msg/@missing")?.matches(&doc)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn matches<'c, 'a: 'c, 'input: 'a>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> Result<bool, Error> {
        let (mut eval, ctx) = Self::start(context);
        // A node-set result stops at its first node.
        eval.truth(&self.inner.expr, ctx)
    }

    /// Evaluates the expression and converts the result as `string()` does.
    ///
    /// # Errors
    ///
    /// As [`evaluate`](Self::evaluate).
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse("<a><b>x</b><b>y</b></a>")?;
    /// assert_eq!(XPath::compile("//b")?.string(&doc)?, "x");
    /// assert_eq!(XPath::compile("1 div 4")?.string(&doc)?, "0.25");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn string<'c, 'a: 'c, 'input: 'a>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> Result<String, Error> {
        self.run(context, |e, v| e.string_of(v).map(eval::Str::into_string))
    }

    /// Evaluates the expression and converts the result as `number()` does.
    ///
    /// # Errors
    ///
    /// As [`evaluate`](Self::evaluate).
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse("<a>12</a>")?;
    /// assert_eq!(XPath::compile("/a")?.number(&doc)?, 12.0);
    /// assert!(XPath::compile("'x'")?.number(&doc)?.is_nan());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn number<'c, 'a: 'c, 'input: 'a>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> Result<f64, Error> {
        self.run(context, Eval::number_of)
    }

    /// Evaluates the expression, which must return a node-set, and returns
    /// its nodes in document order.
    ///
    /// # Errors
    ///
    /// As [`evaluate`](Self::evaluate), plus [`ErrorKind::Type`] (at byte 0)
    /// if the result is not a node-set.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse("<a><b/><c/><b/></a>")?;
    /// assert_eq!(XPath::compile("//b | //c")?.nodes(&doc)?.len(), 3);
    /// assert!(XPath::compile("1")?.nodes(&doc).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn nodes<'c, 'a: 'c, 'input: 'a>(
        &self,
        context: impl Into<Context<'c, 'a, 'input>>,
    ) -> Result<Vec<XPathNode<'a, 'input>>, Error> {
        self.run(context, |_, v| {
            Eval::node_set(v, 0, "the result of the expression")
        })
    }
}

impl fmt::Debug for XPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("XPath").field(&self.inner.source).finish()
    }
}

impl fmt::Display for XPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.inner.source)
    }
}

impl FromStr for XPath {
    type Err = Error;

    /// Same as [`XPath::compile`].
    fn from_str(s: &str) -> Result<Self, Error> {
        XPath::compile(s)
    }
}

/// The README's example is compiled and run as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
