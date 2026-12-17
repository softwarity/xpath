import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';
import type { Row } from './table';


@Component({
  selector: 'app-conformance',
  imports: [CodeComponent],
  template: `
    <h2>Conformance</h2>

    <p>
      The crate implements XPath 1.0 as the Recommendation writes it. Correctness is established three
      ways: unit tests for every grammar rule, function and conversion rule (including the
      Recommendation's own examples), a fuzz target, and differential tests against libxml2.
    </p>

    <h3>Differential tests against libxml2</h3>

    <p>
      libxml2 is the reference XPath 1.0 implementation. Every hand-written expression of the corpus,
      and thousands of random but well-typed expressions generated from each document's vocabulary,
      are evaluated by this crate and by <code>xmllint</code> on a corpus of documents (namespaces and
      undeclarations, mixed content, comments and processing instructions, tricky numbers, Unicode),
      and every result is compared: errors, booleans, numbers, strings through libxml2's own string
      comparison, and node-sets by node types, names and document positions.
    </p>

    <table>
      <thead><tr><th>Run</th><th>Cases</th><th>Identical</th><th>libxml2 deviations</th><th>Unexplained</th></tr></thead>
      <tbody>
        @for (r of runs; track r[0]) {
          <tr><td>{{ r[0] }}</td><td>{{ r[1] }}</td><td>{{ r[2] }}</td><td>{{ r[3] }}</td><td><strong>{{ r[4] }}</strong></td></tr>
        }
      </tbody>
    </table>

    <p>
      The comparison found one bug in this crate before its release: elements under
      <code>xmlns=""</code>, which roxmltree reports with an empty namespace URI instead of none, were
      missed by name tests.
    </p>

    <p>
      A known deviation only passes with its signature: a number-parsing difference must be NaN
      against a number, a <code>following</code> difference must find more nodes, or later ones, and
      so on. The harness itself is tested by injecting bugs into the crate: an empty
      <code>following</code> axis from namespace nodes, a <code>number()</code> that refuses decimals,
      a <code>floor()</code> that loses zero, numbers written <code>100.0</code>, and
      <code>[k]</code> counted from the end all fail it. Putting namespace nodes after attributes does
      not, since that is libxml2's own order; the unit tests catch it, as they catch a step budget
      off by one.
    </p>

    <h3>Where libxml2 departs from the Recommendation</h3>

    <p>
      Each difference is classified, and only a documented one passes. Where libxml2 and the
      Recommendation disagree, this crate follows the Recommendation.
    </p>

    <table>
      <thead><tr><th>Example</th><th>libxml2</th><th>XPath 1.0, and this crate</th></tr></thead>
      <tbody>
        @for (r of deviations; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <div class="callout">
      <strong>Apache Artemis</strong> evaluates <code>XPATH</code> selectors with Java's JAXP, also an
      XPath 1.0 implementation. A selector that relies on one of the libxml2 behaviours above is
      relying on a bug; written per the Recommendation, it gives the same answer here and in JAXP.
    </div>

    <h3>Choices the Recommendation leaves open</h3>

    <ul>
      <li><code>id()</code> returns an empty node-set: IDs are declared by a DTD, and roxmltree exposes no attribute types. <code>xml:id</code> is not part of XPath 1.0.</li>
      <li>The relative order of an element's namespace nodes is stable but unspecified.</li>
      <li>Node-sets from different documents (through variables) are ordered by document, then by document order.</li>
      <li>Names follow XML 1.0 (Fifth Edition).</li>
      <li><code>name()</code> uses the prefix written in the document, or another prefix bound to the same URI when the node comes from an entity expansion.</li>
    </ul>

    <h3>Running it</h3>

    <app-code lang="bash" [code]="run" />
  `,
})
export class ConformanceComponent {
  protected readonly runs: Row[] = [
    ['libxml2 2.9.13, 388 hand-written + 3000 generated per document (CI; 400 by default)', '20,328', '20,214', '114', '0'],
    ['libxml2 2.9.13, more seeds', '≈ 160,000', '—', '—', '0'],
    ['libxml2 2.15.4, hand-written', '2,328', '2,248', '80', '0'],
    ['CI: 2.15 (Ubuntu), 2.12 (Windows), hand-written', '2,328 each', '—', '—', '0'],
  ];

  protected readonly deviations: Row[] = [
    ['string(0.1 + 0.2)', '0.3 (15 significant digits, exponents such as 1e-07)', '0.30000000000000004: the shortest round-trip decimal, never an exponent (§4.2)'],
    ["1e3, number('1e3'), number('-')", '1000, 1000, -0 (NaN from 2.15)', 'a syntax error, NaN, NaN: numbers have no exponent (§3.7, §4.4)'],
    ['//@id/following::*', 'starts after the owner element\'s subtree', 'includes the owner element\'s children, which follow its attributes (§5)'],
    ['//*/namespace::*', 'a namespace node for xmlns=""', 'an undeclaration is not a binding (§5.4)'],
    ['/*/@* | /*/namespace::*', 'attributes before namespace nodes, and namespace nodes not always sorted among other nodes', 'an element, then its namespace nodes, then its attributes (§5)'],
    ['name(//x//following-sibling::node())', 'from 2.12, some node-sets are sorted out of document order; (E)[i] can even be a node outside E', 'document order (§5)'],
  ];

  protected readonly run = `# needs xmllint (libxml2-utils on Debian and Ubuntu; macOS ships it)
cargo test --test differential -- --nocapture

# more generated expressions, another seed, another libxml2
XPATH_DIFF_GENERATED=3000 XPATH_DIFF_SEED=7 XMLLINT=/usr/bin/xmllint \\
  cargo test --release --test differential -- --nocapture`;
}
