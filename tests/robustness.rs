//! Untrusted expressions and documents: every cost is bounded by the step
//! budget, ordinary documents stay well inside it, and the corner cases of
//! the budget and of the limits are exact.

#![allow(clippy::format_collect)]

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
    // 250 string-values of 1 MB each: 250 MB of strings, over the budget.
    let r = timed(&d, "//* = //nothing | //*", Duration::from_secs(5));
    assert_eq!(r, Err(ErrorKind::LimitExceeded));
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
    // Errors detected on a token come before errors on the tokens after it.
    for (expr, kind, pos) in [
        ("/p:a!", ErrorKind::UnknownPrefix, 1),
        ("$p:x!", ErrorKind::UnknownPrefix, 0),
        ("@p:a b", ErrorKind::UnknownPrefix, 1),
        ("count('a') foo", ErrorKind::Type, 6),
        ("concat('a') x", ErrorKind::ArgumentCount, 0),
    ] {
        let e = XPath::compile(expr).unwrap_err();
        assert_eq!((e.kind(), e.position()), (kind, Some(pos)), "{expr}");
    }
}

#[test]
fn error_messages_quote_input_safely() {
    let long = format!("1 {}", "n".repeat(10_000));
    let e = XPath::compile(&long).unwrap_err();
    assert!(e.message().len() < 200, "{} bytes", e.message().len());
    assert!(e.message().ends_with("…'"), "{}", e.message());
    let e = XPath::compile("1 \u{1b}[31m").unwrap_err();
    assert!(!e.message().contains('\u{1b}'), "{:?}", e.message());
    assert!(e.message().contains("\\u{1b}"), "{:?}", e.message());
}

#[test]
fn unusable_namespace_bindings_are_ignored() {
    let ns = Namespaces::new()
        .with("p", "")
        .with("a:b", "urn:x")
        .with("1x", "urn:x")
        .with("ok", "urn:ok");
    assert_eq!(ns.get("p"), None);
    assert_eq!(ns.get("a:b"), None);
    assert_eq!(ns.get("1x"), None);
    assert_eq!(ns.get("ok"), Some("urn:ok"));
    assert_eq!(
        XPath::compile_with("/p:r", &ns).unwrap_err().kind(),
        ErrorKind::UnknownPrefix
    );
}

fn n_of(d: &Document, expr: &str) -> f64 {
    compile(expr)
        .number(d)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}

#[test]
fn attribute_and_namespace_limits_guard_the_parser() {
    use xpath::{DocumentError, ParseOptions};
    let attrs = |n: usize| {
        format!(
            "<a{}/>",
            (0..n).map(|i| format!(" a{i}=''")).collect::<String>()
        )
    };
    assert!(Document::parse(&attrs(256)).is_ok());
    assert!(matches!(
        Document::parse(&attrs(257)),
        Err(DocumentError::TooManyAttributes {
            limit: 256,
            position: 0,
            ..
        })
    ));
    // '>' and '=' inside values, comments, CDATA, PIs and the DTD do not count.
    let tricky = format!(
        "<!DOCTYPE r [<!ENTITY e 'a=b>c'>]><r x='>=>=' y=\"='\"><!-- {} --><![CDATA[{}]]><?p {}?></r>",
        "a=".repeat(1000),
        "<b c=d>".repeat(1000),
        "x=".repeat(1000)
    );
    let opts = ParseOptions::default()
        .with_allow_dtd(true)
        .with_max_attributes(2);
    assert!(Document::parse_with(&tricky, &opts).is_ok());

    let decls = |n: usize| {
        format!(
            "<a{}/>",
            (0..n)
                .map(|i| format!(" xmlns:p{i}='u'"))
                .collect::<String>()
        )
    };
    let ns = ParseOptions::default().with_max_attributes(10_000);
    assert!(Document::parse_with(&decls(1024), &ns).is_ok());
    assert!(matches!(
        Document::parse_with(&decls(1025), &ns),
        Err(DocumentError::TooManyNamespaces { limit: 1024, .. })
    ));
    // `xmlns` in text and in values is not a declaration.
    assert!(
        Document::parse_with(
            "<a v='xmlns'>xmlns</a>",
            &ParseOptions::default().with_max_namespaces(0)
        )
        .is_ok()
    );
}

#[test]
fn inherited_namespaces_stay_bounded() {
    // Each child declaring one more namespace makes roxmltree copy every
    // binding in scope: quadratic memory without the namespace limit.
    let decl: String = (0..20_000).map(|i| format!(" xmlns:p{i}='u'")).collect();
    let text = format!("<a{decl}>{}</a>", "<b xmlns:q='u'/>".repeat(20_000));
    let start = Instant::now();
    assert!(matches!(
        Document::parse(&text),
        Err(xpath::DocumentError::TooManyNamespaces { .. }
            | xpath::DocumentError::TooManyAttributes { .. })
    ));
    let many_attributes = xpath::ParseOptions::default().with_max_attributes(100_000);
    assert!(matches!(
        Document::parse_with(&text, &many_attributes),
        Err(xpath::DocumentError::TooManyNamespaces { .. })
    ));
    assert!(start.elapsed() < Duration::from_secs(1));
    // Within the default limits, the worst case is quick.
    let decl: String = (0..512).map(|i| format!(" xmlns:p{i}='u'")).collect();
    let text = format!("<a{decl}>{}</a>", "<b xmlns:q='u'/>".repeat(511));
    let opts = xpath::ParseOptions::default().with_max_attributes(1024);
    let start = Instant::now();
    assert!(Document::parse_with(&text, &opts).is_ok());
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn every_part_of_an_expression_is_charged() {
    // A long operator chain in a predicate evaluated for many nodes.
    let text = format!("<r>{}</r>", "<a/>".repeat(100_000));
    let d = doc(&text);
    let chain = vec!["0"; 10_000].join("+");
    let expr = format!("count(//*[{chain} = 1])");
    assert_eq!(
        timed(&d, &expr, Duration::from_secs(5)),
        Err(ErrorKind::LimitExceeded)
    );
    let ands = vec!["true()"; 5_000].join(" and ");
    let expr = format!("count(//*[{ands} and false()])");
    assert_eq!(
        timed(&d, &expr, Duration::from_secs(5)),
        Err(ErrorKind::LimitExceeded)
    );
}

#[test]
fn attribute_and_namespace_scans_are_charged() {
    // lang() looks at every attribute of every ancestor.
    let attrs: String = (0..10_000).map(|i| format!(" a{i}=''")).collect();
    let text = format!("<r{attrs}>{}</r>", "<e/>".repeat(100_000));
    let opts = xpath::ParseOptions::default().with_max_attributes(20_000);
    let d = Document::parse_with(&text, &opts).unwrap();
    // 100,000 elements, each with the root's 10,000 attributes to scan.
    for expr in ["boolean(//*[lang('en')])", "count(//*[lang('en')])"] {
        assert_eq!(
            timed(&d, expr, Duration::from_secs(5)),
            Err(ErrorKind::LimitExceeded)
        );
    }

    // name() looks the prefix up among the bindings in scope.
    let decls: String = (0..1_000).map(|i| format!(" xmlns:p{i}='u{i}'")).collect();
    let text = format!("<r{decls} xmlns:z='uz'>{}</r>", "<z:e/>".repeat(20_000));
    let opts = xpath::ParseOptions::default()
        .with_max_attributes(2_000)
        .with_max_namespaces(2_000);
    let d = Document::parse_with(&text, &opts).unwrap();
    // 20,000 elements x 200 calls x 1,001 bindings to scan.
    let names = vec!["name()"; 200].join(", ");
    let expr = format!("boolean(//*[concat({names}, '') = 'x'])");
    assert_eq!(
        timed(&d, &expr, Duration::from_secs(5)),
        Err(ErrorKind::LimitExceeded)
    );
}

#[test]
fn unions_hold_only_distinct_nodes() {
    let text = format!("<r>{}</r>", "<a/>".repeat(200_000));
    let d = doc(&text);
    let union = ["//node()"; 10].join(" | ");
    // Ten times the same 200,001 nodes: the union holds them once.
    let r = timed(&d, &format!("count({union})"), Duration::from_secs(5));
    assert_eq!(r, Ok(Value::Number(200_001.0)));
    assert_eq!(n_of(&d, "count(//a | //a | //r)"), 200_001.0);
}

#[test]
fn large_expressions_compile_in_linear_time() {
    let n = 64 * 1024;
    let shapes = [
        vec!["1"; n / 2].join("+"),
        vec!["*"; n / 2].join("|"),
        vec!["a"; n / 2].join("/"),
        vec!["a"; n / 3].join("//"),
        format!("a{}", "[1]".repeat(n / 3)),
        format!("concat({})", vec!["'x'"; n / 4].join(",")),
        format!("{}1", "-".repeat(n)),
        "a".repeat(n),
        format!("'{}'", "x".repeat(n)),
    ];
    let text = format!("<r>{}</r>", "<a>x</a>".repeat(1_000));
    let d = doc(&text);
    for e in &shapes {
        let start = Instant::now();
        let x = XPath::compile(e).unwrap_or_else(|err| panic!("{err}"));
        let _ = x.evaluate(&d);
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{} bytes: {:?}",
            e.len(),
            start.elapsed()
        );
    }
}

#[test]
fn step_costs_are_exact() {
    // One step per part of the expression evaluated: computed by hand, so
    // that a budget of N allowing N - 1 or N + 1 steps is caught.
    let d = doc("<r/>");
    let cost = |expr: &str| {
        let x = compile(expr);
        (0..100u64)
            .find(|&n| {
                x.evaluate(Context::new(&d).with_limits(Limits::default().with_max_steps(n)))
                    .is_ok()
            })
            .unwrap_or_else(|| panic!("{expr}"))
    };
    assert_eq!(cost("1"), 1);
    assert_eq!(cost("(((1)))"), 1);
    assert_eq!(cost("true()"), 1);
    assert_eq!(cost("1 + 1"), 3);
    assert_eq!(cost("1 + 2 * 3"), 5);
    assert_eq!(cost("-1"), 2);
    assert_eq!(cost("not(true())"), 2);
}
