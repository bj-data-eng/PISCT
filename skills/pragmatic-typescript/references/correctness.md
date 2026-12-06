Rules in this section:
- TS-STRICT-EQUALITY: Compare with `===` and `!==`
- TS-THROW-ERRORS: Throw and reject only with `Error` objects
- TS-NEW-ERROR: Create errors with `new`
- TS-EXCEPTIONS: Signal exceptional cases with exceptions and custom error classes
- TS-CATCH-UNKNOWN: Caught values are `unknown` and assumed to be `Error`
- TS-NO-EMPTY-CATCH: An empty `catch` explains itself in a comment
- TS-ERROR-CAUSE: An error's `cause` is the caught error
- TS-FOCUSED-TRY: Keep `try` blocks small
- TS-SWITCH-DEFAULT: Every `switch` has a final `default` and no fall-through
- TS-BRACES: Control statements use braces
- TS-NO-ASSIGN-IN-CONDITION: Do not assign inside a condition
- TS-ITERATION: Iterate arrays with `for…of`; never `for…in` over arrays
- TS-NUMBER-PARSING: Parse numbers with `Number()` and check the result
- TS-COERCION: Coerce explicitly with `String()`, `Boolean()` or templates
- TS-LITERALS-NOT-CONSTRUCTORS: Build arrays and objects with literals
- TS-ARRAY-INTEGRITY: Arrays hold indexed elements only
- TS-SPREAD-PLAIN: Spread only plain objects into object literals
- TS-NO-DYNAMIC-CODE: No `eval` or `Function` from strings
- TS-NO-DEBUGGER-WITH: No `debugger` statements and no `with`
- TS-NO-GLOBAL-MUTATION: Do not modify built-ins or add globals
- TS-STRINGS: Use template literals for composed strings; no line continuations
- TS-NUMBER-LITERALS: Number literals use lowercase radix prefixes and no leading zeros

# Correctness Guidelines

These rules prevent bugs that JavaScript permits and TypeScript's type checker does not catch. Almost all of them are lint rules; turn them on (see [enforcement.md](enforcement.md)).



## Compare with `===` and `!==` (TS-STRICT-EQUALITY) { #TS-STRICT-EQUALITY }

<why>no implicit coercion.</why>

Always use `===` and `!==`. The loose operators coerce their operands in ways that are hard to predict. The single exception is comparison with the literal `null`: `x == null` and `x != null` may be used to test for `null` and `undefined` together.

```ts
if (kind === 'source' && count !== 0) { … }
if (selection == null) { … } // null or undefined
```

**Strength:** must. **Enforced by:** `eslint/eqeqeq` (allowing `== null`). **Source:** [Equality checks](https://google.github.io/styleguide/tsguide.html#equality-checks).



## Throw and reject only with `Error` objects (TS-THROW-ERRORS) { #TS-THROW-ERRORS }

<why>every failure has a stack trace.</why>

Throw only `Error` or a subclass. Never throw a string, number, `null`, `undefined` or a plain object: only `Error` instances carry a stack trace. The same applies to every API that passes a failure value along, including `Promise.reject`, the `reject` callback of a promise executor, and the `abort` methods of `AbortController` and `AbortSignal`. `Promise.reject()` with no argument is also a violation. Calling `abort()` with no argument is fine, because the platform then supplies an error.

```ts
// Bad
throw 'not found';
Promise.reject('not found');

// Good
throw new Error('Node not found.');
return Promise.reject(new NotFoundError(id));
controller.abort(new Error('Superseded by a newer request.'));
```

**Strength:** must. **Enforced by:** `typescript/only-throw-error`, `typescript/prefer-promise-reject-errors`. **Source:** [Only throw errors](https://google.github.io/styleguide/tsguide.html#only-throw-errors).



## Create errors with `new` (TS-NEW-ERROR) { #TS-NEW-ERROR }

<why>consistent construction.</why>

Write `new Error(…)`, not a bare `Error(…)` call. Both produce an error, but `new` matches how every other object is created.

**Strength:** must. **Enforced by:** `unicorn/throw-new-error`. **Source:** [Instantiate errors using `new`](https://google.github.io/styleguide/tsguide.html#instantiate-errors-using-new).



## Signal exceptional cases with exceptions and custom error classes (TS-EXCEPTIONS) { #TS-EXCEPTIONS }

<why>one error channel.</why>

Use exceptions when exceptional cases occur. Define a custom `Error` subclass wherever the built-in `Error` cannot carry the information a caller needs. Prefer throwing over ad-hoc schemes such as returning an object with an `error` property or passing an error container for the callee to fill in.

*Local note.* A project may adopt a typed result convention for expected, recoverable outcomes at a specific boundary. That is a deliberate project decision recorded in the project, not something to improvise per function.

**Strength:** should. **Enforced by:** *review*. **Source:** [Exception handling](https://google.github.io/styleguide/tsguide.html#exception-handling).



## Caught values are `unknown` and assumed to be `Error` (TS-CATCH-UNKNOWN) { #TS-CATCH-UNKNOWN }

<why>typed handlers without defensive boilerplate.</why>

Type the catch variable as `unknown` (the compiler's `useUnknownInCatchVariables`, part of `strict`, does this by default). Because all code follows TS-THROW-ERRORS, a handler should assume the value is an `Error`: narrow it once with `instanceof` or an assertion function and move on.

Do not write handlers that defensively cover strings, numbers and other non-`Error` values. Do that only for a specific API known to throw such values, and say so in a comment naming the API.

```ts
function assertIsError(value: unknown): asserts value is Error {
  if (!(value instanceof Error)) throw new Error('Thrown value is not an Error.');
}

try {
  load();
} catch (error: unknown) {
  assertIsError(error);
  report(error.message);
}
```

**Strength:** should assume `Error`; must not handle other types without a known cause. **Enforced by:** `typescript/use-unknown-in-catch-callback-variable`; compiler `strict`. **Source:** [Catching and rethrowing](https://google.github.io/styleguide/tsguide.html#catching-and-rethrowing).



## An empty `catch` explains itself in a comment (TS-NO-EMPTY-CATCH) { #TS-NO-EMPTY-CATCH }

<why>no silently swallowed failures.</why>

Doing nothing in response to an exception is almost never right. When it is, the `catch` block contains a comment that says why. In tests, do not use try-then-fail patterns to assert that code throws: the handler also catches the failure signal. Use the test framework's throw assertion.

```ts
try {
  return parseNumeric(text);
} catch {
  // Not numeric: fall through and treat the response as text.
}
return parseText(text);
```

**Strength:** must. **Enforced by:** `eslint/no-empty`. **Source:** [Empty catch blocks](https://google.github.io/styleguide/tsguide.html#empty-catch-blocks).



## An error's `cause` is the caught error (TS-ERROR-CAUSE) { #TS-ERROR-CAUSE }

<why>a chain of stack traces.</why>

When an error is given a `cause`, the cause must be an `Error`, not a status value or a string. Because caught values are assumed to be errors (TS-CATCH-UNKNOWN), a catch variable may be passed as the cause without a further check.

*Local policy:* when a `catch` block throws a new error, it passes the caught one as `{cause: error}`. The source guide does not require this; the lint rule below does, and it keeps the original stack trace.

Take care to pass an options object. An `Error` is itself assignable to the options parameter, so `new Error('message', error)` compiles and quietly drops the cause.

```ts
try {
  await save(graph);
} catch (error: unknown) {
  throw new Error('Could not save the pipeline.', { cause: error });
}
```

**Strength:** must for the cause's type; the always-pass-a-cause policy is local. **Enforced by:** `eslint/preserve-caught-error`; *review* for the options-object mistake. **Source:** [ErrorOptions cause must be an Error object](https://google.github.io/styleguide/tsguide.html#error-cause).



## Keep `try` blocks small (TS-FOCUSED-TRY) { #TS-FOCUSED-TRY }

<why>clear which call can throw.</why>

Put only the code that may throw inside `try`, where that does not hurt readability. Moving the following lines out shows the reader which call is expected to fail. A call that cannot throw may stay inside when extracting it would need an awkward temporary. A `try` may be widened around a whole loop when a `try` per iteration would cost performance.

```ts
let result: Result;
try {
  result = fetchResult();
} catch (error: unknown) {
  …
}
use(result);
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Keep try blocks focused](https://google.github.io/styleguide/tsguide.html#keep-try-blocks-focused).



## Every `switch` has a final `default` and no fall-through (TS-SWITCH-DEFAULT) { #TS-SWITCH-DEFAULT }

<why>no unhandled or accidental cases.</why>

Every `switch` statement has a `default` group, placed last, even when it contains no code. Every non-empty `case` group ends with `break`, `return` or a thrown error; it never falls through to the next group. Empty groups may share a body.

When switching over a union or enum, make the `default` group prove exhaustiveness by passing the value to a function that takes `never`. That is compatible with this rule and turns a newly added member into a compile error.

```ts
switch (kind) {
  case 'csv':
  case 'parquet':
    openSource(kind);
    break;
  case 'join':
    openJoin();
    break;
  default:
    assertNever(kind);
}
```

**Strength:** must. **Enforced by:** `eslint/default-case`, `eslint/default-case-last`, `eslint/no-fallthrough`; compiler `noFallthroughCasesInSwitch`; optionally `typescript/switch-exhaustiveness-check`. **Source:** [Switch statements](https://google.github.io/styleguide/tsguide.html#switch-statements). The exhaustiveness idiom is a local addition.



## Control statements use braces (TS-BRACES) { #TS-BRACES }

<why>no statement silently outside its block.</why>

The body of `if`, `else`, `for`, `do` and `while` is a braced block, even for a single statement, and its first statement starts on a new line. The one exception: an `if` statement that fits entirely on one line may omit the braces.

```ts
if (ready) {
  start();
}
if (done) return;
```

**Strength:** must. **Enforced by:** `eslint/curly` (multi-line); *review* for one-line `for` and `while` bodies, which that setting also lets through. **Source:** [Control flow statements and blocks](https://google.github.io/styleguide/tsguide.html#control-flow-statements-blocks).



## Do not assign inside a condition (TS-NO-ASSIGN-IN-CONDITION) { #TS-NO-ASSIGN-IN-CONDITION }

<why>no `=` mistaken for `===`.</why>

Avoid assigning a variable inside the condition of a control statement. Where the assignment form really is clearer, such as a `while` loop that reads the next item, wrap the assignment in an extra pair of parentheses to show that it is intended.

```ts
while ((match = pattern.exec(text))) { … }
```

**Strength:** should. **Enforced by:** `eslint/no-cond-assign`. **Source:** [Assignment in control statements](https://google.github.io/styleguide/tsguide.html#assignment-in-control-statements).



## Iterate arrays with `for…of`; never `for…in` over arrays (TS-ITERATION) { #TS-ITERATION }

<why>values, not string indices or inherited keys.</why>

Iterate an array with `for (const item of items)`. `forEach` and an indexed `for` loop are also allowed; use `items.entries()` when the index is needed alongside the value.

Never use `for…in` on an array: it yields the indices, as strings. On objects, `for…in` also visits inherited enumerable properties, so either filter each key with an own-property check or, better, iterate `Object.keys`, `Object.values` or `Object.entries` with `for…of`.

```ts
for (const node of nodes) { … }
for (const [index, node] of nodes.entries()) { … }
for (const [key, value] of Object.entries(settings)) { … }
```

**Strength:** should prefer `for…of`; must not use `for…in` on arrays; must filter or avoid `for…in` on objects. **Enforced by:** `typescript/no-for-in-array`, `eslint/guard-for-in`, `typescript/prefer-for-of`. **Source:** [Iterating containers](https://google.github.io/styleguide/tsguide.html#iterating-containers), [Iterating objects](https://google.github.io/styleguide/tsguide.html#iterating-objects).



## Parse numbers with `Number()` and check the result (TS-NUMBER-PARSING) { #TS-NUMBER-PARSING }

<why>no silently accepted garbage.</why>

Convert a string to a number with `Number(text)`, then check the result and handle failure explicitly: parsing does not throw, it returns `NaN`. Do not use unary plus (`+text`), which is easy to miss in review, or `parseFloat`, which ignores trailing garbage. Use `parseInt` only when a non-decimal radix is required; then validate the input's characters before parsing and check the result for `NaN`.

```ts
const width = Number(input);
if (!Number.isFinite(width)) throw new Error(`Invalid width: ${input}`);
```

**Strength:** must. **Enforced by:** `eslint/no-implicit-coercion` for unary plus, `eslint/no-restricted-globals` for `parseFloat` and `parseInt` (a justified non-decimal `parseInt` carries a suppression with its reason); *review* for the result check. **Source:** [Coercing to numbers](https://google.github.io/styleguide/tsguide.html#coercing-to-numbers).



## Coerce explicitly with `String()`, `Boolean()` or templates (TS-COERCION) { #TS-COERCION }

<why>visible conversions.</why>

Convert to a string with `String(value)` or a template literal, and to a boolean with `Boolean(value)` or `!!value`. Do not convert to a string by concatenating with `''`; the operands of `+` should have matching types.

Inside the condition of `if`, `for` and `while`, do not add an explicit boolean conversion: the condition already coerces. Either rely on truthiness or compare explicitly (`items.length > 0`); both are fine. Enum values are the exception and are always compared explicitly (TS-ENUM-COMPARE).

```ts
// Bad
if (!!selection) { … }
const label = count + '';

// Good
if (selection) { … }
const label = String(count);
```

**Strength:** must for conditions; should for string concatenation. **Enforced by:** `eslint/no-extra-boolean-cast`, `eslint/no-implicit-coercion`, `typescript/restrict-plus-operands`. **Source:** [Type coercion](https://google.github.io/styleguide/tsguide.html#type-coercion), [Implicit coercion](https://google.github.io/styleguide/tsguide.html#implicit-coercion).



## Build arrays and objects with literals (TS-LITERALS-NOT-CONSTRUCTORS) { #TS-LITERALS-NOT-CONSTRUCTORS }

<why>no constructor overload traps.</why>

Do not call the `Array` constructor, with or without `new`: `new Array(2)` makes two empty slots while `new Array(2, 3)` makes `[2, 3]`. Use a literal, or `Array.from({length: n})` for an array of a given size. Do not call the `Object` constructor; use `{}`.

```ts
const pair = [2, 3];
const zeros = Array.from<number>({ length: 5 }).fill(0);
```

**Strength:** must. **Enforced by:** `eslint/no-array-constructor`, `unicorn/no-new-array`, `eslint/no-object-constructor`. **Source:** [Do not use the `Array` constructor](https://google.github.io/styleguide/tsguide.html#array-constructor), [Do not use the `Object` constructor](https://google.github.io/styleguide/tsguide.html#object-constructor).



## Arrays hold indexed elements only (TS-ARRAY-INTEGRITY) { #TS-ARRAY-INTEGRITY }

<why>arrays that behave like arrays.</why>

Do not define or read non-numeric properties on an array, other than `length`. For keyed data use a `Map`, or an object.

**Strength:** must. **Enforced by:** *review*. **Source:** [Do not define properties on arrays](https://google.github.io/styleguide/tsguide.html#do-not-define-properties-on-arrays).



## Spread only plain objects into object literals (TS-SPREAD-PLAIN) { #TS-SPREAD-PLAIN }

<why>copies that contain what you expect.</why>

Object spread makes a shallow copy of an object's own enumerable properties, and later keys override earlier ones. Do not spread a value whose prototype is not the plain object prototype: a class instance loses its methods, and an array spread into an object becomes index-keyed with no `length`.

```ts
const defaults = { retries: 3, label: 'job' };
const options = { ...defaults, retries: 5 }; // retries is 5

// Bad
const copy = { ...['a', 'b'] }; // {0: 'a', 1: 'b'}
```

**Strength:** should. **Enforced by:** `typescript/no-misused-spread`. **Source:** [Using spread syntax](https://google.github.io/styleguide/tsguide.html#object-spread-syntax).



## No `eval` or `Function` from strings (TS-NO-DYNAMIC-CODE) { #TS-NO-DYNAMIC-CODE }

<why>safety and Content Security Policy compatibility.</why>

Do not use `eval` or the `Function` constructor with a string of code. They are dangerous and do not work under a strict Content Security Policy. The same goes for passing code as a string to timers (a local addition, matching the lint rule below). A module loader is the only place such a thing can be justified.

**Strength:** must. **Enforced by:** `eslint/no-eval`, `eslint/no-new-func`, `typescript/no-implied-eval`. **Source:** [Dynamic code evaluation](https://google.github.io/styleguide/tsguide.html#dynamic-code-evaluation).



## No `debugger` statements and no `with` (TS-NO-DEBUGGER-WITH) { #TS-NO-DEBUGGER-WITH }

<why>shippable, analyzable code.</why>

Committed code contains no `debugger` statement. The `with` statement is never used; it has been banned in strict mode since ES5.

**Strength:** must. **Enforced by:** `eslint/no-debugger`, `eslint/no-with`. **Source:** [Debugger statements](https://google.github.io/styleguide/tsguide.html#debugger-statements), [`with`](https://google.github.io/styleguide/tsguide.html#disallowed-features-with).



## Do not modify built-ins or add globals (TS-NO-GLOBAL-MUTATION) { #TS-NO-GLOBAL-MUTATION }

<why>no action at a distance.</why>

Never add methods to built-in types, on the constructor or on its prototype, and avoid libraries that do. Do not add properties to the global object unless a third-party API leaves no other way.

**Strength:** must. **Enforced by:** `eslint/no-extend-native`; `eslint/no-global-assign` for reassigned built-in globals; *review* for added globals. **Source:** [Modifying built-in objects](https://google.github.io/styleguide/tsguide.html#modifying-builtin-objects).



## Use template literals for composed strings; no line continuations (TS-STRINGS) { #TS-STRINGS }

<why>readable strings without stray whitespace.</why>

Prefer a template literal to concatenation when a string is built from several pieces. Template literals may span lines.

Never end a line inside a string with a backslash to continue it: trailing whitespace after the backslash breaks it, and the indentation of the next line ends up inside the string. Concatenate, or keep a long string on one line when breaking it would hurt searching for it.

```ts
const summary = `${rowCount} rows • ${columnCount} columns`;
```

**Strength:** should for templates; must for line continuations. **Enforced by:** `eslint/prefer-template`, `eslint/no-multi-str`. **Source:** [Template literals](https://google.github.io/styleguide/tsguide.html#template-literals), [No line continuations](https://google.github.io/styleguide/tsguide.html#no-line-continuations).



## Number literals use lowercase radix prefixes and no leading zeros (TS-NUMBER-LITERALS) { #TS-NUMBER-LITERALS }

<why>no accidental octal.</why>

Write hexadecimal, octal and binary literals with exactly `0x`, `0o` and `0b`, in lowercase. Never start a number with a zero unless it is immediately followed by one of those letters.

**Strength:** must. **Enforced by:** formatter, which lowercases the prefix; the compiler rejects legacy octal literals. **Source:** [Number literals](https://google.github.io/styleguide/tsguide.html#number-literals).
