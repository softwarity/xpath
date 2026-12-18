import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { CodeComponent } from '../code/code.component';
import { fastest } from './best';
import type { Row } from './table';

@Component({
  selector: 'app-performance',
  imports: [CodeComponent, RouterLink],
  template: `
    <h2>Performance</h2>

    <p>
      Criterion benchmarks of the repository's <code>compare</code> crate
      (<code>cargo bench -p xpath-compare</code>): xpath, sxd-xpath 0.4.2, libxml 0.3.28 (libxml2 2.15.4),
      uppsala 0.12.4 and xee-xpath 0.1.5, mean times on an Apple M5 Max with Rust 1.100. Expressions are
      compiled and documents parsed before an evaluation is measured, and every crate gives the same
      result, or its time is struck through. The fastest of each row is in green, with any within
      5&nbsp;% of it. Successive runs on the same machine differ by up to 5&nbsp;%: read the ratios
      rather than the last digit.
    </p>
    <p>
      uppsala is measured with its limit on node visits lifted: with its default, 100,000, it refuses every
      expression on the large document. xpath runs with its default <a routerLink="/safety">step budget</a>,
      which every evaluation pays for.
    </p>

    @for (b of benches; track b.title) {
      <h3>{{ b.title }}</h3>
      <table>
        <thead>
          <tr><th>Expression</th>@for (c of crates; track c) {<th class="num">{{ c }}</th>}</tr>
        </thead>
        <tbody>
          @for (r of b.rows; track r[0]) {
            <tr>
              <td><code>{{ r[0] }}</code></td>
              @for (t of r.slice(1); track $index; let i = $index) {
                <td class="num" [class.best]="best(r)[i]" [class.wrong]="t.includes('wrong')">{{ t.replace(' wrong', '') }}</td>
              }
            </tr>
          }
        </tbody>
      </table>
    }

    <h3>A shape quadratic elsewhere</h3>
    <p>
      One evaluation of <code>count(/log/entry/following-sibling::entry[1])</code> on the large document,
      each in a process of its own stopped after 20&nbsp;s (<code>cargo run --release -p xpath-compare --bin
      comparison</code>): the sibling axis from 50,000 nodes, walked once by xpath, once per node by the
      others.
    </p>
    <table>
      <thead>
        <tr><th></th>@for (c of crates; track c) {<th class="num">{{ c }}</th>}</tr>
      </thead>
      <tbody>
        <tr>
          <td>One evaluation</td>
          @for (t of quadratic; track $index; let i = $index) {
            <td class="num" [class.best]="best(['', ...quadratic])[i]">{{ t }}</td>
          }
        </tr>
      </tbody>
    </table>

    <div class="callout">
      <strong>For a broker, the cost per message is parsing.</strong> Parsing a 633-byte message and
      matching a selector takes under 3&nbsp;µs, of which the match is 0.06 to 0.4&nbsp;µs. Parse each
      message once, and evaluate every selector on the same <code>Document</code>. uppsala parses faster
      (its parser is its own, with SIMD scanners); xpath parses with roxmltree, and refuses before
      parsing the documents that would make it slow.
    </div>

    <h3>What makes it fast</h3>

    <ul>
      <li>Compilation resolves names, prefixes and function calls once; evaluation never looks a name up.</li>
      <li><code>//item[p]</code> runs as <code>descendant::item[p]</code> when <code>p</code> does not depend on the position, instead of visiting every node twice.</li>
      <li>Descendant steps skip context nodes already inside an earlier one's subtree, and results are only sorted when they are out of order.</li>
      <li>String-values and literals are borrowed or shared instead of copied, and <code>[n]</code> stops an axis at its n-th node.</li>
      <li>Existence tests (predicates, <code>boolean()</code>, <code>not()</code>, <code>matches()</code>) stop at the first node; <code>following</code>, <code>preceding</code> and the sibling axes from many nodes walk the document once.</li>
      <li>Node-set comparisons are linear: a hash set for <code>=</code>, minimum and maximum for <code>&lt;</code> and <code>&gt;</code>.</li>
    </ul>

    <app-code lang="bash" [code]="run" />
  `,
})
export class PerformanceComponent {
  protected readonly crates = ['xpath', 'sxd-xpath', 'libxml', 'uppsala', 'xee-xpath'];

  protected best(r: Row): boolean[] {
    return fastest(r.slice(1));
  }

  protected readonly quadratic: Row = ['1.7 ms', 'over 20 s', '1.5 s', 'over 20 s', 'over 20 s'];

  /** Times; "wrong" marks a wrong result. */
  protected readonly benches: { title: string; rows: Row[] }[] = [
    {
      title: 'Evaluate, small document: a 633-byte order message',
      rows: [
        ["/order/@type = 'express'", '64.1 ns', '235 ns', '182 ns', '92.3 ns', '1.58 µs'],
        ['/order/total > 100', '99.9 ns', '292 ns', '228 ns', '120 ns', '1.69 µs'],
        ["contains(/order/customer/name, 'Ada') and /order/@priority >= 5", '206 ns', '713 ns', '454 ns', '236 ns', '3.74 µs'],
        ["//price[@currency = 'EUR'] > 140", '321 ns', '5.67 µs wrong', '1.13 µs', '993 ns', '26.6 µs'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '379 ns', '5.26 µs', '610 ns', '242 ns', '27.8 µs'],
        ['/order/lines/line[@qty > 3]/price < 5', '385 ns', '1.02 µs', '838 ns', '387 ns', '4.55 µs'],
      ],
    },
    {
      title: 'Evaluate, medium document: an 88 KB catalogue of 600 items',
      rows: [
        ['string(/catalog/item[last()]/name)', '5.91 µs', '21.6 µs', '12.1 µs', '5.82 µs', '189 µs'],
        ['count(//*)', '20.9 µs', '576 µs', '30.7 µs', '4.76 µs', '2.80 ms'],
        ['sum(//price)', '26.9 µs', '485 µs', '37.9 µs', '20.4 µs', '2.50 ms'],
        ["//item[@sku = 'S0599']", '46.5 µs', '583 µs', '137 µs', '91.0 µs', '3.51 ms'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '45.3 µs', '138 µs', '93.2 µs', '49.8 µs', '373 µs'],
      ],
    },
    {
      title: 'Evaluate, large document: 2 MB, 50,000 records',
      rows: [
        ["count(//entry[@level = 'error'])", '3.01 ms', '33.0 ms', '9.40 ms', '4.37 ms', '108 ms'],
        ['/log/entry[1]/@id = /log/entry/@id', '1.17 ms', '12.4 ms', '1.31 ms', '1.22 ms', '51.0 ms'],
        ["boolean(//entry[@level = 'error'][msg = 'event 49997 on host47'])", '3.86 ms', '33.9 ms', '12.1 ms', '5.83 ms', '137 ms'],
      ],
    },
    {
      title: 'Parse the document, then evaluate',
      rows: [
        ["633 bytes, /order/@type = 'express'", '2.41 µs', '8.60 µs', '5.51 µs', '1.08 µs', '10.2 µs'],
        ['88 KB, string(/catalog/item[last()]/name)', '311 µs', '1.02 ms', '457 µs', '97.7 µs', '1.17 ms'],
        ["2 MB, count(//entry[@level = 'error'])", '14.5 ms', '69.0 ms', '24.9 ms', '8.25 ms', '156 ms'],
      ],
    },
    {
      title: 'Compile (uppsala has no compiled form)',
      rows: [
        ['/order/total > 100', '378 ns', '1.01 µs', '174 ns', '—', '12.3 µs'],
        ["/order/@type = 'express'", '421 ns', '1.10 µs', '210 ns', '—', '15.0 µs'],
        ['sum(//price)', '391 ns', '926 ns', '199 ns', '—', '20.1 µs'],
        ["//price[@currency = 'EUR'] > 140", '581 ns', '1.53 µs', '298 ns', '—', '19.2 µs'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '922 ns', '2.81 µs', '520 ns', '—', '67.9 µs'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '930 ns', '2.86 µs', '456 ns', '—', '39.5 µs'],
      ],
    },
  ];

  protected readonly run = `cargo bench -p xpath-compare     # every crate (libxml needs libxml2)
cargo run --release -p xpath-compare --bin comparison
cargo bench                         # xpath alone`;
}
