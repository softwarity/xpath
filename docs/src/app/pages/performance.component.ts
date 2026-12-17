import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';
import type { Row } from './table';


@Component({
  selector: 'app-performance',
  imports: [CodeComponent],
  template: `
    <h2>Performance</h2>

    <p>
      Criterion benchmarks, expression compiled once, mean time per evaluation on an Apple M5 Max,
      with the default step budget. Throughput is in evaluations per second, and in bytes of document
      per second when parsing is included.
    </p>

    @for (b of benches; track b.title) {
      <h3>{{ b.title }}</h3>
      <table>
        <thead><tr><th>Expression</th><th>Time</th><th>Throughput</th></tr></thead>
        <tbody>
          @for (r of b.rows; track r[0]) {
            <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
          }
        </tbody>
      </table>
    }

    <div class="callout">
      <strong>For a broker, the cost per message is parsing.</strong> Parsing a 633-byte message and
      matching a selector takes 2&nbsp;µs, of which the match is 0.07 to 0.4&nbsp;µs. Parse each
      message once, and evaluate every selector on the same <code>Document</code>.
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
  protected readonly benches: { title: string; rows: Row[] }[] = [
    {
      title: 'Small document: a 633-byte order message',
      rows: [
        ["/order/@type = 'express'", '68 ns', '14.7 M/s'],
        ['/order/total > 100', '113 ns', '8.9 M/s'],
        ["contains(/order/customer/name, 'Ada') and /order/@priority >= 5", '259 ns', '3.9 M/s'],
        ["//price[@currency = 'EUR'] > 140", '364 ns', '2.7 M/s'],
        ['/order/lines/line[@qty > 3]/price < 5', '394 ns', '2.5 M/s'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '421 ns', '2.4 M/s'],
      ],
    },
    {
      title: 'Medium document: an 88 KB catalogue of 600 items',
      rows: [
        ['string(/catalog/item[last()]/name)', '6.4 µs', '157,000 /s'],
        ['string-length(/)', '17.7 µs', '56,000 /s'],
        ['count(//*)', '22.4 µs', '45,000 /s'],
        ['sum(//price)', '29.5 µs', '34,000 /s'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '50.8 µs', '20,000 /s'],
        ["//item[@sku = 'S0599']", '54.0 µs', '18,500 /s'],
      ],
    },
    {
      title: 'Parsing and matching, per document',
      rows: [
        ["633 bytes, /order/@type = 'express'", '2.03 µs', '297 MiB/s'],
        ["88 KB, //item[@sku = 'S0599']", '317 µs', '264 MiB/s'],
      ],
    },
    {
      title: 'Compilation',
      rows: [
        ['string-length(/)', '0.22 µs', ''],
        ['/order/total > 100', '0.32 µs', ''],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '0.91 µs', ''],
      ],
    },
  ];

  protected readonly run = `cargo bench`;
}
