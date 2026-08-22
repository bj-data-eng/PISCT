# PISCT Rust Modeling Guide

This optional guide governs Rust model design, review, and refactoring when the
current repository contains Rust and the focused Rust-modeling trigger applies.
Its canonical distribution is bundled at
`workflow/references/rust-modeling-guide.md`. Do not require or create
repository copies unless the user-defined/discussed goal explicitly includes one.

Repository policy and source provide package-specific facts and may impose stricter
constraints. They cannot weaken this guide, the dependency rules, or the absolute
prohibition on PISCT-owned `unsafe`.

The objective is not more types. The objective is a model whose owner, phase,
valid states, transitions, conversions, and failures are evident from its API and
testable in the owning package or component.

## 1. Required Modeling Decision

Before adding or materially changing a model, record these decisions in the
specification or one-task brief:

1. **Owner:** the one package or component that owns the concept and its invariants.
2. **Phase:** authored, normalized, resolved, algorithm, runtime, backend, or
   fixture.
3. **Observable behavior:** what callers may construct, request, observe, and
   receive on failure.
4. **Invariants:** every invalid value, combination, and transition the boundary
   must prevent.
5. **Representation:** the least powerful Rust construct that encodes those facts.
6. **Construction:** every path that can create or mutate the value.
7. **Transitions and conversions:** their owners, required context, loss, and
   failure semantics.
8. **Evidence:** focused tests and public/API checks that prove the model.

If any item is unresolved, the model is not ready for an implementation plan.

## 2. Assign One Owner

The owner defines intrinsic validation, constructors, state transitions, semantic
errors, and the public front door. Callers request behavior through that contract;
they do not reconstruct its rules.

- Derive package, component, adapter, and integration ownership from the current
  repository's committed architecture and manifests.
- A consumer may choose policy, but it does not duplicate producer invariants.
- A test package may own fixtures and harness schemas; it does not become the owner
  of production semantics.

Repeated matches, validation, or conversion in multiple packages indicate
missing owner behavior or a missing adapter. A small feature that requires
coordinated model edits across many packages is a boundary warning. Resolve
ownership before adding a shared convenience type or dependency.

## 3. Name Phases Explicitly

Use separate types when phases have different valid states, available context, or
allowed operations.

| Phase | Meaning | Required property |
|---|---|---|
| Authored | User, CSS, template, configuration, or descriptor input | Preserves authored meaning and diagnostic provenance |
| Normalized | Intrinsically valid, canonical domain form | Equivalent inputs have one representation; no external context was guessed |
| Resolved | Context-dependent symbolic choices made concrete | Records or is keyed by every context input that affects resolution |
| Algorithm | Temporary state owned by one computation | Cannot escape as a public domain value without an explicit conversion |
| Runtime | Live identity, lifecycle, scheduling, registry, or retained state | Transitions and stale-handle behavior are explicit |
| Backend | Native or implementation-specific resource and capability state | Hidden behind a safe domain-owned boundary |
| Fixture | Test, oracle, snapshot, or generated interchange data | Conversion to production input is explicit and validated |

Do not reuse one type across phases merely because its fields currently match. Do
not add phase suffixes when invariants and behavior are actually identical.

## 4. Choose The Least Powerful Construct

| Need | Default construct | Do not use it when |
|---|---|---|
| Same semantics, shorter spelling | Type alias | The compiler must prevent mixing or construction |
| One semantic primitive, ID, unit, handle, revision, or bounded scalar | Newtype | Several fields jointly define validity or behavior |
| Several fields with coupled invariants | Struct with private fields | Callers must distinguish a closed set of states with different data |
| One closed choice in one phase | Enum | Variants span phases or most callers reject most variants |
| Public call order must be unrepresentable when invalid | Typestate | State is dynamic, stored heterogeneously, or only internally observed |
| Open shared behavior with multiple meaningful implementations or an intentional backend boundary | Small trait | A concrete type or closed enum owns all valid implementations |
| Independent combinable capabilities | Typed set or flags newtype | Combinations have cross-field invariants requiring a private struct |

Prefer concrete types until openness is a product contract. A test fake alone is
not sufficient reason to introduce a trait.

### Broad-enum stop rule

Stop and split an enum when any of these is true:

- variants belong to different phases or owners;
- validity depends on another flag, field, feature, backend, or call order;
- multiple callers immediately reject or reinterpret most variants;
- one new behavior requires edits to unrelated matches;
- test-only, generator-only, and production states share the same public choice;
- documentation must list which variants are legal for each caller.

An enum is appropriate only when it expresses one finite semantic choice and every
exhaustive caller is entitled to know that choice.

## 5. Encode Invariants At Construction

Use private fields and constructors that return only valid values. Use `TryFrom` or
a named fallible constructor when caller input can be rejected. Methods that mutate
a value must preserve the same invariants.

Audit every construction path:

- constructors and factory functions;
- builders and setters;
- `Default`;
- `From`, `TryFrom`, parsing, and deserialization;
- cloning with field updates;
- fixture and generator conversion;
- internal mutation and state restoration.

`Default` is allowed only when the domain has a real, valid neutral value. Never
use a placeholder default that becomes valid only after later mutation. Do not
expose public fields when a later invariant would require a breaking change.

Validation of external input returns a semantic error; it does not panic. An
internal assertion is appropriate only for an invariant already guaranteed by a
checked boundary and should identify that boundary.

## 6. Separate Validation, Normalization, Resolution, And Lowering

These operations are not interchangeable:

- **Intrinsic validation** checks facts available from the value alone. The domain
  owner performs it.
- **Lossless normalization** chooses one representation without changing meaning
  or requiring external context. The domain owner performs it once.
- **Contextual resolution** uses an explicit basis, environment, capability set,
  registry, locale, style, or runtime state. Use a named method such as
  `resolve_against` and return a phase-specific type.
- **Lossy lowering** discards or approximates information for a target. Use a named
  adapter with explicit target, failure, and diagnostic policy.

Use `From` only for total, infallible, unsurprising, meaning-preserving conversion.
Use `TryFrom` for intrinsic validation. Use a named method or adapter when context,
policy, allocation, I/O, loss, or backend capability affects the result.

Do not add convenience conversion paths that bypass the canonical boundary. Test
round trips where conversion is intended to preserve meaning and test exact loss or
rejection where it is not.

## 7. Preserve Symbolic Values Until Their Owner Can Resolve Them

A percentage, calculation, fallback list, resource handle, capability request, or
deferred command remains symbolic until the layer with all required context owns
the decision.

- An authored or normalized type may contain symbolic structure.
- A resolved type must not retain an “unresolved” escape variant.
- Resolution receives every influencing input explicitly or through one typed
  context object.
- A cache key includes the value plus every context revision or identity that can
  change its result.
- Missing context returns an explicit unresolved/error outcome; it is not replaced
  with a guessed default.

Early collapse is a correctness bug when later layers need information that was
discarded.

## 8. Model Identity, Units, And Revisions Semantically

Use newtypes for values the compiler must not mix: logical and device pixels,
durations and frame counts, node and window IDs, resource and generation IDs,
revisions, spans, offsets, axes, roles, and capability keys.

For each newtype, decide deliberately:

- equality, ordering, hashing, and serialization semantics;
- whether zero, negative, non-finite, or out-of-range values are valid;
- whether arithmetic is meaningful and in which unit;
- whether display output is user-facing, diagnostic, or stable interchange;
- whether identities can be stale or reused and how generation is represented.

Do not derive traits merely because the inner primitive supports them. Floating
point wrappers must define finite/NaN policy before exposing equality or ordering.
Opaque revisions are compared for identity or ordering only when the owner
guarantees that meaning; callers do not perform arbitrary revision arithmetic.

## 9. Model State And Transitions

Use typestate when a public or crate boundary can make invalid call order
unrepresentable and the states do not need heterogeneous runtime storage. Use a
private enum plus transition methods for dynamic runtime state.

For every state machine, specify:

- initial and terminal states;
- allowed transitions and triggering command/event;
- idempotent, duplicate, and out-of-order behavior;
- state changed before and after each emitted event;
- failure atomicity and partial-result policy;
- cancellation, timeout, shutdown, and resource cleanup;
- stale identity or generation behavior;
- provenance and diagnostics for rejected transitions.

No caller directly mutates state fields. One owner applies transitions and emits
events after the observable state is coherent.

## 10. Normalize Commands Before Applying Them

Commands crossing module, crate, task, runtime, host, or backend boundaries use an
owned normalized form when callers must agree on validation, ordering, expansion,
deduplication, mutation, events, invalidation, revisions, or capabilities.

Define:

1. command identity and ordering;
2. validation and normalization;
3. atomicity and partial-failure behavior;
4. duplicate and replay semantics;
5. cancellation and resource ownership;
6. emitted events and revision advancement;
7. capability rejection or fallback policy.

Do not interpret the same command independently at each backend or call site.

## 11. Keep Concurrency And Time Explicit

State which component owns mutable state and which execution plane may access it.
Prefer message passing, immutable snapshots, or safe synchronization through typed
contracts. Never add `unsafe` to force `Send`, `Sync`, pinning, aliasing, callbacks,
or foreign handles.

- Do not hide coordination in process-global mutable state.
- Cancellation and shutdown are state transitions, not dropped booleans.
- A task result identifies the request/generation it completes so stale work can be
  rejected.
- Time-dependent logic receives an owned clock/timer abstraction only when the
  domain needs controllable time; do not add a trait solely to mock one call.
- Tests wait for observable conditions with bounded diagnostic deadlines, not
  arbitrary sleeps.

## 12. Use Semantic Errors

Framework boundaries return errors that identify the rejected operation and the
violated contract. Distinguish where applicable:

- invalid caller input;
- unsupported but well-formed input;
- missing resolution context;
- stale identity or invalid state transition;
- unavailable backend capability;
- dependency/backend failure;
- cancellation, timeout, or shutdown.

Preserve source spans, command IDs, resource identities, and underlying safe error
sources when they materially improve diagnosis. Keep prose rendering at display or
process edges; internal control flow matches typed variants.

For public error enums, decide evolution strategy before release. Adding a variant
can break exhaustive downstream matches; use sealing, `#[non_exhaustive]`, or a
stable wrapper only when that evolution policy is intentional. Do not erase useful
semantics into a string merely to avoid this decision.

## 13. Use Traits Deliberately

Introduce a trait only when the owning domain can state stable shared behavior and
one of these is true:

- multiple meaningful production implementations exist or are part of the reviewed
  design; or
- the trait is an intentional host/backend/executor boundary whose substitution is
  a product requirement.

Keep the trait small and behavior-oriented. Decide whether downstream
implementations are supported; seal the trait when they are not. Require object
safety only when dynamic dispatch is used. Avoid associated types or generic
methods that make the actual consumer unnecessarily complex.

Do not introduce a trait solely so a unit test can mock an internal function. Test
through the owned front door or use a private typed harness.

## 14. Model Capabilities As Contracts

Features choose compiled surface; capabilities describe what a selected backend or
host can do at runtime. Do not conflate them.

Use typed capability reports or query APIs. Define whether absence causes rejection,
an explicit fallback, deferred resolution, or a reduced result. The domain owner
chooses policy; backends report facts.

Do not scatter backend-name matches, platform `cfg` branches, or error strings as
capability detection. Test capability reporting independently from command
application and test fake/real parity for the same report.

## 15. Keep Fake And Production Semantics Aligned

Tests exercise real public or crate front-door behavior by default. A fake may omit
external effects or store a smaller representation, but it preserves every relevant
command, validation, state transition, event, error, cancellation, capability, and
cleanup semantic.

- Never add production-visible API solely for tests.
- Before substituting a dependency, list the relevant side effects and semantics.
- Assert mock calls or counts only when that interaction is the owned observable
  contract.
- Assert resulting state, event, error, or external effect otherwise.
- Use condition-based waits that re-read current state and report the last observed
  state on timeout.

A fake that bypasses the behavior under test is not evidence, even when the test is
green.

## 16. Treat Public APIs As Product Models

Expose intentional front doors from `lib.rs`; keep implementation modules private
by default. Public surface includes types, constructors, fields, reexports, traits,
impls, errors, defaults, serialization, features, docs, examples, and MSRV.

For every public change:

1. classify it as additive, breaking, or internal-only;
2. show how callers construct only valid values;
3. show how errors and unsupported capabilities are handled;
4. account for enum exhaustiveness, trait evolution, and serialization stability;
5. verify every supported affected feature combination;
6. update docs/examples and source-derived API artifacts in their owning repository;
7. run configured API or semver checks.

Avoid broad prelude reexports, public fields, common grab-bag modules, half-modeled
feature states, and access to another component through private paths.

## 17. Required Test Evidence

Use RED-GREEN-REFACTOR for changed behavior. The focused RED names the triggering
condition and observable outcome and fails for the intended missing behavior.

Cover every applicable category:

- valid and invalid construction through every public path;
- boundary values, units, and non-finite numeric policy;
- every allowed and rejected state transition;
- duplicate, replay, cancellation, timeout, and partial-failure behavior;
- conversion round trips, contextual resolution, and explicit loss;
- typed error variants and diagnostic provenance;
- fake/production contract parity;
- affected feature and capability combinations;
- concurrency ordering and stale-result rejection;
- public examples and configured API/semver checks.

Property tests are useful for algebraic invariants, normalization idempotence,
round trips, and broad generated input. They supplement, not replace, named behavior
tests and concrete failure cases.

## 18. Apply Repository-Owned Architecture

Before applying this guide, read the owning repository's committed policy and
manifest. For cross-repository work, read the committed policy, manifests, and
integration declarations in every explicitly scoped repository at the reviewed
revisions. Those versioned sources own the current package inventory, roles,
allowed dependency edges, features, generator paths, and configured checks; do
not cache that mutable map in this guide.

The stable boundary is evidence-based ownership: each package owns the domain
and adapters assigned by current source, cross-repository composition belongs to
the repository that current architecture assigns it to, and dependencies remain
directional and acyclic.

## 19. Review Stop Condition

A model is ready only when a reviewer can answer all of these from source and its
specification without relying on convention:

- Who owns the concept?
- Which phase does each type represent?
- Which invalid values and transitions are unconstructable?
- Does every constructor, builder, conversion, deserializer, and mutation preserve
  the invariants?
- Are contextual resolution and lossy lowering explicit and owned?
- Are identities, units, revisions, capabilities, commands, and errors semantic?
- Are fake and production paths behaviorally aligned?
- Is the public compatibility effect intentional and verified?
- Does the model preserve dependency and adapter direction without `unsafe`?
- Do focused tests prove normal, edge, invalid, and failure behavior?
- Does this boundary reduce future cross-package coordination rather than relocate it?

If any answer is missing, return a modeling finding. Do not approve a loose model
because current tests happen to pass.
