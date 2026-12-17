use core::fmt;

/// The category of an [`Error`].
///
/// ```
/// use xpath::{ErrorKind, XPath};
///
/// let kind = |e: &str| XPath::compile(e).unwrap_err().kind();
/// assert_eq!(kind("1 +"), ErrorKind::Syntax);
/// assert_eq!(kind("upper-case('a')"), ErrorKind::UnknownFunction);
/// assert_eq!(kind("concat('a')"), ErrorKind::ArgumentCount);
/// assert_eq!(kind("/p:a"), ErrorKind::UnknownPrefix);
/// assert_eq!(kind("count('a')"), ErrorKind::Type);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The expression does not follow the XPath 1.0 grammar.
    Syntax,
    /// A function that is not part of the XPath 1.0 core library was called.
    UnknownFunction,
    /// A core function was called with the wrong number of arguments.
    ArgumentCount,
    /// A namespace prefix is not declared in the [`Namespaces`](crate::Namespaces) map.
    UnknownPrefix,
    /// The expression nests deeper than [`MAX_NESTING`](crate::MAX_NESTING).
    TooDeep,
    /// A value of the wrong type was used where a node-set is required.
    Type,
    /// A variable was referenced but not supplied at evaluation time.
    UnknownVariable,
    /// Evaluation exceeded the step budget of its [`Limits`](crate::Limits).
    LimitExceeded,
}

/// An error raised while compiling or evaluating an XPath expression.
///
/// Every error caused by the expression text carries the byte offset in that
/// text where the problem was found.
///
/// ```
/// use xpath::{ErrorKind, XPath};
///
/// let err = XPath::compile("1 + ").unwrap_err();
/// assert_eq!(err.kind(), ErrorKind::Syntax);
/// assert_eq!(err.position(), Some(4));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Error {
    kind: ErrorKind,
    position: Option<usize>,
    message: String,
}

/// Text from the expression, as quoted in an error message: escaped (no
/// control or invisible characters reach a log) and cut to 64 characters.
pub(crate) fn quoted(text: &str) -> String {
    const MAX: usize = 64;
    let mut out: String = text
        .chars()
        .take(MAX)
        .flat_map(char::escape_debug)
        .collect();
    if text.chars().nth(MAX).is_some() {
        out.push('…');
    }
    out
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, position: usize, message: impl Into<String>) -> Self {
        Error {
            kind,
            position: Some(position),
            message: message.into(),
        }
    }

    pub(crate) fn limit() -> Self {
        Error {
            kind: ErrorKind::LimitExceeded,
            position: None,
            message: "evaluation step limit exceeded".into(),
        }
    }

    /// The category of the error.
    ///
    /// ```
    /// # use xpath::{ErrorKind, XPath};
    /// assert_eq!(XPath::compile("foo()").unwrap_err().kind(), ErrorKind::UnknownFunction);
    /// ```
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The byte offset in the expression text where the error was found.
    ///
    /// It is `None` only for [`ErrorKind::LimitExceeded`], which is not tied
    /// to a place in the expression.
    ///
    /// ```
    /// # use xpath::XPath;
    /// assert_eq!(XPath::compile("a[").unwrap_err().position(), Some(2));
    /// ```
    pub fn position(&self) -> Option<usize> {
        self.position
    }

    /// A human-readable description of the error, without the position.
    ///
    /// ```
    /// # use xpath::XPath;
    /// let err = XPath::compile("count(1, 2)").unwrap_err();
    /// assert!(err.message().contains("count"));
    /// ```
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.position {
            Some(p) => write!(f, "{} at byte {p}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Error {}
