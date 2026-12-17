use std::collections::HashMap;

use crate::node::XPathNode;

/// The result of an evaluation: one of the four XPath 1.0 types.
///
/// A node-set is a vector in document order, without duplicates.
///
/// ```
/// use xpath::{Document, Value, XPath};
///
/// let doc = Document::parse("<a><b>1</b><b>2</b></a>")?;
/// assert_eq!(XPath::compile("sum(//b)")?.evaluate(&doc)?, Value::Number(3.0));
/// assert_eq!(XPath::compile("count(//b) = 2")?.evaluate(&doc)?, Value::Boolean(true));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a, 'input> {
    /// A node-set, sorted in document order with no duplicates.
    Nodes(Vec<XPathNode<'a, 'input>>),
    /// A string.
    String(String),
    /// An IEEE 754 double.
    Number(f64),
    /// A boolean.
    Boolean(bool),
}

impl<'a, 'input> Value<'a, 'input> {
    /// Conversion by the `boolean()` function: a node-set is true if it is
    /// not empty, a string if it is not empty, a number if it is neither
    /// zero nor NaN.
    ///
    /// ```
    /// # use xpath::Value;
    /// assert!(!Value::Number(f64::NAN).to_boolean());
    /// assert!(Value::String("false".into()).to_boolean());
    /// ```
    pub fn to_boolean(&self) -> bool {
        match self {
            Value::Nodes(n) => !n.is_empty(),
            Value::String(s) => !s.is_empty(),
            Value::Number(n) => number_to_boolean(*n),
            Value::Boolean(b) => *b,
        }
    }

    /// Conversion by the `number()` function.
    ///
    /// ```
    /// # use xpath::Value;
    /// assert_eq!(Value::String(" -1.5 ".into()).to_number(), -1.5);
    /// assert!(Value::String("1e3".into()).to_number().is_nan());
    /// ```
    pub fn to_number(&self) -> f64 {
        match self {
            Value::Nodes(n) => n
                .first()
                .map_or(f64::NAN, |first| string_to_number(&first.string_value())),
            Value::String(s) => string_to_number(s),
            Value::Number(n) => *n,
            Value::Boolean(b) => f64::from(u8::from(*b)),
        }
    }

    /// Conversion by the `string()` function: the string-value of the first
    /// node for a node-set, the XPath 1.0 number formatting for a number.
    ///
    /// ```
    /// # use xpath::Value;
    /// assert_eq!(Value::Number(1e21).to_xpath_string(), "1000000000000000000000");
    /// assert_eq!(Value::Number(-0.0).to_xpath_string(), "0");
    /// assert_eq!(Value::Boolean(true).to_xpath_string(), "true");
    /// ```
    pub fn to_xpath_string(&self) -> String {
        match self {
            Value::Nodes(n) => n
                .first()
                .map(|n| n.string_value().into_owned())
                .unwrap_or_default(),
            Value::String(s) => s.clone(),
            Value::Number(n) => number_to_string(*n),
            Value::Boolean(b) => boolean_to_string(*b).to_string(),
        }
    }

    /// The node-set, if the value is one.
    ///
    /// ```
    /// # use xpath::Value;
    /// assert!(Value::Number(1.0).as_nodes().is_none());
    /// ```
    pub fn as_nodes(&self) -> Option<&[XPathNode<'a, 'input>]> {
        match self {
            Value::Nodes(n) => Some(n),
            _ => None,
        }
    }

    /// The name of the value's type, as XPath 1.0 spells it.
    ///
    /// ```
    /// # use xpath::Value;
    /// assert_eq!(Value::Boolean(false).type_name(), "boolean");
    /// ```
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nodes(_) => "node-set",
            Value::String(_) => "string",
            Value::Number(_) => "number",
            Value::Boolean(_) => "boolean",
        }
    }
}

impl From<f64> for Value<'_, '_> {
    fn from(n: f64) -> Self {
        Value::Number(n)
    }
}

impl From<bool> for Value<'_, '_> {
    fn from(b: bool) -> Self {
        Value::Boolean(b)
    }
}

impl From<String> for Value<'_, '_> {
    fn from(s: String) -> Self {
        Value::String(s)
    }
}

impl From<&str> for Value<'_, '_> {
    fn from(s: &str) -> Self {
        Value::String(s.to_string())
    }
}

impl<'a, 'input> From<Vec<XPathNode<'a, 'input>>> for Value<'a, 'input> {
    /// Sorts the nodes in document order and removes duplicates.
    fn from(mut nodes: Vec<XPathNode<'a, 'input>>) -> Self {
        nodes.sort_unstable();
        nodes.dedup();
        Value::Nodes(nodes)
    }
}

/// Variable bindings for an evaluation (`$name` in the expression).
///
/// Values holding only strings, numbers and booleans have no ties to a
/// document, so one `Variables` can serve any document.
///
/// ```
/// use xpath::{Context, Document, Variables, XPath};
///
/// let mut vars = Variables::new();
/// vars.set("min", 10.0);
/// let xpath = XPath::compile("/order/total > $min")?;
/// let doc = Document::parse("<order><total>12.5</total></order>")?;
/// assert!(xpath.matches(Context::new(&doc).with_variables(&vars))?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Variables<'a, 'input> {
    map: HashMap<String, Value<'a, 'input>>,
}

impl<'a, 'input> Variables<'a, 'input> {
    /// No bindings.
    ///
    /// ```
    /// # use xpath::Variables;
    /// assert!(Variables::new().get("x").is_none());
    /// ```
    pub fn new() -> Self {
        Variables {
            map: HashMap::new(),
        }
    }

    /// Binds the unprefixed variable `$name`.
    ///
    /// ```
    /// # use xpath::{Value, Variables};
    /// let mut vars = Variables::new();
    /// vars.set("x", "abc");
    /// assert_eq!(vars.get("x"), Some(&Value::String("abc".into())));
    /// ```
    pub fn set(&mut self, name: &str, value: impl Into<Value<'a, 'input>>) -> &mut Self {
        self.map.insert(name.to_string(), normalize(value.into()));
        self
    }

    /// Binds the variable whose expanded name is (`namespace_uri`, `local`),
    /// referenced as `$p:local` with `p` bound to `namespace_uri`.
    ///
    /// ```
    /// # use xpath::{Context, Document, Namespaces, Variables, XPath};
    /// let mut vars = Variables::new();
    /// vars.set_ns("urn:v", "x", 2.0);
    /// let xpath = XPath::compile_with("$v:x * 2", &Namespaces::new().with("v", "urn:v"))?;
    /// let doc = Document::parse("<a/>")?;
    /// assert_eq!(xpath.number(Context::new(&doc).with_variables(&vars))?, 4.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_ns(
        &mut self,
        namespace_uri: &str,
        local: &str,
        value: impl Into<Value<'a, 'input>>,
    ) -> &mut Self {
        self.map
            .insert(expanded_name(namespace_uri, local), normalize(value.into()));
        self
    }

    /// Builder form of [`set`](Self::set).
    ///
    /// ```
    /// # use xpath::Variables;
    /// let vars = Variables::new().with("a", 1.0).with("b", "x");
    /// assert!(vars.get("b").is_some());
    /// ```
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<Value<'a, 'input>>) -> Self {
        self.set(name, value);
        self
    }

    /// The value bound to the variable `$name`; a variable in a namespace
    /// is named `{uri}local`.
    ///
    /// ```
    /// # use xpath::Variables;
    /// assert!(Variables::new().get("x").is_none());
    /// ```
    pub fn get(&self, name: &str) -> Option<&Value<'a, 'input>> {
        self.map.get(name)
    }
}

/// The key of a variable in a namespace: Clark notation, `{uri}local`.
pub(crate) fn expanded_name(namespace_uri: &str, local: &str) -> String {
    format!("{{{namespace_uri}}}{local}")
}

fn normalize<'a, 'input>(value: Value<'a, 'input>) -> Value<'a, 'input> {
    match value {
        Value::Nodes(n) => Value::from(n),
        other => other,
    }
}

pub(crate) fn number_to_boolean(n: f64) -> bool {
    n != 0.0 && !n.is_nan()
}

pub(crate) fn boolean_to_string(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

/// `string(number)`, XPath 1.0 section 4.2: no exponent, no trailing `.0`,
/// `-0` as `0`, and the shortest decimal that round-trips.
pub(crate) fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_string()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if n == 0.0 {
        "0".to_string()
    } else {
        // Rust's `Display` for f64 prints the shortest round-trip decimal
        // without an exponent, which is exactly what XPath 1.0 requires.
        format!("{n}")
    }
}

/// `number(string)`: optional whitespace, an optional minus sign, a `Number`
/// token, optional whitespace; anything else is NaN.
pub(crate) fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(crate::lexer::is_xml_space);
    let body = t.strip_prefix('-').unwrap_or(t);
    let mut digits = 0;
    let mut dots = 0;
    for b in body.bytes() {
        match b {
            b'0'..=b'9' => digits += 1,
            b'.' => dots += 1,
            _ => return f64::NAN,
        }
    }
    if digits == 0 || dots > 1 {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}
