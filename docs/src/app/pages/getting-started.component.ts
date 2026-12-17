import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { CodeComponent } from '../code/code.component';

@Component({
  selector: 'app-getting-started',
  imports: [CodeComponent, RouterLink],
  template: `
    <h2>Getting started</h2>

    <div class="callout">
      <strong>Why this crate.</strong> It was written for
      <a href="https://softwarity.github.io/kalahari/" target="_blank" rel="noopener">Kalahari</a>, an AMQP 1.0
      and MQTT message broker in Rust that speaks the Apache Artemis dialect. Artemis lets a consumer
      filter messages with <code>XPATH '…'</code> selectors over XML bodies, evaluated by Java's XPath 1.0
      implementation, so Kalahari needed the same language, with the same answers, on documents and
      expressions it cannot trust. The crate knows nothing about brokers: it is a general XPath 1.0
      evaluator, and Kalahari is its first user.
    </div>

    <app-code lang="toml" [code]="install" />

    <p>
      One runtime dependency, <code>roxmltree</code>, which the crate re-exports as
      <code>xpath::roxmltree</code>. Rust 1.88 or later, edition 2024.
    </p>

    <h3>Compile once, evaluate many times</h3>

    <p>
      <code>XPath::compile</code> parses the expression, resolves its prefixes and checks its static
      types. The compiled <code>XPath</code> is <code>Send + Sync</code>, and cloning it only bumps a
      reference count: compile a selector when it is registered, then evaluate it on every document.
    </p>

    <app-code lang="rust" [code]="selector" />

    <h3>The four result types</h3>

    <p>
      <code>evaluate</code> returns a <code>Value</code>: a node-set (in document order, without
      duplicates), a string, a number or a boolean. The other methods convert the result exactly as the
      XPath functions of the same names do.
    </p>

    <table>
      <thead>
        <tr><th>Method</th><th>Returns</th><th>Conversion</th></tr>
      </thead>
      <tbody>
        @for (m of methods; track m[0]) {
          <tr><td><code>{{ m[0] }}</code></td><td><code>{{ m[1] }}</code></td><td>{{ m[2] }}</td></tr>
        }
      </tbody>
    </table>

    <app-code lang="rust" [code]="results" />

    <h3>Namespaces</h3>

    <p>
      In XPath 1.0, prefixes come from the evaluation context, not from the document: bind them when
      compiling. An unprefixed name always means the null namespace, never the document's default one.
    </p>

    <app-code lang="rust" [code]="namespaces" />

    <h3>Context node, variables and limits</h3>

    <p>
      The context node can be a document (its root), any <code>roxmltree::Node</code>, or a node
      returned by an earlier evaluation, attributes included. A <code>Context</code> adds variables
      and resource limits.
    </p>

    <app-code lang="rust" [code]="context" />

    <div class="callout">
      <strong>Errors carry a byte position.</strong> Everything that can be checked without a document
      is checked by <code>compile</code>: syntax, unknown functions, argument counts, undeclared
      prefixes and node-set type errors. Evaluation can then fail only on an unbound or ill-typed
      variable, on the <a routerLink="/safety">step budget</a>, or, for <code>nodes()</code>, on a
      result that is not a node-set.
    </div>

    <app-code lang="rust" [code]="errors" />
  `,
})
export class GettingStartedComponent {
  protected readonly install = `[dependencies]
xpath = "0.1"`;

  protected readonly selector = `use xpath::{Document, XPath};

// When the subscription is created:
let selector = XPath::compile("/order[@type = 'express']/total > 100")?;

// For each message:
let doc = Document::parse(body)?;
if selector.matches(&doc)? {
    deliver(message);
}`;

  protected readonly methods: [string, string, string][] = [
    ['evaluate(ctx)', 'Result<Value, Error>', 'none: the value as computed'],
    ['matches(ctx)', 'Result<bool, Error>', 'boolean(): a node-set matches if it is not empty'],
    ['string(ctx)', 'Result<String, Error>', 'string(): the first node in document order for a node-set'],
    ['number(ctx)', 'Result<f64, Error>', 'number(): NaN for a string that does not spell a number'],
    ['nodes(ctx)', 'Result<Vec<XPathNode>, Error>', 'none: a type error if the result is not a node-set'],
  ];

  protected readonly results = `use xpath::{Document, Value, XPath};

let doc = Document::parse(r#"<cart><item sku="A">2.50</item><item sku="B">7</item></cart>"#)?;

assert_eq!(XPath::compile("sum(//item)")?.number(&doc)?, 9.5);
assert_eq!(XPath::compile("string(//item[2]/@sku)")?.string(&doc)?, "B");
assert_eq!(XPath::compile("count(//item) * 2")?.evaluate(&doc)?, Value::Number(4.0));

for item in XPath::compile("//item[. > 5]")?.nodes(&doc)? {
    println!("{} = {}", item.name(), item.string_value());
}`;

  protected readonly namespaces = `use xpath::{Document, Namespaces, XPath};

let ns = Namespaces::new()
    .with("s", "http://schemas.xmlsoap.org/soap/envelope/")
    .with("o", "urn:orders");
let body = XPath::compile_with("/s:Envelope/s:Body/o:order/@id", &ns)?;

let doc = Document::parse(r#"
  <soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
    <soap:Body><order xmlns="urn:orders" id="42"/></soap:Body>
  </soap:Envelope>"#)?;
assert_eq!(body.string(&doc)?, "42");`;

  protected readonly context = `use xpath::{Context, Limits, Variables, XPath};

let mut vars = Variables::new();
vars.set("min", 100.0).set("region", "EU");

let rule = XPath::compile("total > $min and customer/@region = $region")?;

let order = doc.root_element();           // a roxmltree::Node
let ctx = Context::new(order)
    .with_variables(&vars)
    .with_limits(Limits::default().with_max_steps(1_000_000));
assert!(rule.matches(ctx)?);`;

  protected readonly errors = `use xpath::{ErrorKind, XPath};

let err = XPath::compile("//order[@total > ]").unwrap_err();
assert_eq!(err.kind(), ErrorKind::Syntax);
assert_eq!(err.position(), Some(17));
println!("{err}");   // expected an expression, found ']' at byte 17`;
}
