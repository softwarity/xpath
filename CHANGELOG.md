# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- XPath 1.0 parser: the full grammar, with the lexical disambiguation rules
  of section 3.7, static type checks, and errors with byte positions.
- Evaluator over `roxmltree`: all 13 axes, predicates, every operator, the
  conversion and comparison rules of the data model, document order.
- The 27 functions of the core library (`id()` returns an empty node-set).
- `XPath::compile`, `XPath::compile_with` (caller-provided `Namespaces`),
  and `evaluate`, `matches`, `string`, `number`, `nodes`.
- `Context` with `Variables` and `Limits` (a step budget per evaluation).
- `Document::parse` and `Document::parse_with` with `ParseOptions`: maximum
  size, depth and node count, DTDs refused by default, external entities
  never fetched.
- Differential tests against libxml2, a cargo-fuzz target and criterion
  benchmarks.
