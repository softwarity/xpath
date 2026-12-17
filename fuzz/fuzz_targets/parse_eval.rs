//! Compiles and evaluates arbitrary input: `expression NUL document`, or an
//! expression alone against a fixed document. The crate must never panic,
//! the step budget and the document limits keep time and memory bounded, and
//! the evaluation methods must agree with each other.

#![no_main]

use libfuzzer_sys::fuzz_target;
use xpath::{Context, Document, Limits, Namespaces, ParseOptions, Value, Variables, XPath};

const DEFAULT_DOC: &str = r#"<?pi data?><r xmlns:a="urn:a" xml:lang="en" id="1"><a:x a:y="2">t<![CDATA[c]]></a:x><!--c--><b n="-1.5"> s <b/></b>tail</r>"#;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (expr, xml) = text.split_once('\0').unwrap_or((text, DEFAULT_DOC));
    // The prefixes of the corpus expressions (tests/corpus/expressions.txt).
    let ns = Namespaces::new()
        .with("a", "urn:a")
        .with("b", "urn:b")
        .with("d", "urn:default");
    let Ok(xpath) = XPath::compile_with(expr, &ns) else {
        return;
    };
    let options = ParseOptions::default()
        .with_max_size(64 * 1024)
        .with_max_nodes(10_000)
        .with_allow_dtd(true);
    let Ok(doc) = Document::parse_with(xml, &options) else {
        return;
    };
    let mut vars = Variables::new();
    vars.set("n", 1.5).set("s", "1").set("t", true);
    if let Ok(Value::Nodes(nodes)) = XPath::compile("//node() | //@*").unwrap().evaluate(&doc) {
        vars.set("nodes", nodes);
    }
    let limits = Limits::default().with_max_steps(200_000);
    let ctx = Context::new(&doc).with_variables(&vars).with_limits(limits);
    let value = xpath.evaluate(ctx);
    if let Ok(v) = &value {
        let _ = (v.to_boolean(), v.to_number(), v.to_xpath_string());
        // With an unlimited budget, the other methods convert the same value.
        let free = ctx.with_limits(Limits::unlimited());
        if let Ok(b) = xpath.matches(free) {
            assert_eq!(b, v.to_boolean(), "matches() and boolean()");
        }
        if let Ok(s) = xpath.string(free) {
            assert_eq!(s, v.to_xpath_string(), "string() and to_xpath_string()");
        }
        if let Ok(n) = xpath.number(free) {
            let expected = v.to_number();
            assert!(
                n == expected || (n.is_nan() && expected.is_nan()),
                "number() and to_number(): {n} {expected}"
            );
        }
        match (xpath.nodes(free), v) {
            (Ok(nodes), Value::Nodes(expected)) => assert_eq!(&nodes, expected, "nodes()"),
            (Ok(_), _) => panic!("nodes() accepted a {}", v.type_name()),
            (Err(_), _) => {}
        }
        if let Value::Nodes(nodes) = v {
            assert!(nodes.windows(2).all(|w| w[0] < w[1]), "document order");
            for n in nodes.iter().take(64) {
                let _ = (
                    n.name(),
                    n.local_name(),
                    n.namespace_uri(),
                    n.string_value(),
                );
                // Every node can serve as a context node.
                let _ = xpath.matches(Context::new(*n).with_limits(limits).with_variables(&vars));
            }
        }
    }
    let _ = xpath.matches(ctx);
    let _ = xpath.string(ctx);
    let _ = xpath.number(ctx);
    let _ = xpath.nodes(ctx);
});
