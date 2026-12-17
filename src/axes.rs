//! Location steps: the 13 axes, node tests, predicates, and existence tests
//! that stop at the first node.

use std::collections::{HashMap, HashSet};

use roxmltree::{Document as Tree, Node, NodeId};

use crate::ast::{Axis, Expr, NodeTest, Step, Type};
use crate::eval::{Ctx, Eval, R, Val};
use crate::node::{NodeType, XPathNode};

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
            let name = n.tag_name();
            n.is_element()
                && name_matches(
                    ns.as_deref(),
                    local.as_deref(),
                    non_empty(name.namespace()),
                    name.name(),
                )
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

/// Nodes collected by an axis, stopping at `limit`.
struct Collector<'v, 'a, 'input> {
    out: &'v mut Vec<XPathNode<'a, 'input>>,
    limit: usize,
}

impl Collector<'_, '_, '_> {
    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }
}

impl<'a, 'input> Eval<'_, 'a, 'input> {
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
        if plain
            && input.len() > 1
            && let Some(out) = self.merged_step(step, input)?
        {
            return Ok(out);
        }
        let limit = leading_position(&step.predicates).unwrap_or(usize::MAX);
        let mut out = Vec::new();
        let mut buf = Vec::new();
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
                covered = Some((doc, subtree_end(n.tree_node())));
            }
            buf.clear();
            self.axis(
                step.axis,
                &step.test,
                n,
                &mut Collector {
                    out: &mut buf,
                    limit,
                },
            )?;
            if !plain {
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

    /// A step without predicates from several context nodes, on an axis where
    /// one context node per document (or per parent) selects all the others
    /// select: `following` from the earliest, `preceding` from the latest,
    /// `following-sibling` from the first child of each parent and
    /// `preceding-sibling` from the last. `None` for the other axes.
    fn merged_step(
        &mut self,
        step: &Step,
        input: &[XPathNode<'a, 'input>],
    ) -> R<Option<Vec<XPathNode<'a, 'input>>>> {
        let mut out = Vec::new();
        let all = usize::MAX;
        match step.axis {
            Axis::Following => {
                // following(n) is every node from the end of n's subtree (the
                // owner's id + 1 for attributes and namespaces): the union
                // starts at the smallest such start, per document.
                let mut starts: HashMap<usize, (Node<'a, 'input>, u32)> = HashMap::new();
                for &n in input {
                    let tree = n.tree_node();
                    let start = if n.is_tree() {
                        subtree_end(tree)
                    } else {
                        tree.id().get() + 1
                    };
                    let e = starts.entry(document_of(n)).or_insert((tree, start));
                    e.1 = e.1.min(start);
                }
                for (node, start) in starts.into_values() {
                    let mut c = Collector {
                        out: &mut out,
                        limit: all,
                    };
                    self.following_from(node.document(), start, &step.test, &mut c)?;
                }
            }
            Axis::Preceding => {
                // Every node preceding an earlier context node precedes the
                // last one too (it cannot be one of the last one's
                // ancestors), so the union is preceding(last), per document.
                let mut last: HashMap<usize, XPathNode<'a, 'input>> = HashMap::new();
                for &n in input {
                    let e = last.entry(document_of(n)).or_insert(n);
                    if n.tree_node().id().get() > e.tree_node().id().get() {
                        *e = n;
                    }
                }
                for n in last.into_values() {
                    let mut buf = Vec::new();
                    self.preceding(
                        n,
                        &step.test,
                        &mut Collector {
                            out: &mut buf,
                            limit: all,
                        },
                    )?;
                    out.extend(buf.into_iter().rev());
                }
            }
            Axis::FollowingSibling | Axis::PrecedingSibling => {
                let forward = step.axis == Axis::FollowingSibling;
                let mut chosen: HashMap<(usize, NodeId), XPathNode<'a, 'input>> = HashMap::new();
                for &n in input.iter().filter(|n| n.is_tree()) {
                    let Some(parent) = n.tree_node().parent() else {
                        continue;
                    };
                    let key = (document_of(n), parent.id());
                    // Input is in document order: keep the first or the last.
                    if forward {
                        chosen.entry(key).or_insert(n);
                    } else {
                        chosen.insert(key, n);
                    }
                }
                for n in chosen.into_values() {
                    let mut buf = Vec::new();
                    self.axis(
                        step.axis,
                        &step.test,
                        n,
                        &mut Collector {
                            out: &mut buf,
                            limit: all,
                        },
                    )?;
                    if !forward {
                        buf.reverse();
                    }
                    out.extend(buf);
                }
            }
            _ => return Ok(None),
        }
        out.sort_unstable();
        out.dedup();
        Ok(Some(out))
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
    /// when it is a location path: the last step stops at its first node.
    pub(crate) fn exists(&mut self, e: &Expr, c: Ctx<'a, 'input>) -> R<bool> {
        match e {
            Expr::Path { absolute, steps } => {
                let start = if *absolute {
                    XPathNode::tree(c.node.tree_node().document().root())
                } else {
                    c.node
                };
                self.steps_exist(steps, vec![start])
            }
            Expr::PathFrom { base, steps, pos } => {
                let v = self.eval(base, c)?;
                let nodes = Self::node_set(v, *pos, "the left side of '/'")?;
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
        let independent = last.predicates.iter().all(Expr::is_position_independent);
        let mut buf = Vec::new();
        for &n in &nodes {
            buf.clear();
            if last.predicates.is_empty() {
                self.axis(
                    last.axis,
                    &last.test,
                    n,
                    &mut Collector {
                        out: &mut buf,
                        limit: 1,
                    },
                )?;
                if !buf.is_empty() {
                    return Ok(true);
                }
            } else if independent {
                // Positions play no part: test the candidates one by one.
                let limit = usize::MAX;
                self.axis(
                    last.axis,
                    &last.test,
                    n,
                    &mut Collector {
                        out: &mut buf,
                        limit,
                    },
                )?;
                for &candidate in &buf {
                    self.tick()?;
                    if self.all_hold(&last.predicates, candidate)? {
                        return Ok(true);
                    }
                }
            } else {
                let limit = leading_position(&last.predicates).unwrap_or(usize::MAX);
                self.axis(
                    last.axis,
                    &last.test,
                    n,
                    &mut Collector {
                        out: &mut buf,
                        limit,
                    },
                )?;
                self.predicates(&last.predicates, &mut buf)?;
                if !buf.is_empty() {
                    return Ok(true);
                }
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

    #[inline]
    fn push_tree(
        &mut self,
        test: &NodeTest,
        n: Node<'a, 'input>,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        self.tick()?;
        if test_tree(test, n) {
            c.out.push(XPathNode::tree(n));
        }
        Ok(())
    }

    /// Pushes the nodes of `axis` from `n` that pass `test`, in axis order,
    /// until the collector is full.
    fn axis(
        &mut self,
        axis: Axis,
        test: &NodeTest,
        n: XPathNode<'a, 'input>,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        match axis {
            Axis::SelfAxis | Axis::DescendantOrSelf | Axis::AncestorOrSelf => {
                self.tick()?;
                if test_node(test, n, axis) {
                    c.out.push(n);
                }
                match axis {
                    Axis::DescendantOrSelf => self.descendants(n, test, c),
                    Axis::AncestorOrSelf => self.ancestors(n, test, c),
                    _ => Ok(()),
                }
            }
            Axis::Child => {
                if n.is_tree() {
                    for child in tree.children() {
                        if c.full() {
                            break;
                        }
                        self.push_tree(test, child, c)?;
                    }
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
                    let mut s = next(&tree);
                    while let Some(x) = s {
                        if c.full() {
                            break;
                        }
                        self.push_tree(test, x, c)?;
                        s = next(&x);
                    }
                }
                Ok(())
            }
            Axis::Following => {
                // After the node's subtree; for an attribute or namespace
                // node, that includes the owner element's descendants.
                let start = if n.is_tree() {
                    subtree_end(tree)
                } else {
                    tree.id().get() + 1
                };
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
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        if n.is_tree() {
            for d in n.tree_node().descendants().skip(1) {
                if c.full() {
                    break;
                }
                self.push_tree(test, d, c)?;
            }
        }
        Ok(())
    }

    fn ancestors(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let mut p = n.parent().map(|p| p.tree_node());
        while let Some(a) = p {
            if c.full() {
                break;
            }
            self.push_tree(test, a, c)?;
            p = a.parent();
        }
        Ok(())
    }

    /// Every node with an id from `start` on, in document order.
    fn following_from(
        &mut self,
        doc: &'a Tree<'input>,
        start: u32,
        test: &NodeTest,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let mut id = start;
        while id < u32::MAX && !c.full() {
            let Some(x) = doc.get_node(NodeId::new(id)) else {
                break;
            };
            self.push_tree(test, x, c)?;
            id += 1;
        }
        Ok(())
    }

    /// Everything before the node in reverse document order, minus its
    /// ancestors (for an attribute or namespace node, the owner is one).
    fn preceding(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        let doc = tree.document();
        let mut next_ancestor = tree.parent();
        let mut id = tree.id().get();
        while id > 0 && !c.full() {
            id -= 1;
            if next_ancestor.is_some_and(|a| a.id().get() == id) {
                next_ancestor = next_ancestor.and_then(|a| a.parent());
                continue;
            }
            let Some(x) = doc.get_node(NodeId::new(id)) else {
                break;
            };
            self.push_tree(test, x, c)?;
        }
        Ok(())
    }

    fn attributes(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        if n.is_tree() && tree.is_element() {
            for (i, a) in tree.attributes().enumerate() {
                if c.full() {
                    break;
                }
                self.tick()?;
                if test_other(test, non_empty(a.namespace()), a.name(), true) {
                    c.out.push(XPathNode::attribute_of(tree, i));
                }
            }
        }
        Ok(())
    }

    /// The implicit `xml` binding, then roxmltree's in-scope bindings minus
    /// `xmlns=""` undeclarations.
    fn namespaces(
        &mut self,
        n: XPathNode<'a, 'input>,
        test: &NodeTest,
        c: &mut Collector<'_, 'a, 'input>,
    ) -> R<()> {
        let tree = n.tree_node();
        if !(n.is_tree() && tree.is_element()) {
            return Ok(());
        }
        self.tick()?;
        if test_other(test, None, "xml", true) {
            c.out.push(XPathNode::xml_namespace_of(tree));
        }
        let mut seen = HashSet::new();
        for (i, ns) in tree.namespaces().enumerate() {
            if c.full() {
                break;
            }
            self.tick()?;
            // roxmltree lists each in-scope prefix once; the set is a guard.
            if ns.uri().is_empty() || !seen.insert(ns.name()) {
                continue;
            }
            if test_other(test, None, ns.name().unwrap_or(""), true) {
                c.out.push(XPathNode::namespace_entry_of(tree, i));
            }
        }
        Ok(())
    }
}
