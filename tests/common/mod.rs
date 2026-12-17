#![allow(dead_code)]

use xpath::{Document, ErrorKind, Namespaces, NodeType, XPath, XPathNode};

pub fn doc(text: &str) -> Document<'_> {
    Document::parse(text).unwrap_or_else(|e| panic!("bad test document: {e}"))
}

pub fn compile(expr: &str) -> XPath {
    XPath::compile(expr).unwrap_or_else(|e| panic!("{expr}: {e}"))
}

pub fn s(d: &Document, expr: &str) -> String {
    compile(expr)
        .string(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}

pub fn n(d: &Document, expr: &str) -> f64 {
    compile(expr)
        .number(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}

pub fn b(d: &Document, expr: &str) -> bool {
    compile(expr)
        .matches(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}

/// A short description of each selected node, in result order.
pub fn describe(node: &XPathNode) -> String {
    match node.node_type() {
        NodeType::Root => "/".into(),
        NodeType::Element => {
            // Elements are told apart by an `id` attribute when they have one.
            let id = node
                .as_node()
                .and_then(|e| e.attribute("id"))
                .map(|v| format!("#{v}"))
                .unwrap_or_default();
            format!("{}{id}", node.name())
        }
        NodeType::Attribute => format!("@{}", node.name()),
        NodeType::Namespace => format!("ns:{}", node.local_name()),
        NodeType::Text => format!("'{}'", node.string_value()),
        NodeType::Comment => format!("<!--{}-->", node.string_value()),
        NodeType::ProcessingInstruction => format!("<?{}?>", node.local_name()),
    }
}

pub fn sel(d: &Document, expr: &str) -> Vec<String> {
    compile(expr)
        .nodes(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
        .iter()
        .map(describe)
        .collect()
}

pub fn sel_ns(d: &Document, expr: &str, ns: &Namespaces) -> Vec<String> {
    XPath::compile_with(expr, ns)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
        .nodes(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
        .iter()
        .map(describe)
        .collect()
}

pub fn err(expr: &str) -> (ErrorKind, Option<usize>) {
    let e = XPath::compile(expr).expect_err(expr);
    (e.kind(), e.position())
}
