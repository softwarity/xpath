//! The data model: conversions and comparisons (XPath 1.0 sections 3.4 and 4).

mod common;
use common::*;

#[test]
fn number_to_string() {
    let d = doc("<r/>");
    for (expr, expected) in [
        ("0", "0"),
        ("-0", "0"),
        ("0 * -1", "0"),
        ("1", "1"),
        ("-1", "-1"),
        ("1.5", "1.5"),
        ("-0.5", "-0.5"),
        ("100", "100"),
        ("0.1 + 0.2", "0.30000000000000004"),
        ("1 div 3", "0.3333333333333333"),
        ("2 div 3", "0.6666666666666666"),
        ("0.0000001", "0.0000001"),
        ("1 div 1024", "0.0009765625"),
        ("10000000 * 10000000 * 10000000", "1000000000000000000000"),
        ("123456789012345678", "123456789012345680"),
        ("1 div 0", "Infinity"),
        ("-1 div 0", "-Infinity"),
        ("0 div 0", "NaN"),
        ("12.0", "12"),
        ("0.5 * 4", "2"),
    ] {
        assert_eq!(s(&d, &format!("string({expr})")), expected, "{expr}");
    }
}

#[test]
fn string_to_number() {
    let d = doc("<r>42</r>");
    for (expr, expected) in [
        ("'12'", 12.0),
        ("'  12 '", 12.0),
        ("' \n\t5\r'", 5.0),
        ("'-12.5'", -12.5),
        ("'1.'", 1.0),
        ("'.5'", 0.5),
        ("'-.5'", -0.5),
        ("'007'", 7.0),
        ("true()", 1.0),
        ("false()", 0.0),
        ("/r", 42.0),
    ] {
        assert_eq!(n(&d, &format!("number({expr})")), expected, "{expr}");
    }
    for expr in [
        "'+1'",
        "'1e2'",
        "''",
        "'.'",
        "'-'",
        "'- 1'",
        "'0x10'",
        "'1 2'",
        "'1..2'",
        "'１'",
        "'Infinity'",
        "'NaN'",
        "'1,5'",
        "/nothing",
        "'--1'",
    ] {
        assert!(n(&d, &format!("number({expr})")).is_nan(), "{expr}");
    }
}

#[test]
fn boolean_conversions() {
    let d = doc("<r><a/></r>");
    for (expr, expected) in [
        ("0", false),
        ("-0", false),
        ("0 div 0", false),
        ("1", true),
        ("-0.001", true),
        ("1 div 0", true),
        ("''", false),
        ("'0'", true),
        ("'false'", true),
        ("//a", true),
        ("//nothing", false),
        ("/r/a/text()", false),
    ] {
        assert_eq!(b(&d, &format!("boolean({expr})")), expected, "{expr}");
    }
    assert_eq!(s(&d, "string(1 = 1)"), "true");
    assert_eq!(s(&d, "string(1 = 2)"), "false");
    assert_eq!(s(&d, "string(//nothing)"), "");
}

#[test]
fn signed_zero_and_nan() {
    let d = doc("<r/>");
    assert!(b(&d, "0 = -0"));
    assert!(!b(&d, "-0 < 0"));
    assert!(!b(&d, "1 div 0 = 1 div -0"));
    assert_eq!(n(&d, "1 div -0"), f64::NEG_INFINITY);
    assert!(!b(&d, "0 div 0 = 0 div 0"));
    assert!(b(&d, "0 div 0 != 0 div 0"));
    assert!(!b(&d, "number('x') < 1"));
    assert!(!b(&d, "number('x') >= 1"));
    assert!(!b(&d, "number('x') = number('x')"));
    assert!(b(&d, "'NaN' = string(0 div 0)"));
}

const SETS: &str = "<r><a>1</a><a>2</a><b>2</b><b>3</b><e/><f>x</f><f>x</f></r>";

#[test]
fn node_set_with_node_set() {
    let d = doc(SETS);
    assert!(b(&d, "/r/a = /r/b"));
    assert!(b(&d, "/r/a != /r/b"));
    assert!(b(&d, "/r/a < /r/b"));
    assert!(!b(&d, "/r/a > /r/b"));
    assert!(b(&d, "/r/a >= /r/b"));
    assert!(b(&d, "/r/b > /r/a"));
    assert!(b(&d, "/r/a <= /r/b"));
    assert!(b(&d, "/r/a != /r/a"));
    assert!(!b(&d, "/r/f != /r/f"));
    assert!(b(&d, "/r/f = /r/f"));
    assert!(!b(&d, "/r/nothing = /r/nothing"));
    assert!(!b(&d, "/r/nothing != /r/nothing"));
    assert!(!b(&d, "/r/a = /r/nothing"));
    assert!(!b(&d, "/r/f < /r/f"), "non-numeric values never compare");
    assert!(!b(&d, "/r/f < /r/a"));
}

#[test]
fn node_set_with_atoms() {
    let d = doc(SETS);
    // Numbers: compared with the number of each string-value.
    assert!(b(&d, "/r/a = 1"));
    assert!(!b(&d, "/r/a = 3"));
    assert!(b(&d, "/r/a != 1"));
    assert!(b(&d, "/r/a = 1.0"));
    assert!(b(&d, "1 < /r/a"));
    assert!(!b(&d, "2 < /r/a"));
    assert!(b(&d, "3 > /r/a"));
    assert!(b(&d, "/r/a > 1.5"));
    // Strings: = and != compare string-values, the others numbers.
    assert!(b(&d, "/r/a = '1'"));
    assert!(!b(&d, "/r/a = '1.0'"));
    assert!(b(&d, "/r/a < '1.5'"));
    assert!(b(&d, "'1.5' > /r/a"));
    assert!(b(&d, "/r/e = ''"));
    assert!(!b(&d, "/r/nothing = ''"));
    assert!(!b(&d, "/r/nothing != ''"));
    assert!(b(&d, "not(/r/nothing = '')"));
    // Booleans: the node-set is converted to a boolean.
    assert!(b(&d, "/r/a = true()"));
    assert!(b(&d, "true() = /r/a"));
    assert!(b(&d, "/r/nothing = false()"));
    assert!(b(&d, "/r/a > false()"));
    assert!(!b(&d, "/r/nothing > false()"));
    assert!(b(&d, "/r/e = true()"));
}

#[test]
fn atoms_with_atoms() {
    let d = doc("<r/>");
    assert!(b(&d, "1 = '1'"));
    assert!(b(&d, "1 = '1.0'"));
    assert!(b(&d, "'1' != '1.0'"));
    assert!(b(&d, "true() = 'x'"));
    assert!(b(&d, "false() = ''"));
    assert!(b(&d, "true() = 2"));
    assert!(b(&d, "false() = 0 div 0"));
    assert!(
        !b(&d, "'abc' < 'abd'"),
        "relational operators compare numbers"
    );
    assert!(!b(&d, "'2' > '10'"));
    assert!(b(&d, "true() > false()"));
    assert!(b(&d, "'' = ''"));
}

#[test]
fn string_values() {
    let d = doc(r#"<r>a<b>b<c>c</c></b><!--x--><?pi v?>d<e at="v"/></r>"#);
    assert_eq!(s(&d, "string(/)"), "abcd");
    assert_eq!(s(&d, "string(/r)"), "abcd");
    assert_eq!(s(&d, "string(/r/b)"), "bc");
    assert_eq!(s(&d, "string(//comment())"), "x");
    assert_eq!(s(&d, "string(//processing-instruction())"), "v");
    assert_eq!(s(&d, "string(//@at)"), "v");
    assert_eq!(s(&d, "string(//e)"), "");
    let d = doc("<r><![CDATA[<x>]]>&amp;&#65;<b/>t</r>");
    assert_eq!(s(&d, "string(/r)"), "<x>&At");
    assert_eq!(
        n(&d, "count(/r/text())"),
        2.0,
        "CDATA is merged with adjacent text"
    );
    assert_eq!(s(&d, "string(/r/text()[1])"), "<x>&A");
}
