Rules in this section:
- TS-READONLY: Properties never reassigned are `readonly`
- TS-PARAMETER-PROPERTIES: Use parameter properties for plain constructor assignment
- TS-FIELD-INITIALIZERS: Initialize fields where they are declared
- TS-NO-CTOR-ONLY-MEMBERS: State used only during construction stays local to the constructor
- TS-VISIBILITY: Restrict visibility; omit the redundant `public`
- TS-PRIVATE-KEYWORD: Privacy uses TypeScript's `private`, not `#private` fields
- TS-NO-PRIVATE-BYPASS: Never reach around visibility with `obj['name']`
- TS-PURE-ACCESSORS: Getters are pure and accessors are not pass-throughs
- TS-NO-STATIC-THIS: No `this` in static members; call statics on their own class
- TS-MODULE-FUNCTIONS: Prefer module-level functions to private static methods
- TS-CONSTRUCTORS: Constructors are called with parentheses and omitted when empty
- TS-NO-PROTOTYPE: Do not manipulate prototypes
- TS-TOSTRING-SAFE: `toString` always succeeds and has no side effects
- TS-ITERABLE-CLASSES: Iterable classes define `[Symbol.iterator]`
- TS-DECORATORS: Do not define decorators; use only those a framework requires

# Classes Guidelines



## Properties never reassigned are `readonly` (TS-READONLY) { #TS-READONLY }

<why>mutation visible in the declaration.</why>

Mark every property that is not reassigned after the constructor with `readonly`. The value need not be deeply immutable; the modifier says the binding does not change.

**Strength:** must. **Enforced by:** `typescript/prefer-readonly` for private members; *review* for the others. **Source:** [Use readonly](https://google.github.io/styleguide/tsguide.html#use-readonly).



## Use parameter properties for plain constructor assignment (TS-PARAMETER-PROPERTIES) { #TS-PARAMETER-PROPERTIES }

<why>no boilerplate plumbing.</why>

When a constructor parameter is only stored in a member, declare it as a parameter property instead of declaring the member and assigning it by hand. Document such a property with an `@param` tag on the constructor.

```ts
// Bad
class Renderer {
  private readonly canvas: Canvas;
  constructor(canvas: Canvas) {
    this.canvas = canvas;
  }
}

// Good
class Renderer {
  constructor(private readonly canvas: Canvas) {}
}
```

**Strength:** must. **Enforced by:** `typescript/parameter-properties` (prefer parameter properties), `typescript/no-unnecessary-parameter-property-assignment`. **Source:** [Parameter properties](https://google.github.io/styleguide/tsguide.html#parameter-properties).



## Initialize fields where they are declared (TS-FIELD-INITIALIZERS) { #TS-FIELD-INITIALIZERS }

<why>simpler or absent constructors and stable object shapes.</why>

If a member's initial value does not depend on a constructor parameter, initialize it at its declaration. Often this removes the constructor altogether.

A field initializer should not read a parameter property (`this.state` where `state` is a constructor parameter property): the order in which these run is changing to match JavaScript semantics, and such code is becoming a compile error. Initialize that field in the constructor body.

Properties should never be added to or removed from an instance after construction. A field that is filled in later is declared and initialized to `undefined`, so the object's shape never changes.

```ts
// Bad
class Session {
  private readonly users: string[];
  constructor() {
    this.users = [];
  }
}

// Good
class Session {
  private readonly users: string[] = [];
}
```

**Strength:** must initialize at the declaration; should for the two cautions. **Enforced by:** *review*. **Source:** [Field initializers](https://google.github.io/styleguide/tsguide.html#field-initializers).



## State used only during construction stays local to the constructor (TS-NO-CTOR-ONLY-MEMBERS) { #TS-NO-CTOR-ONLY-MEMBERS }

<why>classes with less state.</why>

A value that only the constructor uses is a local variable of the constructor, not a member, and a dependency that is only consulted during construction is a plain parameter, not a parameter property. The same applies to helper methods that exist only to compute construction-time state. Fewer members means a class that is easier to reason about.

```ts
// Bad: `loader` is kept alive but never used again.
class Catalog {
  private readonly entries: Entry[];
  constructor(private readonly loader: Loader) {
    this.entries = this.loader.loadAll();
  }
}

// Good
class Catalog {
  private readonly entries: Entry[];
  constructor(loader: Loader) {
    this.entries = loader.loadAll();
  }
}
```

**Strength:** should. **Enforced by:** *review*; the compiler's `noUnusedLocals` reports private members that are never read. **Source:** [Don't create member variables only used in constructors](https://google.github.io/styleguide/tsguide.html#no-ctor-only-members).



## Restrict visibility; omit the redundant `public` (TS-VISIBILITY) { #TS-VISIBILITY }

<why>decoupled code and no noise.</why>

Give every property, method and type the narrowest visibility that works. Consider turning a private method into a non-exported function in the same file.

Members are public by default, so never write the `public` modifier, with one exception: a non-`readonly` public parameter property needs it (`constructor(public name: string)`), because without a modifier the parameter would not become a property at all.

```ts
// Bad
class Node {
  public label = '';
  constructor(public readonly id: NodeId) {}
}

// Good
class Node {
  label = '';
  constructor(readonly id: NodeId) {}
}
```

**Strength:** must for the `public` modifier; should for narrowing. **Enforced by:** `typescript/explicit-member-accessibility` (no `public`). **Source:** [Visibility](https://google.github.io/styleguide/tsguide.html#visibility).



## Privacy uses TypeScript's `private`, not `#private` fields (TS-PRIVATE-KEYWORD) { #TS-PRIVATE-KEYWORD }

<why>one privacy mechanism.</why>

Declare private members with the `private` modifier, not with JavaScript `#name` private fields. Static type checking already enforces the visibility, and one mechanism is easier to read than two.

*Adapted.* The source guide bans `#private` outright, mainly because down-levelling it to old JavaScript targets is slow and large. That reason does not apply to a project whose target supports private fields natively. In such a project `#name` is acceptable where privacy must hold at runtime, for example against untrusted code in the same realm; record that decision in the project and do not mix the two styles casually.

**Strength:** should. **Enforced by:** *review*. **Source:** [No #private fields](https://google.github.io/styleguide/tsguide.html#private-fields).



## Never reach around visibility with `obj['name']` (TS-NO-PRIVATE-BYPASS) { #TS-NO-PRIVATE-BYPASS }

<why>`private` that tools and readers can trust.</why>

Do not use bracket access with a string literal to read or write a private or protected member from outside its class. Marking something `private` tells people and tools, such as unused-code checks, that every use is inside the class. If a member is used from outside the class's own code, it is not private: make it `protected` or public.

**Strength:** must. **Enforced by:** `typescript/dot-notation`. **Source:** [Properties used outside of class lexical scope](https://google.github.io/styleguide/tsguide.html#properties-used-outside-of-class-lexical-scope).



## Getters are pure and accessors are not pass-throughs (TS-PURE-ACCESSORS) { #TS-PURE-ACCESSORS }

<why>property reads without surprises.</why>

A getter must be a pure function: the same result for the same state, and no change to observable state. Reading a property must never do work the reader cannot see.

Do not write a getter and setter pair that only forwards to a hidden field. Make the property public, or `readonly` if it should not be assigned from outside. At least one accessor of a pair must do something real, such as validating or normalizing. A property hidden behind accessors may be named with any whole word as prefix or suffix (`wrappedBar`, `internalBar`); inside the class, go through the accessor where possible.

```ts
// Bad: changes state on read.
get next() {
  return this.nextId++;
}

// Bad: pass-through pair; just make `bar` public.
get bar() { return this.barInternal; }
set bar(value: string) { this.barInternal = value; }

// Good: the setter normalizes.
get bar() { return this.wrappedBar || 'bar'; }
set bar(value: string) { this.wrappedBar = value.trim(); }
```

*Adapted.* The source guide also forbids defining accessors with `Object.defineProperty` because it interferes with an optimizer's property renaming. That reason is tool-specific and is omitted; defining accessors that way is still unidiomatic in a class.

**Strength:** must. **Enforced by:** *review*; `eslint/getter-return`, `eslint/no-setter-return`. **Source:** [Getters and setters](https://google.github.io/styleguide/tsguide.html#classes-getters-and-setters).



## No `this` in static members; call statics on their own class (TS-NO-STATIC-THIS) { #TS-NO-STATIC-THIS }

<why>no surprising static inheritance.</why>

Do not use `this` inside a static method or static initializer. Static fields are inherited and can be overridden by subclasses, so `this.storage` in a static method may not be the field you see. Refer to the class by name.

Call a static method only on the class that defines it. Never call it on a subclass that merely inherits it, and avoid calling it through a variable that may hold either the class or a subclass.

```ts
class ShoeStore {
  static storage: Storage = createStorage();

  static isAvailable(shoe: Shoe): boolean {
    return ShoeStore.storage.has(shoe.id); // not this.storage
  }
}
```

**Strength:** must not use static `this`; must not call a static on a subclass that does not define it; should not dispatch statics through a variable. **Enforced by:** *review*. **Source:** [Avoid static `this` references](https://google.github.io/styleguide/tsguide.html#static-this), [Do not rely on dynamic dispatch](https://google.github.io/styleguide/tsguide.html#avoid-static-method-dynamic-dispatch).



## Prefer module-level functions to private static methods (TS-MODULE-FUNCTIONS) { #TS-MODULE-FUNCTIONS }

<why>less class surface.</why>

Where it does not hurt readability, write a helper as a non-exported function in the module instead of a private static method. It needs no class to exist, and the class stays focused on its instances.

**Strength:** should. **Enforced by:** *review*. **Source:** [Avoid private static methods](https://google.github.io/styleguide/tsguide.html#avoid-private-static-methods).



## Constructors are called with parentheses and omitted when empty (TS-CONSTRUCTORS) { #TS-CONSTRUCTORS }

<why>no ambiguity and no dead code.</why>

Always call a constructor with parentheses, even with no arguments: `new Foo()`, never `new Foo`.

Do not write an empty constructor or one that only calls `super` with the same arguments; the language supplies both. Keep a constructor with an empty body when it carries parameter properties, a visibility modifier such as `private constructor() {}`, or parameter decorators.

**Strength:** must for parentheses; should for omission. **Enforced by:** `eslint/no-useless-constructor`; formatter adds the parentheses. **Source:** [Constructors](https://google.github.io/styleguide/tsguide.html#constructors).



## Do not manipulate prototypes (TS-NO-PROTOTYPE) { #TS-NO-PROTOTYPE }

<why>classes defined in one readable place.</why>

Define behaviour with `class` syntax. Ordinary code does not assign to `prototype` objects and does not touch `__proto__`. Mixins and changes to the prototypes of built-in objects are forbidden. Code that implements a framework may need to, and is the only exception.

**Strength:** must. **Enforced by:** `eslint/no-proto`, `eslint/no-extend-native`; *review* for the rest. **Source:** [Do not manipulate prototypes directly](https://google.github.io/styleguide/tsguide.html#class-prototypes).



## `toString` always succeeds and has no side effects (TS-TOSTRING-SAFE) { #TS-TOSTRING-SAFE }

<why>safe logging and debugging.</why>

A class may override `toString`, but the method must never throw and must not change visible state. Be careful about calling other methods from it: a failure path that itself stringifies the object recurses without end.

**Strength:** must. **Enforced by:** *review*. **Source:** [Overriding toString](https://google.github.io/styleguide/tsguide.html#overriding-tostring).



## Iterable classes define `[Symbol.iterator]` (TS-ITERABLE-CLASSES) { #TS-ITERABLE-CLASSES }

<why>collections that work with `for…of` and spread.</why>

A class that is logically a collection defines a `[Symbol.iterator]` method, so that callers can use `for…of`, spread and destructuring on it. Beyond that, use `Symbol` sparingly, and be careful with other built-in symbols, which older runtimes may not support.

```ts
class NodeList {
  private readonly nodes: Node[] = [];

  [Symbol.iterator](): Iterator<Node> {
    return this.nodes[Symbol.iterator]();
  }
}
```

**Strength:** should. **Enforced by:** *review*. **Source:** [Computed properties](https://google.github.io/styleguide/tsguide.html#class-computed-properties).



## Do not define decorators; use only those a framework requires (TS-DECORATORS) { #TS-DECORATORS }

<why>no reliance on an unstable feature.</why>

Do not write new decorators. Use a decorator only when a framework the project depends on defines it and requires it. TypeScript's original decorators were experimental and have diverged from the standard proposal, so custom ones are a maintenance risk.

When a decorator is used, it sits directly above the symbol it decorates with no blank line between, and any JSDoc goes before the decorator, never between the decorator and the symbol.

```ts
/** Renders the pipeline canvas. */
@customElement('pipeline-canvas')
export class PipelineCanvas extends LitElement {}
```

*Adapted.* The source guide names the specific frameworks in use at Google; this rule states the principle without them.

**Strength:** must. **Enforced by:** *review*. **Source:** [Decorators](https://google.github.io/styleguide/tsguide.html#decorators), [Place documentation prior to decorators](https://google.github.io/styleguide/tsguide.html#place-documentation-prior-to-decorators).
