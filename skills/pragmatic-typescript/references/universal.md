Rules in this section:
- TS-STATIC-VERIFICATION: Type checker, linter and formatter are mandatory gates
- TS-FORMATTER: Formatting is whatever the formatter emits
- TS-LINT-SUPPRESS: Suppressions are narrow and state a reason
- TS-NO-TS-IGNORE: No `@ts-ignore` or `@ts-nocheck`
- TS-CONST-LET: `const` by default, `let` when reassigned, never `var`
- TS-FILE-STRUCTURE: Files follow one fixed section order
- TS-SOURCE-TEXT: Source is UTF-8 with plain spaces and readable escapes
- TS-SMALL-FUNCTIONS: Functions are small and focused
- TS-STANDARD-FEATURES: Use only standardized language and platform features
- TS-CONSISTENCY: Where the guidelines are silent, match the surrounding code
- TS-GENERATED-EXEMPT: Generated code is exempt, except for the names it exposes

# Universal Guidelines

These rules apply to every TypeScript file, whatever it contains.



## Type checker, linter and formatter are mandatory gates (TS-STATIC-VERIFICATION) { #TS-STATIC-VERIFICATION }

<why>mechanical problems caught by tools, not reviewers.</why>

Every TypeScript project runs three checks, and a change is not done until all three pass:

1. **Type checking** with `strict` enabled. All files pass the standard compiler with no errors.
2. **A type-aware linter with warnings denied.** This is TypeScript's Clippy. The linter must be able to see types, because the rules that matter most (unsafe `any` flows, unhandled promises, unsafe assertions) cannot be decided from syntax alone. A finding is an error, not advice.
3. **The formatter in check mode** (see TS-FORMATTER).

A project that lacks a linter or a formatter is missing required tooling. Propose adding it, naming the exact software and version, before writing more TypeScript; do not treat the absence as permission to skip the check.

Recommended `tsconfig.json` settings beyond `strict`: `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitOverride`, `noFallthroughCasesInSwitch`, `noUnusedLocals`, `moduleDetection: "force"` and `isolatedModules` (or `verbatimModuleSyntax`).

The tool choice and the baseline lint rule set are in [enforcement.md](enforcement.md). Each rule in these guidelines names the lint rules that enforce it, or says *review* when no rule can.

**Strength:** must. **Enforced by:** the project's check commands. **Source:** *Local policy*, extending Google's requirement that all files pass type checking ([TypeScript compiler](https://google.github.io/styleguide/tsguide.html#typescript-compiler)).



## Formatting is whatever the formatter emits (TS-FORMATTER) { #TS-FORMATTER }

<why>no style debates and no formatting noise in diffs.</why>

Whitespace, line breaks, indentation, wrapping, quote style, trailing commas and semicolon placement are decided by the project's formatter, the way `cargo fmt` decides them for Rust. Do not hand-format, do not argue formatting in review, and do not add lint rules that fight the formatter.

Configure the formatter for the two choices the source guide makes:

- **Single quotes** for ordinary string literals. A string that contains a single quote may use double quotes.
- **Semicolons** end every statement. Never rely on automatic semicolon insertion.

Indentation uses spaces, never tabs (TS-SOURCE-TEXT). Everything else, such as line width and indent size, is the project's formatter configuration, chosen once.

```ts
// Formatter output, not a hand-made choice.
const greeting = 'hello';
const quoted = "it's fine";
```

**Strength:** must. **Enforced by:** the formatter's check mode. **Source:** *Local policy*; quote and semicolon choices from [Use single quotes](https://google.github.io/styleguide/tsguide.html#use-single-quotes) and [Automatic Semicolon Insertion](https://google.github.io/styleguide/tsguide.html#automatic-semicolon-insertion).



## Suppressions are narrow and state a reason (TS-LINT-SUPPRESS) { #TS-LINT-SUPPRESS }

<why>a lint set that stays trustworthy.</why>

When a lint finding is a false positive or a deliberate exception, suppress exactly that rule on exactly that line, and write why in a comment beside it. Never disable a rule for a whole file or directory to get past a finding, never use a blanket "disable all rules" comment, and never weaken the shared configuration to clear one case.

Run the linter so that unused suppressions are reported, and remove them. A suppression that no longer suppresses anything is stale, the same idea as Rust's `#[expect]`.

```ts
// The menu opens only after the click handler has set `selection`.
// oxlint-disable-next-line typescript/no-non-null-assertion
const node = selection!;
```

**Strength:** must. **Enforced by:** the linter's unused-suppression report; *review* for the reason. **Source:** *Local policy*, generalizing [Suppressing `any` lint warnings](https://google.github.io/styleguide/tsguide.html#any-suppress).



## No `@ts-ignore` or `@ts-nocheck` (TS-NO-TS-IGNORE) { #TS-NO-TS-IGNORE }

<why>type errors fixed at their cause.</why>

Do not use `@ts-ignore`, `@ts-nocheck` or, in production code, `@ts-expect-error`. A compiler error usually points at a larger problem that has a direct fix, and a suppression comment hides every error on the line, including ones added later.

`@ts-expect-error` is tolerated in unit tests that deliberately pass invalid input, but prefer a cast on the single expression, with a comment, so that only that expression is unchecked.

**Strength:** must. **Enforced by:** `typescript/ban-ts-comment`. **Source:** [@ts-ignore](https://google.github.io/styleguide/tsguide.html#ts-ignore).



## `const` by default, `let` when reassigned, never `var` (TS-CONST-LET) { #TS-CONST-LET }

<why>block scoping and visible mutation.</why>

Declare every variable with `const`, or with `let` if it is reassigned. Never use `var`: it is function-scoped and causes bugs that block scoping prevents. Declare one variable per declaration, and never use a variable before its declaration.

```ts
const limit = 10;
let attempts = 0;
```

**Strength:** must. **Enforced by:** `eslint/no-var`, `eslint/prefer-const`, `eslint/one-var`, `eslint/no-use-before-define` (variables only; hoisted function declarations may be called before they appear). **Source:** [Use const and let](https://google.github.io/styleguide/tsguide.html#use-const-and-let), [One variable per declaration](https://google.github.io/styleguide/tsguide.html#one-variable-per-declaration).



## Files follow one fixed section order (TS-FILE-STRUCTURE) { #TS-FILE-STRUCTURE }

<why>predictable files.</why>

A source file contains, in this order and separated by one blank line each:

1. Licence or copyright information in a JSDoc, if the project needs it.
2. A `@file` JSDoc describing the file, if it helps. The source guide names the tag `@fileoverview`; the JSDoc lint rule accepts only `@file`.
3. Imports.
4. The implementation.

**Strength:** must. **Enforced by:** `import/first`; formatter for blank lines. **Source:** [Source file structure](https://google.github.io/styleguide/tsguide.html#source-file-structure).



## Source is UTF-8 with plain spaces and readable escapes (TS-SOURCE-TEXT) { #TS-SOURCE-TEXT }

<why>text that reads the same in every tool.</why>

Files are UTF-8. The ASCII space is the only whitespace character in a file apart from line endings; any other whitespace inside a string is written as an escape. Use the named escape (`\n`, `\t`) instead of a numeric one, and never a legacy octal escape. Write printable non-ASCII characters directly (`'μs'`); for non-printable ones use a hex or Unicode escape with a comment saying what it is.

```ts
const units = 'μs';
const withBom = '\ufeff' + content; // byte order mark
```

**Strength:** must. **Enforced by:** `eslint/no-irregular-whitespace` (with strings checked); formatter. **Source:** [Source file basics](https://google.github.io/styleguide/tsguide.html#source-file-basics).



## Functions are small and focused (TS-SMALL-FUNCTIONS) { #TS-SMALL-FUNCTIONS }

<why>code that can be read and tested in pieces.</why>

There is no hard length limit, but once a function or method passes about 40 lines, ask whether it can be split without hurting the program's structure. Deep nesting, blocks that each need a heading comment, and error handling scattered through the body are signs that it should be. A private helper used once is a fine way to make code readable.

**Strength:** should. **Enforced by:** *review*; optionally `eslint/max-lines-per-function` and `eslint/max-depth` as warnings-as-errors with project-chosen limits. **Source:** [Function Length](https://google.github.io/styleguide/tsguide.html#function-length).



## Use only standardized language and platform features (TS-STANDARD-FEATURES) { #TS-STANDARD-FEATURES }

<why>code that keeps working across runtimes and compiler versions.</why>

Use ECMAScript features in the current specification and web platform features that completed standardization. Do not use deprecated or removed features, TC39 proposals that are not yet standard, or transpiler-only language extensions. A project that targets one specific runtime may use that runtime's APIs, with care for proprietary surfaces.

**Strength:** must. **Enforced by:** *review*; the compiler's `target` and `lib` settings. **Source:** [Non-standard features](https://google.github.io/styleguide/tsguide.html#non-standard-features).



## Where the guidelines are silent, match the surrounding code (TS-CONSISTENCY) { #TS-CONSISTENCY }

<why>no divergence for its own sake.</why>

For a question these guidelines do not settle, do what the same file already does; failing that, what neighbouring files do. New files follow the guidelines regardless of older files beside them. When touching a file that predates a rule, do not let opportunistic clean-up swamp the change at hand: restyle in a separate change, or only when the file is being substantially rewritten anyway.

**Strength:** should. **Enforced by:** *review*. **Source:** [Consistency](https://google.github.io/styleguide/tsguide.html#consistency).



## Generated code is exempt, except for the names it exposes (TS-GENERATED-EXEMPT) { #TS-GENERATED-EXEMPT }

<why>effort spent on hand-written code.</why>

Code produced by a build step need not follow these guidelines, and should be excluded from the linter and formatter by path. Identifiers that hand-written code refers to must still follow the naming rules; they may contain underscores where that avoids clashes with hand-written names. Never hand-edit generated output to satisfy a rule: change the generator.

**Strength:** must. **Enforced by:** linter and formatter ignore configuration. **Source:** [Generated code: mostly exempt](https://google.github.io/styleguide/tsguide.html#generated-code).
