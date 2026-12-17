# Release Notes

## NEXT RELEASE

### Security

- `translate()` is linear in its arguments (it was quadratic): a short
  expression could keep a thread busy for hours on a large document.
- Every byte of string data read or produced by a function, a comparison or a
  conversion is charged to the step budget (16 bytes a step), so `concat()`
  of many copies of a document, or repeated string-values of large
  elements, end with `LimitExceeded` instead of exhausting memory.
- Node-set `=` hashes the string-values it borrows instead of copying them.

### Changed

- `MAX_NESTING` is 32 (it was 64): the deepest expressions now need about
  650 KiB of stack in a debug build, within the 1 MiB of a Windows main
  thread, where 64 levels overflowed it.
- Steps stop early when they can: `[k]` stops the axis after k nodes, a
  node-set in a boolean context (predicates, `boolean()`, `not()`, `and`,
  `or`, `matches()`) stops at its first node, and `following`, `preceding`
  and the sibling axes from many context nodes walk the document once.
  `count(/r/x/following-sibling::x[1])` on 5,000 siblings no longer runs out
  of budget.
- `ParseOptions::max_depth` counts elements only (text inside the deepest
  allowed element was refused), and `max_nodes` no longer counts the root.
- `DocumentError` has `TooManyNodes` and `DtdNotAllowed` variants, and
  implements `Clone` and `PartialEq`; `Error` implements `Hash`.
- `Namespaces` ignores bindings of the empty prefix and of `xmlns`, and of
  `xml` to another URI than the XML namespace.
- Errors name the token found (a function call, `'::'`…), and the leftmost
  error is the one reported.

### Added

- `ParseOptions::with_max_size`, `with_max_depth`, `with_max_nodes`,
  `with_allow_dtd`; `Variables::with`; `AsRef<roxmltree::Document>` for
  `Document`.

### Fixed

- A budget of N steps allows exactly N steps (string-values failed on the
  last one).
- Descendant steps from nodes of two documents (through a variable) missed
  some nodes.

### Initial release (0.1.0)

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
