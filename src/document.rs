use core::fmt;

use roxmltree::{Node, ParsingOptions};

/// Limits applied by [`Document::parse_with`].
///
/// The defaults are safe for untrusted input: 16 MiB of text, 256 levels of
/// element nesting, one million nodes, and no DTD.
///
/// ```
/// use xpath::{Document, ParseOptions};
///
/// let mut options = ParseOptions::default();
/// options.max_size = 1024;
/// assert!(Document::parse_with(&"<a/>".repeat(1000), &options).is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseOptions {
    /// Maximum length of the input, in bytes.
    pub max_size: usize,
    /// Maximum element nesting depth (the root element is at depth 1).
    pub max_depth: u32,
    /// Maximum number of nodes (elements, text, comments, processing
    /// instructions) in the tree.
    pub max_nodes: u32,
    /// Whether a document type declaration is accepted.
    ///
    /// When `false` (the default), any `<!DOCTYPE` is refused. When `true`,
    /// the internal subset is read and its internal entities are expanded,
    /// with roxmltree's protections against exponential expansion (the
    /// "billion laughs"). External entities are never fetched in either case:
    /// a reference to one is an error.
    pub allow_dtd: bool,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            max_size: 16 * 1024 * 1024,
            max_depth: 256,
            max_nodes: 1_000_000,
            allow_dtd: false,
        }
    }
}

/// Why a document could not be parsed.
///
/// ```
/// use xpath::{Document, DocumentError};
///
/// match Document::parse("<!DOCTYPE a><a/>") {
///     Err(DocumentError::Xml(e)) => println!("refused: {e}"),
///     other => panic!("{other:?}"),
/// }
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum DocumentError {
    /// The input is longer than [`ParseOptions::max_size`].
    TooLarge {
        /// Length of the input, in bytes.
        size: usize,
        /// The limit that was exceeded.
        limit: usize,
    },
    /// Elements nest deeper than [`ParseOptions::max_depth`].
    TooDeep {
        /// The limit that was exceeded.
        limit: u32,
    },
    /// The input is not well-formed XML (or it has a DTD and DTDs are not
    /// allowed, or it exceeds [`ParseOptions::max_nodes`]).
    Xml(roxmltree::Error),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocumentError::TooLarge { size, limit } => {
                write!(
                    f,
                    "document of {size} bytes exceeds the limit of {limit} bytes"
                )
            }
            DocumentError::TooDeep { limit } => {
                write!(f, "elements nest deeper than the limit of {limit} levels")
            }
            DocumentError::Xml(e) => write!(f, "malformed XML: {e}"),
        }
    }
}

impl std::error::Error for DocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DocumentError::Xml(e) => Some(e),
            _ => None,
        }
    }
}

impl From<roxmltree::Error> for DocumentError {
    fn from(e: roxmltree::Error) -> Self {
        DocumentError::Xml(e)
    }
}

/// A parsed, read-only XML document.
///
/// This is a thin wrapper around [`roxmltree::Document`] that enforces
/// [`ParseOptions`]. Expressions can be evaluated on it, on any of its nodes,
/// or directly on a `roxmltree` tree parsed elsewhere.
///
/// ```
/// use xpath::{Document, XPath};
///
/// let doc = Document::parse("<order><qty>3</qty></order>")?;
/// assert_eq!(XPath::compile("/order/qty * 2")?.number(&doc)?, 6.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Document<'input> {
    doc: roxmltree::Document<'input>,
}

impl<'input> Document<'input> {
    /// Parses `text` with the default [`ParseOptions`].
    ///
    /// # Errors
    ///
    /// A [`DocumentError`] if the text is not well-formed XML, contains a
    /// DTD, or exceeds a default limit.
    ///
    /// ```
    /// # use xpath::Document;
    /// assert!(Document::parse("<a>").is_err());
    /// assert!(Document::parse("<!DOCTYPE a><a/>").is_err());
    /// ```
    pub fn parse(text: &'input str) -> Result<Self, DocumentError> {
        Self::parse_with(text, &ParseOptions::default())
    }

    /// Parses `text` with explicit limits.
    ///
    /// # Errors
    ///
    /// A [`DocumentError`] if the text is not well-formed XML or exceeds a
    /// limit of `options`.
    ///
    /// ```
    /// # use xpath::{Document, ParseOptions};
    /// let mut options = ParseOptions::default();
    /// options.allow_dtd = true;
    /// let doc = Document::parse_with(r#"<!DOCTYPE a [<!ENTITY e "x">]><a>&e;</a>"#, &options)?;
    /// assert_eq!(doc.root_element().text(), Some("x"));
    /// # Ok::<(), xpath::DocumentError>(())
    /// ```
    pub fn parse_with(text: &'input str, options: &ParseOptions) -> Result<Self, DocumentError> {
        if text.len() > options.max_size {
            return Err(DocumentError::TooLarge {
                size: text.len(),
                limit: options.max_size,
            });
        }
        let doc = roxmltree::Document::parse_with_options(
            text,
            ParsingOptions {
                allow_dtd: options.allow_dtd,
                nodes_limit: options.max_nodes,
                entity_resolver: None,
            },
        )?;
        // roxmltree builds the tree without recursion, so the depth can be
        // checked afterwards. Nodes are stored in document order, so a
        // parent's depth is known before its children's.
        let mut depth = vec![0u32; 0];
        for n in doc.descendants() {
            let d = n.parent().map_or(0, |p| depth[p.id().get_usize()] + 1);
            if d > options.max_depth {
                return Err(DocumentError::TooDeep {
                    limit: options.max_depth,
                });
            }
            depth.push(d);
        }
        Ok(Document { doc })
    }

    /// The root node (the parent of the root element).
    ///
    /// ```
    /// # use xpath::Document;
    /// let doc = Document::parse("<a/>")?;
    /// assert!(doc.root().is_root());
    /// # Ok::<(), xpath::DocumentError>(())
    /// ```
    pub fn root(&self) -> Node<'_, 'input> {
        self.doc.root()
    }

    /// The root element.
    ///
    /// ```
    /// # use xpath::Document;
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(doc.root_element().tag_name().name(), "a");
    /// # Ok::<(), xpath::DocumentError>(())
    /// ```
    pub fn root_element(&self) -> Node<'_, 'input> {
        self.doc.root_element()
    }

    /// The underlying roxmltree document.
    ///
    /// ```
    /// # use xpath::Document;
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(doc.as_roxmltree().descendants().count(), 2);
    /// # Ok::<(), xpath::DocumentError>(())
    /// ```
    pub fn as_roxmltree(&self) -> &roxmltree::Document<'input> {
        &self.doc
    }
}

impl<'input> From<roxmltree::Document<'input>> for Document<'input> {
    /// Wraps a document parsed elsewhere (no limit is checked).
    fn from(doc: roxmltree::Document<'input>) -> Self {
        Document { doc }
    }
}
