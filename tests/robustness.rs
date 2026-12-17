//! Untrusted expressions and documents: every cost is bounded by the step
//! budget, ordinary documents stay well inside it, and the corner cases of
//! the budget and of the limits are exact.

mod common;
use std::time::{Duration, Instant};

use common::*;
use xpath::{Context, Document, ErrorKind, Limits, Namespaces, Value, Variables, XPath};

/// Evaluates with the default limits, and checks it took less than `max`.
fn timed<'a, 'i>(
    d: &'a Document<'i>,
    expr: &str,
    max: Duration,
) -> Result<Value<'a, 'i>, ErrorKind> {
    let x = compile(expr);
    let start = Instant::now();
    let r = x.evaluate(d).map_err(|e| e.kind());
    assert!(start.elapsed() < max, "{expr} took {:?}", start.elapsed());
    r
}

#[test]
fn translate_is_linear() {
    let n = 200_000;
    let text = format!("<r><a>{}</a><b>{}</b></r>", "a".repeat(n), "b".repeat(n));
    let d = doc(&text);
    // Quadratic, this would take minutes.
    let r = timed(
        &d,
        "string-length(translate(/r/a, /r/b, ''))",
        Duration::from_secs(5),
    );
    assert_eq!(r, Ok(Value::Number(200_000.0)));
    assert_eq!(n_of(&d, "string-length(translate(/r/a, 'a', ''))"), 0.0);
}

#[test]
fn string_amplification_runs_out_of_budget() {
    let text = format!("<r>{}</r>", "x".repeat(1_000_000));
    let d = doc(&text);
    // 300 copies of a 1 MB document would be 300 MB of string.
    let copies = vec!["/"; 300].join(", ");
    let expr = format!("string-length(concat({copies}))");
    assert_eq!(
        timed(&d, &expr, Duration::from_secs(5)),
        Err(ErrorKind::LimitExceeded)
    );
    // A few copies are fine.
    assert_eq!(n_of(&d, "string-length(concat(/, /))"), 2_000_000.0);
}

#[test]
fn string_values_are_charged_by_the_byte() {
    // Every evaluation of string-length(/r) copies 2 MB (two text nodes).
    let half = "a".repeat(1_000_000);
    let text = format!("<r>{half}{}{half}</r>", "<x/>".repeat(10));
    let d = doc(&text);
    // count() needs every node, so the 2 MB copy happens 1,000 times.
    let expr = "count(//x[count(//x[count(//x[string-length(/r) > 0]) > 0]) > 0])";
    assert_eq!(
        timed(&d, expr, Duration::from_secs(5)),
        Err(ErrorKind::LimitExceeded)
    );
    // An existence test stops at the first node and needs only a few copies.
    let exists = "count(//x[//x[//x[//x[string-length(/r) > 0]]]])";
    assert_eq!(
        timed(&d, exists, Duration::from_secs(5)),
        Ok(Value::Number(10.0))
    );
    assert_eq!(n_of(&d, "string-length(/r)"), 2_000_000.0);
}

#[test]
fn node_set_equality_is_bounded() {
    // 250 nested elements: every string-value is the whole 1 MB text.
    let text = format!(
        "{}{}{}",
        "<a>".repeat(250),
        "t".repeat(1_000_000),
        "</a>".repeat(250)
    );
    let d = doc(&text);
    let r = timed(&d, "//* = //nothing | //*", Duration::from_secs(5));
    assert!(matches!(
        r,
        Ok(Value::Boolean(true)) | Err(ErrorKind::LimitExceeded)
    ));
}

#[test]
fn sibling_and_document_axes_stay_linear() {
    let text = format!("<r>{}</r>", "<x/>".repeat(5_000));
    let d = doc(&text);
    let max = Duration::from_secs(5);
    for (expr, expected) in [
        ("count(/r/x/following-sibling::x[1])", 4_999.0),
        ("count(/r/x/preceding-sibling::*[1])", 4_999.0),
        ("count(/r/x[following-sibling::x])", 4_999.0),
        ("count(/r/x[not(preceding-sibling::x)])", 1.0),
        ("count(/r/x/following::x)", 4_999.0),
        ("count(/r/x/preceding::x)", 4_999.0),
        ("count(/r/x/following-sibling::x)", 4_999.0),
        ("count(/r/x/preceding-sibling::x)", 4_999.0),
        ("boolean(/r/x[last()]/preceding::x)", 1.0),
    ] {
        let v = timed(&d, expr, max).unwrap_or_else(|e| panic!("{expr}: {e:?}"));
        let got = match v {
            Value::Number(n) => n,
            Value::Boolean(b) => f64::from(u8::from(b)),
            other => panic!("{expr}: {other:?}"),
        };
        assert_eq!(got, expected, "{expr}");
    }
    assert!(compile("/r/x[following-sibling::x]").matches(&d).unwrap());
}

#[test]
fn merged_axes_match_the_per_node_definition() {
    // The single-walk shortcuts must select what the union of the per-node
    // axes selects; a predicate disables them, so compare both forms.
    let d = doc(
        r#"<r><a id="1"><b id="2"/><c id="3"><d id="4"/></c></a><e id="5"><f id="6"/></e><g id="7"/></r>"#,
    );
    for axis in [
        "following",
        "preceding",
        "following-sibling",
        "preceding-sibling",
    ] {
        for ctx in ["//*", "//*[@id > 2]", "//d | //b", "//@id", "//f | //a/@id"] {
            let merged = sel(&d, &format!("({ctx})/{axis}::node()"));
            let per_node = sel(&d, &format!("({ctx})/{axis}::node()[true()]"));
            assert_eq!(merged, per_node, "{ctx} / {axis}");
        }
    }
}

#[test]
fn descendants_of_nodes_from_two_documents() {
    let a = doc("<a><x/><x/><x/></a>");
    let b = doc("<b><y><x/></y></b>");
    let mut nodes = compile("/a").nodes(&a).unwrap();
    nodes.extend(compile("/b/y").nodes(&b).unwrap());
    let vars = Variables::new().with("v", nodes);
    let ctx = Context::new(&a).with_variables(&vars);
    assert_eq!(compile("count($v//x)").number(ctx).unwrap(), 4.0);
    assert_eq!(compile("count($v/descendant::x)").number(ctx).unwrap(), 4.0);
    assert_eq!(
        compile("count($v/descendant::x[true()])")
            .number(ctx)
            .unwrap(),
        4.0
    );
}

#[test]
fn a_budget_of_n_allows_exactly_n_steps() {
    let d = doc("<r>a</r>");
    for expr in [
        "string(/r)",
        "count(/r)",
        "//r",
        "/r/text() = 'a'",
        "concat(/r, /r)",
    ] {
        let x = compile(expr);
        let needed = (0..1000)
            .find(|&n| {
                x.evaluate(Context::new(&d).with_limits(Limits::default().with_max_steps(n)))
                    .is_ok()
            })
            .unwrap_or_else(|| panic!("{expr} needs more than 1000 steps"));
        let short = Context::new(&d)
            .with_limits(Limits::default().with_max_steps(needed.saturating_sub(1)));
        if needed > 0 {
            assert_eq!(
                x.evaluate(short).unwrap_err().kind(),
                ErrorKind::LimitExceeded,
                "{expr}"
            );
        }
        let more = Context::new(&d).with_limits(Limits::default().with_max_steps(needed + 1));
        assert!(x.evaluate(more).is_ok(), "{expr}");
    }
}

#[test]
fn xml_prefix_cannot_be_rebound() {
    let d = doc(r#"<a xml:lang="en"/>"#);
    let ns = Namespaces::new()
        .with("xml", "urn:evil")
        .with("", "urn:x")
        .with("xmlns", "urn:y");
    assert_eq!(ns.get("xml"), Some(xpath::XML_NAMESPACE));
    assert_eq!(ns.get(""), None);
    assert_eq!(ns.get("xmlns"), None);
    let x = XPath::compile_with("count(/a/@xml:lang)", &ns).unwrap();
    assert_eq!(x.number(&d).unwrap(), 1.0);
    let collected: Namespaces = [("xml", "urn:evil")].into_iter().collect();
    assert_eq!(collected.get("xml"), Some(xpath::XML_NAMESPACE));
}

#[test]
fn axes_from_namespace_nodes() {
    let d = doc(r#"<r xmlns:p="urn:p"><a/><b><c/></b></r>"#);
    assert_eq!(sel(&d, "/r/namespace::p/following::*"), ["a", "b", "c"]);
    assert_eq!(
        sel(&d, "/r/namespace::p/preceding::node()"),
        Vec::<String>::new()
    );
    assert_eq!(sel(&d, "/r/b/namespace::p/preceding::*"), ["a"]);
    assert_eq!(sel(&d, "/r/b/namespace::p/ancestor::*"), ["r", "b"]);
    assert_eq!(
        sel(&d, "/r/namespace::p/following-sibling::node()"),
        Vec::<String>::new()
    );
    assert_eq!(sel(&d, "/r/namespace::p/self::node()"), ["ns:p"]);
}

#[test]
fn the_leftmost_error_is_reported() {
    let e = XPath::compile("1 + ) 'abc").unwrap_err();
    assert_eq!((e.kind(), e.position()), (ErrorKind::Syntax, Some(4)));
    let e = XPath::compile("/a/count(b)").unwrap_err();
    assert_eq!(e.position(), Some(3));
    assert!(e.message().contains("a function call"), "{}", e.message());
    let e = XPath::compile("::a").unwrap_err();
    assert!(e.message().contains("'::'"), "{}", e.message());
}

fn n_of(d: &Document, expr: &str) -> f64 {
    compile(expr)
        .number(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}
