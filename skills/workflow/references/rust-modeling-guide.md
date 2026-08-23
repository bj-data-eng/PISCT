# PISCT Rust Modeling Guide

Use this guide only for Rust model design, review, or refactoring. Repository
policy and source own package facts and may be stricter; they cannot weaken
ownership, dependency direction, or the prohibition on PISCT-owned `unsafe`.
Do not create repository copies unless explicitly authorized.

The goal is not more types. The model must expose its owner, phase, valid states,
transitions, conversions, failures, and evidence through the smallest sufficient
API.

## Required Decision

Before implementation, settle these fields in the specification or one-task
brief. Any unresolved field blocks the model.

| Field | Required decision |
| --- | --- |
| Owner | One package/component owns invariants, constructors, transitions, errors, and front door. |
| Phase | Authored, normalized, resolved, algorithm, runtime, backend, or fixture. |
| Behavior | What callers construct, request, observe, and receive on failure. |
| Invariants | Invalid values, combinations, and transitions prevented at the boundary. |
| Representation | Least powerful construct that encodes those facts. |
| Construction | Every constructor, conversion, deserializer, default, builder, fixture, and mutation path. |
| Transitions | Owner, required context, atomicity, loss, replay, and failure semantics. |
| Evidence | Focused behavior, compile-time, feature, and public-API checks. |

Derive ownership and allowed dependency edges from current committed architecture
and manifests. Consumers choose policy but never duplicate producer invariants.
Repeated validation, conversion, or matching across packages signals a missing
owner behavior or adapter. Resolve that boundary before adding a shared type or
dependency.

## Choose Phase And Representation

Use separate types when phases differ in valid states, available context, or
allowed operations; do not split identical semantics merely to add suffixes.

| Phase | Contract |
| --- | --- |
| Authored | Preserve input meaning and diagnostic provenance. |
| Normalized | Intrinsically valid canonical form; no external context guessed. |
| Resolved | Context-dependent choices concrete and keyed by every influencing input. |
| Algorithm | Temporary computation state that cannot escape without conversion. |
| Runtime | Identity, lifecycle, scheduling, registry, and stale-handle transitions explicit. |
| Backend | Native resource and capability state hidden behind a safe owned boundary. |
| Fixture | Test/generated interchange converted explicitly and validated before production use. |

| Need | Default | Stop using it when |
| --- | --- | --- |
| Shorter spelling for identical semantics | Type alias | Compiler must prevent mixing or construction. |
| Semantic primitive, ID, unit, handle, revision, bounded scalar | Newtype | Validity spans multiple fields. |
| Coupled fields | Private-field struct | Callers distinguish a closed set of states with different data. |
| One finite choice in one phase | Enum | Variants cross owners/phases or callers reject most variants. |
| Invalid public call order must be unrepresentable | Typestate | State is dynamic or heterogeneously stored. |
| Open shared behavior or intentional backend boundary | Small trait | One concrete type or closed enum owns all implementations. |
| Independent composable capabilities | Typed set/flags | Combinations require coupled validation. |

Prefer concrete types until openness is a product contract; a test fake alone
does not justify a trait. Split a broad enum when variants cross phases or
owners, validity depends on another flag/backend/call order, callers reject most
variants, unrelated matches change together, or test/generator states leak into
the production choice.

## Construction, Conversion, And Identity

Private fields and constructors return only valid values. Use `TryFrom` or a
named fallible constructor for rejectable input. `Default` requires a real valid
neutral value. External invalid input returns a semantic error; assertions are
only for invariants already proved at a named boundary.

Keep these operations distinct:

| Operation | Owner and form |
| --- | --- |
| Intrinsic validation | Domain owner; `TryFrom` when conversion validates. |
| Lossless normalization | Domain owner; one canonical meaning-preserving form. |
| Contextual resolution | Named method such as `resolve_against`; explicit context and phase-specific result. |
| Lossy lowering | Named adapter; explicit target, loss, capability, failure, and diagnostics. |
| Total conversion | `From` only when infallible, unsurprising, and meaning-preserving. |

Never add a convenience conversion that bypasses the canonical boundary. Test
round trips for preserved meaning and exact rejection/loss otherwise. Keep
symbolic values symbolic until their owner has all context; a resolved type has
no unresolved escape variant. Cache keys include every context identity or
revision that changes resolution. Missing context is explicit, never guessed.

Use newtypes when values must not mix. Deliberately define validity, units,
arithmetic, equality/order/hash, serialization, display purpose, staleness, and
generation semantics. Do not derive traits merely because the primitive can.
Define finite/NaN policy before float equality or order; never perform arbitrary
arithmetic on opaque revisions.

## State, Commands, Concurrency, And Errors

Use typestate for enforceable boundary call order; use a private enum and
transition methods for dynamic runtime state. One owner mutates state and emits
events only after observable state is coherent. Specify initial/terminal states,
allowed triggers, duplicate and out-of-order behavior, failure atomicity,
cancellation, timeout, shutdown, cleanup, stale generations, and diagnostics.

Normalize commands crossing module, task, runtime, host, or backend boundaries
when callers must agree on validation, ordering, expansion, deduplication,
mutation, events, invalidation, revisions, or capabilities. The owned command
defines identity/order, normalization, atomicity, replay, cancellation/resource
ownership, events/revisions, and capability rejection or fallback. Never
reinterpret it independently at each backend.

Make mutable-state and execution-plane ownership explicit. Prefer messages,
immutable snapshots, or safe typed synchronization; never use `unsafe` to force
`Send`, `Sync`, pinning, aliasing, callbacks, or foreign handles. Results identify
their request/generation so stale work is rejected. Cancellation and shutdown
are transitions, not flags. Add a clock/timer abstraction only when controllable
time is a domain need.

Typed errors distinguish applicable caller-invalid, unsupported, unresolved,
stale/invalid-transition, unavailable-capability, dependency/backend,
cancellation, timeout, and shutdown cases. Preserve useful spans, command IDs,
resource identities, and safe sources; render prose only at display/process
edges. Decide public-enum evolution (`sealed`, `#[non_exhaustive]`, or stable
wrapper) before release rather than erasing semantics into strings.

## Traits, Capabilities, And Test Doubles

A trait requires stable owned behavior plus multiple meaningful production
implementations or an intentional substitutable host/backend/executor boundary.
Keep it small, decide downstream implementation support, seal when closed, and
require object safety only for dynamic dispatch. Do not mock an internal function
through a new public trait.

Features select compiled surface; capabilities report runtime facts. Use typed
reports and define whether absence rejects, falls back explicitly, defers, or
reduces the result. Owners choose policy; backends report facts. Do not scatter
backend-name matches, platform branches, or error strings as detection.

A fake may omit external effects but preserves relevant commands, validation,
state transitions, events, errors, cancellation, capabilities, and cleanup.
Never add production API solely for tests or accept a fake that bypasses the
behavior. Assert calls/counts only when interaction is the observable contract;
otherwise assert resulting state, event, error, or effect. Wait on observable
conditions with bounded diagnostic deadlines.

## Public Surface And Evidence

Expose intentional front doors and keep implementation private. Public surface
includes types, constructors, fields, reexports, traits/impls, errors, defaults,
serialization, features, docs, examples, and MSRV. For each change, classify
compatibility; prove valid construction, error/capability behavior, enum/trait and
serialization evolution; verify supported features; update owned docs/artifacts;
and run configured API or semver checks.

Use RED-GREEN-REFACTOR for changed behavior. Cover applicable construction and
boundaries, units/numerics, allowed and rejected transitions, replay and
cancellation, conversion/resolution/loss, typed diagnostics, fake/real parity,
features/capabilities, concurrency/stale results, examples, and API checks.
Property tests supplement named behavior and failure cases for algebraic
invariants, normalization, round trips, and generated inputs.

## Review Stop Condition

Return a finding unless source and specification establish:

- one owner and explicit phase per type;
- unconstructable invalid values/transitions across every creation path;
- owned contextual resolution, loss, identity, units, revisions, commands,
  capabilities, and errors;
- aligned fake/production behavior and intentional public compatibility;
- directional adapters and dependencies with no owned `unsafe`;
- focused normal, edge, invalid, and failure evidence; and
- a boundary that reduces rather than relocates cross-package coordination.

Passing current tests never excuses an unresolved model decision.
