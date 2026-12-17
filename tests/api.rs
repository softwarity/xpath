//! Public API: compilation, contexts, variables, namespaces, limits, documents.

mod common;
use common::*;
use xpath::roxmltree;
use xpath::{
    Context, Document, DocumentError, ErrorKind, Limits, Namespaces, NodeType, ParseOptions, Value,
    Variables, XPath, XPathNode,
};

#[test]
fn compiled_expressions_are_shareable() {
    fn assert_traits<T: Send + Sync + Clone + 'static>() {}
    assert_traits::<XPath>();
    assert_traits::<xpath::Error>();
    let x = compile("count(//a)");
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let x = x.clone();
            std::thread::spawn(move || {
                let text = "<r>".to_string() + &"<a/>".repeat(i) + "</r>";
                let d = Document::parse(&text).unwrap();
                x.number(&d).unwrap()
            })
        })
        .collect();
    let counts: Vec<f64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(counts, [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(x.to_string(), "count(//a)");
    assert_eq!(format!("{x:?}"), "XPath(\"count(//a)\")");
    assert_eq!("1+1".parse::<XPath>().unwrap().source(), "1+1");
}

#[test]
fn evaluate_returns_each_type() {
    let d = doc("<r><a>1</a><a>2</a></r>");
    assert!(matches!(compile("//a").evaluate(&d).unwrap(), Value::Nodes(ref v) if v.len() == 2));
    assert_eq!(
        compile("'x'").evaluate(&d).unwrap(),
        Value::String("x".into())
    );
    assert_eq!(
        compile("sum(//a)").evaluate(&d).unwrap(),
        Value::Number(3.0)
    );
    assert_eq!(
        compile("//a = 2").evaluate(&d).unwrap(),
        Value::Boolean(true)
    );
    let v = compile("//a").evaluate(&d).unwrap();
    assert_eq!(v.type_name(), "node-set");
    assert_eq!(v.to_xpath_string(), "1");
    assert_eq!(v.to_number(), 1.0);
    assert!(v.to_boolean());
    assert_eq!(v.as_nodes().unwrap().len(), 2);
    let e = compile("1").nodes(&d).unwrap_err();
    assert_eq!((e.kind(), e.position()), (ErrorKind::Type, Some(0)));
}

#[test]
fn contexts_from_every_node_kind() {
    let text = r#"<r><a x="1"><b>t</b></a></r>"#;
    let d = doc(text);
    let raw = roxmltree::Document::parse(text).unwrap();
    assert_eq!(compile("count(//b)").number(&raw).unwrap(), 1.0);
    assert_eq!(compile("count(//b)").number(raw.root()).unwrap(), 1.0);
    let a = d.root_element().first_child().unwrap();
    assert_eq!(compile("name()").string(a).unwrap(), "a");
    let by_ref: &roxmltree::Node = &a;
    assert_eq!(compile("name()").string(by_ref).unwrap(), "a");
    assert_eq!(compile("string(b)").string(Context::new(a)).unwrap(), "t");
    assert_eq!(
        compile("/r/a/b").string(a).unwrap(),
        "t",
        "absolute paths start at the root"
    );
    // An attribute node as context.
    let x: XPathNode = compile("//@x").nodes(&d).unwrap()[0];
    assert_eq!(compile("name(..)").string(x).unwrap(), "a");
    assert_eq!(compile("string()").string(x).unwrap(), "1");
    assert_eq!(compile("count(following::*)").number(x).unwrap(), 1.0);
    assert_eq!(x.node_type(), NodeType::Attribute);
    assert_eq!(x.attribute().unwrap().value(), "1");
    assert!(x.as_node().is_none());
    assert_eq!(x.parent().unwrap().name(), "a");
}

#[test]
fn variables() {
    let d = doc("<r><a>1</a><a>2</a><b>2</b></r>");
    let mut vars = Variables::new();
    vars.set("n", 2.0)
        .set("s", "2")
        .set("t", true)
        .set("owned", String::from("o"));
    let a = compile("//a").nodes(&d).unwrap();
    vars.set("as", Value::from(vec![a[1], a[0], a[1]]));
    vars.set_ns("urn:v", "n", 10.0);
    let ctx = Context::new(&d).with_variables(&vars);
    assert_eq!(compile("$n * 2").number(ctx).unwrap(), 4.0);
    assert!(compile("//a = $s").matches(ctx).unwrap());
    assert!(compile("$t and $owned = 'o'").matches(ctx).unwrap());
    assert_eq!(
        compile("count($as)").number(ctx).unwrap(),
        2.0,
        "normalized"
    );
    assert_eq!(sel_vars(&d, "$as[2]", &vars), ["a"]);
    assert_eq!(compile("string($as[2])").string(ctx).unwrap(), "2");
    assert_eq!(
        compile("count($as/following-sibling::*)")
            .number(ctx)
            .unwrap(),
        2.0
    );
    assert_eq!(compile("count($as | //b)").number(ctx).unwrap(), 3.0);
    let ns = Namespaces::new().with("v", "urn:v");
    let x = XPath::compile_with("$v:n + $n", &ns).unwrap();
    assert_eq!(x.number(ctx).unwrap(), 12.0);

    // Errors that depend on the bound values carry the reference's position.
    let e = compile("1 + $missing").number(ctx).unwrap_err();
    assert_eq!(
        (e.kind(), e.position()),
        (ErrorKind::UnknownVariable, Some(4))
    );
    let e = compile("1 + $missing").number(&d).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::UnknownVariable);
    for (expr, pos) in [
        ("count($n)", 6),
        ("$n/a", 0),
        ("$n[1]", 0),
        ("//a | $s", 6),
        ("name($t)", 5),
        ("sum($s)", 4),
    ] {
        let e = compile(expr).evaluate(ctx).unwrap_err();
        assert_eq!(
            (e.kind(), e.position()),
            (ErrorKind::Type, Some(pos)),
            "{expr}"
        );
    }
    // Scalars-only bindings work with any document.
    let mut scalars: Variables<'static, 'static> = Variables::new();
    scalars.set("k", 1.0);
    let other = doc("<z/>");
    assert_eq!(
        compile("$k")
            .number(Context::new(&other).with_variables(&scalars))
            .unwrap(),
        1.0
    );
}

fn sel_vars(d: &Document, expr: &str, vars: &Variables) -> Vec<String> {
    compile(expr)
        .nodes(Context::new(d).with_variables(vars))
        .unwrap()
        .iter()
        .map(describe)
        .collect()
}

#[test]
fn namespace_prefixes_come_from_the_caller() {
    let d = doc(
        r#"<o:order xmlns:o="urn:orders" xmlns="urn:default"><item o:sku="A1">x</item><o:note/></o:order>"#,
    );
    let ns: Namespaces = [("ord", "urn:orders"), ("d", "urn:default")]
        .into_iter()
        .collect();
    assert_eq!(sel_ns(&d, "/ord:order/d:item", &ns), ["item"]);
    assert_eq!(sel_ns(&d, "/ord:order/ord:*", &ns), ["o:note"]);
    assert_eq!(sel_ns(&d, "/*/d:*", &ns), ["item"]);
    assert_eq!(sel_ns(&d, "//@ord:sku", &ns), ["@o:sku"]);
    assert_eq!(sel_ns(&d, "//@*", &ns), ["@o:sku"]);
    // Unprefixed names mean the null namespace, never the default one.
    assert_eq!(sel(&d, "/*/item"), Vec::<String>::new());
    assert_eq!(sel(&d, "//*[local-name() = 'item']"), ["item"]);
    let ns = Namespaces::new().with("x", "urn:other");
    assert_eq!(sel_ns(&d, "//x:*", &ns), Vec::<String>::new());
    assert_eq!(sel_ns(&d, "//xml:*", &ns), Vec::<String>::new());
    let d = doc(r#"<r xml:lang="fr"/>"#);
    assert_eq!(sel(&d, "/r/@xml:lang"), ["@xml:lang"]);
}

#[test]
fn step_limit() {
    let text = format!("<r>{}</r>", "<a><b/></a>".repeat(200));
    let d = doc(&text);
    let heavy = compile("count(//*[count(//*) > 0])");
    let small = Context::new(&d).with_limits(Limits::default().with_max_steps(10_000));
    let e = heavy.number(small).unwrap_err();
    assert_eq!((e.kind(), e.position()), (ErrorKind::LimitExceeded, None));
    assert_eq!(heavy.number(&d).unwrap(), 401.0);
    assert_eq!(
        heavy
            .number(Context::new(&d).with_limits(Limits::unlimited()))
            .unwrap(),
        401.0
    );
    // String-values count too.
    let e = compile("string-length(/) > 0")
        .matches(Context::new(&d).with_limits(Limits::default().with_max_steps(50)))
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn document_limits_and_dtd() {
    use roxmltree::Error as XmlError;
    let small = ParseOptions::default().with_max_size(17);
    assert!(Document::parse_with("<a>0123456789</a>", &small).is_ok());
    assert!(matches!(
        Document::parse_with("<a>01234567890</a>", &small),
        Err(DocumentError::TooLarge {
            size: 18,
            limit: 17,
            ..
        })
    ));

    // Depth counts elements only: 256 nested elements pass, with or without
    // text, comments or processing instructions inside the deepest.
    let nest = |n: usize, inner: &str| format!("{}{inner}{}", "<a>".repeat(n), "</a>".repeat(n));
    for inner in ["", "text", "<!--c-->", "<?p?>"] {
        assert!(Document::parse(&nest(256, inner)).is_ok(), "{inner}");
    }
    assert!(matches!(
        Document::parse(&nest(257, "")),
        Err(DocumentError::TooDeep { limit: 256, .. })
    ));
    let deep = ParseOptions::default().with_max_depth(300);
    assert!(Document::parse_with(&nest(300, "x"), &deep).is_ok());

    // The node count excludes the root node.
    let few = ParseOptions::default().with_max_nodes(4);
    assert!(Document::parse_with("<a><b/><c/><d/></a>", &few).is_ok());
    assert!(matches!(
        Document::parse_with("<a><b/><c/><d/><e/></a>", &few),
        Err(DocumentError::TooManyNodes { limit: 4, .. })
    ));
    assert!(Document::parse_with("<a/>", &ParseOptions::default().with_max_nodes(1)).is_ok());

    // DTDs are refused by default.
    let dtd = r#"<!DOCTYPE a [<!ENTITY e "v">]><a>&e;</a>"#;
    assert_eq!(
        Document::parse(dtd).unwrap_err(),
        DocumentError::DtdNotAllowed
    );
    let allow = ParseOptions::default().with_allow_dtd(true);
    let d = Document::parse_with(dtd, &allow).unwrap();
    assert_eq!(compile("string(/a)").string(&d).unwrap(), "v");

    // External entities are never fetched.
    let ext = r#"<!DOCTYPE a [<!ENTITY e SYSTEM "file:///etc/passwd">]><a>&e;</a>"#;
    assert!(matches!(
        Document::parse_with(ext, &allow),
        Err(DocumentError::Xml(XmlError::UnknownEntityReference(..)))
    ));

    // Exponential entity expansion is refused.
    let lol = r#"<!DOCTYPE a [
      <!ENTITY a "aaaaaaaaaa">
      <!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">
      <!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">
      <!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;">
      <!ENTITY e "&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;">
      <!ENTITY f "&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;">
      <!ENTITY g "&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;">
      <!ENTITY h "&g;&g;&g;&g;&g;&g;&g;&g;&g;&g;">
    ]><a>&h;</a>"#;
    assert!(matches!(
        Document::parse_with(lol, &allow),
        Err(DocumentError::Xml(XmlError::EntityReferenceLoop(_)))
    ));

    let err = Document::parse("<a>").unwrap_err();
    assert!(err.to_string().starts_with("invalid XML"));
    assert!(std::error::Error::source(&err).is_some());
    assert_eq!(
        DocumentError::DtdNotAllowed.to_string(),
        "document type declarations are not allowed"
    );

    let wrapped = Document::from(roxmltree::Document::parse("<w/>").unwrap());
    assert_eq!(wrapped.root_element().tag_name().name(), "w");
    assert_eq!(wrapped.as_roxmltree().root_element().tag_name().name(), "w");
    let tree: &roxmltree::Document = wrapped.as_ref();
    assert_eq!(tree.root_element().tag_name().name(), "w");
}

#[test]
#[allow(clippy::items_after_statements)]
fn node_accessors() {
    let d = doc(r#"<p:r xmlns:p="urn:p" a="1"><!--c--><?t v?>text</p:r>"#);
    let all = compile("/ | //node() | //@* | /*/namespace::*")
        .nodes(&d)
        .unwrap();
    let kinds: Vec<_> = all.iter().map(XPathNode::node_type).collect();
    use NodeType::*;
    assert_eq!(
        kinds,
        [
            Root,
            Element,
            Namespace,
            Namespace,
            Attribute,
            Comment,
            ProcessingInstruction,
            Text
        ]
    );
    assert_eq!(
        all[2].namespace(),
        Some((Some("xml"), xpath::XML_NAMESPACE))
    );
    assert_eq!(all[3].namespace(), Some((Some("p"), "urn:p")));
    assert_eq!(all[1].namespace_uri(), "urn:p");
    assert_eq!(all[1].local_name(), "r");
    assert_eq!(all[6].local_name(), "t");
    assert_eq!(all[6].string_value(), "v");
    assert!(all[0].parent().is_none());
    assert_eq!(all[7].parent().unwrap(), all[1]);
    assert!(all.windows(2).all(|w| w[0] < w[1]));
    let set: std::collections::HashSet<_> = all.iter().copied().collect();
    assert_eq!(set.len(), all.len());
    assert_eq!(format!("{:?}", all[4]), "Attribute(a=\"1\")");
}

#[test]
fn error_display() {
    let e = XPath::compile("1 +").unwrap_err();
    assert_eq!(
        e.to_string(),
        "expected an expression, found end of expression at byte 3"
    );
    assert_ne!(e.message(), "");
}

#[test]
fn namespace_undeclaration_is_the_null_namespace() {
    let d = doc(r#"<r xmlns="urn:d"><u xmlns=""><i a="1"/></u></r>"#);
    assert_eq!(sel(&d, "//u/i"), ["i"]);
    assert_eq!(sel(&d, "//i/@a"), ["@a"]);
    assert_eq!(s(&d, "namespace-uri(//u)"), "");
    assert_eq!(s(&d, "name(//u)"), "u");
    assert_eq!(sel(&d, "//u/namespace::*"), ["ns:xml"]);
}

#[test]
fn maximal_nesting_fits_in_a_small_stack() {
    // The deepest expressions the compiler accepts, evaluated on a thread
    // with the 1 MiB stack of a Windows main thread, even in a debug build
    // (they need about 650 KiB there, 130 KiB in release).
    let depth = xpath::MAX_NESTING - 1;
    let exprs = [
        format!("{}1{}", "(".repeat(depth), ")".repeat(depth)),
        format!("{}1{}", "-(".repeat(depth), ")".repeat(depth)),
        format!("//*{}{}", "[*".repeat(depth), "]".repeat(depth)),
        format!("{}'a'{}", "concat('x', ".repeat(depth), ")".repeat(depth)),
        format!("{}//*{}", "(".repeat(depth), ")[1]".repeat(depth)),
        format!(
            "{}1{}",
            "-(1 + 2 * (".repeat(depth / 2),
            "))".repeat(depth / 2)
        ),
        // Two levels per step: a predicate, then a function argument.
        format!(
            "//*{}{}",
            "[not(*".repeat(depth / 2),
            ")]".repeat(depth / 2)
        ),
    ];
    let handle = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let d = Document::parse("<a><b><c/></b></a>").unwrap();
            for e in &exprs {
                let x = XPath::compile(e).unwrap_or_else(|err| panic!("{e}: {err}"));
                x.evaluate(&d).unwrap();
            }
        })
        .unwrap();
    handle.join().unwrap();
}
