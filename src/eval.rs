//! The evaluator: location steps over the 13 axes, predicates, operators and
//! the comparison rules of XPath 1.0 section 3.4.

use std::collections::HashSet;
use std::ops::Deref;
use std::sync::Arc;

use roxmltree::{Node, NodeId};

use crate::ast::{Axis, BinOp, Expr, NodeTest, Step};
use crate::document::Document;
use crate::error::{Error, ErrorKind};
use crate::node::{XPathNode, tree_string_value};
use crate::value::{
    Value, Variables, boolean_to_string, number_to_boolean, number_to_string, string_to_number,
};

/// Resource limits for one evaluation.
///
/// A step is one node visited by an axis, one predicate test or one node
/// visited while building a string-value. The default budget of ten million
/// steps takes on the order of a hundred milliseconds, far beyond what a
/// selector needs, and stops expressions such as `//*[//*[//*]]` from running
/// for minutes on a large document.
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

impl<'a> From<std::borrow::Cow<'a, str>> for Str<'a> {
    fn from(c: std::borrow::Cow<'a, str>) -> Self {
        match c {
            std::borrow::Cow::Borrowed(s) => Str::Borrowed(s),
            std::borrow::Cow::Owned(s) => Str::Owned(s),
        }
    }
}

impl Str<'_> {
    pub(crate) fn into_string(self) -> String {
        match self {
            Str::Owned(s) => s,
            other => other.to_string(),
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

    fn from_value(v: &Value<'a, 'input>) -> Self {
        match v {
            Value::Nodes(n) => Val::Nodes(n.clone()),
            Value::String(s) => Val::Str(Str::Owned(s.clone())),
            Value::Number(n) => Val::Num(*n),
            Value::Boolean(b) => Val::Bool(*b),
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
    budget: u64,
}

type R<T> = Result<T, Error>;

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

fn cmp_num(op: BinOp, a: f64, b: f64) -> bool {
    match op {
        BinOp::Eq => a == b,
        BinOp::Ne => a != b,
        BinOp::Lt => a < b,
        BinOp::Le => a <= b,
        BinOp::Gt => a > b,
        _ => a >= b,
    }
}

fn is_equality(op: BinOp) -> bool {
    matches!(op, BinOp::Eq | BinOp::Ne)
}

/// Index of the first node after the subtree of `node`, in document order.
fn subtree_end(node: Node<'_, '_>) -> u32 {
    let mut n = Some(node);
    while let Some(cur) = n {
        if let Some(s) = cur.next_sibling() {
            return s.id().get();
        }
        n = cur.parent();
    }
    u32::MAX
}

fn test_tree(test: &NodeTest, n: Node<'_, '_>) -> bool {
    match test {
        NodeTest::Node => true,
        NodeTest::Text => n.is_text(),
        NodeTest::Comment => n.is_comment(),
        NodeTest::Pi(target) => {
            n.is_pi()
                && target
                    .as_deref()
                    .is_none_or(|t| n.pi().is_some_and(|p| p.target == t))
        }
        NodeTest::Name { ns, local, any_ns } => {
            if !n.is_element() {
                return false;
            }
            let name = n.tag_name();
            local.as_deref().is_none_or(|l| name.name() == l)
                && (*any_ns || non_empty(name.namespace()) == ns.as_deref())
        }
    }
}

/// Test on an attribute (`ns_node == false`) or namespace node, whose
/// expanded-name is (`uri`, `local`).
fn test_other(test: &NodeTest, uri: Option<&str>, local: &str, is_principal: bool) -> bool {
    match test {
        NodeTest::Node => true,
        NodeTest::Name {
            ns,
            local: l,
            any_ns,
        } => {
            is_principal
                && l.as_deref().is_none_or(|l| l == local)
                && (*any_ns || ns.as_deref() == uri)
        }
        _ => false,
    }
}

fn test_node(test: &NodeTest, n: XPathNode<'_, '_>, axis: Axis) -> bool {
    use crate::node::NodeType;
    match n.node_type() {
        NodeType::Attribute => {
            let uri = n.namespace_uri();
            test_other(
                test,
                (!uri.is_empty()).then_some(uri),
                n.local_name(),
                axis == Axis::Attribute,
            )
        }
        NodeType::Namespace => test_other(test, None, n.local_name(), axis == Axis::Namespace),
        _ => test_tree(test, n.tree_node()),
    }
}

impl<'c, 'a, 'input> Eval<'c, 'a, 'input> {
    pub(crate) fn new(ctx: &Context<'c, 'a, 'input>) -> Self {
        Eval {
            vars: ctx.variables,
            budget: ctx.limits.max_steps,
        }
    }

    #[inline]
    fn tick(&mut self) -> R<()> {
        if self.budget == 0 {
            return Err(Error::limit());
        }
        self.budget -= 1;
        Ok(())
    }

    // ---- conversions -------------------------------------------------

    pub(crate) fn string_value(&mut self, n: XPathNode<'a, 'input>) -> R<Str<'a>> {
        if !n.is_tree() {
            return Ok(n.string_value().into());
        }
        let budget = &mut self.budget;
        let s = tree_string_value(n.tree_node(), &mut || {
            if *budget == 0 {
                false
            } else {
                *budget -= 1;
                true
            }
        });
        if self.budget == 0 {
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
            Val::Str(s) => string_to_number(&s),
            v @ Val::Nodes(_) => string_to_number(&self.string_of(v)?),
        })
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

    // ---- expressions -------------------------------------------------

    pub(crate) fn eval(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<Val<'a, 'input>> {
        match e {
            Expr::Or(items) => {
                for item in items {
                    let v = self.eval(item, c)?;
                    if Self::boolean_of(&v) {
                        return Ok(Val::Bool(true));
                    }
                }
                Ok(Val::Bool(false))
            }
            Expr::And(items) => {
                for item in items {
                    let v = self.eval(item, c)?;
                    if !Self::boolean_of(&v) {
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
                let mut out = Vec::new();
                for (item, pos) in items {
                    let v = self.eval(item, c)?;
                    out.extend(Self::node_set(v, *pos, "the operand of '|'")?);
                }
                out.sort_unstable();
                out.dedup();
                Ok(Val::Nodes(out))
            }
            Expr::Path { absolute, steps } => {
                let start = if *absolute {
                    XPathNode::tree(c.node.tree_node().document().root())
                } else {
                    c.node
                };
                self.steps(steps, vec![start]).map(Val::Nodes)
            }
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
                let v = self.eval(base, c)?;
                let nodes = Self::node_set(v, *pos, "the left side of '/'")?;
                self.steps(steps, nodes).map(Val::Nodes)
            }
            Expr::Literal(s) => Ok(Val::Str(Str::Shared(Arc::clone(s)))),
            Expr::Number(n) => Ok(Val::Num(*n)),
            Expr::Variable { name, pos } => self
                .vars
                .and_then(|v| v.get_expanded(name))
                .map(Val::from_value)
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::UnknownVariable,
                        *pos,
                        format!("variable '${name}' is not bound"),
                    )
                }),
            Expr::Call {
                func,
                args,
                arg_pos,
            } => self.call(*func, args, arg_pos, c),
        }
    }

    fn binary(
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
            _ => return self.compare(op, lhs, rhs).map(Val::Bool),
        };
        let a = self.number_of(lhs)?;
        let b = self.number_of(rhs)?;
        Ok(Val::Num(f(a, b)))
    }

    /// Comparison rules of XPath 1.0, section 3.4.
    fn compare(&mut self, op: BinOp, l: Val<'a, 'input>, r: Val<'a, 'input>) -> R<bool> {
        match (l, r) {
            (Val::Nodes(a), Val::Nodes(b)) => self.compare_node_sets(op, &a, &b),
            (Val::Nodes(a), other) => self.compare_nodes_atom(op, &a, other),
            (other, Val::Nodes(b)) => self.compare_nodes_atom(flip(op), &b, other),
            (l, r) => {
                if is_equality(op) {
                    let eq = if matches!(l, Val::Bool(_)) || matches!(r, Val::Bool(_)) {
                        Self::boolean_of(&l) == Self::boolean_of(&r)
                    } else if matches!(l, Val::Num(_)) || matches!(r, Val::Num(_)) {
                        let (a, b) = (self.number_of(l)?, self.number_of(r)?);
                        return Ok(cmp_num(op, a, b));
                    } else {
                        *self.string_of(l)? == *self.string_of(r)?
                    };
                    Ok(eq == (op == BinOp::Eq))
                } else {
                    let (a, b) = (self.number_of(l)?, self.number_of(r)?);
                    Ok(cmp_num(op, a, b))
                }
            }
        }
    }

    /// `node-set op atom`, where `op` has the node-set on its left.
    fn compare_nodes_atom(
        &mut self,
        op: BinOp,
        nodes: &[XPathNode<'a, 'input>],
        atom: Val<'a, 'input>,
    ) -> R<bool> {
        match atom {
            Val::Bool(b) => {
                let a = !nodes.is_empty();
                Ok(if is_equality(op) {
                    (a == b) == (op == BinOp::Eq)
                } else {
                    cmp_num(op, f64::from(u8::from(a)), f64::from(u8::from(b)))
                })
            }
            Val::Num(x) => {
                for &n in nodes {
                    let s = self.string_value(n)?;
                    if cmp_num(op, string_to_number(&s), x) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Val::Str(s) => {
                if is_equality(op) {
                    for &n in nodes {
                        let v = self.string_value(n)?;
                        if (*v == *s) == (op == BinOp::Eq) {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                } else {
                    let x = string_to_number(&s);
                    for &n in nodes {
                        let v = self.string_value(n)?;
                        if cmp_num(op, string_to_number(&v), x) {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
            }
            Val::Nodes(_) => Ok(false), // handled by compare_node_sets
        }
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
                let mut set = HashSet::with_capacity(b.len());
                for &n in b {
                    set.insert(self.string_value(n)?.into_string());
                }
                for &n in a {
                    if set.contains(&*self.string_value(n)?) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            BinOp::Ne => {
                // True unless every string-value on both sides is the same.
                let first = self.string_value(a[0])?.into_string();
                for &n in a.iter().chain(b) {
                    if *self.string_value(n)? != *first {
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
            let x = string_to_number(&self.string_value(n)?);
            if !x.is_nan() {
                lo = if lo.is_nan() { x } else { lo.min(x) };
                hi = if hi.is_nan() { x } else { hi.max(x) };
            }
        }
        Ok((lo, hi))
    }

    // ---- location paths ----------------------------------------------

    fn steps(
        &mut self,
        steps: &[Step],
        mut nodes: Vec<XPathNode<'a, 'input>>,
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        for step in steps {
            if nodes.is_empty() {
                break;
            }
            nodes = self.step(step, &nodes)?;
        }
        Ok(nodes)
    }

    fn step(
        &mut self,
        step: &Step,
        input: &[XPathNode<'a, 'input>],
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        let mut out = Vec::new();
        let mut buf = Vec::new();
        // Without predicates, the descendants of a context node that lies in
        // an earlier context node's subtree are already in the result.
        let skip_nested = step.predicates.is_empty()
            && matches!(step.axis, Axis::Descendant | Axis::DescendantOrSelf);
        let mut covered_until = 0u32;
        for &n in input {
            if skip_nested && n.is_tree() {
                let id = n.tree_node().id().get();
                if id < covered_until {
                    continue;
                }
                covered_until = subtree_end(n.tree_node());
            }
            buf.clear();
            self.axis(step.axis, &step.test, n, &mut buf)?;
            if !step.predicates.is_empty() {
                self.predicates(&step.predicates, &mut buf)?;
            }
            if step.axis.is_reverse() {
                buf.reverse();
            }
            if out.is_empty() {
                std::mem::swap(&mut out, &mut buf);
            } else {
                out.extend_from_slice(&buf);
            }
        }
        if input.len() > 1 {
            if !out.is_sorted() {
                out.sort_unstable();
            }
            out.dedup();
        }
        Ok(out)
    }

    pub(crate) fn predicates(
        &mut self,
        preds: &[Expr],
        nodes: &mut Vec<XPathNode<'a, 'input>>,
    ) -> R<()> {
        for p in preds {
            if nodes.is_empty() {
                return Ok(());
            }
            if let Expr::Number(k) = p {
                // `[k]`: keep only the k-th node.
                self.tick()?;
                #[allow(clippy::cast_precision_loss)]
                let len = nodes.len() as f64;
                if k.fract() == 0.0 && *k >= 1.0 && *k <= len {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let keep = nodes[*k as usize - 1];
                    nodes.clear();
                    nodes.push(keep);
                } else {
                    nodes.clear();
                }
                continue;
            }
            let size = nodes.len();
            let mut kept = 0;
            for i in 0..size {
                self.tick()?;
                let node = nodes[i];
                let v = self.eval(
                    p,
                    Ctx {
                        node,
                        pos: i + 1,
                        size,
                    },
                )?;
                #[allow(clippy::cast_precision_loss)]
                let keep = match v {
                    Val::Num(x) => x == (i + 1) as f64,
                    other => Self::boolean_of(&other),
                };
                if keep {
                    nodes[kept] = node;
                    kept += 1;
                }
            }
            nodes.truncate(kept);
        }
        Ok(())
    }

    #[inline]
    fn push_tree(
        &mut self,
        test: &NodeTest,
        n: Node<'a, 'input>,
        out: &mut Vec<XPathNode<'a, 'input>>,
    ) -> R<()> {
        self.tick()?;
        if test_tree(test, n) {
            out.push(XPathNode::tree(n));
        }
        Ok(())
    }

    /// Pushes the nodes of `axis` from `n` that pass `test`, in axis order.
    #[allow(clippy::too_many_lines)]
    fn axis(
        &mut self,
        axis: Axis,
        test: &NodeTest,
        n: XPathNode<'a, 'input>,
        out: &mut Vec<XPathNode<'a, 'input>>,
    ) -> R<()> {
        let tree = n.tree_node();
        let is_tree = n.is_tree();
        match axis {
            Axis::SelfAxis => {
                self.tick()?;
                if test_node(test, n, Axis::SelfAxis) {
                    out.push(n);
                }
            }
            Axis::Child => {
                if is_tree {
                    for c in tree.children() {
                        self.push_tree(test, c, out)?;
                    }
                }
            }
            Axis::Descendant | Axis::DescendantOrSelf => {
                if axis == Axis::DescendantOrSelf {
                    self.tick()?;
                    if test_node(test, n, Axis::DescendantOrSelf) {
                        out.push(n);
                    }
                }
                if is_tree {
                    for d in tree.descendants().skip(1) {
                        self.push_tree(test, d, out)?;
                    }
                }
            }
            Axis::Parent => {
                if let Some(p) = n.parent() {
                    self.push_tree(test, p.tree_node(), out)?;
                }
            }
            Axis::Ancestor | Axis::AncestorOrSelf => {
                if axis == Axis::AncestorOrSelf {
                    self.tick()?;
                    if test_node(test, n, Axis::AncestorOrSelf) {
                        out.push(n);
                    }
                }
                let mut p = n.parent().map(|p| p.tree_node());
                while let Some(a) = p {
                    self.push_tree(test, a, out)?;
                    p = a.parent();
                }
            }
            Axis::FollowingSibling => {
                if is_tree {
                    let mut s = tree.next_sibling();
                    while let Some(x) = s {
                        self.push_tree(test, x, out)?;
                        s = x.next_sibling();
                    }
                }
            }
            Axis::PrecedingSibling => {
                if is_tree {
                    let mut s = tree.prev_sibling();
                    while let Some(x) = s {
                        self.push_tree(test, x, out)?;
                        s = x.prev_sibling();
                    }
                }
            }
            Axis::Following => {
                // Everything after the node in document order, minus its
                // descendants. For an attribute or namespace node, that
                // includes the owner element's descendants.
                let start = if is_tree {
                    subtree_end(tree)
                } else {
                    tree.id().get() + 1
                };
                let doc = tree.document();
                let mut id = start;
                while id < u32::MAX {
                    let Some(x) = doc.get_node(NodeId::new(id)) else {
                        break;
                    };
                    self.push_tree(test, x, out)?;
                    id += 1;
                }
            }
            Axis::Preceding => {
                // Everything before the node, minus its ancestors (for an
                // attribute or namespace node, the owner is an ancestor).
                let doc = tree.document();
                let mut next_ancestor = tree.parent();
                let mut id = tree.id().get();
                while id > 0 {
                    id -= 1;
                    if next_ancestor.is_some_and(|a| a.id().get() == id) {
                        next_ancestor = next_ancestor.and_then(|a| a.parent());
                        continue;
                    }
                    let Some(x) = doc.get_node(NodeId::new(id)) else {
                        break;
                    };
                    self.push_tree(test, x, out)?;
                }
            }
            Axis::Attribute => {
                if is_tree && tree.is_element() {
                    for (i, a) in tree.attributes().enumerate() {
                        self.tick()?;
                        if test_other(test, non_empty(a.namespace()), a.name(), true) {
                            #[allow(clippy::cast_possible_truncation)]
                            out.push(XPathNode::attribute_of(tree, i as u32));
                        }
                    }
                }
            }
            Axis::Namespace => {
                if is_tree && tree.is_element() {
                    self.tick()?;
                    if test_other(test, None, "xml", true) {
                        out.push(XPathNode::namespace_of(tree, 0));
                    }
                    for (i, ns) in tree.namespaces().enumerate() {
                        self.tick()?;
                        if !ns.uri().is_empty()
                            && test_other(test, None, ns.name().unwrap_or(""), true)
                        {
                            #[allow(clippy::cast_possible_truncation)]
                            out.push(XPathNode::namespace_of(tree, i as u32 + 1));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// roxmltree reports the null namespace of an element under `xmlns=""` as
/// `Some("")`; XPath has a single null namespace.
fn non_empty(uri: Option<&str>) -> Option<&str> {
    uri.filter(|u| !u.is_empty())
}
