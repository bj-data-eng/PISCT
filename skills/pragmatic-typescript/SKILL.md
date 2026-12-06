---
name: pragmatic-typescript
description: Index of 100 Pragmatic TypeScript Guidelines (TS-* rule IDs, adapted from Google's TypeScript Style Guide with Google-internal rules removed) for writing, reviewing or designing TypeScript. Use it whenever work touches a .ts or .tsx file, tsconfig, a TypeScript lint or formatter setup, module and export shape, types and type assertions, classes, functions and callbacks, error handling, naming, or JSDoc — including code reviews, "is this idiomatic TypeScript?" questions and issue writing — even if the user does not mention the guidelines. A type-aware linter, a formatter and strict type checking are mandatory gates here, the way Clippy and rustfmt are for Rust. Cite rule IDs in findings and recommendations.
---

# Pragmatic TypeScript Guidelines

These guidelines are the TypeScript sibling of the `pisct:pragmatic-rust` skill. They are adapted from Google's [TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html) (CC-BY 3.0; `google/styleguide` `gh-pages` commit `d5c987a7133a`, retrieved 2026-11-10). The index lists every rule as one line; the full text, examples, enforcement and source link live in the section files under `references/`. Read only the section(s) relevant to the decision in front of you.

What changed from Google's guide:

- **Reorganized and renamed.** Google's guide has no rule IDs. The `TS-*` IDs and the section layout are this skill's own, modelled on the `M-*` scheme of the Pragmatic Rust Guidelines. Rule text is rewritten; every rule links the section it came from.
- **Google-internal material removed.** Rules that exist only for Google's toolchain or codebase are gone: Closure-compiler property renaming and `@nocollapse`, Apps JSPB imports, `goog.*`, tsetse/tsec conformance, TSLint suppression syntax, Google's snake_case file names, the jQuery/three.js import exceptions and framework-specific exceptions.
- **Three rules adapted**, each marked *Adapted* in its text: TS-PRIVATE-KEYWORD, TS-DECORATORS and TS-PURE-ACCESSORS.
- **Three local rules added**, marked *Local policy*: TS-STATIC-VERIFICATION, TS-FORMATTER and TS-LINT-SUPPRESS. Google delegates these to internal tools; here they are explicit and mandatory.
- **Local notes and policies added** inside otherwise unchanged rules, each labelled where it appears: the exhaustiveness idiom in TS-SWITCH-DEFAULT, the result-convention note in TS-EXCEPTIONS, mandatory `import type` in TS-TYPE-IMPORTS, always passing a `cause` in TS-ERROR-CAUSE, and string timers in TS-NO-DYNAMIC-CODE.
- **Lint rules named.** Each rule's *Enforced by* line is this skill's mapping to current lint rules, not part of Google's guide.

## How to use this

1. Scan the index for rules that bear on the current decision (module shape, types, classes, error handling, naming, docs…).
2. Open the matching section file and read the rule's full text before relying on it. Strength, exceptions and the enforcing lint rules live there.
3. Cite the rule ID when it informs a finding, recommendation or issue (for example "violates TS-NAMED-EXPORTS"). Each rule states its strength: **must** rules are requirements, **should** rules are defaults that need a stated reason to break. Say which one you are citing.
4. Respect precedence. Repository policy (AGENTS.md, project guides, other PISCT skills) and higher-priority instructions can be stricter than a guideline and then win. Never present a guideline as the repository's own policy unless the repository records adopting it.
5. Static verification is not optional (TS-STATIC-VERIFICATION). TypeScript changes pass strict type checking, the type-aware linter with warnings denied, and the formatter's check mode before they are called done. A TypeScript project without a linter or formatter is missing required tooling: say so and propose adding it, naming the software, instead of working around it. `references/enforcement.md` has the tool choice and the baseline rule set.
6. Prefer turning mechanical rules into lint rules; reserve review for the rules marked *review*. When a guideline and the configured linter disagree, fix the configuration deliberately instead of suppressing findings.

## Rule index

### Universal Guidelines — `references/universal.md`

- **TS-STATIC-VERIFICATION** — Type checker, linter and formatter are mandatory gates. *(why: mechanical problems caught by tools, not reviewers)*
- **TS-FORMATTER** — Formatting is whatever the formatter emits. *(why: no style debates and no formatting noise in diffs)*
- **TS-LINT-SUPPRESS** — Suppressions are narrow and state a reason. *(why: a lint set that stays trustworthy)*
- **TS-NO-TS-IGNORE** — No `@ts-ignore` or `@ts-nocheck`. *(why: type errors fixed at their cause)*
- **TS-CONST-LET** — `const` by default, `let` when reassigned, never `var`. *(why: block scoping and visible mutation)*
- **TS-FILE-STRUCTURE** — Files follow one fixed section order. *(why: predictable files)*
- **TS-SOURCE-TEXT** — Source is UTF-8 with plain spaces and readable escapes. *(why: text that reads the same in every tool)*
- **TS-SMALL-FUNCTIONS** — Functions are small and focused. *(why: code that can be read and tested in pieces)*
- **TS-STANDARD-FEATURES** — Use only standardized language and platform features. *(why: code that keeps working across runtimes and compiler versions)*
- **TS-CONSISTENCY** — Where the guidelines are silent, match the surrounding code. *(why: no divergence for its own sake)*
- **TS-GENERATED-EXEMPT** — Generated code is exempt, except for the names it exposes. *(why: effort spent on hand-written code)*

### Naming Guidelines — `references/naming.md`

- **TS-DESCRIPTIVE-NAMES** — Names are descriptive and unabbreviated. *(why: code readable by someone new to the project)*
- **TS-NAME-CASING** — Casing follows the identifier's kind. *(why: the kind of a symbol visible from its name)*
- **TS-ACRONYMS-AS-WORDS** — Acronyms are cased as words. *(why: one unambiguous camel-case form)*
- **TS-NO-TYPE-DECORATION** — Names carry no type or visibility decoration. *(why: the type system already says it)*
- **TS-CONSTANT-CASE** — `CONSTANT_CASE` is for module-level constants only. *(why: a reliable signal for values that never change)*
- **TS-UNUSED-UNDERSCORE** — A leading `_` marks a required but unused binding. *(why: intent visible to readers and the linter)*
- **TS-ALIAS-NAMES** — Local aliases keep the name of what they alias. *(why: one name per thing)*
- **TS-ASCII-IDENTIFIERS** — Identifiers use ASCII letters and digits. *(why: names anyone can type and search)*
- **TS-DECLARATION-OWNS-NAME** — Naming rules bind the original declaration. *(why: external contracts handled once, where they enter)*

### Modules Guidelines — `references/modules.md`

- **TS-ES-MODULES** — Code is organized in ES modules, not namespaces. *(why: one standard module system)*
- **TS-NAMED-EXPORTS** — Exports are named, never default. *(why: one canonical name per export and errors on bad imports)*
- **TS-MINIMAL-EXPORTS** — Export only what other modules use. *(why: a small, deliberate module surface)*
- **TS-NO-MUTABLE-EXPORTS** — Exports are not reassigned. *(why: bindings every importer sees the same way)*
- **TS-NO-CONTAINER-CLASSES** — No static-only classes as namespaces. *(why: the module is already the namespace)*
- **TS-IMPORT-STYLE** — Choose named or namespace imports for readability. *(why: call sites that read well)*
- **TS-RELATIVE-IMPORTS** — Import project files by relative path. *(why: a project that can move without edits)*
- **TS-RENAME-IMPORTS** — Rename imports only to resolve a real problem. *(why: one name per symbol across files)*
- **TS-TYPE-IMPORTS** — Type-only imports and re-exports are marked as such. *(why: correct output under file-by-file compilation)*

### Type System Guidelines — `references/types.md`

- **TS-NO-ANY** — Avoid `any`; use a specific type or `unknown`. *(why: static types that actually check something)*
- **TS-INFERENCE** — Leave trivially inferred types out. *(why: less noise, annotations where they inform)*
- **TS-RETURN-TYPES** — Annotate return types where they inform or protect. *(why: documentation and earlier type errors)*
- **TS-NULLABLE-AT-USE** — Add `|null` or `|undefined` where a value is used, not in aliases. *(why: absence handled close to where it arises)*
- **TS-ANNOTATE-STRUCTURAL** — Annotate object literals that implement a type. *(why: errors at the declaration, not a distant call site)*
- **TS-INTERFACE-OVER-ALIAS** — Object types are interfaces, not type-literal aliases. *(why: one form, better tooling and performance)*
- **TS-ARRAY-SYNTAX** — `T[]` for simple element types, `Array<T>` for complex ones. *(why: readable array types)*
- **TS-INDEX-SIGNATURES** — Index signatures name their key; prefer `Map` and `Set`. *(why: intent stated, object-as-map pitfalls avoided)*
- **TS-SIMPLE-TYPES** — Use the simplest type construct that works. *(why: types a reader can evaluate)*
- **TS-NO-EMPTY-OBJECT-TYPE** — Do not use `{}` as a type. *(why: a type that means what it says)*
- **TS-NO-WRAPPER-TYPES** — Use primitive types, never their wrapper objects. *(why: no surprising boxed values)*
- **TS-TUPLES-OR-NAMED** — Return a tuple or a named object, not a `Pair` type. *(why: lightweight multiple returns)*
- **TS-NO-RETURN-ONLY-GENERICS** — No generics that appear only in the return type. *(why: no hidden unchecked casts)*
- **TS-ASSERTIONS-JUSTIFIED** — Type and non-null assertions need a check or a reason. *(why: no silenced compiler without evidence)*
- **TS-AS-SYNTAX** — Assertions use `as`; double assertions go through `unknown`. *(why: one unambiguous assertion form)*
- **TS-ANNOTATE-NOT-ASSERT** — Type object literals with an annotation, not `as`. *(why: excess and misspelled properties caught)*
- **TS-NO-CONST-ENUM** — Use `enum`, never `const enum`. *(why: enums visible to every consumer)*
- **TS-ENUM-COMPARE** — Compare enum values explicitly; never coerce them to boolean. *(why: no dependence on an enum's numeric value)*

### Classes Guidelines — `references/classes.md`

- **TS-READONLY** — Properties never reassigned are `readonly`. *(why: mutation visible in the declaration)*
- **TS-PARAMETER-PROPERTIES** — Use parameter properties for plain constructor assignment. *(why: no boilerplate plumbing)*
- **TS-FIELD-INITIALIZERS** — Initialize fields where they are declared. *(why: simpler or absent constructors and stable object shapes)*
- **TS-NO-CTOR-ONLY-MEMBERS** — State used only during construction stays local to the constructor. *(why: classes with less state)*
- **TS-VISIBILITY** — Restrict visibility; omit the redundant `public`. *(why: decoupled code and no noise)*
- **TS-PRIVATE-KEYWORD** — Privacy uses TypeScript's `private`, not `#private` fields. *(why: one privacy mechanism)*
- **TS-NO-PRIVATE-BYPASS** — Never reach around visibility with `obj['name']`. *(why: `private` that tools and readers can trust)*
- **TS-PURE-ACCESSORS** — Getters are pure and accessors are not pass-throughs. *(why: property reads without surprises)*
- **TS-NO-STATIC-THIS** — No `this` in static members; call statics on their own class. *(why: no surprising static inheritance)*
- **TS-MODULE-FUNCTIONS** — Prefer module-level functions to private static methods. *(why: less class surface)*
- **TS-CONSTRUCTORS** — Constructors are called with parentheses and omitted when empty. *(why: no ambiguity and no dead code)*
- **TS-NO-PROTOTYPE** — Do not manipulate prototypes. *(why: classes defined in one readable place)*
- **TS-TOSTRING-SAFE** — `toString` always succeeds and has no side effects. *(why: safe logging and debugging)*
- **TS-ITERABLE-CLASSES** — Iterable classes define `[Symbol.iterator]`. *(why: collections that work with `for…of` and spread)*
- **TS-DECORATORS** — Do not define decorators; use only those a framework requires. *(why: no reliance on an unstable feature)*

### Functions Guidelines — `references/functions.md`

- **TS-FUNCTION-DECLARATIONS** — Named functions are function declarations. *(why: one obvious form for named functions)*
- **TS-ARROW-FUNCTIONS** — Use arrow functions, not function expressions. *(why: lexical `this` and less syntax)*
- **TS-ARROW-BODY** — A concise arrow body means the result is used. *(why: no accidentally leaked return values)*
- **TS-THIS-SCOPE** — `this` appears only where a class or typed `this` defines it. *(why: no guessing what `this` is)*
- **TS-WRAP-CALLBACKS** — Pass arrow wrappers, not bare named functions, as callbacks. *(why: no accidental extra arguments)*
- **TS-NO-ARROW-PROPERTIES** — Classes do not store arrow functions as properties. *(why: `this` handled visibly at the call site)*
- **TS-PARAMETER-DEFAULTS** — Default parameter values are simple and side-effect free. *(why: predictable calls)*
- **TS-REST-SPREAD** — Use rest parameters and spread, not `arguments` or `apply`. *(why: typed, readable variadic code)*
- **TS-DESTRUCTURING-PARAMS** — Destructured parameters are one level deep with defaults on the left. *(why: readable signatures)*
- **TS-OPTIONS-OBJECT** — Many optional parameters become one options object. *(why: call sites that explain themselves)*

### Correctness Guidelines — `references/correctness.md`

- **TS-STRICT-EQUALITY** — Compare with `===` and `!==`. *(why: no implicit coercion)*
- **TS-THROW-ERRORS** — Throw and reject only with `Error` objects. *(why: every failure has a stack trace)*
- **TS-NEW-ERROR** — Create errors with `new`. *(why: consistent construction)*
- **TS-EXCEPTIONS** — Signal exceptional cases with exceptions and custom error classes. *(why: one error channel)*
- **TS-CATCH-UNKNOWN** — Caught values are `unknown` and assumed to be `Error`. *(why: typed handlers without defensive boilerplate)*
- **TS-NO-EMPTY-CATCH** — An empty `catch` explains itself in a comment. *(why: no silently swallowed failures)*
- **TS-ERROR-CAUSE** — An error's `cause` is the caught error. *(why: a chain of stack traces)*
- **TS-FOCUSED-TRY** — Keep `try` blocks small. *(why: clear which call can throw)*
- **TS-SWITCH-DEFAULT** — Every `switch` has a final `default` and no fall-through. *(why: no unhandled or accidental cases)*
- **TS-BRACES** — Control statements use braces. *(why: no statement silently outside its block)*
- **TS-NO-ASSIGN-IN-CONDITION** — Do not assign inside a condition. *(why: no `=` mistaken for `===`)*
- **TS-ITERATION** — Iterate arrays with `for…of`; never `for…in` over arrays. *(why: values, not string indices or inherited keys)*
- **TS-NUMBER-PARSING** — Parse numbers with `Number()` and check the result. *(why: no silently accepted garbage)*
- **TS-COERCION** — Coerce explicitly with `String()`, `Boolean()` or templates. *(why: visible conversions)*
- **TS-LITERALS-NOT-CONSTRUCTORS** — Build arrays and objects with literals. *(why: no constructor overload traps)*
- **TS-ARRAY-INTEGRITY** — Arrays hold indexed elements only. *(why: arrays that behave like arrays)*
- **TS-SPREAD-PLAIN** — Spread only plain objects into object literals. *(why: copies that contain what you expect)*
- **TS-NO-DYNAMIC-CODE** — No `eval` or `Function` from strings. *(why: safety and Content Security Policy compatibility)*
- **TS-NO-DEBUGGER-WITH** — No `debugger` statements and no `with`. *(why: shippable, analyzable code)*
- **TS-NO-GLOBAL-MUTATION** — Do not modify built-ins or add globals. *(why: no action at a distance)*
- **TS-STRINGS** — Use template literals for composed strings; no line continuations. *(why: readable strings without stray whitespace)*
- **TS-NUMBER-LITERALS** — Number literals use lowercase radix prefixes and no leading zeros. *(why: no accidental octal)*

### Documentation — `references/documentation.md`

- **TS-JSDOC-VS-COMMENTS** — JSDoc documents for users; line comments explain implementation. *(why: tools and readers find the right text)*
- **TS-DOCUMENT-EXPORTS** — Exported symbols have JSDoc. *(why: an API usable without reading its source)*
- **TS-COMMENTS-ADD-INFORMATION** — Comments say what the code does not. *(why: no noise that goes stale)*
- **TS-NO-JSDOC-TYPES** — JSDoc does not repeat what TypeScript already declares. *(why: one source of truth for types)*
- **TS-JSDOC-FORM** — JSDoc is well-formed Markdown with one tag per line. *(why: documentation that renders correctly)*
- **TS-DEPRECATION** — Deprecated symbols say what to use instead. *(why: callers who can fix their code)*

## Attribution

Adapted from the [Google TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html), © Google, licensed under [CC-BY 3.0](https://creativecommons.org/licenses/by/3.0/). This skill reorganizes, renames, rewrites, removes and adds rules as described above; Google does not endorse it. Most code examples are this skill's own; some are adapted from the guide's samples, which Google licenses under [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0).
