import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';
import type { Row } from './table';


@Component({
  selector: 'app-safety',
  imports: [CodeComponent],
  template: `
    <h2>Untrusted input</h2>

    <p>
      A message broker evaluates expressions written by its clients on documents written by other
      clients. Both are untrusted, so neither may crash, hang or exhaust the process.
    </p>

    <ul>
      <li><strong>No unsafe code</strong>: the crate is <code>#![forbid(unsafe_code)]</code>, and so is roxmltree.</li>
      <li><strong>No panics</strong>: every failure is an <code>Error</code> or a <code>DocumentError</code>. A fuzz target runs arbitrary expressions on arbitrary documents in CI.</li>
      <li><strong>Bounded recursion</strong>: see the nesting limit below.</li>
      <li><strong>Bounded work</strong>: every evaluation has a step budget.</li>
      <li><strong>Bounded documents</strong>: size, depth, node count, namespace declarations and attributes per element are limited, and DTDs are refused by default.</li>
    </ul>

    <h3>Document limits</h3>

    <table>
      <thead><tr><th>ParseOptions field</th><th>Default</th><th>Effect</th></tr></thead>
      <tbody>
        @for (r of parseOptions; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td><code>{{ r[1] }}</code></td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <app-code lang="rust" [code]="parse" />

    <div class="callout">
      <strong>External entities are never fetched</strong>, whatever the options: a reference to one is
      an error. With <code>allow_dtd</code>, internal entities are expanded with roxmltree's protection
      against recursive expansion (the "billion laughs"), but a few kilobytes of declarations can still
      expand to hundreds of megabytes: <strong>do not allow DTDs on untrusted input.</strong>
    </div>

    <div class="callout">
      <strong>Why the namespace and attribute limits.</strong> roxmltree copies the namespace bindings in
      scope into every element that declares one, and checks attributes for duplicates pairwise: both
      grow with the square of their number, and a 250&nbsp;KB document could take a gigabyte.
      <code>Document::parse</code> counts them in one linear pass before roxmltree sees the text.
    </div>

    <h3>The step budget</h3>

    <p>
      XPath 1.0 has no loops, but nested predicates multiply, <code>{{ heavy }}</code> visits every
      element once per element, and string functions can copy a document many times over:
      <code>{{ amplify }}</code> would build gigabytes. So a step is one node visited, one predicate test, one operator or function call evaluated, one
      attribute or namespace binding scanned, or 16 bytes of string read or produced. The default
      budget, ten million steps, takes around a second at most, holds at most 160&nbsp;MB of strings
      and some 150 bytes per distinct node, and is far beyond what a selector needs. When it runs out,
      evaluation stops with <code>ErrorKind::LimitExceeded</code>.
    </p>

    <p>
      Steps also stop early where they can, so ordinary documents stay far from the budget:
      <code>[1]</code> stops an axis at its first node, an existence test (a predicate such as
      <code>[following-sibling::x]</code>, <code>boolean()</code>, <code>not()</code>,
      <code>matches()</code>) stops at the first node found, and <code>following</code>,
      <code>preceding</code> and the sibling axes from many nodes walk the document once.
    </p>

    <app-code lang="rust" [code]="budget" />

    <h3>Nesting</h3>

    <p>
      An expression may nest <code>MAX_NESTING</code> = 32 levels, the whole expression being the
      first: so at most 31 parentheses, predicates or argument lists inside one another, far more than
      a selector needs. Deeper is an <code>ErrorKind::TooDeep</code> error at compile time. That bounds
      the recursion of both compilation and evaluation: the deepest expressions need about
      130&nbsp;KiB of stack in a release build and 650&nbsp;KiB in a debug build, within the 1&nbsp;MiB of
      a Windows main thread and the 2&nbsp;MiB of a tokio worker thread. Operator chains and location paths do not nest, so <code>1 + 1 + … + 1</code> with twenty
      thousand terms compiles.
    </p>

    <h3>Memory</h3>

    <p>
      Node-sets never hold more nodes than the document has: duplicates are removed as they are
      collected. Strings are borrowed from the document when possible, and every byte copied or
      produced is charged: the default budget allows at most 160&nbsp;MB of strings per evaluation. Under the
      fuzzer, without sanitizer, the peak resident memory stays around 40&nbsp;MB.
    </p>
  `,
})
export class SafetyComponent {
  protected readonly parseOptions: Row[] = [
    ['max_size', '16 MiB', 'longer input is refused before parsing'],
    ['max_depth', '256', 'deeper element nesting is refused (the root element is at depth 1)'],
    ['max_nodes', '1 000 000', 'larger trees are refused while parsing (the root node not counted)'],
    ['max_namespaces', '1 024', 'more namespace declarations in the document are refused before parsing'],
    ['max_attributes', '256', 'an element with more attributes is refused before parsing'],
    ['allow_dtd', 'false', 'any <!DOCTYPE is refused'],
  ];

  protected readonly heavy = '//*[count(//*) > 0]';
  protected readonly amplify = 'concat(/, /, /, …)';

  protected readonly parse = `use xpath::{Document, DocumentError, ParseOptions};

let options = ParseOptions::default()
    .with_max_size(1024 * 1024)
    .with_max_depth(64);

match Document::parse_with(body, &options) {
    Ok(doc) => { /* evaluate */ }
    Err(DocumentError::TooLarge { .. }) => { /* refuse: too large */ }
    Err(DocumentError::DtdNotAllowed) => { /* refuse: DTD */ }
    Err(DocumentError::Xml(_)) => { /* refuse: malformed XML, or an undeclared entity */ }
    // Too deep, too many nodes, namespaces or attributes; the enum is
    // #[non_exhaustive], so a wildcard arm is needed anyway.
    Err(_) => { /* refuse: over a limit */ }
}`;

  protected readonly budget = `use xpath::{Context, ErrorKind, Limits};

let ctx = Context::new(&doc).with_limits(Limits::default().with_max_steps(100_000));
let matched = match selector.matches(ctx) {
    Ok(m) => m,
    Err(e) if e.kind() == ErrorKind::LimitExceeded => false, // treat as "no match"
    Err(e) => return Err(e.into()),
};`;
}
