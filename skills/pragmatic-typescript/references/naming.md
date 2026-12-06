Rules in this section:
- TS-DESCRIPTIVE-NAMES: Names are descriptive and unabbreviated
- TS-NAME-CASING: Casing follows the identifier's kind
- TS-ACRONYMS-AS-WORDS: Acronyms are cased as words
- TS-NO-TYPE-DECORATION: Names carry no type or visibility decoration
- TS-CONSTANT-CASE: `CONSTANT_CASE` is for module-level constants only
- TS-UNUSED-UNDERSCORE: A leading `_` marks a required but unused binding
- TS-ALIAS-NAMES: Local aliases keep the name of what they alias
- TS-ASCII-IDENTIFIERS: Identifiers use ASCII letters and digits
- TS-DECLARATION-OWNS-NAME: Naming rules bind the original declaration

# Naming Guidelines

No type-aware naming lint is available in every toolchain (see [enforcement.md](enforcement.md)), so most of this section is enforced in review. That makes it more important, not less.



## Names are descriptive and unabbreviated (TS-DESCRIPTIVE-NAMES) { #TS-DESCRIPTIVE-NAMES }

<why>code readable by someone new to the project.</why>

A name must be clear to a reader who does not know the project. Do not use abbreviations that are ambiguous or unfamiliar outside the team, and do not abbreviate by dropping letters from a word. Universally known abbreviations (`url`, `id`, `dns`) are fine.

Short names, including single letters, are acceptable for a variable in scope for ten lines or fewer and for parameters that are not part of an exported API.

```ts
// Good
errorCount, dnsConnectionIndex, referrerUrl, customerId

// Bad
nErr, wgcConnections, cstmrId, kSecondsPerDay
```

**Strength:** must. **Enforced by:** *review*; optionally `eslint/id-length`. **Source:** [Descriptive names](https://google.github.io/styleguide/tsguide.html#descriptive-names).



## Casing follows the identifier's kind (TS-NAME-CASING) { #TS-NAME-CASING }

<why>the kind of a symbol visible from its name.</why>

| Casing | Used for |
| --- | --- |
| `UpperCamelCase` | classes, interfaces, type aliases, enums, decorators, type parameters, TSX component functions |
| `lowerCamelCase` | variables, parameters, functions, methods, properties, module namespace imports |
| `CONSTANT_CASE` | module-level constants and enum members (see TS-CONSTANT-CASE) |

A type parameter may be a single capital letter (`T`) or `UpperCamelCase`. A namespace import is `lowerCamelCase` whatever the file is called: `import * as fooBar from './foo-bar';`. Test function names in xUnit-style frameworks may use `_` to separate parts, as in `parse_whenEmpty_returnsNull`.

**Strength:** must. **Enforced by:** *review*; `eslint/new-cap` covers constructors. A full naming lint needs `typescript/naming-convention`, where the linter provides it. **Source:** [Rules by identifier type](https://google.github.io/styleguide/tsguide.html#naming-rules-by-identifier-type), [Type parameters](https://google.github.io/styleguide/tsguide.html#identifiers-type-parameters), [Imports](https://google.github.io/styleguide/tsguide.html#identifiers-imports), [Test names](https://google.github.io/styleguide/tsguide.html#identifiers-test-names).



## Acronyms are cased as words (TS-ACRONYMS-AS-WORDS) { #TS-ACRONYMS-AS-WORDS }

<why>one unambiguous camel-case form.</why>

Treat an acronym inside a name as an ordinary word: `loadHttpUrl`, `customerId`, not `loadHTTPURL` or `customerID`. The exception is a name a platform already defines, such as `XMLHttpRequest`.

**Strength:** must. **Enforced by:** *review*. **Source:** [Camel case](https://google.github.io/styleguide/tsguide.html#camel-case).



## Names carry no type or visibility decoration (TS-NO-TYPE-DECORATION) { #TS-NO-TYPE-DECORATION }

<why>the type system already says it.</why>

TypeScript records types and visibility, so names do not repeat them:

- No leading or trailing underscore on private properties or methods.
- No `opt_` prefix on optional parameters.
- No `I` prefix or `Interface` suffix on interfaces, unless that is the established idiom of the environment the code lives in. Name an interface for why it exists: `TodoItemStorage`, not `ITodoItem`.
- No Hungarian notation.

**Strength:** should. **Enforced by:** *review*. **Source:** [Naming style](https://google.github.io/styleguide/tsguide.html#naming-style).



## `CONSTANT_CASE` is for module-level constants only (TS-CONSTANT-CASE) { #TS-CONSTANT-CASE }

<why>a reliable signal for values that never change.</why>

`CONSTANT_CASE` says a value is not meant to change. It may be used for values that are technically mutable (an object that is not frozen) to tell readers not to modify them.

Only module-level symbols, `static readonly` fields of module-level classes, and enum members may use it. Anything that can be created more than once during the program's life, such as a local variable, uses `lowerCamelCase`. A module-level arrow function that implements an interface may also be `lowerCamelCase`.

```ts
const UNIT_SUFFIXES = { milliseconds: 'ms', seconds: 's' };

class Retry {
  private static readonly MAX_ATTEMPTS = 5;
}
```

**Strength:** must. **Enforced by:** *review*. **Source:** [Constants](https://google.github.io/styleguide/tsguide.html#identifiers-constants).



## A leading `_` marks a required but unused binding (TS-UNUSED-UNDERSCORE) { #TS-UNUSED-UNDERSCORE }

<why>intent visible to readers and the linter.</why>

When syntax forces you to name something you will not use, prefix it with an underscore; a meaningful name after the underscore is better than a bare `_`. Do not use the prefix for trailing unused parameters: leave those out. The exception is a method meant to be overridden, which may keep its full parameter list. Never use `_` as a suffix. To skip elements when destructuring an array, leave the position empty instead of naming it: `const [first, , third] = values;`.

```ts
// The index is needed, the element is not.
const evens = items.filter((_item, index) => index % 2 === 0);

// Bad: trailing unused parameter should be omitted.
const live = items.filter((item, _index) => item.active);
```

**Strength:** must. **Enforced by:** `eslint/no-unused-vars` with an ignore pattern of `^_`. `eslint/no-underscore-dangle` must be off: it rejects exactly these bindings. **Source:** [Underscore prefix/suffix](https://google.github.io/styleguide/tsguide.html#identifiers-underscore-prefix-suffix).



## Local aliases keep the name of what they alias (TS-ALIAS-NAMES) { #TS-ALIAS-NAMES }

<why>one name per thing.</why>

A local alias of an existing symbol uses that symbol's name and casing exactly. Declare variable aliases with `const` and class-field aliases with `readonly`.

```ts
const { BrewState } = coffee;

class Teapot {
  readonly BrewState = BrewState;
}
```

**Strength:** must. **Enforced by:** *review*; `eslint/no-useless-rename` for no-op renames. **Source:** [Aliases](https://google.github.io/styleguide/tsguide.html#aliases).



## Identifiers use ASCII letters and digits (TS-ASCII-IDENTIFIERS) { #TS-ASCII-IDENTIFIERS }

<why>names anyone can type and search.</why>

Identifiers use only ASCII letters and digits, plus underscores where TS-CONSTANT-CASE, TS-UNUSED-UNDERSCORE or test names allow them. Do not use `$` unless a third-party framework's naming convention requires it; if a project adopts a `$` suffix for observables, it applies it consistently.

**Strength:** must. **Enforced by:** *review*. **Source:** [Identifiers](https://google.github.io/styleguide/tsguide.html#identifiers), [Dollar sign](https://google.github.io/styleguide/tsguide.html#identifiers-dollar-sign).



## Naming rules bind the original declaration (TS-DECLARATION-OWNS-NAME) { #TS-DECLARATION-OWNS-NAME }

<why>external contracts handled once, where they enter.</why>

A member that overrides or implements another, or appears in a contextually typed object literal, has to match the existing name to compile. The naming rules therefore apply where a member is first declared. If an external contract (a wire format, a third-party API) dictates a non-conforming name, keep it at that one declaration with a narrow suppression and a comment giving the reason (TS-LINT-SUPPRESS). Code that extends or implements the declaration follows it without further suppressions. Where the original declaration is yours to change, fix the name instead.

```ts
interface ServerResponse {
  // Matches the JSON field sent by the billing service.
  error_code: number;
}
```

**Strength:** must. **Enforced by:** *review*. **Source:** [Overridden and implemented members](https://google.github.io/styleguide/tsguide.html#overridden-and-implemented-members).
