import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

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
    ['CI, libxml2 2.9.13, 375 hand-written + 3000 generated per document', '20,250', '20,164', '86', '0'],
    ['Local, libxml2 2.9.13, 16 seeds', '≈ 100,000', '—', '—', '0'],
    ['CI, libxml2 2.15 (Ubuntu) and 2.12 (Windows), hand-written', '2,250 each', '—', '—', '0'],
  ];

  protected readonly deviations: Row[] = [
    ['string(0.1 + 0.2)', '0.3 (15 significant digits, exponents such as 1e-07)', '0.30000000000000004: the shortest round-trip decimal, never an exponent (§4.2)'],
    ["1e3, number('1e3'), number('-')", '1000, 1000, 0', 'a syntax error, NaN, NaN: numbers have no exponent (§3.7, §4.4)'],
    ['//@id/following::*', 'starts after the owner element\'s subtree', 'includes the owner element\'s children, which follow its attributes (§5)'],
    ['//*/namespace::*', 'a namespace node for xmlns=""', 'an undeclaration is not a binding (§5.4)'],
    ['(//namespace::xml | /*)[1]', 'namespace nodes mixed with elements are not always in document order', 'an element comes before its namespace nodes (§5)'],
    ['name(//x//following-sibling::node())', 'from 2.12, some node-sets are sorted out of document order', 'document order (§5)'],
  ];

  protected readonly run = `# needs xmllint (libxml2-utils on Debian and Ubuntu; macOS ships it)
cargo test --test differential -- --nocapture

# more generated expressions, another seed, another libxml2
XPATH_DIFF_GENERATED=3000 XPATH_DIFF_SEED=7 XMLLINT=/usr/bin/xmllint \\
  cargo test --release --test differential -- --nocapture`;
}
