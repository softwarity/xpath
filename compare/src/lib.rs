//! One interface over xpath and the other XPath crates, for the benchmarks
//! and the comparison: parse a document, compile an expression, evaluate it,
//! and read the result in a form every crate can give.
//!
//! The crates: xpath, sxd-xpath (with sxd-document), libxml (libxml2's
//! bindings), uppsala and xee-xpath (XPath 3.1).

use std::any::Any;
use std::fmt::Write as _;

/// A 633-byte order, a typical message body (the small document of the
/// crate's own benchmarks).
pub fn small_document() -> String {
    r#"<?xml version="1.0"?>
<order id="A-1042" type="express" priority="7" xmlns:x="urn:extra">
  <customer tier="gold"><name>Ada Lovelace</name><country>GB</country></customer>
  <lines>
    <line sku="X-100" qty="2"><price currency="EUR">19.90</price><title>Notebook</title></line>
    <line sku="X-200" qty="1"><price currency="EUR">149.00</price><title>Fountain pen</title></line>
    <line sku="X-300" qty="5"><price currency="EUR">2.50</price><title>Ink cartridge</title></line>
  </lines>
  <total currency="EUR">200.30</total>
  <x:trace hop="3">gateway-eu-1</x:trace>
  <notes>Leave at the reception desk, please.</notes>
</order>"#
        .to_string()
}

/// An 88 KB catalogue of 600 items.
pub fn medium_document() -> String {
    let mut s = String::from("<catalog>");
    for i in 0..600 {
        write!(
            s,
            r#"<item sku="S{i:04}" category="{}"><name>Item number {i}</name><price>{}.{:02}</price><stock>{}</stock><tags><tag>t{}</tag><tag>t{}</tag></tags></item>"#,
            ["books", "music", "garden", "tools"][i % 4],
            i % 250,
            i % 100,
            i % 17,
            i % 7,
            i % 11
        )
        .unwrap();
    }
    s.push_str("</catalog>");
    s
}

/// About 2 MB: 50,000 sibling records.
pub fn large_document() -> String {
    let mut s = String::from("<log>");
    for i in 0..50_000 {
        write!(
            s,
            r#"<entry id="{i}" level="{}"><msg>event {i} on host{}</msg></entry>"#,
            ["info", "warn", "error"][i % 3],
            i % 50
        )
        .unwrap();
    }
    s.push_str("</log>");
    s
}

/// The benchmarked expressions, on the small document.
pub const SMALL: &[&str] = &[
    "/order/@type = 'express'",
    "/order/total > 100",
    "contains(/order/customer/name, 'Ada') and /order/@priority >= 5",
    "//price[@currency = 'EUR'] > 140",
    "count(//line) = 3 and sum(//line/@qty) = 8",
    "/order/lines/line[@qty > 3]/price < 5",
];

/// On the medium document.
pub const MEDIUM: &[&str] = &[
    "string(/catalog/item[last()]/name)",
    "count(//*)",
    "sum(//price)",
    "//item[@sku = 'S0599']",
    "count(/catalog/item[@category = 'garden'][price > 100])",
];

/// On the large document.
pub const LARGE: &[&str] = &[
    "count(//entry[@level = 'error'])",
    "count(/log/entry/following-sibling::entry[1])",
    "/log/entry[1]/@id = /log/entry/@id",
    "boolean(//entry[@level = 'error'][msg = 'event 49997 on host47'])",
];

/// The crates compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Xpath,
    Sxd,
    Libxml,
    Uppsala,
    Xee,
}

/// A result read cheaply, for the benchmarks: the count of a node-set, or
/// the value.
#[derive(Debug, Clone, PartialEq)]
pub enum Light {
    Count(usize),
    Number(f64),
    Boolean(bool),
    Text(String),
}

/// A result in full, to compare the crates: the string-value of each node of
/// a node-set, in the order the crate gives them, or the value.
#[derive(Debug, Clone)]
pub enum Outcome {
    Nodes(Vec<String>),
    Number(f64),
    Boolean(bool),
    Text(String),
    Error(String),
}

impl PartialEq for Outcome {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            // The relative order of attributes and namespace nodes is left
            // to the implementation (XPath 1.0, section 5): compare the
            // string-values as a multiset.
            (Outcome::Nodes(a), Outcome::Nodes(b)) => {
                let (mut a, mut b) = (a.clone(), b.clone());
                a.sort_unstable();
                b.sort_unstable();
                a == b
            }
            (Outcome::Number(a), Outcome::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Outcome::Boolean(a), Outcome::Boolean(b)) => a == b,
            (Outcome::Text(a), Outcome::Text(b)) => a == b,
            (Outcome::Error(_), Outcome::Error(_)) => true,
            _ => false,
        }
    }
}

/// Prefixes the expressions of the corpus use.
pub const NAMESPACES: [(&str, &str); 3] = [("a", "urn:a"), ("b", "urn:b"), ("d", "urn:default")];

/// Runs an evaluation, as many times as the caller wants.
pub type Runner<'r> = &'r mut dyn FnMut() -> Light;

fn err(e: impl std::fmt::Debug) -> String {
    let s = format!("{e:?}");
    s.chars().take(120).collect()
}

impl Engine {
    pub const ALL: [Engine; 5] = [
        Engine::Xpath,
        Engine::Sxd,
        Engine::Libxml,
        Engine::Uppsala,
        Engine::Xee,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Engine::Xpath => "xpath",
            Engine::Sxd => "sxd-xpath",
            Engine::Libxml => "libxml",
            Engine::Uppsala => "uppsala",
            Engine::Xee => "xee-xpath",
        }
    }

    pub fn from_name(name: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|e| e.name() == name)
    }

    /// Compiles `expr` into the crate's compiled form, kept by the caller.
    /// uppsala has none: it caches the parsed expression in its evaluator,
    /// which is what this returns, with the expression evaluated once.
    pub fn compile(self, expr: &str) -> Result<Box<dyn Any>, String> {
        Ok(match self {
            Engine::Xpath => {
                Box::new(xpath::XPath::compile_with(expr, &namespaces()).map_err(err)?)
            }
            Engine::Sxd => Box::new(
                sxd_xpath::Factory::new()
                    .build(expr)
                    .map_err(err)?
                    .ok_or("no expression")?,
            ),
            Engine::Libxml => Box::new(libxml::xpath::Expression::compile(expr).map_err(err)?),
            Engine::Uppsala => {
                let evaluator = uppsala_evaluator(None);
                let mut doc = uppsala::parse("<a/>").map_err(err)?;
                doc.prepare_xpath();
                evaluator.evaluate(&doc, doc.root(), expr).map_err(err)?;
                Box::new(evaluator)
            }
            Engine::Xee => {
                let queries = xee_queries();
                let q = queries.sequence(expr).map_err(err)?;
                Box::new(q)
            }
        })
    }

    /// Parses `text`, compiles `expr`, then hands `f` a runner that
    /// evaluates the expression on the document.
    pub fn with_evaluation(
        self,
        text: &str,
        expr: &str,
        f: &mut dyn FnMut(Runner),
    ) -> Result<(), String> {
        match self {
            Engine::Xpath => {
                let doc = xpath::Document::parse(text).map_err(err)?;
                let xp = xpath::XPath::compile_with(expr, &namespaces()).map_err(err)?;
                xp.evaluate(&doc).map_err(err)?;
                f(&mut || xpath_light(&xp.evaluate(&doc).unwrap()));
            }
            Engine::Sxd => {
                let package = sxd_document::parser::parse(text).map_err(err)?;
                let doc = package.as_document();
                let xp = sxd_xpath::Factory::new()
                    .build(expr)
                    .map_err(err)?
                    .ok_or("no expression")?;
                let ctx = sxd_context();
                xp.evaluate(&ctx, doc.root()).map_err(err)?;
                f(&mut || sxd_light(&xp.evaluate(&ctx, doc.root()).unwrap()));
            }
            Engine::Libxml => {
                let doc = libxml::parser::Parser::default()
                    .parse_string(text)
                    .map_err(err)?;
                let ctx = libxml_context(&doc)?;
                let xp = libxml::xpath::Expression::compile(expr).map_err(err)?;
                ctx.evaluate_compiled(&xp).map_err(err)?;
                f(&mut || libxml_light(&ctx.evaluate_compiled(&xp).unwrap()));
            }
            Engine::Uppsala => {
                let mut doc = uppsala::parse(text).map_err(err)?;
                doc.prepare_xpath();
                let evaluator = uppsala_evaluator(Some(usize::MAX));
                evaluator.evaluate(&doc, doc.root(), expr).map_err(err)?;
                f(&mut || uppsala_light(&evaluator.evaluate(&doc, doc.root(), expr).unwrap()));
            }
            Engine::Xee => {
                let mut documents = xee_xpath::Documents::new();
                let handle = documents.add_string_without_uri(text).map_err(err)?;
                let queries = xee_queries();
                let q = queries.sequence(expr).map_err(err)?;
                use xee_xpath::Query;
                q.execute(&mut documents, handle).map_err(err)?;
                f(&mut || xee_light(&q.execute(&mut documents, handle).unwrap()));
            }
        }
        Ok(())
    }

    /// Compiles `expr`, then hands `f` a runner that parses `text` and
    /// evaluates the expression on it: the cost of a message.
    pub fn with_parse_and_evaluation(
        self,
        text: &str,
        expr: &str,
        f: &mut dyn FnMut(Runner),
    ) -> Result<(), String> {
        match self {
            Engine::Xpath => {
                let xp = xpath::XPath::compile_with(expr, &namespaces()).map_err(err)?;
                f(&mut || {
                    let doc = xpath::Document::parse(text).unwrap();
                    xpath_light(&xp.evaluate(&doc).unwrap())
                });
            }
            Engine::Sxd => {
                let xp = sxd_xpath::Factory::new()
                    .build(expr)
                    .map_err(err)?
                    .ok_or("no expression")?;
                let ctx = sxd_context();
                f(&mut || {
                    let package = sxd_document::parser::parse(text).unwrap();
                    let doc = package.as_document();
                    sxd_light(&xp.evaluate(&ctx, doc.root()).unwrap())
                });
            }
            Engine::Libxml => {
                let xp = libxml::xpath::Expression::compile(expr).map_err(err)?;
                let parser = libxml::parser::Parser::default();
                f(&mut || {
                    let doc = parser.parse_string(text).unwrap();
                    let ctx = libxml_context(&doc).unwrap();
                    libxml_light(&ctx.evaluate_compiled(&xp).unwrap())
                });
            }
            Engine::Uppsala => {
                let evaluator = uppsala_evaluator(Some(usize::MAX));
                f(&mut || {
                    let mut doc = uppsala::parse(text).unwrap();
                    doc.prepare_xpath();
                    uppsala_light(&evaluator.evaluate(&doc, doc.root(), expr).unwrap())
                });
            }
            Engine::Xee => {
                let queries = xee_queries();
                let q = queries.sequence(expr).map_err(err)?;
                use xee_xpath::Query;
                f(&mut || {
                    let mut documents = xee_xpath::Documents::new();
                    let handle = documents.add_string_without_uri(text).unwrap();
                    xee_light(&q.execute(&mut documents, handle).unwrap())
                });
            }
        }
        Ok(())
    }

    /// Parses `text` once, then evaluates each of `exprs` on it, with each
    /// crate's defaults (uppsala's evaluation limit included).
    pub fn outcomes(self, text: &str, exprs: &[&str]) -> Result<Vec<Outcome>, String> {
        let caught = |f: &mut dyn FnMut() -> Outcome| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Outcome::Error("panic".into()))
        };
        Ok(match self {
            Engine::Xpath => {
                let doc = xpath::Document::parse(text).map_err(err)?;
                let ns = namespaces();
                exprs
                    .iter()
                    .map(|e| {
                        caught(&mut || match xpath::XPath::compile_with(e, &ns)
                            .map_err(err)
                            .and_then(|x| x.evaluate(&doc).map_err(err))
                        {
                            Ok(v) => xpath_outcome(&v),
                            Err(e) => Outcome::Error(e),
                        })
                    })
                    .collect()
            }
            Engine::Sxd => {
                let package = sxd_document::parser::parse(text).map_err(err)?;
                let doc = package.as_document();
                let ctx = sxd_context();
                exprs
                    .iter()
                    .map(|e| {
                        caught(&mut || {
                            let xp = match sxd_xpath::Factory::new().build(e) {
                                Ok(Some(xp)) => xp,
                                Ok(None) => return Outcome::Error("no expression".into()),
                                Err(e) => return Outcome::Error(err(e)),
                            };
                            match xp.evaluate(&ctx, doc.root()) {
                                Ok(v) => sxd_outcome(&v),
                                Err(e) => Outcome::Error(err(e)),
                            }
                        })
                    })
                    .collect()
            }
            Engine::Libxml => {
                let doc = libxml::parser::Parser::default()
                    .parse_string(text)
                    .map_err(err)?;
                let ctx = libxml_context(&doc)?;
                exprs
                    .iter()
                    .map(|e| {
                        caught(&mut || match ctx.evaluate_checked(e) {
                            Ok(o) => libxml_outcome(&o),
                            Err(e) => Outcome::Error(err(e)),
                        })
                    })
                    .collect()
            }
            Engine::Uppsala => {
                let mut doc = uppsala::parse(text).map_err(err)?;
                doc.prepare_xpath();
                let evaluator = uppsala_evaluator(None);
                exprs
                    .iter()
                    .map(|e| {
                        caught(&mut || match evaluator.evaluate(&doc, doc.root(), e) {
                            Ok(v) => uppsala_outcome(&doc, &v),
                            Err(e) => Outcome::Error(err(e)),
                        })
                    })
                    .collect()
            }
            Engine::Xee => {
                use xee_xpath::Query;
                let mut documents = xee_xpath::Documents::new();
                let handle = documents.add_string_without_uri(text).map_err(err)?;
                let queries = xee_queries();
                exprs
                    .iter()
                    .map(|e| {
                        caught(&mut || {
                            let q = match queries.sequence(e) {
                                Ok(q) => q,
                                Err(e) => return Outcome::Error(err(e)),
                            };
                            match q.execute(&mut documents, handle) {
                                Ok(s) => xee_outcome(&documents, &s),
                                Err(e) => Outcome::Error(err(e)),
                            }
                        })
                    })
                    .collect()
            }
        })
    }

    /// Parses `text` and evaluates `expr` on it with the crate's defaults:
    /// the outcome, for the hostile cases.
    pub fn run(self, text: &str, expr: &str) -> String {
        match self.outcomes(text, &[expr]) {
            Err(e) => format!("document refused: {e}"),
            Ok(mut v) => match v.pop().unwrap() {
                Outcome::Error(e) => format!("refused: {e}"),
                Outcome::Nodes(n) => format!("{} nodes", n.len()),
                o => format!("{o:?}"),
            },
        }
    }
}

fn namespaces() -> xpath::Namespaces {
    NAMESPACES.into_iter().collect()
}

fn xpath_light(v: &xpath::Value) -> Light {
    match v {
        xpath::Value::Nodes(n) => Light::Count(n.len()),
        xpath::Value::Boolean(b) => Light::Boolean(*b),
        xpath::Value::Number(n) => Light::Number(*n),
        xpath::Value::String(s) => Light::Text(s.clone()),
    }
}

fn xpath_outcome(v: &xpath::Value) -> Outcome {
    match v {
        xpath::Value::Nodes(n) => {
            Outcome::Nodes(n.iter().map(|n| n.string_value().into_owned()).collect())
        }
        xpath::Value::Boolean(b) => Outcome::Boolean(*b),
        xpath::Value::Number(n) => Outcome::Number(*n),
        xpath::Value::String(s) => Outcome::Text(s.clone()),
    }
}

fn sxd_context() -> sxd_xpath::Context<'static> {
    let mut ctx = sxd_xpath::Context::new();
    for (p, u) in NAMESPACES {
        ctx.set_namespace(p, u);
    }
    ctx
}

fn sxd_light(v: &sxd_xpath::Value) -> Light {
    match v {
        sxd_xpath::Value::Nodeset(n) => Light::Count(n.size()),
        sxd_xpath::Value::Boolean(b) => Light::Boolean(*b),
        sxd_xpath::Value::Number(n) => Light::Number(*n),
        sxd_xpath::Value::String(s) => Light::Text(s.clone()),
    }
}

fn sxd_outcome(v: &sxd_xpath::Value) -> Outcome {
    match v {
        sxd_xpath::Value::Nodeset(n) => Outcome::Nodes(
            n.document_order()
                .iter()
                .map(sxd_xpath::nodeset::Node::string_value)
                .collect(),
        ),
        sxd_xpath::Value::Boolean(b) => Outcome::Boolean(*b),
        sxd_xpath::Value::Number(n) => Outcome::Number(*n),
        sxd_xpath::Value::String(s) => Outcome::Text(s.clone()),
    }
}

fn libxml_context(doc: &libxml::tree::Document) -> Result<libxml::xpath::Context, String> {
    let ctx = libxml::xpath::Context::new(doc).map_err(|()| "no context".to_string())?;
    // libxml2 starts with no context node, where a relative path selects
    // nothing: the document node, as xmllint and the other crates.
    // SAFETY: the context and the document are live; a plain field.
    unsafe { (*ctx.as_ptr()).node = doc.doc_ptr().cast() };
    for (p, u) in NAMESPACES {
        ctx.register_namespace(p, u)
            .map_err(|()| "namespace".to_string())?;
    }
    Ok(ctx)
}

/// libxml2's type of an XPath object: node-set 1, boolean 2, number 3,
/// string 4.
fn libxml_type(o: &libxml::xpath::Object) -> (u32, bool, f64) {
    // SAFETY: the object is live while `o` is; these are plain fields.
    unsafe { ((*o.ptr).type_, (*o.ptr).boolval != 0, (*o.ptr).floatval) }
}

fn libxml_light(o: &libxml::xpath::Object) -> Light {
    match libxml_type(o) {
        (1, ..) => Light::Count(o.get_number_of_nodes()),
        (2, b, _) => Light::Boolean(b),
        (3, _, n) => Light::Number(n),
        _ => Light::Text(o.to_string()),
    }
}

fn libxml_outcome(o: &libxml::xpath::Object) -> Outcome {
    match libxml_type(o) {
        (1, ..) => Outcome::Nodes(o.get_nodes_as_str()),
        (2, b, _) => Outcome::Boolean(b),
        (3, _, n) => Outcome::Number(n),
        _ => Outcome::Text(o.to_string()),
    }
}

/// uppsala's evaluator, with its default limit on node visits or another.
fn uppsala_evaluator(max_node_visits: Option<usize>) -> uppsala::XPathEvaluator {
    let mut e = uppsala::XPathEvaluator::new();
    if let Some(n) = max_node_visits {
        e = e.with_max_node_visits(n);
    }
    for (p, u) in NAMESPACES {
        e.add_namespace(p, u);
    }
    e
}

fn uppsala_light(v: &uppsala::xpath::XPathValue) -> Light {
    use uppsala::xpath::XPathValue;
    match v {
        XPathValue::NodeSet(n) => Light::Count(n.len()),
        XPathValue::Boolean(b) => Light::Boolean(*b),
        XPathValue::Number(n) => Light::Number(*n),
        XPathValue::String(s) => Light::Text(s.to_string()),
        #[allow(unreachable_patterns)]
        _ => Light::Text(String::new()),
    }
}

fn uppsala_outcome(doc: &uppsala::Document, v: &uppsala::xpath::XPathValue) -> Outcome {
    use uppsala::xpath::XPathValue;
    match v {
        XPathValue::NodeSet(_) => Outcome::Nodes(
            v.as_node_set()
                .iter()
                .map(|&n| XPathValue::NodeSet(vec![n]).to_string_value(doc))
                .collect(),
        ),
        XPathValue::Boolean(b) => Outcome::Boolean(*b),
        XPathValue::Number(n) => Outcome::Number(*n),
        XPathValue::String(s) => Outcome::Text(s.to_string()),
        #[allow(unreachable_patterns)]
        _ => Outcome::Error("other type".into()),
    }
}

fn xee_queries() -> xee_xpath::Queries<'static> {
    let mut builder = xee_xpath::context::StaticContextBuilder::default();
    builder.namespaces(NAMESPACES);
    xee_xpath::Queries::new(builder)
}

fn xee_light(s: &xee_xpath::Sequence) -> Light {
    let mut items = s.iter();
    match (items.next(), s.len()) {
        (Some(xee_xpath::Item::Atomic(a)), 1) => match atomic_number(&a) {
            Some(n) => Light::Number(n),
            None => match a {
                xee_xpath::Atomic::Boolean(b) => Light::Boolean(b),
                a => Light::Text(a.to_string().unwrap_or_else(|_| format!("{a}"))),
            },
        },
        _ => Light::Count(s.len()),
    }
}

fn atomic_number(a: &xee_xpath::Atomic) -> Option<f64> {
    use xee_xpath::Atomic;
    match a {
        Atomic::Integer(..) | Atomic::Decimal(_) | Atomic::Double(_) | Atomic::Float(_) => {
            f64::try_from(a.clone()).ok()
        }
        _ => None,
    }
}

fn xee_outcome(documents: &xee_xpath::Documents, s: &xee_xpath::Sequence) -> Outcome {
    let items: Vec<xee_xpath::Item> = s.iter().collect();
    if let [xee_xpath::Item::Atomic(a)] = items.as_slice() {
        if let Some(n) = atomic_number(a) {
            return Outcome::Number(n);
        }
        return match a {
            xee_xpath::Atomic::Boolean(b) => Outcome::Boolean(*b),
            _ => Outcome::Text(items[0].string_value(documents.xot()).unwrap_or_default()),
        };
    }
    if items.iter().all(|i| matches!(i, xee_xpath::Item::Node(_))) {
        return Outcome::Nodes(
            items
                .iter()
                .map(|i| i.string_value(documents.xot()).unwrap_or_default())
                .collect(),
        );
    }
    Outcome::Text(format!("a sequence of {} items", items.len()))
}
