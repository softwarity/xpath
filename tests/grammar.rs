//! Grammar, lexical rules, axes and location paths (XPath 1.0 sections 2 and 3).

mod common;
use common::*;
use xpath::{Context, ErrorKind, XPath};

const TREE: &str = r#"<r id="r"><a id="a1" x="1" y="2"><b id="b1">t1</b><!--c1--><b id="b2"><c id="c1"/></b><?p1 data?></a><a id="a2"><b id="b3"/></a></r>"#;

#[test]
fn child_and_descendant_axes() {
    let d = doc(TREE);
    assert_eq!(
        sel(&d, "/r/a[1]/child::node()"),
        ["b#b1", "<!--c1-->", "b#b2", "<?p1?>"]
    );
    assert_eq!(sel(&d, "//b"), ["b#b1", "b#b2", "b#b3"]);
    assert_eq!(sel(&d, "/descendant::b"), ["b#b1", "b#b2", "b#b3"]);
    assert_eq!(sel(&d, "/r/a[1]/descendant::*"), ["b#b1", "b#b2", "c#c1"]);
    assert_eq!(
        sel(&d, "//b[@id='b1']/descendant-or-self::node()"),
        ["b#b1", "'t1'"]
    );
    assert_eq!(n(&d, "count(//node())"), 10.0);
    assert_eq!(n(&d, "count(/descendant-or-self::node())"), 11.0);
    assert_eq!(sel(&d, "/descendant::*[3]"), ["b#b1"]);
    assert_eq!(sel(&d, "/r/*/*"), ["b#b1", "b#b2", "b#b3"]);
    assert_eq!(sel(&d, "//a//c"), ["c#c1"]);
    assert_eq!(sel(&d, "//*//*//*"), ["b#b1", "b#b2", "c#c1", "b#b3"]);
}

#[test]
fn parent_and_ancestor_axes() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "//c/parent::*"), ["b#b2"]);
    assert_eq!(sel(&d, "//c/.."), ["b#b2"]);
    assert_eq!(sel(&d, "//c/ancestor::*"), ["r#r", "a#a1", "b#b2"]);
    assert_eq!(
        sel(&d, "//c/ancestor::node()"),
        ["/", "r#r", "a#a1", "b#b2"]
    );
    assert_eq!(sel(&d, "//c/ancestor::*[1]"), ["b#b2"]);
    assert_eq!(sel(&d, "//c/ancestor::*[last()]"), ["r#r"]);
    assert_eq!(
        sel(&d, "//c/ancestor-or-self::*"),
        ["r#r", "a#a1", "b#b2", "c#c1"]
    );
    assert_eq!(sel(&d, "//c/ancestor-or-self::*[1]"), ["c#c1"]);
    assert_eq!(sel(&d, "/.."), Vec::<String>::new());
    assert_eq!(sel(&d, "//b/.."), ["a#a1", "a#a2"]);
}

#[test]
fn sibling_axes() {
    let d = doc(TREE);
    assert_eq!(
        sel(&d, "//b[@id='b1']/following-sibling::node()"),
        ["<!--c1-->", "b#b2", "<?p1?>"]
    );
    assert_eq!(sel(&d, "//b[@id='b2']/preceding-sibling::*"), ["b#b1"]);
    assert_eq!(
        sel(&d, "//b[@id='b2']/preceding-sibling::node()[1]"),
        ["<!--c1-->"]
    );
    assert_eq!(
        sel(&d, "//b[@id='b2']/preceding-sibling::node()[2]"),
        ["b#b1"]
    );
    assert_eq!(sel(&d, "//b[@id='b1']/following-sibling::*[1]"), ["b#b2"]);
    assert_eq!(sel(&d, "/r/a/following-sibling::a"), ["a#a2"]);
}

#[test]
fn following_and_preceding_axes() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "//c/following::*"), ["a#a2", "b#b3"]);
    assert_eq!(sel(&d, "//c/following::node()"), ["<?p1?>", "a#a2", "b#b3"]);
    assert_eq!(sel(&d, "//c/preceding::*"), ["b#b1"]);
    assert_eq!(
        sel(&d, "//c/preceding::node()"),
        ["b#b1", "'t1'", "<!--c1-->"]
    );
    assert_eq!(sel(&d, "//c/preceding::node()[1]"), ["<!--c1-->"]);
    assert_eq!(sel(&d, "//c/preceding::node()[last()]"), ["b#b1"]);
    assert_eq!(sel(&d, "/r/a[2]/preceding::b"), ["b#b1", "b#b2"]);
    assert_eq!(sel(&d, "/r/following::node()"), Vec::<String>::new());
    // The four axes and self partition the document (section 2.2).
    let total = n(&d, "count(//node()) + 1");
    for ctx in ["//c", "//b[1]", "/r/a[2]", "//comment()"] {
        let parts = format!(
            "count({ctx}/ancestor::node() | {ctx}/descendant::node() | {ctx}/following::node() \
             | {ctx}/preceding::node() | {ctx}/self::node())"
        );
        assert_eq!(n(&d, &parts), total, "{ctx}");
    }
}

#[test]
fn attribute_axis_and_attribute_context() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "/r/a[1]/@*"), ["@id", "@x", "@y"]);
    assert_eq!(sel(&d, "/r/a[1]/attribute::x"), ["@x"]);
    assert_eq!(sel(&d, "/r/a[1]/@x/parent::*"), ["a#a1"]);
    assert_eq!(sel(&d, "/r/a[1]/@x/.."), ["a#a1"]);
    assert_eq!(sel(&d, "/r/a[1]/@x/ancestor::*"), ["r#r", "a#a1"]);
    assert_eq!(
        sel(&d, "/r/a[1]/@x/following::*"),
        ["b#b1", "b#b2", "c#c1", "a#a2", "b#b3"]
    );
    assert_eq!(
        sel(&d, "/r/a[1]/@x/preceding::node()"),
        Vec::<String>::new()
    );
    assert_eq!(sel(&d, "/r/a[1]/@x/self::node()"), ["@x"]);
    assert_eq!(sel(&d, "/r/a[1]/@x/self::*"), Vec::<String>::new());
    assert_eq!(sel(&d, "/r/a[1]/@x/child::node()"), Vec::<String>::new());
    assert_eq!(sel(&d, "/r/a[1]/@x/descendant-or-self::node()"), ["@x"]);
    assert_eq!(
        sel(&d, "/r/a[1]/@x/following-sibling::node()"),
        Vec::<String>::new()
    );
    assert_eq!(
        sel(&d, "/r/a[1]/@x/attribute::node()"),
        Vec::<String>::new()
    );
    assert_eq!(sel(&d, "//@id[. = 'b2']/.."), ["b#b2"]);
    assert_eq!(n(&d, "count(//@*)"), 9.0);
    // The attribute axis has attributes as principal type; child does not.
    assert_eq!(sel(&d, "/r/a[1]/child::x"), Vec::<String>::new());
    assert_eq!(sel(&d, "/r/a[1]/@node()"), ["@id", "@x", "@y"]);
    assert_eq!(sel(&d, "/r/a[1]/@text()"), Vec::<String>::new());
}

#[test]
fn namespace_axis() {
    let d = doc(r#"<r xmlns="urn:d" xmlns:p="urn:p"><a xmlns=""><b xmlns:q="urn:q"/></a></r>"#);
    assert_eq!(sel(&d, "/*/namespace::*"), ["ns:xml", "ns:", "ns:p"]);
    assert_eq!(sel(&d, "/*/*/namespace::*"), ["ns:xml", "ns:p"]);
    assert_eq!(
        sel(&d, "//*[local-name()='b']/namespace::*"),
        ["ns:xml", "ns:q", "ns:p"]
    );
    assert_eq!(sel(&d, "/*/namespace::p"), ["ns:p"]);
    assert_eq!(s(&d, "string(/*/namespace::p)"), "urn:p");
    assert_eq!(s(&d, "name(/*/namespace::p)"), "p");
    assert_eq!(s(&d, "namespace-uri(/*/namespace::p)"), "");
    assert_eq!(sel(&d, "/*/namespace::p/.."), ["r"]);
    // Every element has its own namespace nodes.
    assert_eq!(n(&d, "count(//namespace::xml)"), 3.0);
    // Namespace nodes come before attributes in document order.
    let d = doc(r#"<r xmlns:p="urn:p" a="1"/>"#);
    assert_eq!(sel(&d, "/r/@a | /r/namespace::p"), ["ns:p", "@a"]);
    assert_eq!(
        sel(&d, "/r/self::node()/namespace::node()"),
        ["ns:xml", "ns:p"]
    );
}

#[test]
fn node_type_tests() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "//text()"), ["'t1'"]);
    assert_eq!(sel(&d, "//comment()"), ["<!--c1-->"]);
    assert_eq!(sel(&d, "//processing-instruction()"), ["<?p1?>"]);
    assert_eq!(sel(&d, "//processing-instruction('p1')"), ["<?p1?>"]);
    assert_eq!(
        sel(&d, "//processing-instruction(\"p2\")"),
        Vec::<String>::new()
    );
    assert_eq!(n(&d, "count(/r/a[1]/node())"), 4.0);
    assert_eq!(sel(&d, "/self::node()"), ["/"]);
    assert_eq!(sel(&d, "/"), ["/"]);
    assert_eq!(sel(&d, "/."), ["/"]);
    assert_eq!(sel(&d, "/*"), ["r#r"]);
    assert_eq!(sel(&d, "node ( )"), ["r#r"]);
}

#[test]
fn predicates_and_positions() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "//b[1]"), ["b#b1", "b#b3"]);
    assert_eq!(sel(&d, "(//b)[1]"), ["b#b1"]);
    assert_eq!(sel(&d, "(//b)[last()]"), ["b#b3"]);
    assert_eq!(sel(&d, "//b[2]"), ["b#b2"]);
    assert_eq!(sel(&d, "/r/a[last()]"), ["a#a2"]);
    assert_eq!(sel(&d, "/r/a[position() = last() - 1]"), ["a#a1"]);
    assert_eq!(sel(&d, "//b[@id][2]"), ["b#b2"]);
    assert_eq!(sel(&d, "//b[2][@id]"), ["b#b2"]);
    assert_eq!(sel(&d, "//b[position() > 1]"), ["b#b2"]);
    assert_eq!(sel(&d, "//*[c]"), ["b#b2"]);
    assert_eq!(sel(&d, "//*[1.5]"), Vec::<String>::new());
    assert_eq!(sel(&d, "//*[0]"), Vec::<String>::new());
    assert_eq!(sel(&d, "/r/a[number('2')]"), ["a#a2"]);
    assert_eq!(sel(&d, "/r/a['']"), Vec::<String>::new());
    assert_eq!(sel(&d, "/r/a['x']"), ["a#a1", "a#a2"]);
    assert_eq!(sel(&d, "(//b | //c)[3]"), ["c#c1"]);
    assert_eq!(sel(&d, "(//c/ancestor::*)[1]"), ["r#r"]);
    assert_eq!(sel(&d, "//c/ancestor::*[2]"), ["a#a1"]);
    assert_eq!(sel(&d, "//b[last()][1]"), ["b#b2", "b#b3"]);
    assert_eq!(sel(&d, "/r/a[1]/*[last()]"), ["b#b2"]);
    assert_eq!(sel(&d, "/r/a[b[c]]"), ["a#a1"]);
}

#[test]
fn unions_are_in_document_order_without_duplicates() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "//c | //a"), ["a#a1", "c#c1", "a#a2"]);
    assert_eq!(n(&d, "count(//a | //a | /r/a[1])"), 2.0);
    assert_eq!(
        sel(&d, "//c/ancestor::* | //c"),
        ["r#r", "a#a1", "b#b2", "c#c1"]
    );
    assert_eq!(sel(&d, "(//c | //a)/@id"), ["@id", "@id", "@id"]);
    assert_eq!(
        sel(&d, "//c/preceding::node() | /r/a[2]"),
        ["b#b1", "'t1'", "<!--c1-->", "a#a2"]
    );
}

#[test]
fn filter_expressions() {
    let d = doc(TREE);
    assert_eq!(sel(&d, "(/r/a)[2]/b"), ["b#b3"]);
    assert_eq!(sel(&d, "(/r/a)//b"), ["b#b1", "b#b2", "b#b3"]);
    assert_eq!(sel(&d, "(//b)[@id='b3']/.."), ["a#a2"]);
    assert_eq!(n(&d, "count((//b)[position() < 3])"), 2.0);
}

#[test]
fn operator_names_and_star_disambiguation() {
    let d = doc("<r><div>6</div><mod>4</mod><and>1</and><or>0</or></r>");
    let r = d.root_element();
    let num = |e: &str| compile(e).number(Context::new(r)).unwrap();
    let boolean = |e: &str| compile(e).matches(Context::new(r)).unwrap();
    assert_eq!(num("div div mod"), 1.5);
    assert_eq!(num("div mod mod"), 2.0);
    assert_eq!(num("* * *"), 36.0);
    assert_eq!(num("count(*)"), 4.0);
    assert!(boolean("and and or"));
    assert!(boolean("or or and"));
    assert_eq!(num("count(div | mod)"), 2.0);
    assert_eq!(num("2*3"), 6.0);
    assert_eq!(num("2* 3"), 6.0);
}

#[test]
fn hyphens_belong_to_names() {
    let d = doc("<r><a-1>5</a-1><a>7</a></r>");
    assert_eq!(n(&d, "/r/a-1"), 5.0);
    assert_eq!(n(&d, "/r/a -1"), 6.0);
    assert_eq!(n(&d, "/r/a - 1"), 6.0);
    assert_eq!(n(&d, "1-1"), 0.0);
}

#[test]
fn arithmetic_and_precedence() {
    let d = doc("<r/>");
    assert_eq!(n(&d, "1 + 2 * 3"), 7.0);
    assert_eq!(n(&d, "(1 + 2) * 3"), 9.0);
    assert_eq!(n(&d, "10 - 4 - 3"), 3.0);
    assert_eq!(n(&d, "8 div 4 div 2"), 1.0);
    assert_eq!(n(&d, "5 mod 2"), 1.0);
    assert_eq!(n(&d, "5 mod -2"), 1.0);
    assert_eq!(n(&d, "-5 mod 2"), -1.0);
    assert_eq!(n(&d, "-5 mod -2"), -1.0);
    assert_eq!(n(&d, "5.5 mod 2"), 1.5);
    assert!(n(&d, "5 mod 0").is_nan());
    assert_eq!(n(&d, "1 div 0"), f64::INFINITY);
    assert_eq!(n(&d, "-1 div 0"), f64::NEG_INFINITY);
    assert!(n(&d, "0 div 0").is_nan());
    assert_eq!(n(&d, "-1"), -1.0);
    assert_eq!(n(&d, "--1"), 1.0);
    assert_eq!(n(&d, "- - '2'"), 2.0);
    assert_eq!(n(&d, "---1"), -1.0);
    assert!(n(&d, "-'x'").is_nan());
    assert_eq!(n(&d, "1 - -1"), 2.0);
    assert_eq!(n(&d, "-(1 + 1)"), -2.0);
    assert_eq!(n(&d, "'3' + true()"), 4.0);
    assert!(b(&d, "true() or false() and false()"));
    assert!(!b(&d, "(true() or false()) and false()"));
    assert!(b(&d, "1 < 2 = 2 < 3"));
    assert!(b(&d, "1 = 1 = 1"));
    assert!(!b(&d, "3 > 2 > 1"));
    assert!(b(&d, "1 < 2 and 2 <= 2 and 3 > 2 and 3 >= 3 and 1 != 2"));
}

#[test]
fn numbers_and_literals() {
    let d = doc("<r/>");
    assert_eq!(n(&d, ".5"), 0.5);
    assert_eq!(n(&d, "5."), 5.0);
    assert_eq!(n(&d, "007"), 7.0);
    assert_eq!(n(&d, "12.250"), 12.25);
    assert_eq!(s(&d, "\"it's\""), "it's");
    assert_eq!(s(&d, "'say \"hi\"'"), "say \"hi\"");
    assert_eq!(s(&d, "''"), "");
    assert_eq!(s(&d, "'日本語'"), "日本語");
}

#[test]
fn whitespace_between_tokens() {
    let d = doc(TREE);
    assert_eq!(
        sel(&d, " / r / a [ 1 ] / child :: b [ @ id = 'b1' ] "),
        ["b#b1"]
    );
    assert_eq!(sel(&d, "\t//b\n[\r2]"), ["b#b2"]);
    assert_eq!(n(&d, "count ( //b )"), 3.0);
}

#[test]
fn syntax_errors_with_positions() {
    use ErrorKind::*;
    assert_eq!(err(""), (Syntax, Some(0)));
    assert_eq!(err("1 +"), (Syntax, Some(3)));
    assert_eq!(err("a["), (Syntax, Some(2)));
    assert_eq!(err("a[1"), (Syntax, Some(3)));
    assert_eq!(err("'abc"), (Syntax, Some(0)));
    assert_eq!(err("@"), (Syntax, Some(1)));
    assert_eq!(err("child::"), (Syntax, Some(7)));
    assert_eq!(err("foo::bar"), (Syntax, Some(0)));
    assert_eq!(err("1e3"), (Syntax, Some(1)));
    assert_eq!(err("$"), (Syntax, Some(1)));
    assert_eq!(err("$ x"), (Syntax, Some(1)));
    assert_eq!(err("//"), (Syntax, Some(2)));
    assert_eq!(err("a/"), (Syntax, Some(2)));
    assert_eq!(err(".[1]"), (Syntax, Some(1)));
    assert_eq!(err("..[1]"), (Syntax, Some(2)));
    assert_eq!(err("!"), (Syntax, Some(0)));
    assert_eq!(err("1 2"), (Syntax, Some(2)));
    assert_eq!(err(")"), (Syntax, Some(0)));
    assert_eq!(err("a b"), (Syntax, Some(2)));
    assert_eq!(err("p : x"), (Syntax, Some(2)));
    assert_eq!(err("p:"), (Syntax, Some(2)));
    assert_eq!(err(". ."), (Syntax, Some(2)));
    assert_eq!(err("processing-instruction(p1)"), (Syntax, Some(23)));
    assert_eq!(err("text(1)"), (Syntax, Some(5)));
    assert_eq!(err("a | "), (Syntax, Some(4)));
    assert_eq!(err("count(1,)"), (Syntax, Some(8)));
    assert_eq!(err("1 = = 1"), (Syntax, Some(4)));
    assert_eq!(err("#"), (Syntax, Some(0)));
    assert_eq!(err("é#"), (Syntax, Some(2)));
}

#[test]
fn semantic_errors_with_positions() {
    use ErrorKind::*;
    assert_eq!(err("foo()"), (UnknownFunction, Some(0)));
    assert_eq!(err("1 + p:f(1)"), (UnknownFunction, Some(4)));
    assert_eq!(err("count()"), (ArgumentCount, Some(0)));
    assert_eq!(err("concat('a')"), (ArgumentCount, Some(0)));
    assert_eq!(err("true(1)"), (ArgumentCount, Some(0)));
    assert_eq!(err("substring('a', 1, 2, 3)"), (ArgumentCount, Some(0)));
    assert_eq!(err("p:a"), (UnknownPrefix, Some(0)));
    assert_eq!(err("//a/@p:b"), (UnknownPrefix, Some(5)));
    assert_eq!(err("$p:v"), (UnknownPrefix, Some(0)));
    assert_eq!(err("a | 1"), (Type, Some(4)));
    assert_eq!(err("'a' | a"), (Type, Some(0)));
    assert_eq!(err("count(1)"), (Type, Some(6)));
    assert_eq!(err("sum('a')"), (Type, Some(4)));
    assert_eq!(err("name(1)"), (Type, Some(5)));
    assert_eq!(err("(1)[1]"), (Type, Some(0)));
    assert_eq!(err("'a'/b"), (Type, Some(0)));
    assert_eq!(err("count(a) // b"), (Type, Some(0)));
    let deep = format!("{}1{}", "(".repeat(70), ")".repeat(70));
    assert_eq!(err(&deep).0, TooDeep);
    let ok = format!("{}1{}", "(".repeat(60), ")".repeat(60));
    assert!(XPath::compile(&ok).is_ok());
    let preds = format!("a{}", "[b".repeat(70));
    assert_eq!(err(&preds).0, TooDeep);
}

#[test]
fn long_flat_expressions_are_fine() {
    // Operator chains are flat, so their length is not limited by nesting.
    let d = doc("<r/>");
    let sum = vec!["1"; 20_000].join(" + ");
    assert_eq!(n(&d, &sum), 20_000.0);
    let neg = format!("{}1", "-".repeat(10_001));
    assert_eq!(n(&d, &neg), -1.0);
    let path = vec!["."; 5_000].join("/");
    assert_eq!(sel(&d, &path), ["/"]);
}

#[test]
fn descendant_rewrite_keeps_positional_predicates() {
    // `//x[p]` is evaluated as `descendant::x[p]` only when `p` does not
    // depend on the position; these must keep their per-parent meaning.
    let d = doc("<r><a><b>1</b><b>2</b></a><a><b>3</b></a></r>");
    assert_eq!(sel(&d, "//b[1]"), ["b", "b"]);
    assert_eq!(n(&d, "count(//b[last()])"), 2.0);
    assert_eq!(n(&d, "count(//b[position() = 1])"), 2.0);
    assert_eq!(n(&d, "count(//b[. > 1 and position() = 1])"), 1.0);
    // Positions 1 and 2 under the first a; descendant::b[number(.)] would give 3.
    assert_eq!(
        n(&d, "count(//b[number(.)])"),
        2.0,
        "a number predicate is positional"
    );
    assert_eq!(n(&d, "count(//b[. > 1])"), 2.0);
    assert_eq!(
        n(&d, "count(//b[../b[2]])"),
        2.0,
        "nested predicates have their own context"
    );
    assert_eq!(n(&d, "count(//b[string(.)])"), 3.0);
    assert_eq!(n(&d, "count(/descendant::b[1])"), 1.0);
    // last() is the number of b siblings; descendant::b[...] would give 0.
    assert_eq!(n(&d, "count(//b[count(../b) = last()])"), 3.0);
}
