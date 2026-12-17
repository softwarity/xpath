import { Component } from '@angular/core';
import type { Row } from './table';


@Component({
  selector: 'app-language',
  template: `
    <h2>XPath 1.0</h2>

    <p>
      The whole of the
      <a href="https://www.w3.org/TR/1999/REC-xpath-19991116/" target="_blank" rel="noopener">
        W3C Recommendation of 16 November 1999</a>, and only it: no XPath 2.0 or later, no XSLT
      functions, no extension functions. A prefixed function name is an
      <code>UnknownFunction</code> error.
    </p>

    <h3>Axes</h3>

    <table>
      <thead><tr><th>Axis</th><th>Selects</th><th>Order</th></tr></thead>
      <tbody>
        @for (r of axes; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <div class="callout">
      In a reverse axis, <code>[1]</code> is the nearest node: <code>ancestor::*[1]</code> is the
      nearest element ancestor. Attributes and namespace nodes come after their element and before its children in
      document order, so the <code>following</code> axis of an attribute includes the element's
      children.
    </div>

    <h3>Abbreviations</h3>

    <table>
      <thead><tr><th>Written</th><th>Means</th></tr></thead>
      <tbody>
        @for (r of abbreviations; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td><code>{{ r[1] }}</code></td></tr>
        }
      </tbody>
    </table>

    <h3>Node tests</h3>

    <p>
      A name (<code>item</code>, <code>p:item</code>), <code>*</code> or <code>p:*</code> tests the
      principal node type of the axis: attributes on <code>attribute::</code>, namespace nodes on
      <code>namespace::</code>, elements everywhere else. <code>node()</code>, <code>text()</code>,
      <code>comment()</code> and <code>processing-instruction('target')</code> test the node type.
    </p>

    <h3>Operators, by increasing precedence</h3>

    <table>
      <thead><tr><th>Operators</th><th>Operands</th></tr></thead>
      <tbody>
        @for (r of operators; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td></tr>
        }
      </tbody>
    </table>

    <p>
      <code>*</code>, <code>and</code>, <code>or</code>, <code>div</code> and <code>mod</code> are
      operators only after an operand: <code>div div div</code> divides the <code>div</code> child by
      itself. A <code>-</code> inside a name belongs to it: <code>a-1</code> is an element name,
      <code>a - 1</code> a subtraction.
    </p>

    <h3>Comparisons</h3>

    <table>
      <thead><tr><th>Operands</th><th><code>=</code> and <code>!=</code></th><th><code>&lt;</code> <code>&lt;=</code> <code>&gt;</code> <code>&gt;=</code></th></tr></thead>
      <tbody>
        @for (r of comparisons; track r[0]) {
          <tr><td>{{ r[0] }}</td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <div class="callout warn">
      <strong>A node-set comparison is existential.</strong> <code>{{ existential[0] }}</code> is true
      if <em>some</em> price exceeds 100, and <code>{{ existential[1] }}</code> is true as soon as two
      prices differ. To test every node, negate the opposite: <code>{{ existential[2] }}</code>.
    </div>

    <h3>Conversions</h3>

    <table>
      <thead><tr><th>From</th><th>boolean()</th><th>number()</th><th>string()</th></tr></thead>
      <tbody>
        @for (r of conversions; track r[0]) {
          <tr><td>{{ r[0] }}</td><td>{{ r[1] }}</td><td>{{ r[2] }}</td><td>{{ r[3] }}</td></tr>
        }
      </tbody>
    </table>

    <p>
      Numbers are IEEE 754 doubles. <code>string()</code> of a number never uses an exponent and gives
      the shortest decimal that reads back to the same double: <code>0.1 + 0.2</code> is
      <code>0.30000000000000004</code>, <code>-0</code> is <code>0</code>, and the others are
      <code>NaN</code>, <code>Infinity</code> and <code>-Infinity</code>. <code>number()</code>
      accepts optional spaces, an optional minus sign and digits with an optional decimal point:
      <code>'1e3'</code>, <code>'+1'</code> and <code>'-'</code> are NaN.
    </p>

    <h3>The 27 core functions</h3>

    @for (group of functions; track group.title) {
      <h4>{{ group.title }}</h4>
      <table>
        <thead><tr><th>Function</th><th>Returns</th></tr></thead>
        <tbody>
          @for (f of group.rows; track f[0]) {
            <tr><td><code>{{ f[0] }}</code></td><td>{{ f[1] }}</td></tr>
          }
        </tbody>
      </table>
    }

    <p>
      Without an argument, <code>string()</code>, <code>number()</code>, <code>string-length()</code>,
      <code>normalize-space()</code>, <code>name()</code>, <code>local-name()</code> and
      <code>namespace-uri()</code> apply to the context node. Positions and lengths count characters
      (Unicode code points), not bytes or UTF-16 units.
    </p>
  `,
})
export class LanguageComponent {
  protected readonly axes: Row[] = [
    ['child', 'the children: elements, text, comments, processing instructions', 'document'],
    ['descendant', 'children, their children, and so on', 'document'],
    ['descendant-or-self', 'the node and its descendants', 'document'],
    ['parent', 'the parent; the owner element of an attribute or namespace node', 'document'],
    ['ancestor', 'parent, its parent, and so on up to the root', 'reverse'],
    ['ancestor-or-self', 'the node and its ancestors', 'reverse'],
    ['following-sibling', 'the next siblings (none for attributes)', 'document'],
    ['preceding-sibling', 'the previous siblings', 'reverse'],
    ['following', 'every node after this one, its descendants excepted', 'document'],
    ['preceding', 'every node before this one, its ancestors excepted', 'reverse'],
    ['attribute', 'the attributes of an element (namespace declarations are not attributes)', 'document'],
    ['namespace', 'one node per in-scope prefix binding, xml included', 'unspecified'],
    ['self', 'the node itself', 'document'],
  ];

  protected readonly abbreviations: Row[] = [
    ['item', 'child::item'],
    ['@id', 'attribute::id'],
    ['.', 'self::node()'],
    ['..', 'parent::node()'],
    ['//item', '/descendant-or-self::node()/child::item'],
    ['a//b', 'a/descendant-or-self::node()/child::b'],
    ['item[2]', 'item[position() = 2]'],
  ];

  protected readonly operators: Row[] = [
    ['or', 'booleans'],
    ['and', 'booleans'],
    ['=  !=', 'any type, see below'],
    ['<  <=  >  >=', 'any type, compared as numbers'],
    ['+  -', 'numbers'],
    ['*  div  mod', 'numbers; mod truncates like Java and C (-5 mod 2 = -1)'],
    ['- (unary)', 'a number'],
    ['|', 'node-sets'],
    ['/  //  [ ]', 'location paths and predicates'],
  ];

  protected readonly comparisons: Row[] = [
    ['node-set and node-set', 'some pair of string-values compares', 'some pair of numbers compares'],
    ['node-set and number', 'some node\'s number compares', 'some node\'s number compares'],
    ['node-set and string', 'some node\'s string-value compares', 'some node\'s number compares'],
    ['node-set and boolean', 'boolean(node-set) compares', 'both as numbers'],
    ['boolean and anything', 'both as booleans', 'both as numbers'],
    ['number and string', 'both as numbers', 'both as numbers'],
    ['string and string', 'as strings', 'both as numbers'],
  ];

  protected readonly existential = [
    '//price > 100',
    '//price != //price',
    'not(//price <= 100)',
  ];

  protected readonly conversions: Row[] = [
    ['node-set', 'not empty', 'number of its string()', 'string-value of the first node in document order, or ""'],
    ['string', 'not empty', 'the number it spells, or NaN', 'itself'],
    ['number', 'neither 0 nor NaN', 'itself', 'see below'],
    ['boolean', 'itself', '1 or 0', '"true" or "false"'],
  ];

  protected readonly functions: { title: string; rows: Row[] }[] = [
    {
      title: 'Node-set functions',
      rows: [
        ['last()', 'the context size'],
        ['position()', 'the context position'],
        ['count(node-set)', 'the number of nodes'],
        ['id(object)', 'always an empty node-set: IDs are declared by a DTD, and roxmltree exposes no attribute types'],
        ['local-name(node-set?)', 'the local part of the first node\'s name (a namespace node\'s prefix, a PI\'s target)'],
        ['namespace-uri(node-set?)', 'the namespace URI of the first node\'s name'],
        ['name(node-set?)', 'the qualified name, with the prefix used in the document'],
      ],
    },
    {
      title: 'String functions',
      rows: [
        ['string(object?)', 'conversion to string'],
        ['concat(string, string, string*)', 'concatenation of two or more strings'],
        ['starts-with(string, string)', 'whether the first starts with the second'],
        ['contains(string, string)', 'whether the first contains the second'],
        ['substring-before(string, string)', 'the part before the first occurrence, or ""'],
        ['substring-after(string, string)', 'the part after the first occurrence, or ""'],
        ['substring(string, number, number?)', 'characters from round(start), round(length) of them, with the Recommendation\'s NaN and infinity rules'],
        ['string-length(string?)', 'the number of characters'],
        ['normalize-space(string?)', 'trimmed, inner whitespace collapsed to single spaces'],
        ['translate(string, string, string)', 'character-by-character replacement; characters without a replacement are removed'],
      ],
    },
    {
      title: 'Boolean functions',
      rows: [
        ['boolean(object)', 'conversion to boolean'],
        ['not(boolean)', 'negation'],
        ['true(), false()', 'the constants'],
        ['lang(string)', 'whether the nearest xml:lang equals the argument or starts with it and a hyphen, ignoring case'],
      ],
    },
    {
      title: 'Number functions',
      rows: [
        ['number(object?)', 'conversion to number'],
        ['sum(node-set)', 'the sum of the nodes\' numbers'],
        ['floor(number), ceiling(number)', 'rounding down and up'],
        ['round(number)', 'the nearest integer, halves upwards; -0.5 gives -0'],
      ],
    },
  ];
}
