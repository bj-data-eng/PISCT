Rules in this section:
- TS-NO-ANY: Avoid `any`; use a specific type or `unknown`
- TS-INFERENCE: Leave trivially inferred types out
- TS-RETURN-TYPES: Annotate return types where they inform or protect
- TS-NULLABLE-AT-USE: Add `|null` or `|undefined` where a value is used, not in aliases
- TS-ANNOTATE-STRUCTURAL: Annotate object literals that implement a type
- TS-INTERFACE-OVER-ALIAS: Object types are interfaces, not type-literal aliases
- TS-ARRAY-SYNTAX: `T[]` for simple element types, `Array<T>` for complex ones
- TS-INDEX-SIGNATURES: Index signatures name their key; prefer `Map` and `Set`
- TS-SIMPLE-TYPES: Use the simplest type construct that works
- TS-NO-EMPTY-OBJECT-TYPE: Do not use `{}` as a type
- TS-NO-WRAPPER-TYPES: Use primitive types, never their wrapper objects
- TS-TUPLES-OR-NAMED: Return a tuple or a named object, not a `Pair` type
- TS-NO-RETURN-ONLY-GENERICS: No generics that appear only in the return type
- TS-ASSERTIONS-JUSTIFIED: Type and non-null assertions need a check or a reason
- TS-AS-SYNTAX: Assertions use `as`; double assertions go through `unknown`
- TS-ANNOTATE-NOT-ASSERT: Type object literals with an annotation, not `as`
- TS-NO-CONST-ENUM: Use `enum`, never `const enum`
- TS-ENUM-COMPARE: Compare enum values explicitly; never coerce them to boolean

# Type System Guidelines



## Avoid `any`; use a specific type or `unknown` (TS-NO-ANY) { #TS-NO-ANY }

<why>static types that actually check something.</why>

`any` is assignable to and from everything and lets every property be dereferenced, so it hides real errors and spreads: whatever touches an `any` becomes unchecked too. When `any` looks tempting, do one of these instead:

1. **Give it a real type**: an interface for the data's shape, an inline object type, a type alias, or a generic parameter.
2. **Use `unknown`** when the type really is not known. `unknown` accepts any value but allows nothing to be done with it until a type guard narrows it.
3. **Suppress the lint finding with a reason** in the rare legitimate case, such as a deliberately partial mock in a test (TS-LINT-SUPPRESS).

```ts
// Bad
const payload: any = JSON.parse(text);
payload.items.forEach(render); // unchecked

// Good
const payload: unknown = JSON.parse(text);
if (isOrderPayload(payload)) {
  payload.items.forEach(render);
}
```

**Strength:** should not use `any`; must not leave it unexplained. **Enforced by:** `typescript/no-explicit-any`, `typescript/no-unsafe-assignment`, `typescript/no-unsafe-argument`, `typescript/no-unsafe-call`, `typescript/no-unsafe-member-access`, `typescript/no-unsafe-return`. **Source:** [`any` Type](https://google.github.io/styleguide/tsguide.html#any), [Using `unknown` over `any`](https://google.github.io/styleguide/tsguide.html#any-unknown).



## Leave trivially inferred types out (TS-INFERENCE) { #TS-INFERENCE }

<why>less noise, annotations where they inform.</why>

Rely on inference for variables, fields and parameters whose type is obvious from a `string`, `number` or `boolean` literal. Do not repeat a generic argument that the annotation or the constructor already states.

Do annotate when it helps: an exported symbol whose type must be explicit for `isolatedDeclarations`, or a complex expression whose type a reader cannot see at a glance.

```ts
// Bad
let count: number = 0;
const names: Set<string> = new Set<string>();

// Good
let count = 0;
const names = new Set<string>();
const rows: string[] = await source.fetch().transform();
```

**Strength:** must for trivially inferred types and repeated generic arguments; judgement for the rest. **Enforced by:** `typescript/no-inferrable-types`, `typescript/consistent-generic-constructors`, `typescript/no-unnecessary-type-arguments`. **Source:** [Type inference](https://google.github.io/styleguide/tsguide.html#type-inference).



## Annotate return types where they inform or protect (TS-RETURN-TYPES) { #TS-RETURN-TYPES }

<why>documentation and earlier type errors.</why>

Return type annotations are optional in general. They document the function precisely and turn an accidental change of return type into an error at the function instead of at its callers, so add them for complex returns and consider them for exported functions. A project may adopt a stricter local policy that requires them on every exported function; record that policy in the project, and enforce it with the linter.

**Strength:** may; project may raise to must. **Enforced by:** *review*; `typescript/explicit-module-boundary-types` when a project requires them. **Source:** [Return types](https://google.github.io/styleguide/tsguide.html#return-types).



## Add `|null` or `|undefined` where a value is used, not in aliases (TS-NULLABLE-AT-USE) { #TS-NULLABLE-AT-USE }

<why>absence handled close to where it arises.</why>

A type alias must not include `|null` or `|undefined`. A nullable alias hides the fact that a value may be absent and lets absence travel through many layers. Write the union at the place the value is declared or returned, and handle the absent case near where it originates.

Use either `null` or `undefined` for absence, whichever the surrounding APIs use: many JavaScript APIs return `undefined`, many DOM APIs return `null`. There is no general preference.

```ts
// Bad
type Selection = NodeId | EdgeId | undefined;
function current(): Selection { … }

// Good
type Selection = NodeId | EdgeId;
function current(): Selection | undefined { … }
```

**Strength:** must. **Enforced by:** *review*. **Source:** [Nullable/undefined type aliases](https://google.github.io/styleguide/tsguide.html#nullableundefined-type-aliases), [Undefined and null](https://google.github.io/styleguide/tsguide.html#undefined-and-null).



## Annotate object literals that implement a type (TS-ANNOTATE-STRUCTURAL) { #TS-ANNOTATE-STRUCTURAL }

<why>errors at the declaration, not a distant call site.</why>

TypeScript's types are structural: a value fits a type if it has the required properties. When you write an object that is meant to be a `Foo`, annotate it as `Foo` where you declare it. Without the annotation the object's type is inferred from its contents, a missing or misspelled property goes unnoticed there, and the error appears later wherever the object is passed.

Define structural types with interfaces, not classes.

```ts
interface Animal {
  sound: string;
  name: string;
}

// Bad: inferred as {sound: string}; the error surfaces at some later call.
const cat = { sound: 'meow' };

// Good: the missing `name` is reported here.
const dog: Animal = { sound: 'bark', name: 'Rex' };
```

**Strength:** must. **Enforced by:** *review*. **Source:** [Use structural types](https://google.github.io/styleguide/tsguide.html#use-structural-types).



## Object types are interfaces, not type-literal aliases (TS-INTERFACE-OVER-ALIAS) { #TS-INTERFACE-OVER-ALIAS }

<why>one form, better tooling and performance.</why>

Declare the shape of an object with `interface`, not with a type alias for an object literal type. The two are nearly equivalent, so pick one; interfaces also display better in tooling and are cheaper for the compiler. Type aliases remain the right tool for unions, tuples, primitives and other type expressions.

```ts
// Bad
type User = { firstName: string; lastName: string };

// Good
interface User {
  firstName: string;
  lastName: string;
}
```

**Strength:** must. **Enforced by:** `typescript/consistent-type-definitions` (interface). **Source:** [Prefer interfaces over type literal aliases](https://google.github.io/styleguide/tsguide.html#prefer-interfaces).



## `T[]` for simple element types, `Array<T>` for complex ones (TS-ARRAY-SYNTAX) { #TS-ARRAY-SYNTAX }

<why>readable array types.</why>

When the element type is a simple name (letters, digits and dots), write `T[]` or `readonly T[]`. Multi-dimensional arrays of simple types that are not `readonly` use `T[][]`. When the element type is anything more complex, such as a union, an object type or a `readonly` inner array, write `Array<T>` or `ReadonlyArray<T>`. Apply the rule at each level of nesting.

```ts
// Good
let names: string[];
let frozen: readonly string[];
let cells: Array<string | number>;
let rows: Array<{ id: number; label: string }>;
let grid: ReadonlyArray<string[]>;

// Bad
let names: Array<string>;
let cells: (string | number)[];
let grid: readonly string[][];
```

**Strength:** must. **Enforced by:** `typescript/array-type` (`array-simple`). **Source:** [`Array<T>` Type](https://google.github.io/styleguide/tsguide.html#arrayt-type).



## Index signatures name their key; prefer `Map` and `Set` (TS-INDEX-SIGNATURES) { #TS-INDEX-SIGNATURES }

<why>intent stated, object-as-map pitfalls avoided.</why>

When an object is used as a dictionary, give the index signature's key a meaningful label: `{[userName: string]: number}`, not `{[key: string]: number}`. Better, use `Map` or `Set`: they state the intent, accept keys other than strings, and avoid the surprises of plain objects used as maps. Use `Record<Keys, Value>` when the set of keys is known statically.

**Strength:** must for the key label; should consider `Map` and `Set`. **Enforced by:** *review*. **Source:** [Indexable types / index signatures](https://google.github.io/styleguide/tsguide.html#indexable-key-string-type).



## Use the simplest type construct that works (TS-SIMPLE-TYPES) { #TS-SIMPLE-TYPES }

<why>types a reader can evaluate.</why>

Mapped and conditional types (and the utilities built on them, such as `Pick`, `Partial` and `Omit`) are allowed, but they make the reader compute the type in their head, their evaluation is subtle and changes between compiler versions, and editor tooling such as find-references sees through them poorly. Always use the simplest construct that expresses the type. A little repetition is cheaper than a clever type expression; often an interface that extends another, or a nested field, says the same thing more plainly.

```ts
// Allowed, but the reader must evaluate it.
type FoodPreferences = Pick<User, 'favoriteIcecream' | 'favoriteChocolate'>;

// Usually clearer.
interface FoodPreferences {
  favoriteIcecream: string;
  favoriteChocolate: string;
}
interface User extends FoodPreferences {
  shoeSize: number;
}
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Mapped and conditional types](https://google.github.io/styleguide/tsguide.html#mapped-conditional-types).



## Do not use `{}` as a type (TS-NO-EMPTY-OBJECT-TYPE) { #TS-NO-EMPTY-OBJECT-TYPE }

<why>a type that means what it says.</why>

`{}` does not mean "empty object": it accepts every value except `null` and `undefined`, including numbers and strings. Use the type you actually mean:

- `unknown` for an opaque value that may be anything, including `null`.
- `Record<string, T>` for a dictionary-like object.
- `object` for any non-primitive value.

**Strength:** should. **Enforced by:** `typescript/no-empty-object-type`. **Source:** [`{}` Type](https://google.github.io/styleguide/tsguide.html#empty-interface-type).



## Use primitive types, never their wrapper objects (TS-NO-WRAPPER-TYPES) { #TS-NO-WRAPPER-TYPES }

<why>no surprising boxed values.</why>

Write `string`, `number` and `boolean`, never `String`, `Number`, `Boolean` or `Object` as types. Never construct the wrappers with `new`: a `new Boolean(false)` is truthy. Calling them as plain functions to convert a value (`String(n)`, `Boolean(x)`) is fine and is the preferred way to coerce (TS-COERCION).

**Strength:** must. **Enforced by:** `typescript/no-wrapper-object-types`, `eslint/no-new-wrappers`. **Source:** [Wrapper types](https://google.github.io/styleguide/tsguide.html#wrapper-types), [Wrapper objects for primitive types](https://google.github.io/styleguide/tsguide.html#primitive-types-wrapper-classes).



## Return a tuple or a named object, not a `Pair` type (TS-TUPLES-OR-NAMED) { #TS-TUPLES-OR-NAMED }

<why>lightweight multiple returns.</why>

Do not define generic `Pair`-style interfaces with fields like `first` and `second`. Return a tuple type and destructure it, or, when names make the meaning clearer, an inline object type.

```ts
function splitInHalf(input: string): [string, string] { … }
const [left, right] = splitInHalf(text);

function splitHostPort(address: string): { host: string; port: number } { … }
const { host, port } = splitHostPort(address);
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Tuple types](https://google.github.io/styleguide/tsguide.html#tuple-types).



## No generics that appear only in the return type (TS-NO-RETURN-ONLY-GENERICS) { #TS-NO-RETURN-ONLY-GENERICS }

<why>no hidden unchecked casts.</why>

Do not write an API whose type parameter appears only in its return type, such as `function get<T>(key: string): T`. Nothing constrains `T`, so the caller picks any type and the function is an unchecked cast in disguise. When you must call an existing API of this shape, always pass the type argument explicitly so the cast is at least visible.

**Strength:** should. **Enforced by:** `typescript/no-unnecessary-type-parameters`. **Source:** [Return type only generics](https://google.github.io/styleguide/tsguide.html#return-type-only-generics).



## Type and non-null assertions need a check or a reason (TS-ASSERTIONS-JUSTIFIED) { #TS-ASSERTIONS-JUSTIFIED }

<why>no silenced compiler without evidence.</why>

`x as Foo` and `y!` tell the compiler to stop checking and insert nothing at runtime, so a wrong assertion becomes a crash somewhere else. Prefer a runtime check that narrows the type. Where you know from local reasoning that the assertion is safe, write a comment saying why, unless the reason is plain from the surrounding lines.

```ts
// Bad
(node as SourceNode).path;
selection!.id;

// Good
if (node instanceof SourceNode) {
  node.path;
}

// `selection` was set by the click handler that opened this menu.
selection!.id;
```

**Strength:** should. **Enforced by:** `typescript/no-non-null-assertion`, `typescript/no-unsafe-type-assertion`, `typescript/no-unnecessary-type-assertion`; a justified use carries a suppression with its reason. **Source:** [Type and non-nullability assertions](https://google.github.io/styleguide/tsguide.html#type-and-non-nullability-assertions).



## Assertions use `as`; double assertions go through `unknown` (TS-AS-SYNTAX) { #TS-AS-SYNTAX }

<why>one unambiguous assertion form.</why>

Write type assertions with `as`, never with angle brackets. The `as` form forces parentheses when a member is accessed, so it cannot be misread. When the compiler rejects a direct assertion and you are sure it is safe, assert through `unknown`, never through `any` or `{}`, and say why.

```ts
// Bad
const length = (<Row>value).cells.length;

// Good
const length = (value as Row).cells.length;

// The worker only ever posts Row messages.
const row = event.data as unknown as Row;
```

**Strength:** must. **Enforced by:** `typescript/consistent-type-assertions`. **Source:** [Type assertion syntax](https://google.github.io/styleguide/tsguide.html#type-assertions-syntax), [Double assertions](https://google.github.io/styleguide/tsguide.html#double-assertions).



## Type object literals with an annotation, not `as` (TS-ANNOTATE-NOT-ASSERT) { #TS-ANNOTATE-NOT-ASSERT }

<why>excess and misspelled properties caught.</why>

Give an object literal its type with `: Foo` on the variable or the function's return type, not with `as Foo` on the literal. An annotation makes the compiler check every property; an assertion accepts unknown and misspelled properties, so a renamed field goes unnoticed.

```ts
interface Options {
  retries: number;
  label?: string;
}

// Bad: `lable` is silently accepted.
const bad = { retries: 3, lable: 'x' } as Options;

// Good: `lable` is an error.
const good: Options = { retries: 3, label: 'x' };
```

**Strength:** must. **Enforced by:** `typescript/consistent-type-assertions` with object-literal assertions disallowed. **Source:** [Type assertions and object literals](https://google.github.io/styleguide/tsguide.html#type-assertions-and-object-literals).



## Use `enum`, never `const enum` (TS-NO-CONST-ENUM) { #TS-NO-CONST-ENUM }

<why>enums visible to every consumer.</why>

Use plain `enum`. A regular enum is already immutable; `const enum` is a separate optimization feature that erases the enum from the emitted JavaScript, which makes it invisible to JavaScript users of the module.

**Strength:** must. **Enforced by:** `oxc/no-const-enum`. **Source:** [Const enums](https://google.github.io/styleguide/tsguide.html#enums).



## Compare enum values explicitly; never coerce them to boolean (TS-ENUM-COMPARE) { #TS-ENUM-COMPARE }

<why>no dependence on an enum's numeric value.</why>

Do not convert an enum value to a boolean, explicitly (`Boolean(level)`, `!!level`) or implicitly (`if (level)`). The first member of a numeric enum is `0` and therefore falsy, which readers do not expect. Compare against a named member, and test for `undefined` separately when the value is optional.

```ts
enum SupportLevel { NONE, BASIC, ADVANCED }

// Bad
if (level) { … }

// Good
if (level !== SupportLevel.NONE) { … }
if (maybeLevel !== undefined && maybeLevel !== SupportLevel.NONE) { … }
```

**Strength:** must. **Enforced by:** partially, by `typescript/strict-boolean-expressions` and `typescript/no-unsafe-enum-comparison`; *review* for plain numeric enums. **Source:** [Type coercion](https://google.github.io/styleguide/tsguide.html#type-coercion), [Implicit coercion](https://google.github.io/styleguide/tsguide.html#implicit-coercion).
