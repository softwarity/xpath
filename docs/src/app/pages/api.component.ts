import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';
import type { Row } from './table';


@Component({
  selector: 'app-api',
  imports: [CodeComponent],
  template: `
    <h2>API</h2>

    <p>
      The essentials, type by type. Every public item is documented with an example on
      <a href="https://docs.rs/xpath" target="_blank" rel="noopener">docs.rs</a>.
    </p>

    @for (t of types; track t.name) {
      <h3><code>{{ t.name }}</code></h3>
      <p>{{ t.about }}</p>
      <table>
        <thead><tr><th>Member</th><th>Description</th></tr></thead>
        <tbody>
          @for (m of t.members; track m[0]) {
            <tr><td><code>{{ m[0] }}</code></td><td>{{ m[1] }}</td></tr>
          }
        </tbody>
      </table>
      @if (t.example) {
        <app-code lang="rust" [code]="t.example" />
      }
    }
  `,
})
export class ApiComponent {
  protected readonly types: { name: string; about: string; members: Row[]; example?: string }[] = [
    {
      name: 'XPath',
      about:
        'A compiled expression: Send + Sync, cheap to clone (a reference count). Every evaluation method takes anything that converts into a Context.',
      members: [
        ['XPath::compile(&str) -> Result<XPath, Error>', 'compile without namespace bindings (xml is always bound)'],
        ['XPath::compile_with(&str, &Namespaces) -> Result<XPath, Error>', 'compile, resolving prefixes through the map'],
        ['evaluate(ctx) -> Result<Value, Error>', 'the result, of whichever type'],
        ['matches(ctx) -> Result<bool, Error>', 'boolean() of the result: the selector case'],
        ['string(ctx) -> Result<String, Error>', 'string() of the result'],
        ['number(ctx) -> Result<f64, Error>', 'number() of the result'],
        ['nodes(ctx) -> Result<Vec<XPathNode>, Error>', 'the node-set, in document order'],
        ['source() -> &str', 'the expression text; also Display, Debug and FromStr'],
      ],
    },
    {
      name: 'Context',
      about:
        'The context node, the variable bindings and the limits. A &Document, a &roxmltree::Document, a roxmltree::Node (or a &Node) and an XPathNode all convert into a Context with no variables and the default limits.',
      members: [
        ['Context::new(node)', 'the context node; position and size are 1'],
        ['with_variables(&Variables)', 'the values of $variables'],
        ['with_limits(Limits)', 'replaces the default step budget'],
        ['node()', 'the context node'],
      ],
      example: `let ctx = Context::new(doc.root_element())
    .with_variables(&vars)
    .with_limits(Limits::default().with_max_steps(100_000));
let ok = selector.matches(ctx)?;`,
    },
    {
      name: 'Limits',
      about:
        'The step budget of one evaluation. A step is a node visited, a predicate test, or 16 bytes of string read or produced: the budget bounds both time and memory.',
      members: [
        ['Limits::DEFAULT_MAX_STEPS', '10,000,000 steps'],
        ['Limits::default()', 'a budget of DEFAULT_MAX_STEPS'],
        ['Limits::unlimited()', 'no limit (for trusted expressions and documents)'],
        ['with_max_steps(u64), max_steps()', 'set and read the budget'],
      ],
    },
    {
      name: 'Value',
      about: 'The four XPath types.',
      members: [
        ['Value::Nodes(Vec<XPathNode>)', 'a node-set, in document order, without duplicates'],
        ['Value::String(String)', 'a string'],
        ['Value::Number(f64)', 'a number'],
        ['Value::Boolean(bool)', 'a boolean'],
        ['to_boolean(), to_number(), to_xpath_string()', 'the XPath conversions'],
        ['as_nodes(), type_name()', 'the node-set if it is one; "node-set", "string"…'],
      ],
    },
    {
      name: 'XPathNode',
      about:
        'A node of the XPath data model: a roxmltree node, or an attribute or namespace node designated by its element. Copy, and ordered in document order.',
      members: [
        ['node_type() -> NodeType', 'Root, Element, Attribute, Namespace, Text, Comment, ProcessingInstruction'],
        ['name(), local_name(), namespace_uri()', 'the parts of the expanded name'],
        ['string_value()', 'the string-value of section 5'],
        ['parent()', 'the parent; the owner element for attributes and namespace nodes'],
        ['as_node(), attribute(), namespace()', 'the underlying roxmltree node, attribute or binding'],
      ],
    },
    {
      name: 'Namespaces',
      about:
        'Prefix-to-URI bindings for compilation. Unprefixed names always mean the null namespace; xml is always bound.',
      members: [
        ['Namespaces::new().with(prefix, uri)', 'builder form; a binding no expression could use (not an NCName, xmlns, an empty URI, xml to another URI) is ignored'],
        ['insert(prefix, uri), get(prefix)', 'map form; also FromIterator<(prefix, uri)>'],
      ],
    },
    {
      name: 'Variables',
      about:
        'Values of $variables. A Variables holding only strings, numbers and booleans works with any document.',
      members: [
        ['set(name, value), with(name, value)', '$name; the value is anything that converts into a Value (f64, bool, &str, String, Vec<XPathNode>)'],
        ['set_ns(uri, local, value)', '$p:local, with p bound to uri at compile time'],
        ['get(name)', 'the bound value'],
      ],
    },
    {
      name: 'Document',
      about: 'A parsed document, with limits enforced. Thin wrapper over roxmltree::Document.',
      members: [
        ['Document::parse(&str)', 'with the default ParseOptions'],
        ['Document::parse_with(&str, &ParseOptions)', 'with explicit limits'],
        ['ParseOptions', 'max_size, max_depth, max_nodes, max_namespaces, max_attributes, allow_dtd; with_… builders and DEFAULT_… constants; #[non_exhaustive], so built from default()'],
        ['DocumentError', 'TooLarge, TooDeep, TooManyNodes, TooManyNamespaces, TooManyAttributes, DtdNotAllowed, or Xml (malformed, or an undeclared entity); #[non_exhaustive], like its variants with fields'],
        ['root(), root_element(), as_roxmltree(), as_ref()', 'access to the tree'],
        ['From<roxmltree::Document>', 'wraps a tree parsed elsewhere'],
      ],
    },
    {
      name: 'MAX_NESTING, XML_NAMESPACE, NodeType',
      about: 'Constants and the node types.',
      members: [
        ['MAX_NESTING = 32', 'nesting levels of an expression, the whole expression being level 1'],
        ['XML_NAMESPACE', 'the URI bound to the xml prefix'],
        ['NodeType', 'Root, Element, Attribute, Namespace, Text, Comment, ProcessingInstruction'],
      ],
    },
    {
      name: 'Error',
      about: 'Why an expression could not be compiled or evaluated.',
      members: [
        ['kind() -> ErrorKind', 'Syntax, UnknownFunction, ArgumentCount, UnknownPrefix, TooDeep, Type, UnknownVariable, LimitExceeded (#[non_exhaustive]: match it with a wildcard arm)'],
        ['position() -> Option<usize>', 'byte offset in the expression; None only for LimitExceeded'],
        ['message() -> &str', 'the description; Display adds "at byte N"'],
      ],
    },
  ];
}
