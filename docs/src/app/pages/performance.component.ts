import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

@Component({
  selector: 'app-performance',
  imports: [CodeComponent],
  template: `
    <h2>Performance</h2>

    <p>
      Criterion benchmarks, expression compiled once, mean time per evaluation on an Apple M5 Max.
      Throughput is the document's size divided by the time.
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
      matching a selector takes 1.9&nbsp;µs, of which the match is 0.06 to 0.35&nbsp;µs. Parse each
      message once, and evaluate every selector on the same <code>Document</code>.
    </div>

    <h3>What makes it fast</h3>

    <ul>
      <li>Compilation resolves names, prefixes and function calls once; evaluation never looks a name up.</li>
      <li><code>//item[p]</code> runs as <code>descendant::item[p]</code> when <code>p</code> does not depend on the position, instead of visiting every node twice.</li>
      <li>Descendant steps skip context nodes already inside an earlier one's subtree, and results are only sorted when they are out of order.</li>
      <li>String-values and literals are borrowed or shared instead of copied, and <code>[n]</code> picks the n-th node without evaluating anything.</li>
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
        ["/order/@type = 'express'", '63 ns', '9,574 MiB/s'],
        ['/order/total > 100', '114 ns', '5,308 MiB/s'],
        ["contains(/order/customer/name, 'Ada') and /order/@priority >= 5", '211 ns', '2,864 MiB/s'],
        ["//price[@currency = 'EUR'] > 140", '287 ns', '2,106 MiB/s'],
        ['/order/lines/line[@qty > 3]/price < 5', '342 ns', '1,764 MiB/s'],
        ['count(//line) = 3 and sum(//line/@qty) = 8', '342 ns', '1,763 MiB/s'],
        ["parse + /order/@type = 'express'", '1.91 µs', '317 MiB/s'],
      ],
    },
    {
      title: 'Medium document: an 88 KB catalogue of 600 items',
      rows: [
        ['string(/catalog/item[last()]/name)', '8.3 µs', '10,075 MiB/s'],
        ['string-length(/)', '15.4 µs', '5,444 MiB/s'],
        ['count(//*)', '17.8 µs', '4,690 MiB/s'],
        ['sum(//price)', '26.1 µs', '3,200 MiB/s'],
        ["//item[@sku = 'S0599']", '46.4 µs', '1,799 MiB/s'],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '47.7 µs', '1,753 MiB/s'],
        ["parse + //item[@sku = 'S0599']", '253 µs', '330 MiB/s'],
      ],
    },
    {
      title: 'Compilation',
      rows: [
        ['/order/total > 100', '0.34 µs', ''],
        ["count(/catalog/item[@category = 'garden'][price > 100])", '0.96 µs', ''],
      ],
    },
  ];

  protected readonly run = `cargo bench`;
}
