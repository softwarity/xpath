//! The evaluator core: the step budget, the evaluation context, internal
//! values and the evaluation of expressions. Location steps are in
//! `axes.rs`, comparisons in `compare.rs`, functions in `functions.rs`.

use std::hash::{Hash, Hasher};
use std::ops::{Deref, Range};
use std::sync::Arc;

use roxmltree::Node;

use crate::ast::{Expr, Type};
use crate::axes::normalize;
use crate::document::Document;
use crate::error::{Error, ErrorKind};
use crate::node::{XPathNode, tree_string_value};
use crate::value::{
    Value, Variables, boolean_to_string, number_to_boolean, number_to_string, string_to_number,
};

/// Resource limits for one evaluation.
///
/// The budget is counted in steps. A step is one node visited by an axis or
/// while building a string-value, one predicate test, one operator, function
/// call or other part of the expression evaluated, one attribute or namespace
/// binding scanned, or 16 bytes of string data read or produced. So it bounds
/// both time and memory: the default budget of ten million steps takes
/// around a second at most, and an evaluation holds at most about 160 MB of
/// strings and some 150 bytes per distinct node it selects, far beyond what a
/// selector needs, while expressions such as `//*[//*[//*]]` or a `concat()`
/// of many copies of a large document stop with
/// [`ErrorKind::LimitExceeded`](crate::ErrorKind::LimitExceeded).
///
/// ```
/// use xpath::{Context, Document, ErrorKind, Limits, XPath};
///
/// let doc = Document::parse("<a><b/><b/><b/></a>")?;
/// let ctx = Context::new(&doc).with_limits(Limits::default().with_max_steps(3));
/// let err = XPath::compile("//b")?.evaluate(ctx).unwrap_err();
/// assert_eq!(err.kind(), ErrorKind::LimitExceeded);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    max_steps: u64,
}

impl Limits {
    /// The default step budget.
    ///
    /// ```
    /// # use xpath::Limits;
    /// assert_eq!(Limits::DEFAULT_MAX_STEPS, 10_000_000);
    /// ```
    pub const DEFAULT_MAX_STEPS: u64 = 10_000_000;

    /// No limit at all.
    ///
    /// ```
    /// # use xpath::Limits;
    /// assert_eq!(Limits::unlimited().max_steps(), u64::MAX);
    /// ```
    pub fn unlimited() -> Self {
        Limits {
            max_steps: u64::MAX,
        }
    }

    /// Sets the step budget.
    ///
    /// ```
    /// # use xpath::Limits;
    /// assert_eq!(Limits::default().with_max_steps(5).max_steps(), 5);
    /// ```
    #[must_use]
    pub fn with_max_steps(mut self, max_steps: u64) -> Self {
        self.max_steps = max_steps;
        self
    }

    /// The step budget.
    ///
    /// ```
    /// # use xpath::Limits;
    /// assert_eq!(Limits::default().max_steps(), Limits::DEFAULT_MAX_STEPS);
    /// ```
    pub fn max_steps(&self) -> u64 {
        self.max_steps
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_steps: Self::DEFAULT_MAX_STEPS,
        }
    }
}

/// The evaluation context: the context node, variable bindings and limits.
///
/// Every evaluation method of [`XPath`](crate::XPath) accepts anything that
/// converts into a `Context`: a [`Document`] (its root node), a
/// [`roxmltree::Document`], a [`roxmltree::Node`] or an [`XPathNode`].
///
/// ```
/// use xpath::{Context, Document, XPath};
///
/// let doc = Document::parse("<a><b>1</b></a>")?;
/// let b = doc.root_element().first_child().unwrap();
/// // Relative to <b>, not to the root.
/// assert_eq!(XPath::compile("string(.)")?.string(Context::new(b))?, "1");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Context<'c, 'a, 'input> {
    node: XPathNode<'a, 'input>,
    variables: Option<&'c Variables<'a, 'input>>,
    limits: Limits,
}

impl<'c, 'a, 'input> Context<'c, 'a, 'input> {
    /// A context on `node`, without variables, with default limits.
    ///
    /// ```
    /// # use xpath::{Context, Document};
    /// let doc = Document::parse("<a/>")?;
    /// let ctx = Context::new(doc.root_element());
    /// assert_eq!(ctx.node().name(), "a");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(node: impl Into<XPathNode<'a, 'input>>) -> Self {
        Context {
            node: node.into(),
            variables: None,
            limits: Limits::default(),
        }
    }

    /// Supplies the values of `$variables`.
    ///
    /// ```
    /// # use xpath::{Context, Document, Variables, XPath};
    /// let mut vars = Variables::new();
    /// vars.set("n", 3.0);
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(XPath::compile("$n + 1")?.number(Context::new(&doc).with_variables(&vars))?, 4.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn with_variables(mut self, variables: &'c Variables<'a, 'input>) -> Self {
        self.variables = Some(variables);
        self
    }

    /// Replaces the default [`Limits`].
    ///
    /// ```
    /// # use xpath::{Context, Document, Limits};
    /// let doc = Document::parse("<a/>")?;
    /// let ctx = Context::new(&doc).with_limits(Limits::unlimited());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The context node.
    ///
    /// ```
    /// # use xpath::{Context, Document, NodeType};
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(Context::new(&doc).node().node_type(), NodeType::Root);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn node(&self) -> XPathNode<'a, 'input> {
        self.node
    }
}

impl<'a, 'input> From<XPathNode<'a, 'input>> for Context<'_, 'a, 'input> {
    fn from(node: XPathNode<'a, 'input>) -> Self {
        Context::new(node)
    }
}

impl<'a, 'input> From<Node<'a, 'input>> for Context<'_, 'a, 'input> {
    fn from(node: Node<'a, 'input>) -> Self {
        Context::new(node)
    }
}

impl<'a, 'input> From<&Node<'a, 'input>> for Context<'_, 'a, 'input> {
    fn from(node: &Node<'a, 'input>) -> Self {
        Context::new(*node)
    }
}

impl<'a, 'input> From<&'a roxmltree::Document<'input>> for Context<'_, 'a, 'input> {
    fn from(doc: &'a roxmltree::Document<'input>) -> Self {
        Context::new(doc.root())
    }
}

impl<'a, 'input> From<&'a Document<'input>> for Context<'_, 'a, 'input> {
    fn from(doc: &'a Document<'input>) -> Self {
        Context::new(doc.root())
    }
}

/// A string produced during evaluation: borrowed from the document, shared
/// with a literal of the expression, or computed.
#[derive(Debug, Clone)]
pub(crate) enum Str<'a> {
    Borrowed(&'a str),
    Shared(Arc<str>),
    Owned(String),
}

impl Deref for Str<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Str::Borrowed(s) => s,
            Str::Shared(s) => s,
            Str::Owned(s) => s,
        }
    }
}

impl PartialEq for Str<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Str<'_> {}

impl Hash for Str<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (**self).hash(state);
    }
}

impl<'a> From<std::borrow::Cow<'a, str>> for Str<'a> {
    fn from(c: std::borrow::Cow<'a, str>) -> Self {
        match c {
            std::borrow::Cow::Borrowed(s) => Str::Borrowed(s),
            std::borrow::Cow::Owned(s) => Str::Owned(s),
        }
    }
}

impl<'a> Str<'a> {
    pub(crate) fn into_string(self) -> String {
        match self {
            Str::Owned(s) => s,
            other => other.to_string(),
        }
    }

    /// The bytes `range` of the string, borrowed from the document when the
    /// string is. `range` must lie on character boundaries.
    pub(crate) fn slice(&self, range: Range<usize>) -> Str<'a> {
        match self {
            Str::Borrowed(s) => Str::Borrowed(s.get(range).unwrap_or("")),
            other => Str::Owned(other.get(range).unwrap_or("").to_string()),
        }
    }
}

/// Internal value type: like [`Value`], with cheaper strings.
#[derive(Debug, Clone)]
pub(crate) enum Val<'a, 'input> {
    Nodes(Vec<XPathNode<'a, 'input>>),
    Str(Str<'a>),
    Num(f64),
    Bool(bool),
}

impl<'a, 'input> Val<'a, 'input> {
    pub(crate) fn into_value(self) -> Value<'a, 'input> {
        match self {
            Val::Nodes(n) => Value::Nodes(n),
            Val::Str(s) => Value::String(s.into_string()),
            Val::Num(n) => Value::Number(n),
            Val::Bool(b) => Value::Boolean(b),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a, 'input> {
    pub node: XPathNode<'a, 'input>,
    pub pos: usize,
    pub size: usize,
}

pub(crate) struct Eval<'c, 'a, 'input> {
    vars: Option<&'c Variables<'a, 'input>>,
    /// Steps left. Axis walks read it into a local and write it back when
    /// done (see `Eval::walk`); everything else goes through `charge`.
    pub(crate) budget: u64,
}

pub(crate) type R<T> = Result<T, Error>;

/// The node a location path starts from: the root of the context node's
/// document for an absolute path, the context node otherwise.
pub(crate) fn path_start<'a, 'input>(absolute: bool, c: Ctx<'a, 'input>) -> XPathNode<'a, 'input> {
    if absolute {
        XPathNode::tree(c.node.tree_node().document().root())
    } else {
        c.node
    }
}

/// The union of two node-sets in document order, each already sorted and
/// without duplicates.
fn merge_sorted<'a, 'input>(
    a: Vec<XPathNode<'a, 'input>>,
    b: Vec<XPathNode<'a, 'input>>,
) -> Vec<XPathNode<'a, 'input>> {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    // Operands of a union often overlap: reserve for the larger one only.
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// Bytes of string data that cost one step. Copying or scanning a byte is far
/// cheaper than visiting a node, and charging strings at this rate bounds the
/// memory an evaluation can allocate to 16 bytes per step of the budget.
pub(crate) const BYTES_PER_STEP: usize = 16;

/// Steps charged for `bytes` bytes of string data.
fn bytes_cost(bytes: usize) -> u64 {
    (bytes / BYTES_PER_STEP) as u64
}

impl<'c, 'a, 'input> Eval<'c, 'a, 'input> {
    pub(crate) fn new(ctx: &Context<'c, 'a, 'input>) -> Self {
        Eval {
            vars: ctx.variables,
            budget: ctx.limits.max_steps(),
        }
    }

    /// Spends one step.
    #[inline]
    pub(crate) fn tick(&mut self) -> R<()> {
        self.charge(1)
    }

    /// Spends `steps` steps; a budget of N allows exactly N.
    #[inline]
    pub(crate) fn charge(&mut self, steps: u64) -> R<()> {
        if steps > self.budget {
            self.budget = 0;
            return Err(Error::limit());
        }
        self.budget -= steps;
        Ok(())
    }

    /// Spends the steps for reading or producing `bytes` bytes of string.
    #[inline]
    pub(crate) fn charge_bytes(&mut self, bytes: usize) -> R<()> {
        self.charge(bytes_cost(bytes))
    }

    // ---- conversions -------------------------------------------------

    /// The string-value of a node: one step per node visited, plus the bytes
    /// copied when an element has several text descendants.
    pub(crate) fn string_value(&mut self, n: XPathNode<'a, 'input>) -> R<Str<'a>> {
        if !n.is_tree() {
            return Ok(n.string_value().into());
        }
        let budget = &mut self.budget;
        let mut exhausted = false;
        let s = tree_string_value(n.tree_node(), &mut |copied| {
            let cost = 1 + bytes_cost(copied);
            if cost > *budget {
                exhausted = true;
                *budget = 0;
                false
            } else {
                *budget -= cost;
                true
            }
        });
        if exhausted {
            return Err(Error::limit());
        }
        Ok(s.into())
    }

    pub(crate) fn string_of(&mut self, v: Val<'a, 'input>) -> R<Str<'a>> {
        Ok(match v {
            Val::Str(s) => s,
            Val::Nodes(n) => match n.first() {
                Some(&first) => self.string_value(first)?,
                None => Str::Borrowed(""),
            },
            Val::Num(n) => Str::Owned(number_to_string(n)),
            Val::Bool(b) => Str::Borrowed(boolean_to_string(b)),
        })
    }

    pub(crate) fn number_of(&mut self, v: Val<'a, 'input>) -> R<f64> {
        Ok(match v {
            Val::Num(n) => n,
            Val::Bool(b) => f64::from(u8::from(b)),
            Val::Str(s) => self.parse_number(&s)?,
            v @ Val::Nodes(_) => {
                let s = self.string_of(v)?;
                self.parse_number(&s)?
            }
        })
    }

    /// `number(string)`, charged for the bytes read.
    pub(crate) fn parse_number(&mut self, s: &str) -> R<f64> {
        self.charge_bytes(s.len())?;
        Ok(string_to_number(s))
    }

    pub(crate) fn boolean_of(v: &Val<'a, 'input>) -> bool {
        match v {
            Val::Bool(b) => *b,
            Val::Num(n) => number_to_boolean(*n),
            Val::Str(s) => !s.is_empty(),
            Val::Nodes(n) => !n.is_empty(),
        }
    }

    pub(crate) fn node_set(
        v: Val<'a, 'input>,
        pos: usize,
        what: &str,
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        match v {
            Val::Nodes(n) => Ok(n),
            _ => Err(Error::new(
                ErrorKind::Type,
                pos,
                format!("{what} must be a node-set"),
            )),
        }
    }

    /// `boolean(e)`. A node-set is only tested for emptiness, which stops at
    /// its first node instead of building it.
    pub(crate) fn truth(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<bool> {
        if e.static_type() == Type::NodeSet {
            return self.exists(e, c);
        }
        let v = self.eval(e, c)?;
        Ok(Self::boolean_of(&v))
    }

    // ---- expressions -------------------------------------------------

    /// The node-set a `FilterExpr / steps` path starts from.
    pub(crate) fn path_base(
        &mut self,
        base: &Expr,
        pos: usize,
        c: Ctx<'a, 'input>,
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        let v = self.eval(base, c)?;
        Self::node_set(v, pos, "the left side of '/'")
    }

    pub(crate) fn eval(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<Val<'a, 'input>> {
        // Every part of the expression costs a step, so that long operator
        // chains, inside a predicate evaluated for many nodes, are bounded.
        self.tick()?;
        match e {
            Expr::Or(items) => {
                for item in items {
                    if self.truth(item, c)? {
                        return Ok(Val::Bool(true));
                    }
                }
                Ok(Val::Bool(false))
            }
            Expr::And(items) => {
                for item in items {
                    if !self.truth(item, c)? {
                        return Ok(Val::Bool(false));
                    }
                }
                Ok(Val::Bool(true))
            }
            Expr::Binary { first, rest } => {
                let mut acc = self.eval(first, c)?;
                for (op, e) in rest {
                    let r = self.eval(e, c)?;
                    acc = self.binary(*op, acc, r)?;
                }
                Ok(acc)
            }
            Expr::Neg { expr, negate } => {
                let v = self.eval(expr, c)?;
                let n = self.number_of(v)?;
                Ok(Val::Num(if *negate { -n } else { n }))
            }
            Expr::Union(items) => {
                // Each operand is merged in as it comes, so that the result
                // never holds duplicates.
                let mut out = Vec::new();
                for (item, pos) in items {
                    let v = self.eval(item, c)?;
                    let mut nodes = Self::node_set(v, *pos, "the operand of '|'")?;
                    normalize(&mut nodes);
                    out = merge_sorted(out, nodes);
                }
                Ok(Val::Nodes(out))
            }
            Expr::Path { absolute, steps } => self
                .steps(steps, vec![path_start(*absolute, c)])
                .map(Val::Nodes),
            Expr::Filter {
                primary,
                predicates,
                pos,
            } => {
                let v = self.eval(primary, c)?;
                let mut nodes = Self::node_set(v, *pos, "a filtered expression")?;
                self.predicates(predicates, &mut nodes)?;
                Ok(Val::Nodes(nodes))
            }
            Expr::PathFrom { base, steps, pos } => {
                let nodes = self.path_base(base, *pos, c)?;
                self.steps(steps, nodes).map(Val::Nodes)
            }
            Expr::Literal(s) => Ok(Val::Str(Str::Shared(Arc::clone(s)))),
            Expr::Number(n) => Ok(Val::Num(*n)),
            Expr::Variable { name, pos } => self.variable(name, *pos),
            Expr::Call {
                func,
                args,
                arg_pos,
            } => self.call(*func, args, arg_pos, c),
        }
    }

    /// The value of a variable, copied into this evaluation (and charged).
    fn variable(&mut self, name: &str, pos: usize) -> R<Val<'a, 'input>> {
        let Some(value) = self.vars.and_then(|v| v.get(name)) else {
            return Err(Error::new(
                ErrorKind::UnknownVariable,
                pos,
                format!("variable '${name}' is not bound"),
            ));
        };
        Ok(match value {
            Value::Nodes(n) => {
                self.charge(n.len() as u64)?;
                Val::Nodes(n.clone())
            }
            Value::String(s) => {
                self.charge_bytes(s.len())?;
                Val::Str(Str::Owned(s.clone()))
            }
            Value::Number(n) => Val::Num(*n),
            Value::Boolean(b) => Val::Bool(*b),
        })
    }
}
