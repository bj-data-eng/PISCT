Rules in this section:
- TS-JSDOC-VS-COMMENTS: JSDoc documents for users; line comments explain implementation
- TS-DOCUMENT-EXPORTS: Exported symbols have JSDoc
- TS-COMMENTS-ADD-INFORMATION: Comments say what the code does not
- TS-NO-JSDOC-TYPES: JSDoc does not repeat what TypeScript already declares
- TS-JSDOC-FORM: JSDoc is well-formed Markdown with one tag per line
- TS-DEPRECATION: Deprecated symbols say what to use instead

# Documentation



## JSDoc documents for users; line comments explain implementation (TS-JSDOC-VS-COMMENTS) { #TS-JSDOC-VS-COMMENTS }

<why>tools and readers find the right text.</why>

Use `/** … */` JSDoc for documentation: what someone using the code should read. Editors and documentation generators understand it. Use `//` line comments for notes about the implementation itself.

A comment that spans several lines is written as several `//` lines, indented with the code. Do not use `/* … */` block comments for prose, and do not draw boxes around comments with asterisks or other characters.

```ts
/** Returns the nodes that have no incoming edges. */
function sources(graph: Graph): Node[] {
  // Edges are stored by target, so a node absent from the index
  // has nothing flowing into it.
  return graph.nodes.filter((node) => !graph.incoming.has(node.id));
}
```

**Strength:** must. **Enforced by:** *review*. **Source:** [JSDoc versus comments](https://google.github.io/styleguide/tsguide.html#jsdoc-vs-comments), [Multi-line comments](https://google.github.io/styleguide/tsguide.html#multi-line-comments).



## Exported symbols have JSDoc (TS-DOCUMENT-EXPORTS) { #TS-DOCUMENT-EXPORTS }

<why>an API usable without reading its source.</why>

Every top-level export has a JSDoc comment written for its users. Also document any property or method, exported or not, whose purpose is not obvious from its name.

- A **class** comment tells the reader how and when to use the class and anything they must know to use it correctly.
- A **function or method** description starts with a verb phrase in the third person, as if preceded by "This method …": "Returns the selected node." Parameter and return descriptions may be left out when the name, the type and the description make them obvious.
- A **parameter property** is documented with an `@param` tag on the constructor; an ordinary field with a JSDoc comment on the field.

A symbol exported only so that tooling can find it needs no comment.

```ts
/** Lays out a pipeline graph on the canvas. */
export class Layout {
  /**
   * @param spacing Gap between node columns, in pixels.
   */
  constructor(private readonly spacing: number) {}

  /** Returns the position assigned to `node`, or undefined before the first run. */
  positionOf(node: NodeId): Point | undefined { … }
}
```

**Strength:** must for exports; should for unclear internals. **Enforced by:** *review*. **Source:** [Document all top-level exports of modules](https://google.github.io/styleguide/tsguide.html#document-all-top-level-exports-of-modules), [Class comments](https://google.github.io/styleguide/tsguide.html#jsdoc-class-comments), [Method and function comments](https://google.github.io/styleguide/tsguide.html#method-and-function-comments), [Parameter property comments](https://google.github.io/styleguide/tsguide.html#parameter-property-comments).



## Comments say what the code does not (TS-COMMENTS-ADD-INFORMATION) { #TS-COMMENTS-ADD-INFORMATION }

<why>no noise that goes stale.</why>

Do not write a comment that only restates a name and its type. Write `@param` and `@returns` lines only when they add something: a unit, a constraint, a consequence. Most code benefits from more explanation than its names give, so the rule is to make comments informative, not to remove them.

```ts
// Bad
/** @param nodeService The node service. */

// Good
/**
 * Starts the pipeline run.
 * @param rowLimit Maximum rows to preview. Must not exceed the cache size.
 */
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Make comments that actually add information](https://google.github.io/styleguide/tsguide.html#redundant-comments).



## JSDoc does not repeat what TypeScript already declares (TS-NO-JSDOC-TYPES) { #TS-NO-JSDOC-TYPES }

<why>one source of truth for types.</why>

In TypeScript files, do not put types in `@param` or `@returns` tags, and do not write `@implements`, `@enum`, `@private`, `@override` and similar tags on code that already uses the corresponding keyword. The compiler checks the keyword; the tag can only drift out of date.

**Strength:** must. **Enforced by:** *review*. **Source:** [JSDoc type annotations](https://google.github.io/styleguide/tsguide.html#jsdoc-type-annotations).



## JSDoc is well-formed Markdown with one tag per line (TS-JSDOC-FORM) { #TS-JSDOC-FORM }

<why>documentation that renders correctly.</why>

JSDoc is either a single line (`/** Short description. */`) or a block with `/**` and `*/` on their own lines. Tools parse it, so it must be well formed.

The text is Markdown. Plain-text layout such as indented pseudo-lists is collapsed when rendered, so write real Markdown lists. Each block tag starts its own line; do not put two tags on one line. A wrapped tag description is indented four spaces.

```ts
/**
 * Computes the node's weight from:
 *
 * - rows received
 * - rows emitted
 *
 * @param node The node to weigh.
 */
```

**Strength:** must. **Enforced by:** `jsdoc/check-tag-names`, `jsdoc/no-blank-blocks`; *review* for layout. **Source:** [JSDoc general form](https://google.github.io/styleguide/tsguide.html#jsdoc-general-form), [Markdown](https://google.github.io/styleguide/tsguide.html#jsdoc-markdown), [JSDoc tags](https://google.github.io/styleguide/tsguide.html#jsdoc-tags), [Line wrapping](https://google.github.io/styleguide/tsguide.html#jsdoc-line-wrapping).



## Deprecated symbols say what to use instead (TS-DEPRECATION) { #TS-DEPRECATION }

<why>callers who can fix their code.</why>

Mark a deprecated method, class or interface with an `@deprecated` JSDoc tag, and give simple, clear directions for fixing call sites: what to use instead and how.

```ts
/** @deprecated Use `layoutGraph`, which also positions edges. */
export function layoutNodes(nodes: Node[]): void { … }
```

**Strength:** must. **Enforced by:** `typescript/no-deprecated` reports uses of deprecated symbols; *review* for the directions. **Source:** [Deprecation](https://google.github.io/styleguide/tsguide.html#deprecation).
