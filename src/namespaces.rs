use std::collections::HashMap;

use crate::lexer::{is_name_char, is_name_start};

/// The namespace URI permanently bound to the `xml` prefix.
///
/// ```
/// use xpath::{Document, XPath, XML_NAMESPACE};
///
/// let doc = Document::parse(r#"<a xml:lang="en"/>"#)?;
/// assert_eq!(XPath::compile("namespace-uri(/a/@xml:lang)")?.string(&doc)?, XML_NAMESPACE);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

/// Prefix-to-URI bindings used to resolve prefixed names in an expression.
///
/// XPath 1.0 takes namespace declarations from the evaluation context, not
/// from the document: a name test `p:item` matches elements whose namespace
/// URI is the one bound to `p` here, whatever prefix the document uses.
/// Unprefixed names always mean the null namespace, so there is no default
/// namespace to bind. The `xml` prefix is always bound to [`XML_NAMESPACE`]:
/// as in XML, it cannot be rebound, and the empty prefix and `xmlns` cannot
/// be bound at all.
///
/// ```
/// use xpath::{Document, Namespaces, XPath};
///
/// let ns = Namespaces::new().with("o", "urn:orders");
/// let xpath = XPath::compile_with("/o:order/o:id", &ns)?;
/// let doc = Document::parse(r#"<order xmlns="urn:orders"><id>7</id></order>"#)?;
/// assert_eq!(xpath.string(&doc)?, "7");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Namespaces {
    map: HashMap<String, String>,
}

impl Namespaces {
    /// An empty map (the `xml` prefix is still bound).
    ///
    /// ```
    /// # use xpath::Namespaces;
    /// assert_eq!(Namespaces::new().get("xml"), Some(xpath::XML_NAMESPACE));
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds `prefix` to `uri`, returning the URI it was bound to before.
    /// A binding that no expression could use, or that XML forbids, is
    /// ignored (and returns `None`): a prefix that is not an NCName (the
    /// empty prefix included), `xmlns`, an empty URI, and `xml` bound to
    /// another URI than [`XML_NAMESPACE`].
    ///
    /// ```
    /// # use xpath::{Namespaces, XML_NAMESPACE};
    /// let ns = Namespaces::new().with("xml", "urn:other").with("", "urn:default");
    /// assert_eq!(ns.get("xml"), Some(XML_NAMESPACE));
    /// assert_eq!(ns.get(""), None);
    /// ```
    ///
    /// ```
    /// # use xpath::Namespaces;
    /// let mut ns = Namespaces::new();
    /// assert_eq!(ns.insert("a", "urn:a"), None);
    /// assert_eq!(ns.insert("a", "urn:b"), Some("urn:a".to_string()));
    /// ```
    pub fn insert(&mut self, prefix: impl Into<String>, uri: impl Into<String>) -> Option<String> {
        let (prefix, uri) = (prefix.into(), uri.into());
        let mut chars = prefix.chars();
        let ncname = chars.next().is_some_and(is_name_start) && chars.all(is_name_char);
        let reserved = !ncname
            || uri.is_empty()
            || match prefix.as_str() {
                "xmlns" => true,
                "xml" => uri != XML_NAMESPACE,
                _ => false,
            };
        if reserved {
            return None;
        }
        self.map.insert(prefix, uri)
    }

    /// Builder form of [`insert`](Self::insert).
    ///
    /// ```
    /// # use xpath::Namespaces;
    /// let ns = Namespaces::new().with("a", "urn:a");
    /// assert_eq!(ns.get("a"), Some("urn:a"));
    /// ```
    #[must_use]
    pub fn with(mut self, prefix: impl Into<String>, uri: impl Into<String>) -> Self {
        self.insert(prefix, uri);
        self
    }

    /// The URI bound to `prefix`, if any.
    ///
    /// ```
    /// # use xpath::Namespaces;
    /// assert_eq!(Namespaces::new().get("a"), None);
    /// ```
    pub fn get(&self, prefix: &str) -> Option<&str> {
        match self.map.get(prefix) {
            Some(uri) => Some(uri),
            None if prefix == "xml" => Some(XML_NAMESPACE),
            None => None,
        }
    }
}

impl<P: Into<String>, U: Into<String>> FromIterator<(P, U)> for Namespaces {
    fn from_iter<I: IntoIterator<Item = (P, U)>>(iter: I) -> Self {
        let mut ns = Namespaces::new();
        for (p, u) in iter {
            ns.insert(p, u);
        }
        ns
    }
}
