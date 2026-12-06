# Enforcement

TS-STATIC-VERIFICATION makes three checks mandatory: strict type checking, a type-aware linter with warnings denied, and a formatter in check mode. This file says which tools provide them and which lint rules implement the guidelines. It is reference material, not a rule section.

## What plays the role of Clippy and rustfmt

| Rust | TypeScript |
| --- | --- |
| `cargo check` | `tsc --noEmit` with `strict` |
| `cargo clippy -- -D warnings` | a type-aware linter with warnings denied |
| `cargo fmt --check` | the formatter's check mode |
| `#[expect(lint)]` with a reason | a single-rule, single-line suppression comment with a reason, plus unused-suppression reporting |

## Choosing the linter

The lint rules cited in these guidelines use the rule names of ESLint, typescript-eslint, eslint-plugin-import, eslint-plugin-unicorn and eslint-plugin-jsdoc, written as `plugin/rule`. oxlint uses those names directly. Under ESLint with typescript-eslint, a few base rules have TypeScript-aware replacements that must be used instead (`no-unused-vars`, `no-use-before-define` and `no-useless-constructor` among them); follow typescript-eslint's extension-rule list there.

| Project's TypeScript | Linter | Notes |
| --- | --- | --- |
| 7.x (the native compiler) | **oxlint** with **oxlint-tsgolint** for type-aware rules | The only option that understands TypeScript 7. tsgolint is built on the TypeScript 7 compiler and its version tracks it (`7.0.2xxx` supports TypeScript 7.0.2). |
| 6.0 and earlier | oxlint with oxlint-tsgolint, or ESLint with typescript-eslint (`strictTypeChecked` and `stylisticTypeChecked`) | typescript-eslint drives the JavaScript-based compiler API. |

Facts checked on 2026-11-10; re-check before relying on them:

- typescript-eslint 8.72.2 declares the peer range `typescript >=4.8.4 <6.1.0`, so it cannot be installed beside TypeScript 7.
- oxlint 1.93.0 and oxlint-tsgolint 7.0.2006 are current. tsgolint describes itself as stable and implements 60 of the 62 type-aware typescript-eslint rules it targets. The two missing rules are `naming-convention` and `prefer-destructuring`, which is why the naming section is enforced by review.
- Every rule cited in these guidelines, except `typescript/naming-convention`, appears in oxlint's published rule list or tsgolint's implemented list at those versions.

Both linters are software to acquire. Adding one to a project needs the owner's approval for that named software and version, and the versions are pinned exactly.

## Choosing the formatter

Pick one formatter per project and pin its version exactly, because formatter output can change between releases:

| Formatter | Notes |
| --- | --- |
| **oxfmt** | Rust, same project as oxlint, Prettier-compatible output. Version 0.78.0 on 2026-11-10: fast, but still before 1.0. |
| **Prettier** | The long-standing default; stable output; slower. Version 3.9.10 on 2026-11-10. |
| **Biome** (formatter only) | Rust, stable, close to Prettier's style. Version 2.6.6 on 2026-11-10. |

Set single quotes and semicolons (TS-FORMATTER). Choose line width and indentation once and leave them alone.

## Commands

These commands were run with oxlint 1.93.0, oxlint-tsgolint 7.0.2006, oxfmt 0.78.0 and TypeScript 7.0.2. Record the project's real commands in its own guide.

```sh
tsc --noEmit -p .
oxlint --deny-warnings --report-unused-disable-directives
oxfmt --check
```

Type-aware linting is switched on by `options.typeAware` in the configuration below, or by the `--type-aware` flag. `oxlint --type-aware --type-check` can report compiler diagnostics in the same run. A clean oxlint run prints nothing and exits 0.

oxfmt reads `.gitignore` only from the directory it runs in. When the project's ignore file lives higher up, list build output under `ignorePatterns` in `.oxfmtrc.json`.

## Baseline rule set

Start from the linter's `correctness` and `suspicious` categories as errors, then enable every rule the guidelines cite. The configuration below is in oxlint's `.oxlintrc.json` format. It was run on 2026-11-10 with the versions above, against a file of deliberate violations and a file that follows the guidelines. The options named under *Confirmed behaviour* were exercised; the rest follow the upstream ESLint and typescript-eslint option shapes and have not each been probed. Correct this reference if a later version behaves differently.

```json
{
  "$schema": "./node_modules/oxlint/configuration_schema.json",
  "plugins": ["typescript", "import", "unicorn", "jsdoc", "oxc"],
  "options": { "typeAware": true },
  "categories": { "correctness": "error", "suspicious": "error" },
  "rules": {
    "eslint/curly": ["error", "multi-line"],
    "eslint/default-case": "error",
    "eslint/default-case-last": "error",
    "eslint/eqeqeq": ["error", "always", { "null": "ignore" }],
    "eslint/func-style": ["error", "declaration", { "allowArrowFunctions": true }],
    "eslint/getter-return": "error",
    "eslint/guard-for-in": "error",
    "eslint/no-array-constructor": "error",
    "eslint/no-cond-assign": ["error", "except-parens"],
    "eslint/no-debugger": "error",
    "eslint/no-empty": "error",
    "eslint/no-eval": "error",
    "eslint/no-extend-native": "error",
    "eslint/no-extra-bind": "error",
    "eslint/no-extra-boolean-cast": "error",
    "eslint/no-fallthrough": "error",
    "eslint/no-global-assign": "error",
    "eslint/no-implicit-coercion": ["error", { "allow": ["!!"] }],
    "eslint/no-irregular-whitespace": ["error", { "skipStrings": false }],
    "eslint/no-multi-str": "error",
    "eslint/no-new-func": "error",
    "eslint/no-new-wrappers": "error",
    "eslint/no-object-constructor": "error",
    "eslint/no-proto": "error",
    "eslint/no-restricted-globals": ["error", { "name": "parseFloat", "message": "Use Number() and check the result." }, { "name": "parseInt", "message": "Use Number() and check the result; parseInt is only for a non-decimal radix." }],
    "eslint/no-setter-return": "error",
    "eslint/no-underscore-dangle": "off",
    "eslint/no-unused-vars": ["error", { "args": "after-used", "argsIgnorePattern": "^_", "varsIgnorePattern": "^_" }],
    "eslint/no-use-before-define": ["error", { "functions": false, "classes": false, "variables": true }],
    "eslint/no-useless-constructor": "error",
    "eslint/no-useless-rename": "error",
    "eslint/no-var": "error",
    "eslint/no-with": "error",
    "eslint/one-var": ["error", "never"],
    "eslint/prefer-arrow-callback": "error",
    "eslint/prefer-const": "error",
    "eslint/prefer-rest-params": "error",
    "eslint/prefer-spread": "error",
    "eslint/prefer-template": "error",
    "eslint/preserve-caught-error": "error",
    "import/first": "error",
    "import/no-commonjs": "error",
    "import/no-default-export": "error",
    "import/no-mutable-exports": "error",
    "jsdoc/check-tag-names": "error",
    "jsdoc/no-blank-blocks": "error",
    "oxc/no-const-enum": "error",
    "typescript/array-type": ["error", { "default": "array-simple" }],
    "typescript/ban-ts-comment": ["error", { "ts-expect-error": true, "ts-ignore": true, "ts-nocheck": true }],
    "typescript/consistent-generic-constructors": "error",
    "typescript/consistent-type-assertions": ["error", { "assertionStyle": "as", "objectLiteralTypeAssertions": "never" }],
    "typescript/consistent-type-definitions": ["error", "interface"],
    "typescript/consistent-type-exports": "error",
    "typescript/consistent-type-imports": ["error", { "prefer": "type-imports", "disallowTypeAnnotations": true }],
    "typescript/dot-notation": "error",
    "typescript/explicit-member-accessibility": ["error", { "accessibility": "no-public" }],
    "typescript/no-confusing-void-expression": "error",
    "typescript/no-deprecated": "error",
    "typescript/no-empty-object-type": "error",
    "typescript/no-explicit-any": "error",
    "typescript/no-extraneous-class": "error",
    "typescript/no-for-in-array": "error",
    "typescript/no-implied-eval": "error",
    "typescript/no-import-type-side-effects": "error",
    "typescript/no-inferrable-types": "error",
    "typescript/no-misused-spread": "error",
    "typescript/no-namespace": "error",
    "typescript/no-non-null-assertion": "error",
    "typescript/no-require-imports": "error",
    "typescript/no-unnecessary-parameter-property-assignment": "error",
    "typescript/no-unnecessary-type-arguments": "error",
    "typescript/no-unnecessary-type-assertion": "error",
    "typescript/no-unnecessary-type-parameters": "error",
    "typescript/no-unsafe-argument": "error",
    "typescript/no-unsafe-assignment": "error",
    "typescript/no-unsafe-call": "error",
    "typescript/no-unsafe-enum-comparison": "error",
    "typescript/no-unsafe-member-access": "error",
    "typescript/no-unsafe-return": "error",
    "typescript/no-unsafe-type-assertion": "error",
    "typescript/no-wrapper-object-types": "error",
    "typescript/only-throw-error": "error",
    "typescript/parameter-properties": ["error", { "prefer": "parameter-property" }],
    "typescript/prefer-for-of": "error",
    "typescript/prefer-promise-reject-errors": "error",
    "typescript/prefer-readonly": "error",
    "typescript/restrict-plus-operands": "error",
    "typescript/strict-boolean-expressions": "error",
    "typescript/strict-void-return": "error",
    "typescript/triple-slash-reference": "error",
    "typescript/unbound-method": "error",
    "typescript/use-unknown-in-catch-callback-variable": "error",
    "unicorn/no-new-array": "error",
    "unicorn/no-static-only-class": "error",
    "unicorn/no-this-assignment": "error",
    "typescript/no-this-alias": "error",
    "unicorn/throw-new-error": "error"
  }
}
```

Rules the guidelines call optional are left out of the baseline; a project that wants them adds them with its own limits: `eslint/id-length`, `eslint/max-depth`, `eslint/max-lines-per-function`, `eslint/new-cap`, `typescript/explicit-module-boundary-types`, `typescript/switch-exhaustiveness-check`, `unicorn/no-array-callback-reference`. `typescript/naming-convention` is cited for TS-NAME-CASING but is not available in oxlint-tsgolint.

Confirmed behaviour:

- `typescript/explicit-member-accessibility` with `no-public` reports `public` on members and on `readonly` parameter properties, and accepts `public` on a non-`readonly` parameter property, as TS-VISIBILITY requires.
- `typescript/ban-ts-comment` reports `@ts-expect-error`.
- `eslint/eqeqeq` accepts `== null`; `eslint/no-implicit-coercion` accepts `!!value` and reports unary plus; `eslint/no-restricted-globals` reports `parseFloat`.
- `eslint/func-style` reports a named function expression and accepts a nested arrow function; `eslint/no-use-before-define` accepts a call to a function declared later in the file.
- `eslint/curly` accepts a one-line `if` without braces.
- `typescript/array-type` reports `Array<string>` and `(string | number)[]`.

The `suspicious` category brings rules of its own. Three matter in practice:

- `eslint/no-underscore-dangle` rejects a loop variable such as `_item`, which TS-UNUSED-UNDERSCORE permits. The baseline turns it off.
- `unicorn/require-module-specifiers` rejects `export {};`. To make a file with no imports or exports a module, set `moduleDetection` to `"force"` in `tsconfig.json`.
- `typescript/no-meaningless-void-operator` rejects `void` in front of an expression that already returns nothing (TS-ARROW-BODY).

An unused catch variable is reported even with a leading underscore; write `catch {` with no binding.

Known gaps to keep in mind:

- `eslint/func-style` cannot tell a top-level arrow function from a nested one, and nested ones are legitimate (TS-FUNCTION-DECLARATIONS). The baseline therefore allows arrow functions and leaves top-level named arrows to review.
- `typescript/ban-ts-comment` bans `@ts-expect-error` everywhere; add an override for test files if the project uses it there (TS-NO-TS-IGNORE).
- `eslint/curly` with `multi-line` also accepts one-line `for` and `while` bodies without braces, which TS-BRACES does not.
- `typescript/strict-boolean-expressions` catches nullable enums in conditions by default; a plain numeric enum in a condition may still need review (TS-ENUM-COMPARE). The rule is also stricter than the guidelines about nullable strings and numbers; tune its options before weakening anything else.
- `import/no-default-export` needs an override for tool configuration files that must export a default.
- JavaScript build scripts that use Node APIs resolve to error types, and trip the `no-unsafe-*` rules, unless Node's type declarations are installed. Install `@types/node`, give the scripts their own `tsconfig.json` (`allowJs`, `checkJs`, `types: ["node"]`, `noEmit`) and type-check it with the rest. In the lint configuration, an `overrides` entry for those files sets the Node environment and can enable the `node` plugin's rules, such as `node/no-path-concat`. Confirmed with `@types/node` 20.19.43 under TypeScript 7.0.2.
- Rules marked *review* in the section files have no lint and depend on code review.
