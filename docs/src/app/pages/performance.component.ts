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
      5&nbsp;% of it. The machine was under load during the runs: times are higher than on an idle one,
      the crates were measured in turn, and their ratios are what to read.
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
      matching a selector takes under 3&nbsp;µs, of which the match is 0.1 to 0.5&nbsp;µs. Parse each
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

  protected readonly quadratic: Row = ['1.5 ms', 'over 20 s', '1.2 s', 'over 20 s', 'over 20 s'];

  /** Times; "wrong" marks a wrong result. */
  protected readonly benches: { title: string; rows: Row[] }[] = [
    {
      title: 'Evaluate, small document: a 633-byte order message',
      rows: [
        ["/order/@type = 'express'", '106 ns', '303 ns', '227 ns', '125 ns', '1.94 µs'],
        ['/order/total > 100', '164 ns', '406 ns', '280 ns', '151 ns', '2.14 µs'],
        ["contains(/order/customer/name, 'Ada') and /order/@priority >= 5", '326 ns', '875 ns', '640 ns', '292 ns', '5.04 µs'],
        ["//price[@currency = 'EUR'] > 140", '479 ns', '8.07 µs wrong', '1.55 µs', '939 ns', '28.7 µs'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '505 ns', '6.74 µs', '727 ns', '298 ns', '33.4 µs'],
        ['/order/lines/line[@qty > 3]/price < 5', '505 ns', '1.05 µs', '882 ns', '410 ns', '4.90 µs'],
      ],
    },
    {
      title: 'Evaluate, medium document: an 88 KB catalogue of 600 items',
      rows: [
        ['string(/catalog/item[last()]/name)', '6.80 µs', '24.8 µs', '14.7 µs', '7.33 µs', '230 µs'],
        ['count(//*)', '36.2 µs', '1.03 ms', '58.6 µs', '5.41 µs', '3.14 ms'],
        ['sum(//price)', '34.6 µs', '526 µs', '38.5 µs', '20.8 µs', '2.84 ms'],
        ["//item[@sku = 'S0599']", '59.1 µs', '617 µs', '152 µs', '98.3 µs', '3.83 ms'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '60.0 µs', '150 µs', '105 µs', '54.0 µs', '405 µs'],
      ],
    },
    {
      title: 'Evaluate, large document: 2 MB, 50,000 records',
      rows: [
        ["count(//entry[@level = 'error'])", '3.59 ms', '24.6 ms', '9.30 ms', '4.35 ms', '105 ms'],
        ['/log/entry[1]/@id = /log/entry/@id', '1.27 ms', '13.6 ms', '3.05 ms', '2.07 ms', '78.2 ms'],
        ["boolean(//entry[@level = 'error'][msg = 'event 49997 on host47'])", '6.27 ms', '57.2 ms', '27.7 ms', '10.1 ms', '202 ms'],
      ],
    },
    {
      title: 'Parse the document, then evaluate',
      rows: [
        ["633 bytes, /order/@type = 'express'", '2.73 µs', '9.40 µs', '7.79 µs', '1.24 µs', '11.4 µs'],
        ['88 KB, string(/catalog/item[last()]/name)', '324 µs', '1.03 ms', '450 µs', '98.3 µs', '1.18 ms'],
        ["2 MB, count(//entry[@level = 'error'])", '20.4 ms', '99.9 ms', '41.3 ms', '12.2 ms', '207 ms'],
      ],
    },
    {
      title: 'Compile (uppsala has no compiled form)',
      rows: [
        ['/order/total > 100', '425 ns', '1.10 µs', '191 ns', '—', '13.8 µs'],
        ["/order/@type = 'express'", '436 ns', '1.19 µs', '218 ns', '—', '15.4 µs'],
        ['sum(//price)', '502 ns', '1.32 µs', '332 ns', '—', '26.8 µs'],
        ["//price[@currency = 'EUR'] > 140", '631 ns', '1.67 µs', '316 ns', '—', '22.6 µs'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '1.15 µs', '3.29 µs', '622 ns', '—', '79.8 µs'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '2.05 µs', '6.78 µs', '580 ns', '—', '47.4 µs'],
      ],
    },
  ];

  protected readonly run = `cargo bench -p xpath-compare     # every crate (libxml needs libxml2)
cargo run --release -p xpath-compare --bin comparison
cargo bench                         # xpath alone`;
}
