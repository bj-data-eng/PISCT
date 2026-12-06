Rules in this section:
- TS-ES-MODULES: Code is organized in ES modules, not namespaces
- TS-NAMED-EXPORTS: Exports are named, never default
- TS-MINIMAL-EXPORTS: Export only what other modules use
- TS-NO-MUTABLE-EXPORTS: Exports are not reassigned
- TS-NO-CONTAINER-CLASSES: No static-only classes as namespaces
- TS-IMPORT-STYLE: Choose named or namespace imports for readability
- TS-RELATIVE-IMPORTS: Import project files by relative path
- TS-RENAME-IMPORTS: Rename imports only to resolve a real problem
- TS-TYPE-IMPORTS: Type-only imports and re-exports are marked as such

# Modules Guidelines



## Code is organized in ES modules, not namespaces (TS-ES-MODULES) { #TS-ES-MODULES }

<why>one standard module system.</why>

Refer to code in other files only through ES `import` and `export`. Do not write `namespace Foo { … }` or the older `module Foo { … }`, do not use `import x = require('…')`, and do not use `/// <reference path="…" />`. To group code under a name, put it in its own file. A `namespace` is allowed only where a third-party library's types require it.

```ts
// Bad
namespace Rocket {
  export function launch() {}
}

// Good: rocket.ts
export function launch() {}
```

**Strength:** must. **Enforced by:** `typescript/no-namespace`, `typescript/no-require-imports`, `typescript/triple-slash-reference`, `import/no-commonjs`. **Source:** [Use modules not namespaces](https://google.github.io/styleguide/tsguide.html#use-modules-not-namespaces).



## Exports are named, never default (TS-NAMED-EXPORTS) { #TS-NAMED-EXPORTS }

<why>one canonical name per export and errors on bad imports.</why>

Use named exports everywhere. A default export has no canonical name, so every importer may call it something different, and importing a name that does not exist silently yields the default instead of an error. Default *imports* remain acceptable for external packages that only offer a default export.

```ts
// Bad
export default class Canvas {}

// Good
export class Canvas {}
```

**Strength:** must. **Enforced by:** `import/no-default-export`. **Source:** [Exports](https://google.github.io/styleguide/tsguide.html#exports).



## Export only what other modules use (TS-MINIMAL-EXPORTS) { #TS-MINIMAL-EXPORTS }

<why>a small, deliberate module surface.</why>

TypeScript cannot restrict who imports an exported symbol, so the only control is not exporting it. Export a symbol only when another module needs it, and keep each module's exported surface as small as it can be.

**Strength:** must export only what is used outside the module; should minimize the surface generally. **Enforced by:** *review*. **Source:** [Export visibility](https://google.github.io/styleguide/tsguide.html#export-visibility).



## Exports are not reassigned (TS-NO-MUTABLE-EXPORTS) { #TS-NO-MUTABLE-EXPORTS }

<why>bindings every importer sees the same way.</why>

Never write `export let`. A reassigned export behaves differently depending on how it is imported and re-exported, which is hard to reason about and debug. If outside code needs a changing value, export a getter function. To export one of two values conditionally, decide first and export the result as a `const`, so that every export is final once the module body has run.

```ts
let current = 3;

export function getCurrent(): number {
  return current;
}
```

**Strength:** must. **Enforced by:** `import/no-mutable-exports`. **Source:** [Mutable exports](https://google.github.io/styleguide/tsguide.html#mutable-exports).



## No static-only classes as namespaces (TS-NO-CONTAINER-CLASSES) { #TS-NO-CONTAINER-CLASSES }

<why>the module is already the namespace.</why>

Do not create a class whose only purpose is to hold static methods or constants. Export the functions and constants themselves; the file gives them a namespace, and importers can still write `import * as geometry from './geometry'` when they want a prefix.

```ts
// Bad
export class Geometry {
  static readonly ORIGIN = { x: 0, y: 0 };
  static distance(a: Point, b: Point): number { … }
}

// Good
export const ORIGIN = { x: 0, y: 0 };
export function distance(a: Point, b: Point): number { … }
```

**Strength:** must. **Enforced by:** `typescript/no-extraneous-class`, `unicorn/no-static-only-class`. **Source:** [Container classes](https://google.github.io/styleguide/tsguide.html#container-classes).



## Choose named or namespace imports for readability (TS-IMPORT-STYLE) { #TS-IMPORT-STYLE }

<why>call sites that read well.</why>

Both `import {Thing} from '…'` and `import * as things from '…'` are fine. Use named imports for symbols used often or with clear names. Use a namespace import when a file uses many symbols from a large API, or when the exported names are generic (`Model`, `Item`) and the module name supplies the missing context.

Use a default import only for external code that requires it. Use a side-effect import (`import '…';`) only to load a module for its effect on load.

```ts
// Bad: aliasing a pile of generic names
import {Item as TableItem, Row as TableRow, Model as TableModel} from './table';

// Good
import * as table from './table';
let row: table.Row;
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Imports](https://google.github.io/styleguide/tsguide.html#imports), [Namespace versus named imports](https://google.github.io/styleguide/tsguide.html#namespace-versus-named-imports).



## Import project files by relative path (TS-RELATIVE-IMPORTS) { #TS-RELATIVE-IMPORTS }

<why>a project that can move without edits.</why>

Import files of the same logical project with relative paths (`./sibling`, `../parent/file`), so the project can be relocated without touching its imports. Keep chains of `../../..` short; long ones make the structure hard to follow and suggest the modules are in the wrong place.

**Strength:** should. **Enforced by:** *review*. **Source:** [Import paths](https://google.github.io/styleguide/tsguide.html#import-paths).



## Rename imports only to resolve a real problem (TS-RENAME-IMPORTS) { #TS-RENAME-IMPORTS }

<why>one name per symbol across files.</why>

Fix a name collision with a namespace import or by renaming the export itself. `import {a as b}` is acceptable when two imports collide, when the imported name is generated, or when the name is unclear on its own (for example renaming a library's `from` to `observableFrom`).

**Strength:** should. **Enforced by:** *review*; `eslint/no-useless-rename` for no-op renames. **Source:** [Renaming imports](https://google.github.io/styleguide/tsguide.html#renaming-imports).



## Type-only imports and re-exports are marked as such (TS-TYPE-IMPORTS) { #TS-TYPE-IMPORTS }

<why>correct output under file-by-file compilation.</why>

Re-export a type with `export type {…} from '…'`. A file-by-file compiler cannot otherwise tell that the name has no runtime value.

Import a symbol used only as a type with `import type {…}` or an inline `type` qualifier. *Local policy:* the source guide permits this without requiring it; under `isolatedModules` or `verbatimModuleSyntax` the compiler needs it, so here the linter makes it uniform.

Do not use `import('…')` inside a type annotation. Use `import type` instead.

```ts
import type {Graph} from './graph';
import {type Edge, connect} from './edges';

export type {Graph} from './graph';

// Bad
let graph: import('./graph').Graph;
```

**Strength:** must for `export type` and for no `import()` types; `import type` is may in the source guide and must here by local policy. **Enforced by:** `typescript/consistent-type-exports`, `typescript/consistent-type-imports`, `typescript/no-import-type-side-effects`. **Source:** [Import type](https://google.github.io/styleguide/tsguide.html#import-type), [Export type](https://google.github.io/styleguide/tsguide.html#export-type), [Dynamic import() type](https://google.github.io/styleguide/tsguide.html#dynamic-import-type).
