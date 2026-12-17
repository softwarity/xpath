use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use std::borrow::Cow;

use roxmltree::{Attribute, Node};

use crate::namespaces::XML_NAMESPACE;

/// The seven node types of the XPath 1.0 data model.
///
/// ```
/// use xpath::{Document, NodeType, XPath};
///
/// let doc = Document::parse("<a b='1'><!--c-->t</a>")?;
/// let types: Vec<NodeType> = XPath::compile("/a | /a/@b | /a/node()")?
///     .nodes(&doc)?
///     .iter()
///     .map(|n| n.node_type())
///     .collect();
/// assert_eq!(types, [NodeType::Element, NodeType::Attribute, NodeType::Comment, NodeType::Text]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeType {
    /// The root node (the document itself).
    Root,
    /// An element.
    Element,
    /// An attribute (namespace declarations are not attributes).
    Attribute,
    /// A namespace node: one per in-scope prefix binding of an element.
    Namespace,
    /// A text node. CDATA sections are merged into the surrounding text.
    Text,
    /// A comment.
    Comment,
    /// A processing instruction.
    ProcessingInstruction,
}

#[derive(Clone, Copy)]
enum Kind {
    Tree,
    /// Index into the element's in-scope namespaces: 0 is the implicit `xml`
    /// binding, `i > 0` is entry `i - 1` of `roxmltree::Node::namespaces`.
    Namespace(u32),
    /// Index into the element's attributes.
    Attribute(u32),
}

/// A node of the XPath data model.
///
/// It wraps a [`roxmltree::Node`] (root, element, text, comment or processing
/// instruction), or designates an attribute or namespace node by its owner
/// element, since roxmltree does not represent those as nodes. It is `Copy`,
/// and its `Ord` implementation is document order.
///
/// ```
/// use xpath::{Document, NodeType, XPath};
///
/// let doc = Document::parse(r#"<a id="x">hi</a>"#)?;
/// let nodes = XPath::compile("/a/@id | /a/text()")?.nodes(&doc)?;
/// assert_eq!(nodes[0].node_type(), NodeType::Attribute);
/// assert_eq!(nodes[0].name(), "id");
/// assert_eq!(nodes[1].string_value(), "hi");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy)]
pub struct XPathNode<'a, 'input> {
    node: Node<'a, 'input>,
    kind: Kind,
}

impl<'a, 'input> XPathNode<'a, 'input> {
    pub(crate) fn tree(node: Node<'a, 'input>) -> Self {
        XPathNode {
            node,
            kind: Kind::Tree,
        }
    }

    /// Attribute `index` of `element` (roxmltree caps attributes per element
    /// far below `u32::MAX`).
    pub(crate) fn attribute_of(element: Node<'a, 'input>, index: usize) -> Self {
        XPathNode {
            node: element,
            kind: Kind::Attribute(u32::try_from(index).unwrap_or(u32::MAX)),
        }
    }

    /// The namespace node of `element` for the implicit `xml` binding.
    pub(crate) fn xml_namespace_of(element: Node<'a, 'input>) -> Self {
        XPathNode {
            node: element,
            kind: Kind::Namespace(0),
        }
    }

    /// The namespace node of `element` for entry `index` of
    /// `roxmltree::Node::namespaces`.
    pub(crate) fn namespace_entry_of(element: Node<'a, 'input>, index: usize) -> Self {
        XPathNode {
            node: element,
            kind: Kind::Namespace(u32::try_from(index).map_or(u32::MAX, |i| i.saturating_add(1))),
        }
    }

    /// The node's type.
    ///
    /// ```
    /// # use xpath::{Document, NodeType, XPathNode};
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(XPathNode::from(doc.root()).node_type(), NodeType::Root);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn node_type(&self) -> NodeType {
        match self.kind {
            Kind::Attribute(_) => NodeType::Attribute,
            Kind::Namespace(_) => NodeType::Namespace,
            Kind::Tree => match self.node.node_type() {
                roxmltree::NodeType::Root => NodeType::Root,
                roxmltree::NodeType::Element => NodeType::Element,
                roxmltree::NodeType::PI => NodeType::ProcessingInstruction,
                roxmltree::NodeType::Comment => NodeType::Comment,
                roxmltree::NodeType::Text => NodeType::Text,
            },
        }
    }

    /// The underlying roxmltree node, for root, element, text, comment and
    /// processing-instruction nodes; `None` for attribute and namespace nodes.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse("<a><b/></a>")?;
    /// let b = XPath::compile("//b")?.nodes(&doc)?[0];
    /// assert_eq!(b.as_node().unwrap().tag_name().name(), "b");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn as_node(&self) -> Option<Node<'a, 'input>> {
        match self.kind {
            Kind::Tree => Some(self.node),
            _ => None,
        }
    }

    /// The roxmltree attribute, for attribute nodes.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<a id="7"/>"#)?;
    /// let id = XPath::compile("/a/@id")?.nodes(&doc)?[0];
    /// assert_eq!(id.attribute().unwrap().value(), "7");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn attribute(&self) -> Option<Attribute<'a, 'input>> {
        match self.kind {
            Kind::Attribute(i) => self.node.attributes().nth(i as usize),
            _ => None,
        }
    }

    /// The prefix (`None` for the default namespace) and URI of a namespace node.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<a xmlns:p="urn:p"/>"#)?;
    /// let ns = XPath::compile("/a/namespace::p")?.nodes(&doc)?[0];
    /// assert_eq!(ns.namespace(), Some((Some("p"), "urn:p")));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn namespace(&self) -> Option<(Option<&'a str>, &'a str)> {
        match self.kind {
            Kind::Namespace(0) => Some((Some("xml"), XML_NAMESPACE)),
            Kind::Namespace(i) => self
                .node
                .namespaces()
                .nth(i as usize - 1)
                .map(|ns| (ns.name(), ns.uri())),
            _ => None,
        }
    }

    /// The parent in the XPath sense: the owner element for attribute and
    /// namespace nodes, `None` for the root.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<a id="1"/>"#)?;
    /// let id = XPath::compile("/a/@id")?.nodes(&doc)?[0];
    /// assert_eq!(id.parent().unwrap().name(), "a");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn parent(&self) -> Option<XPathNode<'a, 'input>> {
        match self.kind {
            Kind::Tree => self.node.parent().map(XPathNode::tree),
            _ => Some(XPathNode::tree(self.node)),
        }
    }

    /// The element owning an attribute or namespace node, or the tree node itself.
    pub(crate) fn tree_node(&self) -> Node<'a, 'input> {
        self.node
    }

    pub(crate) fn is_tree(&self) -> bool {
        matches!(self.kind, Kind::Tree)
    }

    /// The string-value of the node (XPath 1.0, section 5): the concatenated
    /// text descendants for root and element nodes, the value for attributes,
    /// the URI for namespace nodes, the content for the others.
    ///
    /// ```
    /// # use xpath::{Document, XPathNode};
    /// let doc = Document::parse("<a>x<b>y</b>z</a>")?;
    /// assert_eq!(XPathNode::from(doc.root()).string_value(), "xyz");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn string_value(&self) -> Cow<'a, str> {
        match self.kind {
            Kind::Attribute(_) => Cow::Borrowed(self.attribute().map_or("", |a| a.value())),
            Kind::Namespace(_) => Cow::Borrowed(self.namespace().map_or("", |n| n.1)),
            Kind::Tree => tree_string_value(self.node, &mut |_| true),
        }
    }

    /// The local part of the expanded-name: the target of a processing
    /// instruction, the prefix of a namespace node, empty for nodes without
    /// a name.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<p:a xmlns:p="urn:p"/>"#)?;
    /// assert_eq!(XPath::compile("/*")?.nodes(&doc)?[0].local_name(), "a");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn local_name(&self) -> &'a str {
        match self.kind {
            Kind::Attribute(_) => self.attribute().map_or("", |a| a.name()),
            Kind::Namespace(_) => self.namespace().and_then(|n| n.0).unwrap_or(""),
            Kind::Tree => match self.node.node_type() {
                roxmltree::NodeType::Element => self.node.tag_name().name(),
                roxmltree::NodeType::PI => self.node.pi().map_or("", |p| p.target),
                _ => "",
            },
        }
    }

    /// The namespace URI of the expanded-name, empty if there is none.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<p:a xmlns:p="urn:p"/>"#)?;
    /// assert_eq!(XPath::compile("/*")?.nodes(&doc)?[0].namespace_uri(), "urn:p");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn namespace_uri(&self) -> &'a str {
        match self.kind {
            Kind::Attribute(_) => self.attribute().and_then(|a| a.namespace()).unwrap_or(""),
            Kind::Tree if self.node.is_element() => self.node.tag_name().namespace().unwrap_or(""),
            Kind::Namespace(_) | Kind::Tree => "",
        }
    }

    /// The qualified name, with the prefix used in the document when it can
    /// be recovered, otherwise one bound to the same URI on this element.
    ///
    /// ```
    /// # use xpath::{Document, XPath};
    /// let doc = Document::parse(r#"<p:a xmlns:p="urn:p" p:x="1"/>"#)?;
    /// let nodes = XPath::compile("/* | /*/@*")?.nodes(&doc)?;
    /// assert_eq!(nodes[0].name(), "p:a");
    /// assert_eq!(nodes[1].name(), "p:x");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn name(&self) -> Cow<'a, str> {
        let local = self.local_name();
        let uri = self.namespace_uri();
        if uri.is_empty() {
            return Cow::Borrowed(local);
        }
        let element = self.node;
        let written = match self.kind {
            Kind::Attribute(_) => self
                .attribute()
                .and_then(|a| element.document().input_text().get(a.range_qname())),
            Kind::Tree => {
                let text = element.document().input_text().get(element.range());
                text.and_then(|t| t.strip_prefix('<')).map(|t| {
                    let end = t
                        .find(|c: char| crate::lexer::is_xml_space(c) || c == '>' || c == '/')
                        .unwrap_or(t.len());
                    &t[..end]
                })
            }
            Kind::Namespace(_) => None,
        };
        // Trust the source text only if it is consistent with the tree (it is
        // not for nodes produced by entity expansion).
        if let Some(q) = written {
            match q.split_once(':') {
                Some((p, l))
                    if l == local && element.lookup_namespace_uri(Some(p)) == Some(uri) =>
                {
                    return Cow::Borrowed(q);
                }
                None if q == local
                    && !self.is_attribute()
                    && element.default_namespace() == Some(uri) =>
                {
                    return Cow::Borrowed(q);
                }
                _ => {}
            }
        }
        if uri == XML_NAMESPACE {
            return Cow::Owned(format!("xml:{local}"));
        }
        let is_attr = self.is_attribute();
        let prefix = element
            .namespaces()
            .filter(|ns| ns.uri() == uri)
            .map(roxmltree::Namespace::name)
            .find(|p| !(is_attr && p.is_none()));
        match prefix {
            Some(Some(p)) => Cow::Owned(format!("{p}:{local}")),
            _ => Cow::Borrowed(local),
        }
    }

    fn is_attribute(&self) -> bool {
        matches!(self.kind, Kind::Attribute(_))
    }

    /// Sort key in document order: document, tree node, then the element's
    /// namespace nodes before its attributes (XPath 1.0, section 5).
    fn key(&self) -> (usize, u32, u8, u32) {
        let doc = core::ptr::from_ref(self.node.document()).addr();
        let (sub, idx) = match self.kind {
            Kind::Tree => (0, 0),
            Kind::Namespace(i) => (1, i),
            Kind::Attribute(i) => (2, i),
        };
        (doc, self.node.id().get(), sub, idx)
    }
}

/// String-value of a root or element (concatenated text descendants) or of
/// another tree node. `tick` is called once per visited node with the number
/// of bytes that visit copies (0 while the value can still be borrowed from
/// a single text node), and may stop the walk by returning `false`.
pub(crate) fn tree_string_value<'a>(
    node: Node<'a, '_>,
    tick: &mut dyn FnMut(usize) -> bool,
) -> Cow<'a, str> {
    match node.node_type() {
        roxmltree::NodeType::Root | roxmltree::NodeType::Element => {
            let mut first: Option<&'a str> = None;
            let mut owned: Option<String> = None;
            for d in node.descendants() {
                let text = d.is_text().then(|| d.text()).flatten();
                let copied = match (text, &owned, first) {
                    (None, _, _) | (Some(_), None, None) => 0,
                    (Some(t), Some(_), _) => t.len(),
                    (Some(t), None, Some(f)) => f.len() + t.len(),
                };
                if !tick(copied) {
                    break;
                }
                if let Some(t) = text {
                    match (&mut owned, first) {
                        (Some(s), _) => s.push_str(t),
                        (None, Some(f)) => {
                            let mut s = String::with_capacity(f.len() + t.len());
                            s.push_str(f);
                            s.push_str(t);
                            owned = Some(s);
                        }
                        (None, None) => first = Some(t),
                    }
                }
            }
            match owned {
                Some(s) => Cow::Owned(s),
                None => Cow::Borrowed(first.unwrap_or("")),
            }
        }
        roxmltree::NodeType::PI => Cow::Borrowed(node.pi().and_then(|p| p.value).unwrap_or("")),
        _ => Cow::Borrowed(node.text().unwrap_or("")),
    }
}

impl<'a, 'input> From<Node<'a, 'input>> for XPathNode<'a, 'input> {
    fn from(node: Node<'a, 'input>) -> Self {
        XPathNode::tree(node)
    }
}

impl<'a, 'input> From<&Node<'a, 'input>> for XPathNode<'a, 'input> {
    fn from(node: &Node<'a, 'input>) -> Self {
        XPathNode::tree(*node)
    }
}

impl<'a, 'input> From<&'a roxmltree::Document<'input>> for XPathNode<'a, 'input> {
    /// The root node of the document.
    fn from(doc: &'a roxmltree::Document<'input>) -> Self {
        XPathNode::tree(doc.root())
    }
}

impl<'a, 'input> From<&'a crate::Document<'input>> for XPathNode<'a, 'input> {
    /// The root node of the document.
    fn from(doc: &'a crate::Document<'input>) -> Self {
        XPathNode::tree(doc.root())
    }
}

impl PartialEq for XPathNode<'_, '_> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for XPathNode<'_, '_> {}

impl PartialOrd for XPathNode<'_, '_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for XPathNode<'_, '_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl Hash for XPathNode<'_, '_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl fmt::Debug for XPathNode<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.node_type() {
            NodeType::Root => write!(f, "Root"),
            NodeType::Element => write!(f, "Element({})", self.name()),
            NodeType::Attribute => {
                write!(f, "Attribute({}={:?})", self.name(), self.string_value())
            }
            NodeType::Namespace => write!(
                f,
                "Namespace({}={:?})",
                self.local_name(),
                self.string_value()
            ),
            NodeType::Text => write!(f, "Text({:?})", self.string_value()),
            NodeType::Comment => write!(f, "Comment({:?})", self.string_value()),
            NodeType::ProcessingInstruction => write!(f, "PI({})", self.local_name()),
        }
    }
}
