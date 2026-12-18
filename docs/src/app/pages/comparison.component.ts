import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { smallest } from './best';
import type { Row } from './table';

/** yes · partly · no. */
type Mark = 'yes' | 'part' | 'no';

interface Feature {
  name: string;
  /** xpath, sxd-xpath, libxml, uppsala, xee-xpath. */
  marks: [Mark, Mark, Mark, Mark, Mark];
  note?: string;
}

/** A row and the indexes of its best cells, chosen by hand. */
interface Judged {
  cells: Row;
  best: readonly number[];
}

@Component({
  selector: 'app-comparison',
  imports: [RouterLink],
  template: `
    <h2>xpath and the other crates</h2>
    <p>
      The Rust crates that evaluate XPath besides this one are
      <a href="https://crates.io/crates/sxd-xpath" target="_blank" rel="noopener">sxd-xpath</a> 0.4.2,
      <a href="https://crates.io/crates/libxml" target="_blank" rel="noopener">libxml</a> 0.3.28 (the bindings of
      libxml2, here 2.15.4), <a href="https://crates.io/crates/uppsala" target="_blank" rel="noopener">uppsala</a>
      0.12.4 and <a href="https://crates.io/crates/xee-xpath" target="_blank" rel="noopener">xee-xpath</a> 0.1.5,
      which implements XPath 3.1. What each covers of XPath 1.0, what it offers, how it behaves on hostile
      input, the memory it takes, and what it brings along. Every figure below is measured by the
      <code>compare</code> crate of the repository; the best of each row is in green.
    </p>

    <h3>The standard</h3>
    <p>
      The hand-written corpus of the <a routerLink="/conformance">differential tests</a>, 388 expressions on 6
      documents, evaluated by each crate and compared with xpath, whose every result is checked against
      libxml2 and every difference with libxml2 against the specification. Node-sets are compared as sets
      of string-values: the order of attributes and namespace nodes is left to each implementation.
    </p>
    <table>
      <thead>
        <tr><th></th>@for (c of crates; track c) {<th class="num">{{ c }}</th>}</tr>
      </thead>
      <tbody>
        @for (r of standard; track r.cells[0]) {
          <tr>
            <td>{{ r.cells[0] }}</td>
            @for (t of r.cells.slice(1); track $index; let i = $index) {
              <td class="num" [class.best]="r.best.includes(i)">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>The kinds of departures, each checked against the specification with a minimal example:</p>
    <ul>
      <li>
        <strong>libxml2</strong>: numbers written with too many digits (<code>string(0.1 + 0.2)</code>) and
        read with exponents (<code>number('1e2')</code>); the <code>following</code> axis of an attribute or a
        namespace node; namespace nodes after the attributes; a namespace node for <code>xmlns=""</code>.
      </li>
      <li>
        <strong>uppsala</strong>: <code>(//para)[1]</code> and <code>(…)/step</code> refused;
        <code>processing-instruction('name')</code> refused; no namespace axis; no type errors
        (<code>count(1)</code> is 0); the <code>following</code> axis of an attribute;
        <code>id()</code> selects any <code>id</code> attribute, without a DTD.
      </li>
      <li>
        <strong>sxd-xpath</strong>: no <code>id()</code> nor <code>lang()</code>; <code>!=</code> on node-sets
        (<code>//nothing != ''</code> is true); node-sets compared with booleans and with
        <code>&lt;</code>, <code>&gt;</code> (<code>//price &gt; 140</code> false when a price is 149);
        <code>number('+1')</code> is 1; <code>string(-0)</code> is <code>-0</code>; adjacent text and CDATA
        not merged; <code>xmlns=""</code> ignored; namespace nodes missing; the <code>following</code> axis of
        an attribute.
      </li>
      <li>
        <strong>xee-xpath</strong> implements XPath 3.1, whose rules differ from 1.0 on purpose: no namespace
        axis, an error for an integer divided by zero or for comparing a string with a boolean, numbers
        typed as integers and decimals. Not departures, but a 1.0 expression may not give its 1.0 result.
      </li>
    </ul>

    <h3>Features</h3>
    <table>
      <thead>
        <tr><th></th>@for (c of crates; track c) {<th>{{ c }}</th>}</tr>
      </thead>
      <tbody>
        @for (f of features; track f.name) {
          <tr>
            <td>{{ f.name }}@if (f.note) {<br /><small>{{ f.note }}</small>}</td>
            @for (m of f.marks; track $index) {
              <td [class]="'mark ' + m">{{ label[m] }}</td>
            }
          </tr>
        }
      </tbody>
    </table>

    <h3>Hostile input</h3>
    <p>
      An expression and a document from a client, on a thread with the usual 2&nbsp;MiB stack, with each
      crate's defaults. Each case runs in a process of its own, stopped after 20&nbsp;s; the memory is the
      peak resident size it added. A crash here is a stack overflow, which aborts the whole process: a
      server cannot catch it. In green, the crates that end the case at once with a right answer or a
      refusal.
    </p>
    <table>
      <thead>
        <tr><th>Case</th>@for (c of crates; track c) {<th>{{ c }}</th>}</tr>
      </thead>
      <tbody>
        @for (r of hostile; track r.cells[0]) {
          <tr>
            <td>{{ r.cells[0] }}</td>
            @for (t of r.cells.slice(1); track $index; let i = $index) {
              <td [class.best]="r.best.includes(i)">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>
      xpath stops each case on one of its <a routerLink="/safety">limits</a> and returns an error, or
      refuses the document or the expression; the limits are settable. uppsala's limit counts the nodes an
      evaluation visits, not the strings it builds. libxml parses in recovery mode by default: a document
      too deep or with too many entities is cut short without an error, and its strings stop at 10⁹
      characters.
    </p>

    <h3>Memory</h3>
    <p>
      The peak resident size a process adds to parse the 2&nbsp;MB document of the benchmarks (50,000
      records) and evaluate <code>count(//entry[&#64;level = 'error'])</code> on it: mostly the document's tree.
    </p>
    <table>
      <thead>
        <tr><th></th>@for (c of crates; track c) {<th class="num">{{ c }}</th>}</tr>
      </thead>
      <tbody>
        <tr>
          <td>Peak memory</td>
          @for (t of memory; track $index; let i = $index) {
            <td class="num" [class.best]="smallest(memory)[i]">{{ t }}</td>
          }
        </tr>
      </tbody>
    </table>

    <h3>Speed</h3>
    <p>
      Compilation and evaluation, on small, medium and large documents, with the fastest of each row in
      green: see <a routerLink="/performance">Performance</a>.
    </p>

    <h3>What comes along</h3>
    <table>
      <thead>
        <tr><th></th>@for (c of crates; track c) {<th>{{ c }}</th>}</tr>
      </thead>
      <tbody>
        @for (r of project; track r.cells[0]) {
          <tr>
            <td>{{ r.cells[0] }}</td>
            @for (t of r.cells.slice(1); track $index; let i = $index) {
              <td [class.best]="r.best.includes(i)">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
  `,
})
export class ComparisonComponent {
  protected readonly crates = ['xpath', 'sxd-xpath', 'libxml', 'uppsala', 'xee-xpath'];
  protected readonly label: Record<Mark, string> = { yes: '✓', part: 'partly', no: '—' };
  protected readonly smallest = smallest;

  protected readonly standard: Judged[] = [
    { cells: ['XPath version', '1.0', '1.0', '1.0', '1.0', '3.1'], best: [] },
    {
      cells: ['Same result as the reference (2,328 cases)', '2,328', '2,172', '2,262', '2,207', '1,871'],
      best: [0],
    },
    { cells: ['Valid expressions refused', '0', '45', '0', '48', '328'], best: [0, 2] },
    { cells: ['Kinds of departures from XPath 1.0', '0', '10', '5', '6', 'XPath 3.1'], best: [0] },
  ];

  protected readonly features: Feature[] = [
    { name: 'The 13 axes, namespace included', marks: ['yes', 'part', 'yes', 'no', 'no'], note: 'sxd-xpath misses namespace nodes; XPath 3.1 makes the namespace axis optional' },
    { name: 'The 27 functions of the core library', marks: ['yes', 'part', 'yes', 'yes', 'yes'], note: 'sxd-xpath: no id() nor lang()' },
    { name: 'Compiled once, evaluated many times', marks: ['yes', 'yes', 'yes', 'part', 'yes'], note: 'uppsala caches the expression by its text in an evaluator' },
    { name: 'Compiled form shared between threads (Send + Sync)', marks: ['yes', 'no', 'no', 'yes', 'no'], note: 'checked by the compiler; uppsala: its evaluator' },
    { name: 'Errors with the position in the expression', marks: ['yes', 'no', 'no', 'no', 'yes'] },
    { name: 'Wrong arity and types refused at compilation', marks: ['yes', 'no', 'no', 'part', 'yes'], note: 'count(/a, 1): sxd-xpath and libxml accept it; uppsala refuses it when evaluating' },
    { name: 'Variables', marks: ['yes', 'yes', 'no', 'no', 'yes'], note: 'libxml2 has them; the crate does not expose them' },
    { name: 'A bound on the work of an evaluation, settable', marks: ['yes', 'no', 'no', 'part', 'no'], note: 'uppsala counts node visits, not strings' },
    { name: 'Bounds on the document: size, depth, nodes, attributes', marks: ['yes', 'no', 'part', 'part', 'no'], note: 'libxml2 and uppsala: depth and entities' },
    { name: 'Evaluation on a roxmltree document you already have', marks: ['yes', 'no', 'no', 'no', 'no'] },
    { name: 'Pure Rust, no unsafe code', marks: ['yes', 'part', 'no', 'part', 'yes'], note: 'forbidden in xpath; unsafe in sxd-document and uppsala; libxml calls C' },
  ];

  protected readonly hostile: Judged[] = [
    {
      cells: ['count(//a[. = //a]) on 20,000 elements (quadratic)', '26 ms: step limit', 'still running after 20 s', '3.5 s', '0.7 ms: visit limit', 'still running after 20 s'],
      best: [0, 3],
    },
    {
      cells: ['concat() of 100 copies of a 10 MB text', '17 ms, 51 MB: step limit', '0.2 s, 2.1 GB', '1.3 s, 8.2 GB, a wrong length', '0.4 s, 3.0 GB', '0.6 s, 5.0 GB'],
      best: [0],
    },
    {
      cells: ['An expression of 20,000 nested parentheses', '0.03 ms: refused', 'crashes', '0.1 ms: refused', '0.4 ms: refused', 'still running after 20 s'],
      best: [0, 2, 3],
    },
    {
      cells: ['count(//a) on a document 100,000 elements deep', '3.9 ms: refused', '11 s', '0.07 ms: 256, cut short without an error', '0.02 ms: refused', '3.3 s'],
      best: [0, 3],
    },
    {
      cells: ['count(//@*) on an element with 50,000 attributes', '0.01 ms: refused', '2.3 s', '9.1 ms', '1.6 s', '3.7 s'],
      best: [0, 2],
    },
    {
      cells: ['A billion laughs: nested entities', '0.01 ms: refused (DTD)', '0.02 ms: refused (no DTD support)', '0.6 ms: cut short without an error', '7.0 ms: refused (expansion limit)', '0.04 ms: refused (no DTD support)'],
      best: [0, 1, 3, 4],
    },
  ];

  protected readonly memory: Row = ['18 MB', '85 MB', '45 MB', '15 MB', '93 MB'];

  protected readonly project: Judged[] = [
    { cells: ['Runtime dependencies (crates)', '2', '3', '1, and libxml2 in C', '0', '151'], best: [3] },
    { cells: ['Latest release', 'December 2026', 'October 2018', 'November 2026', 'December 2026', 'August 2025'], best: [] },
    { cells: ['License', 'MIT OR Apache-2.0', 'MIT OR Apache-2.0 (sxd-document: MIT)', 'MIT', 'BSD-2-Clause', 'MIT'], best: [] },
    { cells: ['Minimum supported Rust version', '1.88, stated and tested', 'not stated', '1.88, stated', 'not stated', 'not stated'], best: [0] },
    { cells: ['Edition', '2024', '2015', '2024', '2021', '2021'], best: [] },
  ];
}
