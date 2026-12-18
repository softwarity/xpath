//! Location steps: the 13 axes, node tests, predicates, and existence tests
//! that stop at the first node.

use roxmltree::{Document as Tree, Node, NodeId};

use crate::ast::{Axis, Expr, NodeTest, Step, Type};
use crate::error::Error;
use crate::eval::{Ctx, Eval, R, Val, path_start};
use crate::node::{NodeType, XPathNode};

/// Identity of a node's document, to tell apart node ids of different trees.
fn document_of(n: XPathNode<'_, '_>) -> usize {
    std::ptr::from_ref(n.tree_node().document()).addr()
}

/// roxmltree reports the null namespace of an element under `xmlns=""` as
/// `Some("")`; XPath has a single null namespace.
fn non_empty(uri: Option<&str>) -> Option<&str> {
    uri.filter(|u| !u.is_empty())
}

/// Whether a name test `(ns, local)` matches the expanded name `(uri, name)`.
/// A bare `*` (no prefix, no local part) matches any namespace.
fn name_matches(ns: Option<&str>, local: Option<&str>, uri: Option<&str>, name: &str) -> bool {
    local.is_none_or(|l| l == name) && ((ns.is_none() && local.is_none()) || ns == uri)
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
        NodeTest::Name { ns, local } => {
            if !n.is_element() {
                return false;
            }
            // `*` needs no name; otherwise the local part first, which is
            // cheaper to read than the namespace and usually decides.
            let (ns, local) = (ns.as_deref(), local.as_deref());
            if ns.is_none() && local.is_none() {
                return true;
            }
            let name = n.tag_name();
            local.is_none_or(|l| l == name.name()) && ns == non_empty(name.namespace())
        }
    }
}

/// Test on an attribute or namespace node with expanded name (`uri`,
/// `local`). `is_principal`: whether that node type is the principal node
/// type of the axis, which name tests require.
fn test_other(test: &NodeTest, uri: Option<&str>, local: &str, is_principal: bool) -> bool {
    match test {
        NodeTest::Node => true,
        NodeTest::Name { ns, local: l } => {
            is_principal && name_matches(ns.as_deref(), l.as_deref(), uri, local)
        }
        NodeTest::Text | NodeTest::Comment | NodeTest::Pi(_) => false,
    }
}

fn test_node(test: &NodeTest, n: XPathNode<'_, '_>, axis: Axis) -> bool {
    match n.node_type() {
        NodeType::Attribute => test_other(
            test,
            non_empty(Some(n.namespace_uri())),
            n.local_name(),
            axis == Axis::Attribute,
        ),
        NodeType::Namespace => test_other(test, None, n.local_name(), axis == Axis::Namespace),
        _ => test_tree(test, n.tree_node()),
    }
}

/// `[k]` as a first predicate: only the first k nodes of the axis matter.
fn leading_position(predicates: &[Expr]) -> Option<usize> {
    match predicates.first() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(Expr::Number(k)) if k.fract() == 0.0 && *k >= 1.0 && *k <= 1e15 => Some(*k as usize),
        _ => None,
    }
}

/// Where an axis puts the nodes it selects, and when it stops.
struct Collector<'v, 'p, 'a, 'input> {
    out: &'v mut Vec<XPathNode<'a, 'input>>,
    /// The axis stops once `out` holds this many nodes.
    limit: usize,
    /// Position-independent predicates a node must pass to be collected,
    /// tested as the axis reaches it.
    filter: &'p [Expr],
}

impl<'v, 'a, 'input> Collector<'v, '_, 'a, 'input> {
    /// Every node, in axis order.
    fn all(out: &'v mut Vec<XPathNode<'a, 'input>>) -> Self {
        Collector {
            out,
            limit: usize::MAX,
            filter: &[],
        }
    }

    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }
}

/// Sorts `nodes` in document order and removes duplicates. The stable sort
/// is adaptive: nodes collected from several context nodes come in sorted
/// runs, which it merges instead of sorting from scratch.
pub(crate) fn normalize(nodes: &mut Vec<XPathNode<'_, '_>>) {
    if !nodes.is_sorted() {
        nodes.sort();
    }
    nodes.dedup();
    if nodes.capacity() > 2 * nodes.len() + 64 {
        nodes.shrink_to_fit();
    }
}

impl<'a, 'input> Eval<'_, 'a, 'input> {
    /// Index of the first node after the subtree of `node`, in document
    /// order: one step per ancestor climbed.
    fn subtree_end(&mut self, node: Node<'a, 'input>) -> R<u32> {
        let mut n = Some(node);
        while let Some(cur) = n {
            self.tick()?;
            if let Some(s) = cur.next_sibling() {
                return Ok(s.id().get());
            }
            n = cur.parent();
        }
        Ok(u32::MAX)
    }

    /// Where `following` starts: after the node's subtree, or, for an
    /// attribute or namespace node, right after its owner element (whose
    /// children follow its attributes).
    fn following_start(&mut self, n: XPathNode<'a, 'input>) -> R<u32> {
        let tree = n.tree_node();
        if n.is_tree() {
            self.subtree_end(tree)
        } else {
            Ok(tree.id().get().saturating_add(1))
        }
    }

    pub(crate) fn steps(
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
        let plain = step.predicates.is_empty();
        if plain && input.len() > 1 {
            match step.axis {
                Axis::Following => return self.merged_following(&step.test, input),
                Axis::Preceding => return self.merged_preceding(&step.test, input),
                Axis::FollowingSibling | Axis::PrecedingSibling => {
                    return self.merged_siblings(step.axis, &step.test, input);
                }
                _ => {}
            }
        }
        let limit = leading_position(&step.predicates).unwrap_or(usize::MAX);
        let mut out = Vec::new();
        let mut buf = Vec::new();
        let mut distinct = 0;
        // Without predicates, the descendants of a context node inside an
        // earlier context node's subtree (of the same document) are already in.
        let skip_nested = plain && matches!(step.axis, Axis::Descendant | Axis::DescendantOrSelf);
        let mut covered: Option<(usize, u32)> = None;
        for &n in input {
            if skip_nested && n.is_tree() {
                let (doc, id) = (document_of(n), n.tree_node().id().get());
                if covered.is_some_and(|(d, end)| d == doc && id < end) {
                    continue;
                }
                covered = Some((doc, self.subtree_end(n.tree_node())?));
            }
            buf.clear();
            let mut c = Collector {
                out: &mut buf,
                limit,
                filter: &[],
            };
            self.axis(step.axis, &step.test, n, &mut c)?;
            if !plain {
                self.predicates(&step.predicates, &mut buf)?;
            }
            if step.axis.is_reverse() {
                buf.reverse();
            }
            if input.len() == 1 {
                // A single context node: its nodes are the result, uncopied.
                return Ok(buf);
            }
            out.extend_from_slice(&buf);
            // Duplicates go as the result grows, so that it never holds much
            // more than the distinct nodes it selects.
            if input.len() > 1 && out.len() > 2 * distinct + 1024 {
                normalize(&mut out);
                distinct = out.len();
            }
        }
        if input.len() > 1 {
            normalize(&mut out);
        }
        Ok(out)
    }

    /// `following` from several nodes: every node from the earliest start on,
    /// per document (the input is sorted by document first).
    fn merged_following(
        &mut self,
        test: &NodeTest,
        input: &[XPathNode<'a, 'input>],
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        let mut out = Vec::new();
        for group in input.chunk_by(|a, b| document_of(*a) == document_of(*b)) {
            let mut start = u32::MAX;
            for &n in group {
                start = start.min(self.following_start(n)?);
            }
            let doc = group[0].tree_node().document();
            self.following_from(doc, start, test, &mut Collector::all(&mut out))?;
        }
        normalize(&mut out);
        Ok(out)
    }

    /// `preceding` from several nodes: every node preceding an earlier
    /// context node precedes the last one too (it cannot be one of the last
    /// one's ancestors), so the union is preceding(last), per document.
    fn merged_preceding(
        &mut self,
        test: &NodeTest,
        input: &[XPathNode<'a, 'input>],
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        let mut out = Vec::new();
        for group in input.chunk_by(|a, b| document_of(*a) == document_of(*b)) {
            let last = group[group.len() - 1];
            let mut buf = Vec::new();
            self.preceding(last, test, &mut Collector::all(&mut buf))?;
            out.extend(buf.into_iter().rev());
        }
        normalize(&mut out);
        Ok(out)
    }

    /// Sibling axes from several nodes: the first child of each parent among
    /// the context nodes selects all the following siblings the others do,
    /// and the last one all the preceding siblings.
    fn merged_siblings(
        &mut self,
        axis: Axis,
        test: &NodeTest,
        input: &[XPathNode<'a, 'input>],
    ) -> R<Vec<XPathNode<'a, 'input>>> {
        let forward = axis == Axis::FollowingSibling;
        let mut chosen: Vec<((usize, u32), XPathNode<'a, 'input>)> = Vec::new();
        for &n in input {
            self.tick()?;
            if let (true, Some(parent)) = (n.is_tree(), n.tree_node().parent()) {
                chosen.push(((document_of(n), parent.id().get()), n));
            }
        }
        // Stable: within a parent, nodes stay in document order.
        chosen.sort_by_key(|(key, _)| *key);
        if !forward {
            chosen.reverse();
        }
        chosen.dedup_by_key(|(key, _)| *key);
        let mut out = Vec::new();
        let mut buf = Vec::new();
        for (_, n) in chosen {
            buf.clear();
            self.axis(axis, test, n, &mut Collector::all(&mut buf))?;
            if !forward {
                buf.reverse();
            }
            out.extend_from_slice(&buf);
        }
        normalize(&mut out);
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
                let c = Ctx {
                    node,
                    pos: i + 1,
                    size,
                };
                if self.predicate_holds(p, c)? {
                    nodes[kept] = node;
                    kept += 1;
                }
            }
            nodes.truncate(kept);
        }
        Ok(())
    }

    /// A predicate is true if it equals the position (a number) or converts
    /// to true (anything else).
    fn predicate_holds(&mut self, p: &Expr, c: Ctx<'a, 'input>) -> R<bool> {
        match p.static_type() {
            Type::Number | Type::Any =>
            {
                #[allow(clippy::cast_precision_loss)]
                Ok(match self.eval(p, c)? {
                    Val::Num(x) => x == c.pos as f64,
                    other => Self::boolean_of(&other),
                })
            }
            Type::NodeSet | Type::Boolean | Type::String => self.truth(p, c),
        }
    }

    /// `boolean(e)` for a node-set expression, without building the node-set
    /// when it is a location path: its last step stops at the first node it
    /// selects.
    pub(crate) fn exists(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<bool> {
        self.tick()?;
        match e {
            Expr::Path { absolute, steps } => {
                self.steps_exist(steps, vec![path_start(*absolute, c)])
            }
            Expr::PathFrom { base, steps, pos } => {
                let nodes = self.path_base(base, *pos, c)?;
                self.steps_exist(steps, nodes)
            }
            Expr::Union(items) => {
                for (item, pos) in items {
                    let found = if item.static_type() == Type::NodeSet {
                        self.exists(item, c)?
                    } else {
                        let v = self.eval(item, c)?;
                        !Self::node_set(v, *pos, "the operand of '|'")?.is_empty()
                    };
                    if found {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => {
                let v = self.eval(e, c)?;
                Ok(Self::boolean_of(&v))
            }
        }
    }

    fn steps_exist(&mut self, steps: &[Step], nodes: Vec<XPathNode<'a, 'input>>) -> R<bool> {
        let Some((last, init)) = steps.split_last() else {
            return Ok(!nodes.is_empty());
        };
        let nodes = self.steps(init, nodes)?;
        let preds = &last.predicates[..];
        // Without predicates, or with predicates that ignore positions, the
        // first node the axis reaches that passes them settles it.
        let independent = preds.iter().all(Expr::is_position_independent);
        let (limit, filter) = if independent {
            (1, preds)
        } else {
            (leading_position(preds).unwrap_or(usize::MAX), &[][..])
        };
        let mut buf = Vec::new();
        for &n in &nodes {
            buf.clear();
            let mut c = Collector {
                out: &mut buf,
                limit,
                filter,
            };
            self.axis(last.axis, &last.test, n, &mut c)?;
            if !independent {
                self.predicates(preds, &mut buf)?;
            }
            if !buf.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Position-independent predicates, all true for `node`.
    fn all_hold(&mut self, predicates: &[Expr], node: XPathNode<'a, 'input>) -> R<bool> {
        let c = Ctx {
            node,
            pos: 1,
            size: 1,
        };
        for p in predicates {
            if !self.truth(p, c)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // ---- axes ----------------------------------------------------------

    /// Collects `n` if it passes the collector's filter.
    fn collect(
        &mut self,
        n: XPathNode<'a, 'input>,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        if c.filter.is_empty() || self.all_hold(c.filter, n)? {
            c.out.push(n);
        }
        Ok(())
    }

    #[inline]
    fn push_tree(
        &mut self,
        test: &NodeTest,
        n: Node<'a, 'input>,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        self.tick()?;
        if test_tree(test, n) {
            self.collect(XPathNode::tree(n), c)?;
        }
        Ok(())
    }

    /// Pushes the nodes of `nodes` that pass `test`, one step each, until the
    /// collector is full. Without a filter nothing else can spend the budget
    /// during the walk, so the steps are counted in a local, which stays in a
    /// register, and settled once at the end: the same count as a `tick` per
    /// node, without a store to `self` per node.
    #[inline]
    fn walk(
        &mut self,
        nodes: impl Iterator<Item = Node<'a, 'input>>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        if !c.filter.is_empty() {
            for x in nodes {
                if c.full() {
                    break;
                }
                self.push_tree(test, x, c)?;
            }
            return Ok(());
        }
        let mut left = self.budget;
        for x in nodes {
            if c.full() {
                break;
            }
            if left == 0 {
                self.budget = 0;
                return Err(Error::limit());
            }
            left -= 1;
            if test_tree(test, x) {
                c.out.push(XPathNode::tree(x));
            }
        }
        self.budget = left;
        Ok(())
    }

    /// Pushes the nodes of `axis` from `n` that pass `test`, in axis order,
    /// until the collector is full.
    fn axis(
        &mut self,
        axis: Axis,
        test: &NodeTest,
        n: XPathNode<'a, 'input>,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        match axis {
            Axis::SelfAxis | Axis::DescendantOrSelf | Axis::AncestorOrSelf => {
                self.tick()?;
                if test_node(test, n, axis) {
                    self.collect(n, c)?;
                }
                match axis {
                    Axis::DescendantOrSelf => self.descendants(n, test, c),
                    Axis::AncestorOrSelf => self.ancestors(n, test, c),
                    _ => Ok(()),
                }
            }
            Axis::Child => {
                if n.is_tree() {
                    self.walk(tree.children(), test, c)?;
                }
                Ok(())
            }
            Axis::Descendant => self.descendants(n, test, c),
            Axis::Parent => match n.parent() {
                Some(p) => self.push_tree(test, p.tree_node(), c),
                None => Ok(()),
            },
            Axis::Ancestor => self.ancestors(n, test, c),
            Axis::FollowingSibling | Axis::PrecedingSibling => {
                if n.is_tree() {
                    let next = if axis == Axis::FollowingSibling {
                        Node::next_sibling
                    } else {
                        Node::prev_sibling
                    };
                    self.walk(std::iter::successors(next(&tree), next), test, c)?;
                }
                Ok(())
            }
            Axis::Following => {
                let start = self.following_start(n)?;
                self.following_from(tree.document(), start, test, c)
            }
            Axis::Preceding => self.preceding(n, test, c),
            Axis::Attribute => self.attributes(n, test, c),
            Axis::Namespace => self.namespaces(n, test, c),
        }
    }

    fn descendants(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        if n.is_tree() {
            self.walk(n.tree_node().descendants().skip(1), test, c)?;
        }
        Ok(())
    }

    fn ancestors(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let first = n.parent().map(|p| p.tree_node());
        self.walk(std::iter::successors(first, Node::parent), test, c)
    }

    /// Every node with an id from `start` on, in document order.
    fn following_from(
        &mut self,
        doc: &'a Tree<'input>,
        start: u32,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let nodes = (start..u32::MAX).map_while(|id| doc.get_node(NodeId::new(id)));
        self.walk(nodes, test, c)
    }

    /// Everything before the node in reverse document order, minus its
    /// ancestors (for an attribute or namespace node, the owner is one).
    fn preceding(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        let doc = tree.document();
        let mut next_ancestor = tree.parent();
        let nodes = (0..tree.id().get())
            .rev()
            .filter(move |&id| {
                let ancestor = next_ancestor.is_some_and(|a| a.id().get() == id);
                if ancestor {
                    next_ancestor = next_ancestor.and_then(|a| a.parent());
                }
                !ancestor
            })
            .map_while(|id| doc.get_node(NodeId::new(id)));
        self.walk(nodes, test, c)
    }

    fn attributes(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        if n.is_tree() && tree.is_element() {
            for (i, a) in tree.attributes().enumerate() {
                if c.full() {
                    break;
                }
                self.tick()?;
                if test_other(test, non_empty(a.namespace()), a.name(), true) {
                    self.collect(XPathNode::attribute_of(tree, i), c)?;
                }
            }
        }
        Ok(())
    }

    /// The implicit `xml` binding, then roxmltree's in-scope bindings (one
    /// per prefix) minus `xmlns=""` undeclarations.
    fn namespaces(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, '_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        if !(n.is_tree() && tree.is_element()) {
            return Ok(());
        }
        self.tick()?;
        if test_other(test, None, "xml", true) {
            self.collect(XPathNode::xml_namespace_of(tree), c)?;
        }
        for (i, ns) in tree.namespaces().enumerate() {
            if c.full() {
                break;
            }
            self.tick()?;
            if !ns.uri().is_empty() && test_other(test, None, ns.name().unwrap_or(""), true) {
                self.collect(XPathNode::namespace_entry_of(tree, i), c)?;
            }
        }
        Ok(())
    }
}
