//! The 27 functions of the core library (XPath 1.0 section 4).

mod common;
use common::*;
use xpath::{Context, XPath};

const DOC: &str = r#"<r id="r"><a id="a1">1</a><a id="a2">2</a><b> x  y
 z </b><?tgt v?></r>"#;

#[test]
fn node_set_functions() {
    let d = doc(DOC);
    assert_eq!(n(&d, "count(//a)"), 2.0);
    assert_eq!(n(&d, "count(//nothing)"), 0.0);
    assert_eq!(n(&d, "count(/r/a[last()]/preceding-sibling::*)"), 1.0);
    assert_eq!(n(&d, "count(//a[position() = last()])"), 1.0);
    assert_eq!(sel(&d, "/r/*[position() = 2]"), ["a#a2"]);
    assert_eq!(n(&d, "last()"), 1.0);
    assert_eq!(n(&d, "position()"), 1.0);
    // Without a DTD no attribute is an ID, so id() never selects anything.
    assert_eq!(n(&d, "count(id('a1'))"), 0.0);
    assert_eq!(n(&d, "count(id(//a/@id))"), 0.0);
    assert_eq!(n(&d, "count(id('a1 a2')/b)"), 0.0);
}

#[test]
fn name_functions() {
    let d = doc(
        r#"<p:r xmlns:p="urn:p" xmlns="urn:d" xmlns:q="urn:p"><e p:at="1" plain="2" xml:lang="en"/><?tgt v?><!--c--></p:r>"#,
    );
    assert_eq!(s(&d, "local-name(/*)"), "r");
    assert_eq!(s(&d, "namespace-uri(/*)"), "urn:p");
    assert_eq!(s(&d, "name(/*)"), "p:r", "the prefix used in the document");
    assert_eq!(s(&d, "name(/*/*)"), "e");
    assert_eq!(s(&d, "namespace-uri(/*/*)"), "urn:d");
    assert_eq!(s(&d, "name(/*/*/@*[1])"), "p:at");
    assert_eq!(s(&d, "local-name(/*/*/@*[1])"), "at");
    assert_eq!(s(&d, "namespace-uri(/*/*/@*[1])"), "urn:p");
    assert_eq!(s(&d, "name(/*/*/@*[2])"), "plain");
    assert_eq!(s(&d, "namespace-uri(/*/*/@*[2])"), "");
    assert_eq!(s(&d, "name(/*/*/@*[3])"), "xml:lang");
    assert_eq!(s(&d, "local-name(//processing-instruction())"), "tgt");
    assert_eq!(s(&d, "name(//processing-instruction())"), "tgt");
    assert_eq!(s(&d, "name(//comment())"), "");
    assert_eq!(s(&d, "local-name()"), "");
    assert_eq!(s(&d, "name(/)"), "");
    assert_eq!(s(&d, "name(//nothing)"), "");
    assert_eq!(s(&d, "local-name(//nothing)"), "");
    assert_eq!(s(&d, "namespace-uri(//nothing)"), "");
    // The first node in document order is used.
    assert_eq!(s(&d, "local-name(//@* | /*)"), "r");
    let e = d.root_element().first_child().unwrap();
    assert_eq!(compile("name()").string(Context::new(e)).unwrap(), "e");
}

#[test]
fn string_functions() {
    let d = doc(DOC);
    assert_eq!(s(&d, "string()"), "12 x  y\n z ");
    assert_eq!(s(&d, "string(//a)"), "1");
    assert_eq!(s(&d, "concat('a', 'b')"), "ab");
    assert_eq!(s(&d, "concat('a', 1, true(), //a)"), "a1true1");
    assert!(b(&d, "starts-with('abc', 'ab')"));
    assert!(b(&d, "starts-with('abc', '')"));
    assert!(!b(&d, "starts-with('abc', 'b')"));
    assert!(b(&d, "contains('abc', 'bc')"));
    assert!(b(&d, "contains('abc', '')"));
    assert!(!b(&d, "contains('', 'a')"));
    assert_eq!(s(&d, "substring-before('1999/04/01', '/')"), "1999");
    assert_eq!(s(&d, "substring-after('1999/04/01', '/')"), "04/01");
    assert_eq!(s(&d, "substring-after('1999/04/01', '19')"), "99/04/01");
    assert_eq!(s(&d, "substring-before('abc', '')"), "");
    assert_eq!(s(&d, "substring-after('abc', '')"), "abc");
    assert_eq!(s(&d, "substring-before('abc', 'x')"), "");
    assert_eq!(s(&d, "substring-after('abc', 'x')"), "");
    assert_eq!(n(&d, "string-length('héllo')"), 5.0);
    assert_eq!(
        n(&d, "string-length('𝄞')"),
        1.0,
        "characters, not UTF-16 units"
    );
    assert_eq!(n(&d, "string-length('')"), 0.0);
    assert_eq!(n(&d, "string-length(//a)"), 1.0);
    let a = d.root_element().first_child().unwrap();
    assert_eq!(
        compile("string-length()").number(Context::new(a)).unwrap(),
        1.0
    );
    assert_eq!(s(&d, "normalize-space('  a  b\n\tc ')"), "a b c");
    assert_eq!(s(&d, "normalize-space(//b)"), "x y z");
    assert_eq!(s(&d, "normalize-space('')"), "");
    assert_eq!(
        s(&d, "normalize-space('\u{a0}a')"),
        "\u{a0}a",
        "only XML whitespace"
    );
    let b_el = d.root_element().children().nth(2).unwrap();
    assert_eq!(
        compile("normalize-space()")
            .string(Context::new(b_el))
            .unwrap(),
        "x y z"
    );
    assert_eq!(s(&d, "translate('bar', 'abc', 'ABC')"), "BAr");
    assert_eq!(s(&d, "translate('--aaa--', 'abc-', 'ABC')"), "AAA");
    assert_eq!(
        s(&d, "translate('aaa', 'aa', 'bc')"),
        "bbb",
        "first occurrence wins"
    );
    assert_eq!(s(&d, "translate('héllo', 'é', 'e')"), "hello");
    assert_eq!(s(&d, "translate('abc', '', 'x')"), "abc");
}

#[test]
fn substring_edge_cases_from_the_recommendation() {
    let d = doc("<r/>");
    for (expr, expected) in [
        ("substring('12345', 2, 3)", "234"),
        ("substring('12345', 2)", "2345"),
        ("substring('12345', 1.5, 2.6)", "234"),
        ("substring('12345', 0, 3)", "12"),
        ("substring('12345', 0 div 0, 3)", ""),
        ("substring('12345', 1, 0 div 0)", ""),
        ("substring('12345', -42, 1 div 0)", "12345"),
        ("substring('12345', -1 div 0, 1 div 0)", ""),
        ("substring('12345', 1 div 0)", ""),
        ("substring('12345', -1 div 0)", "12345"),
        ("substring('12345', 5)", "5"),
        ("substring('12345', 6)", ""),
        ("substring('12345', 2, -1)", ""),
        ("substring('12345', 1.5)", "2345"),
        ("substring('12345', 0.5)", "12345"),
        ("substring('12345', -0.5, 2)", "1"),
        ("substring('héllo', 2, 2)", "él"),
        ("substring('𝄞ab', 2)", "ab"),
        ("substring('', 1, 1)", ""),
    ] {
        assert_eq!(s(&d, expr), expected, "{expr}");
    }
}

#[test]
fn boolean_functions() {
    let d = doc(DOC);
    assert!(b(&d, "boolean(//a)"));
    assert!(!b(&d, "boolean(//nothing)"));
    assert!(b(&d, "not(false())"));
    assert!(!b(&d, "not(//a)"));
    assert!(b(&d, "true()"));
    assert!(!b(&d, "false()"));
}

#[test]
fn lang_function() {
    let d = doc(
        r#"<r xml:lang="en"><a xml:lang="en-US"><b/></a><c xml:lang="EN"/><d xml:lang="de"><t>x</t></d><e xml:lang=""/></r>"#,
    );
    assert_eq!(sel(&d, "//*[lang('en')]"), ["r", "a", "b", "c"]);
    assert_eq!(sel(&d, "//*[lang('EN-us')]"), ["a", "b"]);
    assert_eq!(sel(&d, "//*[lang('de')]"), ["d", "t"]);
    assert_eq!(sel(&d, "//*[lang('en-')]"), Vec::<String>::new());
    assert_eq!(sel(&d, "//*[lang('e')]"), Vec::<String>::new());
    assert_eq!(sel(&d, "//text()[lang('de')]"), ["'x'"]);
    assert_eq!(sel(&d, "//a/@xml:lang[lang('en-us')]"), ["@xml:lang"]);
    assert_eq!(
        sel(&d, "/r/e[lang('en')]"),
        Vec::<String>::new(),
        "xml:lang='' resets"
    );
    assert!(!b(&d, "lang('en')"), "the root node has no language");
}

#[test]
fn number_functions() {
    let d = doc(DOC);
    assert!(n(&d, "number()").is_nan());
    let a = d.root_element().first_child().unwrap();
    assert_eq!(compile("number()").number(Context::new(a)).unwrap(), 1.0);
    assert_eq!(n(&d, "sum(//a)"), 3.0);
    assert_eq!(n(&d, "sum(//nothing)"), 0.0);
    assert!(n(&d, "sum(/r/*)").is_nan());
    assert_eq!(n(&d, "floor(1.5)"), 1.0);
    assert_eq!(n(&d, "floor(-1.5)"), -2.0);
    assert_eq!(n(&d, "floor(0.5)"), 0.0);
    assert_eq!(n(&d, "1 div floor(0.5)"), f64::INFINITY);
    assert_eq!(n(&d, "ceiling(0.5)"), 1.0);
    assert_eq!(n(&d, "floor(-0.5)"), -1.0);
    assert_eq!(n(&d, "floor(0)"), 0.0);
    assert_eq!(n(&d, "ceiling(1.5)"), 2.0);
    assert_eq!(n(&d, "ceiling(-1.5)"), -1.0);
    assert_eq!(n(&d, "1 div ceiling(-0.5)"), f64::NEG_INFINITY);
    assert_eq!(n(&d, "round(2.5)"), 3.0);
    assert_eq!(n(&d, "round(2.4)"), 2.0);
    assert_eq!(n(&d, "round(-2.5)"), -2.0);
    assert_eq!(n(&d, "round(-2.6)"), -3.0);
    assert_eq!(n(&d, "1 div round(-0.5)"), f64::NEG_INFINITY);
    assert_eq!(n(&d, "1 div round(-0)"), f64::NEG_INFINITY);
    assert_eq!(n(&d, "1 div round(0.4)"), f64::INFINITY);
    assert_eq!(n(&d, "round(0.49999999999999994)"), 0.0);
    assert_eq!(n(&d, "round(4503599627370497)"), 4_503_599_627_370_497.0);
    assert!(n(&d, "round(0 div 0)").is_nan());
    assert_eq!(n(&d, "round(1 div 0)"), f64::INFINITY);
    assert_eq!(n(&d, "floor(-1 div 0)"), f64::NEG_INFINITY);
    assert!(n(&d, "floor('x')").is_nan());
    assert_eq!(n(&d, "floor(' 2.7 ')"), 2.0);
}

#[test]
fn functions_compose() {
    let d = doc(DOC);
    assert_eq!(
        s(
            &d,
            "concat(substring-before(normalize-space(//b), ' '), '-', translate(name(/*), 'r', 'R'))"
        ),
        "x-R"
    );
    assert_eq!(n(&d, "sum(//a) div count(//a)"), 1.5);
    assert!(XPath::compile("string(string(string()))").is_ok());
}
