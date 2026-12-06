Rules in this section:
- TS-FUNCTION-DECLARATIONS: Named functions are function declarations
- TS-ARROW-FUNCTIONS: Use arrow functions, not function expressions
- TS-ARROW-BODY: A concise arrow body means the result is used
- TS-THIS-SCOPE: `this` appears only where a class or typed `this` defines it
- TS-WRAP-CALLBACKS: Pass arrow wrappers, not bare named functions, as callbacks
- TS-NO-ARROW-PROPERTIES: Classes do not store arrow functions as properties
- TS-PARAMETER-DEFAULTS: Default parameter values are simple and side-effect free
- TS-REST-SPREAD: Use rest parameters and spread, not `arguments` or `apply`
- TS-DESTRUCTURING-PARAMS: Destructured parameters are one level deep with defaults on the left
- TS-OPTIONS-OBJECT: Many optional parameters become one options object

# Functions Guidelines

Terms used here: a *function declaration* is a statement starting with `function`; a *function expression* is the `function` keyword used as a value; an *arrow function* uses `=>` and has either a *concise body* (an expression) or a *block body* (braces).



## Named functions are function declarations (TS-FUNCTION-DECLARATIONS) { #TS-FUNCTION-DECLARATIONS }

<why>one obvious form for named functions.</why>

Define a named function with a function declaration, not by assigning an arrow function or function expression to a `const`. An arrow function assigned to a name is fine when the name needs an explicit function type. Inside another function either form may be used; inside a method, prefer arrows because they see the method's `this`.

```ts
// Bad
const area = (shape: Shape) => shape.width * shape.height;

// Good
function area(shape: Shape): number {
  return shape.width * shape.height;
}

// Fine: the annotation is the point.
const matches: SearchFunction = (source, text) => source.includes(text);
```

**Strength:** should. **Enforced by:** `eslint/func-style` rejects named function expressions; *review* for top-level arrow functions, which the lint must allow because nested ones are legitimate. **Source:** [Prefer function declarations for named functions](https://google.github.io/styleguide/tsguide.html#function-declarations), [Nested functions](https://google.github.io/styleguide/tsguide.html#nested-functions).



## Use arrow functions, not function expressions (TS-ARROW-FUNCTIONS) { #TS-ARROW-FUNCTIONS }

<why>lexical `this` and less syntax.</why>

Where a function is a value (a callback, an argument, a returned function), write an arrow function. Do not use `function` expressions. The only exceptions are generator functions, which have no arrow form, and the rare function that must receive a dynamically bound `this`.

```ts
// Bad
items.forEach(function (item) {
  render(item);
});

// Good
items.forEach((item) => {
  render(item);
});
```

**Strength:** must. **Enforced by:** `eslint/prefer-arrow-callback`. **Source:** [Do not use function expressions](https://google.github.io/styleguide/tsguide.html#function-expressions).



## A concise arrow body means the result is used (TS-ARROW-BODY) { #TS-ARROW-BODY }

<why>no accidentally leaked return values.</why>

Use a concise body (`x => expr`) only when the caller uses the returned value. When the function is called for its effect, use a block body so that it returns `void`; otherwise the expression's value leaks to a caller that may act on it. Where a one-liner is still wanted and the expression returns a value, prefix it with `void`; on an expression that already returns nothing, `void` is noise and the block body is the fix.

```ts
// Bad: the promise chain receives console.log's result.
ready.then((value) => console.log(value));

// Good
ready.then((value) => {
  console.log(value);
});

// Good: `Map.set` returns the map, which `void` discards.
ready.then((value) => void cache.set(key, value));

// Good: the result is used.
const long = names.filter((name) => name.length > 20);
```

**Strength:** must. **Enforced by:** `typescript/no-confusing-void-expression`, `typescript/strict-void-return`. **Source:** [Arrow function bodies](https://google.github.io/styleguide/tsguide.html#arrow-function-bodies).



## `this` appears only where a class or typed `this` defines it (TS-THIS-SCOPE) { #TS-THIS-SCOPE }

<why>no guessing what `this` is.</why>

Use `this` only in class constructors and methods, in functions that declare an explicit `this` parameter type, and in arrow functions written inside one of those. Never use `this` to mean the global object, an event target, or the receiver of an unnecessary `call` or `apply`.

Function declarations and function expressions do not use `this` unless rebinding it is their purpose, which is discouraged. Prefer an arrow function or an explicit parameter over `f.bind(this)` and over `const self = this`.

```ts
// Bad: what is `this` here?
function onClick() {
  this.textContent = 'clicked';
}
button.onclick = onClick;

// Good
button.onclick = () => {
  button.textContent = 'clicked';
};
```

**Strength:** must. **Enforced by:** `typescript/no-this-alias`, `unicorn/no-this-assignment`, `eslint/no-extra-bind`; the compiler's `noImplicitThis` (part of `strict`). **Source:** [this](https://google.github.io/styleguide/tsguide.html#features-this), [Rebinding `this`](https://google.github.io/styleguide/tsguide.html#rebinding-this).



## Pass arrow wrappers, not bare named functions, as callbacks (TS-WRAP-CALLBACKS) { #TS-WRAP-CALLBACKS }

<why>no accidental extra arguments.</why>

Higher-order functions often pass more arguments than you expect: `map` passes the index and the array too. A named function handed over directly receives them all, and if it has optional parameters the call type-checks and silently does the wrong thing. Pass an arrow function that forwards exactly the arguments you mean. Passing a function directly is fine when it is defined locally and written to be used as that callback.

```ts
// Bad: the index is passed as the `fractionDigits` argument.
const labels = values.map(formatNumber);

// Good
const labels = values.map((value) => formatNumber(value));
```

**Strength:** should. **Enforced by:** *review*; optionally `unicorn/no-array-callback-reference`, which is stricter than this rule because it also rejects purpose-built local callbacks. **Source:** [Prefer passing arrow functions as callbacks](https://google.github.io/styleguide/tsguide.html#functions-as-callbacks).



## Classes do not store arrow functions as properties (TS-NO-ARROW-PROPERTIES) { #TS-NO-ARROW-PROPERTIES }

<why>`this` handled visibly at the call site.</why>

Do not initialize a class property to an arrow function as a way of pre-binding `this`. A call site that passes `this.handler` then looks as if it forgot to bind, and only non-local knowledge shows that it is correct. Keep handlers as methods, and call them from an arrow function at the point of use. Avoid taking or passing a bare reference to an instance method.

The exception is an event handler that must later be removed: there an arrow-function property is the right tool, because it gives one stable, bound reference for both `addEventListener` and `removeEventListener`. Do not use `bind` in the expression that installs a handler, because that creates a reference you cannot remove.

```ts
class Tooltip {
  attach(): void {
    // No need to remove: plain arrow at the call site.
    this.element.addEventListener('click', () => {
      this.toggle();
    });
    // Must be removed later: stable arrow property.
    window.addEventListener('resize', this.onResize);
  }

  detach(): void {
    window.removeEventListener('resize', this.onResize);
  }

  private readonly onResize = () => {
    this.reposition();
  };
}
```

**Strength:** should. **Enforced by:** `typescript/unbound-method`; *review* for the property form. **Source:** [Arrow functions as properties](https://google.github.io/styleguide/tsguide.html#arrow-functions-as-properties), [Event handlers](https://google.github.io/styleguide/tsguide.html#event-handlers).



## Default parameter values are simple and side-effect free (TS-PARAMETER-DEFAULTS) { #TS-PARAMETER-DEFAULTS }

<why>predictable calls.</why>

An optional parameter may have a default initializer. The initializer must not have observable side effects and should be as simple as possible; it must not hand out shared mutable state. Use defaults sparingly.

```ts
// Good
function connect(port = 8080, hosts: string[] = []) {}

// Bad: side effect in the initializer.
let nextId = 0;
function createNode(id = nextId++) {}
```

**Strength:** must for side effects; should for simplicity. **Enforced by:** *review*. **Source:** [Parameter initializers](https://google.github.io/styleguide/tsguide.html#parameter-initializers).



## Use rest parameters and spread, not `arguments` or `apply` (TS-REST-SPREAD) { #TS-REST-SPREAD }

<why>typed, readable variadic code.</why>

Accept a variable number of arguments with a rest parameter, never through the `arguments` object, and never name a variable or parameter `arguments`. Call a function with an array of arguments using spread syntax, not `Function.prototype.apply`.

```ts
function sum(first: number, ...rest: number[]): number { … }
sum(...values);
```

**Strength:** must. **Enforced by:** `eslint/prefer-rest-params`, `eslint/prefer-spread`. **Source:** [Prefer rest and spread when appropriate](https://google.github.io/styleguide/tsguide.html#rest-and-spread).



## Destructured parameters are one level deep with defaults on the left (TS-DESTRUCTURING-PARAMS) { #TS-DESTRUCTURING-PARAMS }

<why>readable signatures.</why>

A destructured object parameter uses a single level of shorthand properties: no nested patterns and no computed keys. Put default values on the left-hand side, inside the pattern. If the whole parameter is optional it defaults to `{}` (or `[]` for an array pattern), never to an object that carries the defaults.

For returning or passing several values, prefer object destructuring over array destructuring: the elements get names and can have different types.

```ts
interface Options {
  retries?: number;
  label?: string;
}

// Good
function run({ retries = 3, label = 'job' }: Options = {}) {}

// Bad: nested pattern, and defaults supplied on the right.
function runNested({ limits: { retries } }: { limits: Options }) {}
function runDefault({ retries, label }: Options = { retries: 3, label: 'job' }) {}
```

**Strength:** must. **Enforced by:** *review*. **Source:** [Object destructuring](https://google.github.io/styleguide/tsguide.html#object-destructuring), [Array destructuring](https://google.github.io/styleguide/tsguide.html#array-destructuring).



## Many optional parameters become one options object (TS-OPTIONS-OBJECT) { #TS-OPTIONS-OBJECT }

<why>call sites that explain themselves.</why>

When a function has more than a small handful of optional parameters with no natural order, take one object parameter and destructure it. The same fix applies when a call needs "parameter name" comments such as `/* shouldRender= */ true` to be understood: prefer changing the signature to accept a named object. Where such a comment is still needed, it goes before the value and ends with `=`.

```ts
// Bad
layout(nodes, true, false, 40);

// Good
layout(nodes, { animate: true, snapToGrid: false, spacing: 40 });
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Parameter initializers](https://google.github.io/styleguide/tsguide.html#parameter-initializers), [Comments when calling a function](https://google.github.io/styleguide/tsguide.html#comments-when-calling-a-function).
