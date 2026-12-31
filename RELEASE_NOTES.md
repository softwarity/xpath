# Release Notes

## NEXT RELEASE

---

## 0.2.3

Maintenance release: no change in the crate, only in its lock files and its site.

---

## 0.2.2

Maintenance release: no change in the crate. It is now published by the run that tested the code, once the release is approved.

---

## 0.2.1

### Performance

- Axis walks count the step budget in a register and settle it once at the
  end, with the same count as before.
- A name test reads only the parts of a name it compares (none for `*`, the
  local name before the namespace), and a step from a single context node
  returns its nodes without copying them: `count(//*)` takes about 40 %
  less time on a 2 MB document.

---

## 0.2.0

### Breaking

- Documents and expressions that 0.1.0 accepted can now be refused: more
  than 256 attributes on an element or 1,024 namespace declarations in a
  document (new `ParseOptions` limits), expressions nesting more than 31
  levels (`MAX_NESTING` is 32), and evaluations that exceed the step
  budget, which now counts every part of the expression and string bytes.
- A DTD is refused as `DocumentError::DtdNotAllowed`, and too many nodes as
  `TooManyNodes`, instead of `Xml(..)`; `max_depth` counts elements only and
  `max_nodes` no longer counts the root; `Namespaces` ignores bindings no
  expression could use.

### Security

- `translate()` is linear in its arguments (it was quadratic): a short
  expression could keep a thread busy for hours on a large document.
- Every byte of string data read or produced by a function, a comparison or a
  conversion is charged to the step budget (16 bytes a step), so `concat()`
  of many copies of a document, or repeated string-values of large
  elements, end with `LimitExceeded` instead of exhausting memory.
- Node-set `=` hashes the string-values it borrows instead of copying them.
- Every part of the expression evaluated costs a step: a long operator chain
  in a predicate can no longer run for minutes within the budget.
- `lang()` and `name()` charge the attributes and namespace bindings they
  scan, and the `following` axis the ancestors it climbs.
- Unions and multi-node steps remove duplicates as they collect nodes, so an
  evaluation holds about 150 bytes per distinct node at most.
- `ParseOptions::max_namespaces` (1,024) and `max_attributes` (256 per
  element), checked in one linear pass before roxmltree, whose work on
  namespaces and attributes is quadratic: a 250 KB document could take a
  gigabyte of memory. New `DocumentError::TooManyNamespaces` and
  `TooManyAttributes`.
- Error messages escape the expression text they quote and cut it to 64
  characters.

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
- `Namespaces` ignores the bindings no expression could use: a prefix that
  is not an NCName, `xmlns`, an empty URI, and `xml` to another URI than the
  XML namespace.
- The variants of `DocumentError` with fields are `#[non_exhaustive]`.
- Errors name the token found (a function call, `'::'`…), and an error is
  reported before any error to its right.

### Added

- `ParseOptions::with_max_size`, `with_max_depth`, `with_max_nodes`,
  `with_max_namespaces`, `with_max_attributes`, `with_allow_dtd`, and the
  `ParseOptions::DEFAULT_*` constants; `Variables::with`;
  `AsRef<roxmltree::Document>` for `Document`.

### Fixed

- A budget of N steps allows exactly N steps (string-values failed on the
  last one).
- Descendant steps from nodes of two documents (through a variable) missed
  some nodes.

---

## 0.1.0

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
