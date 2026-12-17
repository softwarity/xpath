# xpath

A complete, spec-conformant [XPath 1.0](https://www.w3.org/TR/1999/REC-xpath-19991116/)
evaluator for Rust, over the read-only [`roxmltree`](https://crates.io/crates/roxmltree) tree.

**Documentation: <https://softwarity.github.io/xpath/>** · API: <https://docs.rs/xpath>

- The whole XPath 1.0 language: 13 axes, abbreviated syntax, predicates, every
  operator, variables, the four data types with their exact conversion and
  comparison rules, and the 27 functions of the core library.
- Compile once, evaluate many times: a compiled `XPath` is `Send + Sync`, and
  cloning it is cheap.
- Safe on untrusted input: no `unsafe`, no panics, errors with byte
  positions, bounded document size, depth, node count, namespace
  declarations and attributes per element, DTDs refused by default, external
  entities never fetched, and a step budget per evaluation that counts nodes
  visited, parts of the expression evaluated and bytes of strings, so neither
  time nor memory can run away.
- One runtime dependency: `roxmltree`.

## Usage

```rust
use xpath::{Document, Namespaces, XPath};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A message selector, compiled once.
    let selector = XPath::compile("/order[@type = 'express']/total > 100")?;

    let doc = Document::parse(r#"<order type="express"><total>120.50</total></order>"#)?;
    assert!(selector.matches(&doc)?);

    // Other result types, and namespaces bound by the caller.
    let ns = Namespaces::new().with("o", "urn:orders");
    let doc = Document::parse(r#"<order xmlns="urn:orders"><line qty="2"/><line qty="3"/></order>"#)?;
    assert_eq!(XPath::compile_with("sum(/o:order/o:line/@qty)", &ns)?.number(&doc)?, 5.0);
    assert_eq!(XPath::compile_with("count(//o:line)", &ns)?.string(&doc)?, "2");
    Ok(())
}
```

`evaluate` returns a `Value` (node-set, string, number or boolean), and
`matches`, `string`, `number` and `nodes` convert the result as the XPath
functions of the same names do. Evaluation also accepts any
`roxmltree::Node` as context, variables (`$name`) and limits through
`Context`. See the [API documentation](https://docs.rs/xpath).

## Conformance

This crate implements XPath 1.0 (W3C Recommendation, 16 November 1999) and
nothing else: no XPath 2.0 or later, no XSLT functions, no extension
functions. Where the Recommendation leaves a choice to the implementation:

- `id()` returns an empty node-set: IDs come from a DTD, and `roxmltree`
  exposes no attribute types (`xml:id` is not part of XPath 1.0).
- The relative order of an element's namespace nodes is stable but
  unspecified.
- Names follow XML 1.0 (Fifth Edition).

Correctness is checked by unit tests of every grammar rule, function and
conversion rule, by a fuzz target, and by differential tests against
libxml2, the reference implementation: 388 hand-written expressions and
thousands of generated ones on a corpus of documents, with no unexplained
difference. libxml2 departs from the Recommendation in a few places, where
this crate follows the Recommendation:

| libxml2 behaviour | XPath 1.0 |
|---|---|
| `string(0.1 + 0.2)` is `0.3`, `string(1 div 3)` has 15 digits, large and small numbers use exponents | shortest round-trip decimal, never an exponent (§4.2) |
| `1e3` and `number('1e3')` are 1000, `number('-')` is -0 (NaN from 2.15) | no exponent; anything else than a Number is NaN (§3.7, §4.4) |
| the `following` axis of an attribute skips the owner element's children | attributes precede the owner's children, so these follow them (§5) |
| `xmlns=""` creates a namespace node | only bindings create namespace nodes (§5.4) |
| an element's attributes come before its namespace nodes, and namespace nodes are not always sorted among other nodes | namespace nodes follow their element and precede its attributes (§5) |
| from 2.12, some node-sets are sorted out of document order (for example `//x//following-sibling::node()`), which changes `name()`, `string()` and positions | document order (§5) |

The comparison runs against libxml2 2.9.13 with generated expressions, and
against 2.12 and 2.15 with the hand-written ones. Each difference must have
the signature of its documented class, and the harness is checked by
injecting bugs into the crate. The full report, with the
classification of every difference, comes from
`cargo test --test differential -- --nocapture` (it needs `xmllint`).

## Minimum supported Rust version

Rust 1.88, edition 2024.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this crate by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
