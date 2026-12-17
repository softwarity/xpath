//! Criterion benchmarks: compile once, evaluate on a small (633 bytes, a
//! typical message body), a medium (88 KB) and a large (about 2 MB) document.
//!
//! Run with `cargo bench`. Evaluation throughput is in evaluations per
//! second, parsing plus matching in bytes of document per second.

use std::fmt::Write as _;
use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use xpath::{Document, XPath};

fn small_document() -> String {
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

fn medium_document() -> String {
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

/// About 2 MB: 50,000 sibling records, for the paths that walk many nodes.
fn large_document() -> String {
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

const LARGE: &[(&str, &str)] = &[
    (
        "next sibling of each",
        "count(/log/entry/following-sibling::entry[1])",
    ),
    (
        "existence with predicate",
        "boolean(//entry[@level = 'error'][msg = 'event 49997 on host47'])",
    ),
    (
        "translate a long string",
        "string-length(translate(/log, 'aeiou', 'AEIOU'))",
    ),
    ("node-set equality", "/log/entry[1]/@id = /log/entry/@id"),
    (
        "preceding from many",
        "count(/log/entry[@level = 'warn']/preceding::msg)",
    ),
];

const SMALL: &[(&str, &str)] = &[
    ("attribute equality", "/order/@type = 'express'"),
    ("numeric comparison", "/order/total > 100"),
    (
        "predicate on lines",
        "/order/lines/line[@qty > 3]/price < 5",
    ),
    ("descendant search", "//price[@currency = 'EUR'] > 140"),
    (
        "string function",
        "contains(/order/customer/name, 'Ada') and /order/@priority >= 5",
    ),
    (
        "count and sum",
        "count(//line) = 3 and sum(//line/@qty) = 8",
    ),
];

const MEDIUM: &[(&str, &str)] = &[
    ("find by attribute", "//item[@sku = 'S0599']"),
    ("sum of prices", "sum(//price)"),
    ("count all elements", "count(//*)"),
    (
        "filter and position",
        "count(/catalog/item[@category = 'garden'][price > 100])",
    ),
    ("last item", "string(/catalog/item[last()]/name)"),
    ("string-value of root", "string-length(/)"),
];

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("compile");
    for (name, expr) in SMALL.iter().chain(MEDIUM) {
        group.bench_function(*name, |b| {
            b.iter(|| XPath::compile(black_box(expr)).unwrap());
        });
    }
    group.finish();

    for (label, text, cases) in [
        ("small", small_document(), SMALL),
        ("medium", medium_document(), MEDIUM),
        ("large", large_document(), LARGE),
    ] {
        let doc = Document::parse(&text).unwrap();
        // Evaluations per second: most expressions touch a few nodes, so the
        // document's size says nothing about their cost.
        let mut group = c.benchmark_group(format!("evaluate/{label}"));
        group.throughput(Throughput::Elements(1));
        for (name, expr) in cases {
            let xpath = XPath::compile(expr).unwrap();
            group.bench_function(*name, |b| {
                b.iter(|| xpath.evaluate(black_box(&doc)).unwrap());
            });
        }
        group.finish();

        // What a broker pays per message: parse the body, then match. Here
        // the bytes of document per second are the throughput.
        let mut group = c.benchmark_group(format!("parse+match/{label}"));
        group.throughput(Throughput::Bytes(text.len() as u64));
        let xpath = XPath::compile(cases[0].1).unwrap();
        group.bench_function(cases[0].0, |b| {
            b.iter(|| {
                let doc = Document::parse(black_box(&text)).unwrap();
                xpath.matches(&doc).unwrap()
            });
        });
        group.finish();
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
