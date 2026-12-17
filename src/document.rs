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
/// let options = ParseOptions::default().with_max_size(1024);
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
    /// instructions) in the tree, the root node not counted.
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

impl ParseOptions {
    /// Sets [`max_size`](Self::max_size).
    ///
    /// ```
    /// # use xpath::ParseOptions;
    /// assert_eq!(ParseOptions::default().with_max_size(1024).max_size, 1024);
    /// ```
    #[must_use]
    pub fn with_max_size(mut self, max_size: usize) -> Self {
        self.max_size = max_size;
        self
    }

    /// Sets [`max_depth`](Self::max_depth).
    ///
    /// ```
    /// # use xpath::ParseOptions;
    /// assert_eq!(ParseOptions::default().with_max_depth(32).max_depth, 32);
    /// ```
    #[must_use]
    pub fn with_max_depth(mut self, max_depth: u32) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Sets [`max_nodes`](Self::max_nodes).
    ///
    /// ```
    /// # use xpath::ParseOptions;
    /// assert_eq!(ParseOptions::default().with_max_nodes(500).max_nodes, 500);
    /// ```
    #[must_use]
    pub fn with_max_nodes(mut self, max_nodes: u32) -> Self {
        self.max_nodes = max_nodes;
        self
    }

    /// Sets [`allow_dtd`](Self::allow_dtd).
    ///
    /// ```
    /// # use xpath::ParseOptions;
    /// assert!(ParseOptions::default().with_allow_dtd(true).allow_dtd);
    /// ```
    #[must_use]
    pub fn with_allow_dtd(mut self, allow_dtd: bool) -> Self {
        self.allow_dtd = allow_dtd;
        self
    }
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
/// assert_eq!(Document::parse("<!DOCTYPE a><a/>").unwrap_err(), DocumentError::DtdNotAllowed);
/// match Document::parse("<a>") {
///     Err(DocumentError::Xml(e)) => println!("malformed: {e}"),
///     other => panic!("{other:?}"),
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// The tree has more nodes than [`ParseOptions::max_nodes`].
    TooManyNodes {
        /// The limit that was exceeded.
        limit: u32,
    },
    /// The input has a document type declaration and
    /// [`ParseOptions::allow_dtd`] is false.
    DtdNotAllowed,
    /// The input is not well-formed XML, or refers to an entity that is not
    /// declared (external entities are never loaded).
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
            DocumentError::TooManyNodes { limit } => {
                write!(f, "document has more than the limit of {limit} nodes")
            }
            DocumentError::DtdNotAllowed => {
                f.write_str("document type declarations are not allowed")
            }
            DocumentError::Xml(e) => write!(f, "invalid XML: {e}"),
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

/// The error for a roxmltree failure under `options`.
fn from_roxmltree(e: roxmltree::Error, options: &ParseOptions) -> DocumentError {
    match e {
        roxmltree::Error::NodesLimitReached => DocumentError::TooManyNodes {
            limit: options.max_nodes,
        },
        roxmltree::Error::DtdDetected => DocumentError::DtdNotAllowed,
        e => DocumentError::Xml(e),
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
    /// let options = ParseOptions::default().with_allow_dtd(true);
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
                // roxmltree counts the root node too.
                nodes_limit: options.max_nodes.saturating_add(1),
                entity_resolver: None,
            },
        )
        .map_err(|e| from_roxmltree(e, options))?;
        // roxmltree builds the tree without recursion, so the depth can be
        // checked afterwards. Nodes are stored in document order, so a
        // parent's depth is known before its children's. Only elements count:
        // the root element is at depth 1.
        let mut depth: Vec<u32> = Vec::new();
        for n in doc.descendants() {
            let parent = n
                .parent()
                .map_or(0, |p| depth.get(p.id().get_usize()).copied().unwrap_or(0));
            let d = if n.is_element() { parent + 1 } else { parent };
            if n.is_element() && d > options.max_depth {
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

impl<'input> AsRef<roxmltree::Document<'input>> for Document<'input> {
    fn as_ref(&self) -> &roxmltree::Document<'input> {
        &self.doc
    }
}

impl<'input> From<roxmltree::Document<'input>> for Document<'input> {
    /// Wraps a document parsed elsewhere (no limit is checked).
    fn from(doc: roxmltree::Document<'input>) -> Self {
        Document { doc }
    }
}
