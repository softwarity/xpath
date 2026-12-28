//! Differential tests against libxml2 (`xmllint --shell`), the reference
//! XPath 1.0 implementation.
//!
//! Every expression of `tests/corpus/expressions.txt`, plus expressions
//! generated from each document's vocabulary, is evaluated by this crate and
//! by libxml2 on every document of `tests/corpus`, and the results are
//! compared:
//!
//! - errors: both must refuse the expression;
//! - booleans: compared exactly;
//! - numbers: libxml2 prints 15 significant digits, so values are compared
//!   with that precision (NaN and infinities exactly);
//! - strings: libxml2 evaluates `(E) = 'expected'` itself, so no output
//!   formatting gets in the way;
//! - node-sets: same size, same node types and names in the same order, and
//!   the same document position for (up to) the first and last five nodes.
//!
//! Known libxml2 deviations from the Recommendation are classified, not
//! counted as failures; see `KNOWN_DEVIATIONS` and the summary printed at
//! the end (`cargo test --test differential -- --nocapture`).
//!
//! Environment: `XMLLINT` (path to the binary), `XPATH_DIFF_GENERATED`
//! (generated expressions per document, default 400), `XPATH_DIFF_SEED`,
//! `XPATH_REQUIRE_XMLLINT=1` (fail instead of skipping when xmllint is
//! missing, as CI does).

#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names,
    clippy::match_same_arms,
    clippy::needless_pass_by_value,
    clippy::cast_precision_loss,
    // Rust 1.88 (the MSRV) needs some derefs that newer compilers infer.
    clippy::explicit_auto_deref
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use xpath::{Document, Namespaces, NodeType, Value, XPath, XPathNode};

const PREFIXES: [(&str, &str); 3] = [("a", "urn:a"), ("b", "urn:b"), ("d", "urn:default")];

/// libxml2's interactive shell truncates command arguments at 400 bytes.
const MAX_SHELL_ARG: usize = 380;

/// Documented differences between libxml2 and the Recommendation, where this
/// crate follows the Recommendation. Hand-written expressions that hit one
/// are annotated `#! class` in `expressions.txt`; the others are recognized
/// automatically from their own signature: `number-format` (an exponent, or
/// 15 significant digits, on libxml2's side), `xmlns-undeclaration`,
/// `namespace-node-order` and `libxml2-inconsistent` (libxml2 contradicting
/// its own answers).
const KNOWN_DEVIATIONS: &[(&str, &str)] = &[
    (
        "number-format",
        "string(number): libxml2 prints at most 15 significant digits and uses exponents \
         (1e-07, 1e+10); section 4.2 requires the shortest round-trip decimal without exponent",
    ),
    (
        "number-parsing",
        "libxml2 accepts exponents (1e3) in number literals and in number(string), and \
         reads malformed strings such as '-' as 0; XPath 1.0 numbers have no exponent \
         and number() of anything that is not a Number is NaN (section 4.4)",
    ),
    (
        "following-from-attribute",
        "the following axis of an attribute or namespace node: libxml2 starts after the \
         owner element's subtree; section 5 puts attributes before the owner's children, \
         so those children follow the attribute",
    ),
    (
        "namespace-node-order",
        "libxml2 puts an element's attributes before its namespace nodes, and does not \
         always sort namespace nodes among other nodes; section 5 puts them after their \
         element and before its attributes and children",
    ),
    (
        "xmlns-undeclaration",
        "libxml2 creates a namespace node for xmlns=\"\"; section 5.4 creates namespace \
         nodes for bindings only",
    ),
    (
        "libxml2-inconsistent",
        "libxml2 contradicts itself: its shell listing or a positional probe disagrees \
         with its own count() or with xmllint --xpath on the same expression, and that \
         other answer agrees with ours (the listing of .//. drops the root), the order of \
         a node-set contradicts its own preceding and ancestor axes, or (E)[i] is a node \
         that its own listing of E does not contain",
    ),
];

// ---------------------------------------------------------------------------
// Our side

#[derive(Debug, Clone, PartialEq)]
struct NodeInfo {
    kind: &'static str,
    name: String,
    /// URI of a namespace node, empty otherwise.
    uri: String,
    /// Document position (roxmltree id) of the node, or of the owner element
    /// for attribute and namespace nodes.
    index: u32,
    tree: bool,
}

#[derive(Debug, Clone)]
enum Outcome {
    Error(String),
    Bool(bool),
    Num(f64),
    Str(String),
    Nodes(Vec<NodeInfo>),
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

fn info(n: &XPathNode) -> NodeInfo {
    let (kind, name) = match n.node_type() {
        NodeType::Root => ("root", String::new()),
        // libxml2 lists elements by qualified name, attributes by local name.
        NodeType::Element => ("element", n.name().into_owned()),
        NodeType::Attribute => ("attribute", n.local_name().to_string()),
        NodeType::Namespace => ("namespace", n.local_name().to_string()),
        NodeType::Text => ("text", String::new()),
        NodeType::Comment => ("comment", String::new()),
        NodeType::ProcessingInstruction => ("pi", n.local_name().to_string()),
    };
    let tree = n.as_node().is_some();
    let owner = if tree { *n } else { n.parent().unwrap() };
    let uri = if kind == "namespace" {
        n.string_value().into_owned()
    } else {
        String::new()
    };
    NodeInfo {
        kind,
        name,
        uri,
        index: owner.as_node().unwrap().id().get(),
        tree,
    }
}

fn ours(doc: &Document, expr: &str, ns: &Namespaces) -> Outcome {
    let x = match XPath::compile_with(expr, ns) {
        Ok(x) => x,
        Err(e) => return Outcome::Error(e.to_string()),
    };
    match x.evaluate(doc) {
        Err(e) => Outcome::Error(e.to_string()),
        Ok(Value::Boolean(b)) => Outcome::Bool(b),
        Ok(Value::Number(n)) => Outcome::Num(n),
        Ok(Value::String(s)) => Outcome::Str(s),
        Ok(Value::Nodes(n)) => Outcome::Nodes(n.iter().map(info).collect()),
    }
}

// ---------------------------------------------------------------------------
// libxml2 side

/// An XPath literal for `s`, in a form the shell can take on one line.
fn literal(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else if !s.contains('"') {
        format!("\"{s}\"")
    } else {
        let parts: Vec<String> = s.split('\'').map(|p| format!("'{p}'")).collect();
        format!("concat({}, '')", parts.join(", \"'\", "))
    }
}

/// Queries sent to the shell for one case, and how to read their answers.
#[derive(Debug, Clone)]
enum Query {
    /// `xpath E` (errors, booleans, node-sets).
    Plain,
    /// `xpath count(E)`, libxml2's own count of a node-set.
    Count,
    /// `xpath string(E)` for numbers.
    NumberString,
    /// `xpath (E) = 'lit'`.
    StringEq,
    /// A string the shell cannot carry (too long, or with line breaks):
    /// fetched whole with `xmllint --xpath`.
    Spawn,
    /// Document position of the i-th node (of its owner element if `!tree`).
    Probe { position: usize },
    /// Local name of the i-th node, for attribute and namespace nodes, which
    /// share their owner's document position.
    LocalName { position: usize },
}

/// A node as the shell lists it: kind, local name, and the URI of a
/// namespace node.
type Listed = (String, String, String);

#[derive(Debug, Clone)]
enum Answer {
    Error,
    Bool(bool),
    Num(String),
    Str(String),
    Nodes(Vec<Listed>),
    Other(#[allow(dead_code)] String),
}

fn parse_answer(segment: &str) -> Answer {
    let seg = segment.trim_end();
    if seg.contains("Object is empty") || seg.contains("XPath error") || seg.is_empty() {
        return Answer::Error;
    }
    if let Some(v) = seg.strip_prefix("Object is a Boolean : ") {
        return Answer::Bool(v.trim() == "true");
    }
    if let Some(v) = seg.strip_prefix("Object is a number : ") {
        return Answer::Num(v.trim().to_string());
    }
    // An empty string prints as "Object is a string : " and lost its last
    // space to trim_end.
    if let Some(v) = seg.strip_prefix("Object is a string :") {
        return Answer::Str(v.strip_prefix(' ').unwrap_or(v).to_string());
    }
    if seg.starts_with("Object is a Node Set") {
        let mut nodes = Vec::new();
        for line in seg.lines().skip(2) {
            if !line.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let rest = line.trim_start_matches(|c: char| c.is_ascii_digit()).trim();
            let words: Vec<&str> = rest.split_whitespace().collect();
            let word = |i: usize| words.get(i).copied().unwrap_or("").to_string();
            let href = |w: &str| w.strip_prefix("href=").unwrap_or("").to_string();
            let node = match words.first().copied().unwrap_or("") {
                "/" => ("root".into(), String::new(), String::new()),
                "ELEMENT" => ("element".into(), word(1), String::new()),
                "ATTRIBUTE" => ("attribute".into(), local(&word(1)), String::new()),
                "TEXT" => ("text".into(), String::new(), String::new()),
                "COMMENT" => ("comment".into(), String::new(), String::new()),
                "PI" => ("pi".into(), word(1), String::new()),
                // "default namespace href=URI"
                "default" => ("namespace".into(), String::new(), href(&word(2))),
                // "namespace PREFIX href=URI"
                "namespace" => ("namespace".into(), word(1), href(&word(2))),
                other => (other.to_lowercase(), String::new(), String::new()),
            };
            nodes.push(node);
        }
        return Answer::Nodes(nodes);
    }
    Answer::Other(seg.to_string())
}

fn xmllint() -> Option<PathBuf> {
    let candidate =
        std::env::var_os("XMLLINT").map_or_else(|| PathBuf::from("xmllint"), PathBuf::from);
    Command::new(&candidate)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success() || !o.stderr.is_empty())
        .map(|_| candidate)
}

fn run_shell(xmllint: &Path, doc: &Path, commands: &[String]) -> Vec<String> {
    // Each command is preceded by a sentinel, `xpath 'SEP-i'`, and its answer
    // is what the shell prints between that sentinel's echo and the next one:
    // no answer can shift the others, whatever text it contains.
    let mut script = String::new();
    for (p, u) in PREFIXES {
        writeln!(script, "setns {p}={u}").unwrap();
    }
    for (i, c) in commands.iter().enumerate() {
        assert!(
            c.len() <= MAX_SHELL_ARG,
            "command too long for the xmllint shell ({} bytes): {c}",
            c.len()
        );
        writeln!(script, "xpath 'SEP-{i}'\n{c}").unwrap();
    }
    writeln!(script, "xpath 'SEP-{}'", commands.len()).unwrap();
    let mut child = Command::new(xmllint)
        .arg("--shell")
        .arg(doc)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("run xmllint");
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
    let out = child.wait_with_output().expect("xmllint output");
    writer.join().unwrap().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let mut answers = Vec::with_capacity(commands.len());
    for i in 0..commands.len() {
        let open = format!("Object is a string : SEP-{i}\n");
        let close = format!("Object is a string : SEP-{}\n", i + 1);
        let from = text.find(&open).map(|p| p + open.len());
        let to = text.find(&close);
        let answer = match (from, to) {
            (Some(f), Some(t)) if f <= t => text[f..t].trim_start_matches("/ > "),
            _ => "",
        };
        answers.push(answer.strip_suffix("/ > ").unwrap_or(answer).to_string());
    }
    answers
}

/// Rewrites the prefixed name tests of `expr` (outside literals) into
/// equivalent predicates, since `xmllint --xpath` cannot bind prefixes:
/// `d:x` becomes `*[namespace-uri()='urn:default'][local-name()='x']`, which
/// selects the same nodes at the same positions.
fn unprefix(expr: &str) -> String {
    let mut out = String::new();
    let mut rest = expr;
    while let Some(c) = rest.chars().next() {
        if c == '\'' || c == '"' {
            let end = rest[1..].find(c).map_or(rest.len(), |i| i + 2);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let prev = out.chars().last();
        let starts_name = !prev.is_some_and(|p| p.is_alphanumeric() || "-_.$".contains(p));
        let found = PREFIXES.iter().find(|(p, _)| {
            starts_name
                && rest.starts_with(p)
                && rest[p.len()..].starts_with(':')
                && !rest[p.len()..].starts_with("::")
        });
        if let Some((p, uri)) = found {
            let after = &rest[p.len() + 1..];
            let len = if after.starts_with('*') {
                1
            } else {
                after
                    .find(|ch: char| !(ch.is_alphanumeric() || "-_.".contains(ch)))
                    .unwrap_or(after.len())
            };
            let local = &after[..len];
            write!(out, "*[namespace-uri()='{uri}']").unwrap();
            if local != "*" {
                write!(out, "[local-name()='{local}']").unwrap();
            }
            rest = &after[len..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn xpath_spawn(xmllint: &Path, doc: &Path, expr: &str) -> Option<String> {
    let out = Command::new(xmllint)
        .arg("--xpath")
        .arg(format!("string({})", unprefix(expr)))
        .arg(doc)
        .output()
        .ok()?;
    // On Windows, xmllint writes CRLF line ends.
    let mut s = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    // `--xpath` ends its output with a newline.
    if s.ends_with('\n') {
        s.pop();
    }
    out.status.success().then_some(s)
}

// ---------------------------------------------------------------------------
// Comparison

fn numbers_agree(ours: f64, theirs: &str) -> bool {
    let theirs = theirs.trim();
    let t: f64 = match theirs {
        "NaN" => return ours.is_nan(),
        "Infinity" => return ours == f64::INFINITY,
        "-Infinity" => return ours == f64::NEG_INFINITY,
        _ => match theirs.parse() {
            Ok(t) => t,
            Err(_) => return false,
        },
    };
    if ours == t {
        return true;
    }
    // libxml2 prints 15 significant digits.
    (ours - t).abs() <= 1e-14 * ours.abs().max(t.abs())
}

/// Splits a string into maximal runs of number characters and the rest.
fn tokens(s: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for c in s.chars() {
        let num = c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e');
        match out.last_mut() {
            Some((k, t)) if *k == num => t.push(c),
            _ => out.push((num, c.to_string())),
        }
    }
    out
}

/// Whether two strings differ only in how numbers are written, the way
/// libxml2 writes them: with an exponent, or rounded to 15 significant
/// digits where ours, the shortest round-trip decimal, has more. Any other
/// difference in a number (`100.0` for `100`) is not this deviation.
fn same_modulo_number_format(ours: &str, theirs: &str) -> bool {
    let (a, b) = (tokens(ours), tokens(theirs));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|((ka, ta), (kb, tb))| ka == kb && (ta == tb || (*ka && libxml2_writes(ta, tb))))
}

/// Whether `theirs` is how libxml2 prints the number we print as `ours`.
fn libxml2_writes(ours: &str, theirs: &str) -> bool {
    let (Ok(o), Ok(t)) = (ours.parse::<f64>(), theirs.parse::<f64>()) else {
        return false;
    };
    let significant = ours
        .trim_start_matches(['-', '0', '.'])
        .chars()
        .filter(char::is_ascii_digit)
        .count();
    let rounded_15 = format!("{o:.14e}").parse::<f64>().ok();
    (theirs.contains('e') && numbers_agree(o, theirs))
        || (significant > 15 && rounded_15 == Some(t))
}

#[derive(Default)]
struct Tally {
    cases: usize,
    agree: usize,
    by_type: BTreeMap<&'static str, usize>,
    deviations: BTreeMap<String, Vec<String>>,
    stale_annotations: Vec<String>,
    failures: Vec<String>,
}

/// A documented deviation class, and the documents it applies to (all of
/// them when the list is empty).
type Annotation = (String, Vec<String>);

struct Case {
    expr: String,
    /// A documented deviation class expected on this expression.
    annotation: Option<String>,
    ours: Outcome,
    first: usize,
    queries: Vec<Query>,
}

enum Verdict {
    Agree,
    Deviation(&'static str, String),
    Fail(String),
}

/// Positions probed in a node-set: all of them, up to a cap.
const MAX_PROBES: usize = 300;

fn plan(expr: &str, ours: &Outcome, commands: &mut Vec<String>) -> Vec<Query> {
    let mut q = Vec::new();
    match ours {
        Outcome::Error(_) | Outcome::Bool(_) => {
            commands.push(format!("xpath {expr}"));
            q.push(Query::Plain);
        }
        Outcome::Num(_) => {
            commands.push(format!("xpath string({expr})"));
            q.push(Query::NumberString);
        }
        Outcome::Str(s) => {
            let cmd = format!("xpath ({expr}) = {}", literal(s));
            if cmd.len() > MAX_SHELL_ARG || s.contains(['\n', '\r']) {
                q.push(Query::Spawn);
            } else {
                commands.push(cmd);
                q.push(Query::StringEq);
            }
        }
        Outcome::Nodes(nodes) => {
            commands.push(format!("xpath {expr}"));
            q.push(Query::Plain);
            commands.push(format!("xpath count({expr})"));
            q.push(Query::Count);
            for (i, node) in nodes.iter().enumerate().take(MAX_PROBES) {
                let position = i + 1;
                let tree = node.tree;
                let target = if tree {
                    format!("({expr})[{position}]")
                } else {
                    format!("({expr})[{position}]/..")
                };
                commands.push(format!(
                    "xpath count({target}/preceding::node()) + count({target}/ancestor::node())"
                ));
                q.push(Query::Probe { position });
                if !tree {
                    commands.push(format!("xpath local-name(({expr})[{position}])"));
                    q.push(Query::LocalName { position });
                }
            }
        }
    }
    q
}

/// Node-sets are unordered (XPath 1.0 section 1): libxml2 does not always
/// list them in document order, so listings are compared as multisets.
/// Document order itself is checked by the positional probes `(E)[i]`.
fn canonical(mut list: Vec<Listed>) -> Vec<Listed> {
    list.sort();
    list
}

/// Why libxml2's answer at one position differs from ours, if it is a known
/// deviation; `None` if it is unexplained.
fn explain_probe(
    mine: &[NodeInfo],
    position: usize,
    answer: &Answer,
    expr: &str,
    doc: &Path,
    xmllint: &Path,
    monotonic: &mut Option<bool>,
) -> Option<&'static str> {
    let n = &mine[position - 1];
    let expected = f64::from(n.index);
    let probe_target = if n.tree {
        format!("({expr})[{position}]")
    } else {
        format!("({expr})[{position}]/..")
    };
    let probe =
        format!("count({probe_target}/preceding::node()) + count({probe_target}/ancestor::node())");
    if xpath_spawn(xmllint, doc, &probe)
        .is_some_and(|t| t.trim().parse::<f64>().ok() == Some(expected))
    {
        return Some("libxml2-inconsistent");
    }
    let theirs = match answer {
        Answer::Num(t) => t.trim().parse::<f64>().ok(),
        _ => None,
    };
    // libxml2's `(E)[i]` is a node its own E does not contain: confirmed by
    // libxml2 itself, so that a wrong node of ours is never excused.
    if theirs.is_some_and(|t| !mine.iter().any(|m| f64::from(m.index) == t)) {
        let outside = format!("count(({expr})[{position}] | {expr}) - count({expr})");
        if xpath_spawn(xmllint, doc, &outside).is_some_and(|t| t.trim() != "0") {
            return Some("libxml2-inconsistent");
        }
    }
    // libxml2 put a namespace node of some element where we have another node.
    // (A blind spot: our own namespace-node order is checked by the unit
    // tests, not here.)
    if n.kind == "namespace"
        || mine
            .iter()
            .any(|m| m.kind == "namespace" && Some(f64::from(m.index)) == theirs)
    {
        return Some("namespace-node-order");
    }
    let strict = mine.iter().all(|m| m.tree);
    let ordered = *monotonic.get_or_insert_with(|| {
        libxml2_order_is_monotonic(mine.len().min(MAX_PROBES), strict, expr, doc, xmllint)
    });
    if !ordered {
        return Some("libxml2-inconsistent");
    }
    None
}

/// Whether `xmllint --xpath`, evaluating `expr` on its own, gives our nodes
/// at every position (the document position of each node, or of its owner
/// element and its local name): libxml2 then contradicts its own shell,
/// whose answer alone differs from ours.
fn xpath_agrees(mine: &[NodeInfo], expr: &str, doc: &Path, xmllint: &Path) -> bool {
    let number = |e: &str| xpath_spawn(xmllint, doc, e).and_then(|t| t.trim().parse::<f64>().ok());
    if number(&format!("count({expr})")) != Some(mine.len() as f64) {
        return false;
    }
    mine.iter().enumerate().take(MAX_PROBES).all(|(i, n)| {
        let position = i + 1;
        let target = if n.tree {
            format!("({expr})[{position}]")
        } else {
            format!("({expr})[{position}]/..")
        };
        let probe = format!("count({target}/preceding::node()) + count({target}/ancestor::node())");
        number(&probe) == Some(f64::from(n.index))
            && (n.tree
                || xpath_spawn(xmllint, doc, &format!("local-name(({expr})[{position}])"))
                    .is_some_and(|t| t.trim_end() == n.name))
    })
}

fn compare_nodes(
    mine: &[NodeInfo],
    answers: &[(Query, Answer)],
    expr: &str,
    doc: &Path,
    xmllint: &Path,
) -> Verdict {
    let mut theirs = None;
    let mut count = None;
    for (q, a) in answers {
        match (q, a) {
            (Query::Plain, Answer::Nodes(n)) => theirs = Some(n.clone()),
            (Query::Count, Answer::Num(c)) => count = c.parse::<usize>().ok(),
            (Query::Plain | Query::Count, a) => {
                return Verdict::Fail(format!("libxml2 returns {a:?}"));
            }
            _ => {}
        }
    }
    let Some(theirs) = theirs else {
        return Verdict::Fail("no node listing from libxml2".into());
    };
    let listed: Vec<Listed> = mine
        .iter()
        .map(|n| (n.kind.to_string(), n.name.clone(), n.uri.clone()))
        .collect();
    let (ours_c, theirs_c) = (canonical(listed), canonical(theirs.clone()));
    let mut explained: Option<&'static str> = None;
    if ours_c != theirs_c {
        let without_undeclarations: Vec<Listed> = theirs_c
            .iter()
            .filter(|(k, name, uri)| !(k == "namespace" && name.is_empty() && uri.is_empty()))
            .cloned()
            .collect();
        if without_undeclarations == ours_c {
            // Positions shift around the extra nodes: nothing more to compare.
            return Verdict::Deviation(
                "xmlns-undeclaration",
                format!("{} extra nodes", theirs_c.len() - ours_c.len()),
            );
        }
        if count != Some(mine.len()) || theirs.len() == mine.len() {
            // Its shell lists other nodes; its own --xpath may list ours.
            if xpath_agrees(mine, expr, doc, xmllint) {
                return Verdict::Deviation(
                    "libxml2-inconsistent",
                    "its shell listing differs, its --xpath agrees with ours".into(),
                );
            }
            return Verdict::Fail(format!("ours    {ours_c:?}\n      libxml2 {theirs_c:?}"));
        }
        // The listing disagrees with libxml2's own count(): the probes, which
        // go through count()'s evaluation, still have to agree.
        explained = Some("libxml2-inconsistent");
    }
    if count != Some(mine.len()) {
        return Verdict::Fail(format!(
            "libxml2 count() is {count:?}, we have {}",
            mine.len()
        ));
    }
    let mut unexplained = Vec::new();
    let mut monotonic = None;
    for (q, a) in answers {
        match (q, a) {
            (Query::Probe { position }, a) => {
                let n = &mine[position - 1];
                let agrees = matches!(a, Answer::Num(t) if t.trim().parse::<f64>().ok() == Some(f64::from(n.index)));
                if !agrees {
                    match explain_probe(mine, *position, a, expr, doc, xmllint, &mut monotonic) {
                        Some(class) => explained = explained.or(Some(class)),
                        None => unexplained.push(format!(
                            "{} {position}: our document position {}, libxml2 {a:?}",
                            if n.tree {
                                "node"
                            } else {
                                "owner element of node"
                            },
                            n.index
                        )),
                    }
                }
            }
            (Query::LocalName { position }, a) => {
                let n = &mine[position - 1];
                let theirs = match a {
                    Answer::Str(t) => t.trim_end().to_string(),
                    _ => format!("{a:?}"),
                };
                // Namespace nodes of one element come in an unspecified order:
                // any of that element's prefixes may be at this position.
                let fits = if n.kind == "namespace" {
                    mine.iter()
                        .any(|m| m.kind == "namespace" && m.index == n.index && m.name == theirs)
                } else {
                    theirs == n.name
                };
                // libxml2 puts attributes before namespace nodes, and does not
                // sort namespace nodes among the rest: at this position it may
                // have another attribute or namespace node, which must then
                // be one we selected too, on the element libxml2's own position
                // probe names. Anything else is not explained. (Our order is
                // covered by the unit tests.)
                let theirs_owner = answers.iter().find_map(|(q, a)| match (q, a) {
                    (Query::Probe { position: p }, Answer::Num(t)) if p == position => {
                        t.trim().parse::<f64>().ok()
                    }
                    _ => None,
                });
                let same_owner = mine.iter().any(|m| {
                    !m.tree && Some(f64::from(m.index)) == theirs_owner && m.name == theirs
                }) && mine.iter().any(|m| m.kind == "namespace");
                if !fits && same_owner {
                    explained = explained.or(Some("namespace-node-order"));
                } else if !fits
                    && xpath_spawn(xmllint, doc, &format!("local-name(({expr})[{position}])"))
                        .is_some_and(|t| t.trim_end() == n.name)
                {
                    // Its shell names another node here; its own --xpath names ours.
                    explained = explained.or(Some("libxml2-inconsistent"));
                } else if !fits
                    && n.kind == "namespace"
                    // Elements are listed by qualified name, local-name() is local.
                    && mine
                        .iter()
                        .any(|m| m.name.rsplit(':').next() == Some(theirs.as_str()))
                {
                    // libxml2 did not sort our namespace node among the other
                    // nodes: at its position it has another node we selected.
                    explained = explained.or(Some("namespace-node-order"));
                } else if !fits {
                    unexplained.push(format!(
                        "node {position}: our {} {:?}, libxml2's local-name() {theirs:?}",
                        n.kind, n.name
                    ));
                }
            }
            _ => {}
        }
    }
    match (unexplained.is_empty(), explained) {
        (false, _) => Verdict::Fail(unexplained.join("\n      ")),
        (true, Some(class)) => Verdict::Deviation(class, "positions differ, all explained".into()),
        (true, None) => Verdict::Agree,
    }
}

/// Whether libxml2's own measure of document position, the number of
/// preceding and ancestor nodes, increases along its `(E)[i]`: strictly for
/// tree nodes, not strictly when attributes share their element's measure.
fn libxml2_order_is_monotonic(
    n: usize,
    strict: bool,
    expr: &str,
    doc: &Path,
    xmllint: &Path,
) -> bool {
    if n < 2 {
        return true;
    }
    let probes: Vec<String> = (1..=n)
        .map(|i| {
            format!(
                "count(({expr})[{i}]/preceding::node()) + count(({expr})[{i}]/ancestor::node())"
            )
        })
        .collect();
    let joined = format!("concat({})", probes.join(", ' ', "));
    let Some(out) = xpath_spawn(xmllint, doc, &joined) else {
        return true;
    };
    let values: Vec<f64> = out.split(' ').filter_map(|v| v.parse().ok()).collect();
    values.len() != n
        || values
            .windows(2)
            .all(|w| if strict { w[0] < w[1] } else { w[0] <= w[1] })
}

fn compare_string(s: &str, theirs: Option<String>) -> Verdict {
    match theirs {
        Some(t) if t == s => Verdict::Agree,
        Some(t) if same_modulo_number_format(s, &t) => {
            Verdict::Deviation("number-format", format!("ours {s:?}, libxml2 {t:?}"))
        }
        t => Verdict::Fail(format!("ours {s:?}, libxml2 {t:?}")),
    }
}

/// Whether a difference on an annotated expression has the signature of its
/// documented class, so that an annotation cannot hide another bug.
fn annotation_holds(class: &str, case: &Case, answers: &[(Query, Answer)]) -> bool {
    let first = answers.first().map(|(_, a)| a);
    let count = answers.iter().find_map(|(q, a)| match (q, a) {
        (Query::Count, Answer::Num(c)) => c.parse::<f64>().ok(),
        _ => None,
    });
    let theirs_number = match first {
        Some(Answer::Str(t) | Answer::Num(t)) => t.trim().parse::<f64>().ok(),
        _ => None,
    };
    match (class, &case.ours) {
        // We read NaN where libxml2 reads a number, or refuse an exponent.
        ("number-parsing", Outcome::Num(n)) => {
            n.is_nan() && theirs_number.is_some_and(f64::is_finite)
        }
        ("number-parsing", Outcome::Error(_)) => {
            !matches!(first, Some(Answer::Error)) && case.expr.contains(['e', 'E'])
        }
        // Our following axis from an attribute selects more than libxml2's.
        ("following-from-attribute", Outcome::Num(n)) => theirs_number.is_some_and(|t| *n > t),
        // Or, node by node, libxml2's nodes come later (after the owner's
        // subtree) and there are no more of them.
        ("following-from-attribute", Outcome::Nodes(nodes)) => {
            // Positions past libxml2's own count probe an empty set.
            let theirs_len = count.unwrap_or(0.0);
            let later = answers.iter().all(|(q, a)| match (q, a) {
                (Query::Probe { position }, Answer::Num(t)) if (*position as f64) <= theirs_len => {
                    t.trim()
                        .parse::<f64>()
                        .is_ok_and(|t| t >= f64::from(nodes[position - 1].index))
                }
                _ => true,
            });
            later && count.is_some_and(|c| c <= nodes.len() as f64)
        }
        // A position taken in a set mixing attributes and namespace nodes,
        // which libxml2 orders differently: the same number of nodes, or a
        // different name.
        ("namespace-node-order", Outcome::Nodes(nodes)) => {
            case.expr.contains("namespace::") && count.is_some_and(|c| c == nodes.len() as f64)
        }
        ("namespace-node-order", Outcome::Str(_)) => case.expr.contains("namespace::"),
        // libxml2 counts namespace nodes we do not create.
        ("xmlns-undeclaration", Outcome::Num(n)) => theirs_number.is_some_and(|t| t > *n),
        _ => false,
    }
}

fn judge(case: &Case, answers: Vec<(Query, Answer)>, doc: &Path, xmllint: &Path) -> Verdict {
    let expr = &case.expr;
    let first = answers.first().map(|(_, a)| a.clone());
    match (&case.ours, first) {
        (Outcome::Error(_), Some(Answer::Error)) => Verdict::Agree,
        (Outcome::Error(e), a) => Verdict::Fail(format!("we reject ({e}), libxml2 returns {a:?}")),
        (o, Some(Answer::Error)) => Verdict::Fail(format!("libxml2 rejects, we return {o:?}")),
        (Outcome::Bool(b), Some(Answer::Bool(t))) if *b == t => Verdict::Agree,
        (Outcome::Num(n), Some(Answer::Str(t))) if numbers_agree(*n, &t) => Verdict::Agree,
        (Outcome::Str(_), Some(Answer::Bool(true))) => Verdict::Agree,
        (Outcome::Str(s), Some(Answer::Bool(false))) => {
            compare_string(s, xpath_spawn(xmllint, doc, expr))
        }
        (Outcome::Str(s), None) if matches!(case.queries[..], [Query::Spawn]) => {
            compare_string(s, xpath_spawn(xmllint, doc, expr))
        }
        (Outcome::Nodes(n), Some(_)) => compare_nodes(n, &answers, expr, doc, xmllint),
        (o, a) => Verdict::Fail(format!("ours {o:?}, libxml2 {a:?}")),
    }
}

// ---------------------------------------------------------------------------
// Random numbers for the expression generator

struct Rng(u64);

/// Spreads a seed over 64 bits (and never returns 0, a fixed point of xorshift).
fn splitmix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) | 1
}

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'v, T>(&mut self, v: &'v [T]) -> &'v T {
        &v[self.below(v.len())]
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

// ---------------------------------------------------------------------------
// Expression generator
//
// Random, well-typed expressions over a document's vocabulary. Every function
// takes `attr`: whether the context node may be an attribute or namespace
// node; the `following` axis is not generated from such a context, where
// libxml2 is known to deviate (see `KNOWN_DEVIATIONS`).

struct Gen {
    rng: Rng,
    elements: Vec<String>,
    attributes: Vec<String>,
    strings: Vec<String>,
    /// The namespace axis is not generated on documents with an `xmlns=""`
    /// undeclaration, where libxml2 is known to deviate.
    namespace_axis: bool,
}

/// Strings from which concatenation or translation easily builds what libxml2
/// reads as a number and XPath does not (`-`, `100E`): kept out of the
/// generator's vocabulary, see the `number-parsing` deviation.
fn lenient(s: &str) -> bool {
    s.starts_with(['-', '+', 'e', 'E'])
}

const AXES: [&str; 13] = [
    "ancestor",
    "ancestor-or-self",
    "attribute",
    "child",
    "descendant",
    "descendant-or-self",
    "following",
    "following-sibling",
    "namespace",
    "parent",
    "preceding",
    "preceding-sibling",
    "self",
];
const NUMBERS: [&str; 12] = [
    "0", "1", "2", "3", "5", "0.5", "1.5", "2.25", "10", "100", "-1", "0.1",
];

impl Gen {
    fn new(text: &str, doc: &xpath::roxmltree::Document, seed: u64) -> Gen {
        let mut elements = Vec::new();
        let mut attributes = Vec::new();
        let mut strings = vec![String::new(), "x".into(), " ".into()];
        let prefix_for = |uri: Option<&str>| match uri {
            None | Some("") => Some(None),
            Some(u) => PREFIXES
                .iter()
                .find(|(_, v)| *v == u)
                .map(|(p, _)| Some(*p)),
        };
        let qname = |uri: Option<&str>, local: &str| {
            prefix_for(uri).map(|p| p.map_or_else(|| local.to_string(), |p| format!("{p}:{local}")))
        };
        let add = |list: &mut Vec<String>, s: String| {
            if !list.contains(&s) {
                list.push(s);
            }
        };
        for n in doc.descendants() {
            if n.is_element() {
                if let Some(q) = qname(n.tag_name().namespace(), n.tag_name().name()) {
                    add(&mut elements, q);
                }
                for a in n.attributes() {
                    if let Some(q) = qname(a.namespace(), a.name()) {
                        add(&mut attributes, q);
                    }
                    if a.value().len() < 20 && !a.value().contains('\'') && !lenient(a.value()) {
                        add(&mut strings, a.value().to_string());
                    }
                }
            } else if let Some(t) = n.text() {
                let t = t.trim();
                if !t.is_empty() && t.len() < 20 && !t.contains(['\n', '\r', '\'']) && !lenient(t) {
                    add(&mut strings, t.to_string());
                }
            }
        }
        elements.push("nothing".into());
        attributes.push("nothing".into());
        Gen {
            rng: Rng(splitmix(seed)),
            elements,
            attributes,
            strings,
            namespace_axis: !text.contains("xmlns=\"\""),
        }
    }

    fn string_literal(&mut self) -> String {
        format!("'{}'", self.rng.pick(&self.strings))
    }

    fn name_test(&mut self, axis: &str) -> String {
        // Only named tests on the namespace axis: the relative order of one
        // element's namespace nodes is implementation-defined, so positions
        // among them may differ.
        if axis == "namespace" {
            return (*self.rng.pick(&["a", "b", "xml", "d"])).to_string();
        }
        match self.rng.below(10) {
            0 => "*".into(),
            1 => "node()".into(),
            2 => "text()".into(),
            3 => "comment()".into(),
            4 => "processing-instruction()".into(),
            _ if axis == "attribute" => self.rng.pick(&self.attributes).clone(),
            _ => self.rng.pick(&self.elements).clone(),
        }
    }

    /// One location step; returns it and whether it may select attribute or
    /// namespace nodes.
    fn step(&mut self, depth: usize, attr: bool) -> (String, bool) {
        let (mut s, out) = match self.rng.below(12) {
            0 => (".".to_string(), attr),
            1 => ("..".to_string(), false),
            2 => {
                let t = if self.rng.chance(70) {
                    self.rng.pick(&self.attributes).clone()
                } else {
                    "*".into()
                };
                (format!("@{t}"), true)
            }
            3..=6 => (self.name_test("child"), false),
            _ => {
                let axis = loop {
                    let a = *self.rng.pick(&AXES);
                    if (a != "following" || !attr) && (a != "namespace" || self.namespace_axis) {
                        break a;
                    }
                };
                let out = match axis {
                    "attribute" | "namespace" => true,
                    "self" | "descendant-or-self" | "ancestor-or-self" => attr,
                    _ => false,
                };
                (format!("{axis}::{}", self.name_test(axis)), out)
            }
        };
        if depth < 3 && self.rng.chance(35) && s != "." && s != ".." {
            let p = self.predicate(depth + 1, out);
            write!(s, "[{p}]").unwrap();
        }
        (s, out)
    }

    fn predicate(&mut self, depth: usize, attr: bool) -> String {
        match self.rng.below(8) {
            0 => (1 + self.rng.below(3)).to_string(),
            1 => "last()".into(),
            2 => format!(
                "position() {} {}",
                self.rng.pick(&["<", ">", "=", "!=", "<=", ">="]),
                1 + self.rng.below(3)
            ),
            3 => self.number(depth, attr),
            _ => self.boolean(depth, attr),
        }
    }

    fn path(&mut self, depth: usize, attr: bool) -> (String, bool) {
        let root = *self.rng.pick(&["/", "//", "", "", ""]);
        let mut s = root.to_string();
        let mut ctx = root.is_empty() && attr;
        for i in 0..=self.rng.below(3) {
            if i > 0 {
                let separator: &str = *self.rng.pick(&["/", "/", "//"]);
                s.push_str(separator);
            }
            let (step, out) = self.step(depth, ctx);
            s.push_str(&step);
            ctx = out;
        }
        (s, ctx)
    }

    fn node_set(&mut self, depth: usize, attr: bool) -> (String, bool) {
        if depth >= 3 {
            return self.path(depth, attr);
        }
        let d = depth + 1;
        match self.rng.below(10) {
            0 => {
                let (a, x) = self.path(d, attr);
                let (b, y) = self.path(d, attr);
                (format!("{a} | {b}"), x || y)
            }
            1 => {
                let (inner, out) = self.node_set(d, attr);
                let p = self.predicate(d, out);
                (format!("({inner})[{p}]"), out)
            }
            2 => {
                let (inner, out) = self.node_set(d, attr);
                let (step, out) = self.step(d, out);
                (format!("({inner})/{step}"), out)
            }
            _ => self.path(depth, attr),
        }
    }

    fn number(&mut self, depth: usize, attr: bool) -> String {
        if depth >= 3 {
            return (*self.rng.pick(&NUMBERS)).to_string();
        }
        let d = depth + 1;
        match self.rng.below(12) {
            0 => format!("count({})", self.node_set(d, attr).0),
            1 => format!("sum({})", self.node_set(d, attr).0),
            2 => format!("string-length({})", self.string(d, attr)),
            3 => format!("number({})", self.node_set(d, attr).0),
            4 => format!(
                "{}({})",
                self.rng.pick(&["floor", "ceiling", "round"]),
                self.number(d, attr)
            ),
            5 | 6 => format!(
                "{} {} {}",
                self.number(d, attr),
                self.rng.pick(&["+", "-", "*", "div", "mod"]),
                self.number(d, attr)
            ),
            7 => format!("-{}", self.number(d, attr)),
            8 => format!("number({})", self.string(d, attr)),
            _ => (*self.rng.pick(&NUMBERS)).to_string(),
        }
    }

    fn string(&mut self, depth: usize, attr: bool) -> String {
        if depth >= 3 {
            return self.string_literal();
        }
        let d = depth + 1;
        match self.rng.below(14) {
            0 => format!("string({})", self.node_set(d, attr).0),
            1 => format!(
                "{}({})",
                self.rng.pick(&["name", "local-name", "namespace-uri"]),
                self.node_set(d, attr).0
            ),
            2 => format!("concat({}, {})", self.string(d, attr), self.string(d, attr)),
            3 => format!(
                "substring({}, {})",
                self.string(d, attr),
                self.number(d, attr)
            ),
            4 => format!(
                "substring({}, {}, {})",
                self.string(d, attr),
                self.number(d, attr),
                self.number(d, attr)
            ),
            5 => format!(
                "substring-before({}, {})",
                self.string(d, attr),
                self.string(d, attr)
            ),
            6 => format!(
                "substring-after({}, {})",
                self.string(d, attr),
                self.string(d, attr)
            ),
            7 => format!(
                "translate({}, {}, {})",
                self.string(d, attr),
                self.string_literal(),
                self.string_literal()
            ),
            8 => format!("normalize-space({})", self.string(d, attr)),
            // No string(number): its formatting is a known libxml2 deviation
            // that would leak into lengths and comparisons.
            9 | 10 => format!("string({})", self.boolean(d, attr)),
            _ => self.string_literal(),
        }
    }

    fn any(&mut self, depth: usize, attr: bool) -> String {
        match self.rng.below(4) {
            0 => self.node_set(depth, attr).0,
            1 => self.number(depth, attr),
            2 => self.string(depth, attr),
            _ => self.boolean(depth, attr),
        }
    }

    fn boolean(&mut self, depth: usize, attr: bool) -> String {
        if depth >= 3 {
            return (*self.rng.pick(&["true()", "false()"])).to_string();
        }
        let d = depth + 1;
        match self.rng.below(10) {
            0..=3 => format!(
                "{} {} {}",
                self.any(d, attr),
                self.rng.pick(&["=", "!=", "<", "<=", ">", ">="]),
                self.any(d, attr)
            ),
            4 => format!(
                "{} {} {}",
                self.boolean(d, attr),
                self.rng.pick(&["and", "or"]),
                self.boolean(d, attr)
            ),
            5 => format!("not({})", self.any(d, attr)),
            6 => format!(
                "{}({}, {})",
                self.rng.pick(&["contains", "starts-with"]),
                self.string(d, attr),
                self.string(d, attr)
            ),
            7 => format!("boolean({})", self.any(d, attr)),
            8 => format!(
                "lang({})",
                self.rng.pick(&["'en'", "'fr'", "'de'", "'EN-us'"])
            ),
            _ => self.path(d, attr).0,
        }
    }

    fn expression(&mut self) -> String {
        loop {
            let e = self.any(0, false);
            if e.len() <= 150 {
                return e;
            }
        }
    }
}

// ---------------------------------------------------------------------------

#[test]
fn differential_against_libxml2() {
    let Some(xmllint) = xmllint() else {
        assert!(
            !std::env::var("XPATH_REQUIRE_XMLLINT").is_ok_and(|v| v == "1"),
            "xmllint not found and XPATH_REQUIRE_XMLLINT=1"
        );
        eprintln!("xmllint not found: differential tests skipped");
        return;
    };
    let version = Command::new(&xmllint).arg("--version").output().unwrap();
    let version = String::from_utf8_lossy(&version.stderr)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();

    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    // `expr  #! class @doc.xml @other.xml`: the class applies on the listed
    // documents only, or on all of them when none is listed.
    let manual: Vec<(String, Option<Annotation>)> =
        std::fs::read_to_string(corpus.join("expressions.txt"))
            .unwrap()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| match l.split_once("#!") {
                Some((e, rest)) => {
                    let mut words = rest.split_whitespace();
                    let class = words.next().unwrap_or("").to_string();
                    let docs = words
                        .filter_map(|w| w.strip_prefix('@'))
                        .map(str::to_string)
                        .collect();
                    (e.trim().to_string(), Some((class, docs)))
                }
                None => (l.to_string(), None),
            })
            .collect();
    for (_, annotation) in &manual {
        if let Some((c, _)) = annotation {
            assert!(
                KNOWN_DEVIATIONS.iter().any(|(k, _)| k == c),
                "unknown deviation class {c}"
            );
        }
    }
    let mut docs: Vec<PathBuf> = std::fs::read_dir(&corpus)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xml"))
        .collect();
    docs.sort();
    // libxml2 2.12 and later sort some node-sets out of document order,
    // which leaks into scalar results: generated expressions run against
    // older releases unless asked for.
    let libxml2_version: u32 = version
        .split_whitespace()
        .find_map(|w| w.parse().ok())
        .unwrap_or(0);
    let generated: usize = std::env::var("XPATH_DIFF_GENERATED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if libxml2_version >= 21200 { 0 } else { 400 });
    let seed: u64 = std::env::var("XPATH_DIFF_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_261_217);
    let ns: Namespaces = PREFIXES.into_iter().collect();

    let mut tally = Tally::default();
    for path in &docs {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(path).unwrap();
        let doc = Document::parse(&text).unwrap();
        let mut g = Gen::new(&text, doc.as_roxmltree(), seed ^ text.len() as u64);
        let mut exprs: Vec<(String, Option<String>)> = manual
            .iter()
            .map(|(e, a)| {
                let class = a.as_ref().and_then(|(class, docs)| {
                    (docs.is_empty() || docs.contains(&file)).then(|| class.clone())
                });
                (e.clone(), class)
            })
            .collect();
        for _ in 0..generated {
            exprs.push((g.expression(), None));
        }

        let mut commands = Vec::new();
        let mut cases = Vec::new();
        for (expr, annotation) in exprs {
            let outcome = ours(&doc, &expr, &ns);
            let first = commands.len();
            let queries = plan(&expr, &outcome, &mut commands);
            cases.push(Case {
                expr,
                annotation,
                ours: outcome,
                first,
                queries,
            });
        }
        let segments = run_shell(&xmllint, path, &commands);
        for case in &cases {
            let shell: Vec<Query> = case
                .queries
                .iter()
                .filter(|q| !matches!(q, Query::Spawn))
                .cloned()
                .collect();
            let answers: Vec<(Query, Answer)> = shell
                .into_iter()
                .zip(&segments[case.first..])
                .map(|(q, seg)| (q, parse_answer(seg)))
                .collect();
            let kind = match &case.ours {
                Outcome::Error(_) => "error",
                Outcome::Bool(_) => "boolean",
                Outcome::Num(_) => "number",
                Outcome::Str(_) => "string",
                Outcome::Nodes(_) => "node-set",
            };
            *tally.by_type.entry(kind).or_default() += 1;
            tally.cases += 1;
            let label = format!("[{file}] {}", case.expr);
            let verdict = judge(case, answers.clone(), path, &xmllint);
            match (verdict, &case.annotation) {
                (Verdict::Agree, None) => tally.agree += 1,
                (Verdict::Agree, Some(_)) => {
                    tally.agree += 1;
                    tally.stale_annotations.push(label);
                }
                (Verdict::Deviation(class, detail), _) => {
                    tally
                        .deviations
                        .entry(class.to_string())
                        .or_default()
                        .push(format!("{label}: {detail}"));
                }
                (Verdict::Fail(msg), Some(class)) if annotation_holds(class, case, &answers) => {
                    tally
                        .deviations
                        .entry(class.clone())
                        .or_default()
                        .push(format!("{label}: {msg}"));
                }
                (Verdict::Fail(msg), Some(class)) => tally.failures.push(format!(
                    "{label}\n      {msg}\n      (annotated '{class}', but not with its signature)"
                )),
                (Verdict::Fail(msg), None) => tally.failures.push(format!("{label}\n      {msg}")),
            }
        }
    }

    println!("\nDifferential test against libxml2 ({version}), seed {seed}");
    println!(
        "  {} documents x ({} hand-written + {generated} generated expressions) = {} cases",
        docs.len(),
        manual.len(),
        tally.cases
    );
    println!("  result types: {:?}", tally.by_type);
    println!("  identical results: {}", tally.agree);
    for (class, items) in &tally.deviations {
        let why = KNOWN_DEVIATIONS
            .iter()
            .find(|(c, _)| c == class)
            .map_or("", |d| d.1);
        println!(
            "  known libxml2 deviation '{class}': {} cases\n      ({why})",
            items.len()
        );
        for item in items.iter().take(2) {
            println!("      e.g. {item}");
        }
    }
    println!(
        "  annotated deviations that did not occur: {}",
        tally.stale_annotations.len()
    );
    for label in tally.stale_annotations.iter().take(3) {
        println!("      e.g. {label}");
    }
    println!("  unexplained differences: {}", tally.failures.len());
    for f in tally.failures.iter().take(40) {
        println!("    {f}");
    }
    assert!(
        tally.failures.is_empty(),
        "{} unexplained differences with libxml2",
        tally.failures.len()
    );
}
