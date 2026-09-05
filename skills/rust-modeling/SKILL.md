---
name: rust-modeling
description: Design or review Rust domain models, public APIs, state transitions, ownership, conversions, and typed errors. Use for focused modeling decisions within the caller's task; it does not coordinate PISCT assignments.
---

# PISCT Rust Modeling

Apply this discipline to the Rust model question in the caller's current task.
It supplies technical decisions, not PISCT assignment authority. The caller owns
the authorized edits, review verdict, verification execution, commits, and
publication; using this skill grants no coordination-plane, installation, or
wider repository authority. Do not create repository copies unless authorized.

Ground decisions in current source, public contracts, callers, manifests,
committed architecture, feature boundaries, and MSRV. Repository policy may be
stricter; it cannot weaken ownership, dependency direction, or the prohibition on
PISCT-owned `unsafe`. Distinguish observed facts from proposed design.

Expose the owner, phase, valid states, transitions, conversions, failures, and
evidence through the smallest sufficient API. More types are not a goal.

## Settle The Model

Before implementing a model, resolve these decisions in the answer or the
caller's current authorized artifact. No separate plan or brief is required.
An unresolved decision prevents accepting that model, not unrelated task work.

| Decision | Establish |
| --- | --- |
| Owner | One package/component owns invariants, constructors, transitions, errors, and front door. |
| Phase | Authored, normalized, resolved, algorithm, runtime, backend, or fixture. |
| Behavior | What callers construct, request, observe, and receive on failure. |
| Invariants | Invalid values, combinations, and transitions prevented at the boundary. |
| Representation | Least powerful construct encoding those facts. |
| Construction | Every constructor, conversion, deserializer, default, builder, fixture, and mutation path. |
| Transitions | Owner, required context, atomicity, loss, replay, and failure semantics. |
| Evidence | Applicable behavior, compile-time, feature, and public-API checks. |

Derive ownership and allowed dependency edges from committed architecture and
manifests. Consumers choose policy without duplicating producer invariants.
Repeated validation, conversion, or matching across packages suggests missing
owner behavior or an adapter; resolve that boundary before adding a shared type
or dependency.

## Phase And Representation

Separate types when phases differ in valid states, available context, or allowed
operations; do not split identical semantics merely to add suffixes.

| Phase | Contract |
| --- | --- |
| Authored | Preserve input meaning and diagnostic provenance. |
| Normalized | Intrinsically valid canonical form; no external context guessed. |
| Resolved | Context-dependent choices concrete and keyed by every influencing input. |
| Algorithm | Temporary computation state cannot escape without conversion. |
| Runtime | Identity, lifecycle, scheduling, registry, and stale-handle transitions explicit. |
| Backend | Native resource and capability state hidden behind a safe owned boundary. |
| Fixture | Test/generated interchange converted explicitly and validated before production use. |

| Need | Default | Limit |
| --- | --- | --- |
| Shorter spelling for identical semantics | Type alias | Cannot prevent mixing or construction. |
| Semantic primitive, ID, unit, handle, revision, bounded scalar | Newtype | Multi-field validity needs a coupled model. |
| Coupled fields | Private-field struct | Distinct closed states with different data need an enum. |
| Finite choice in one phase | Enum | Split choices crossing owners/phases or mostly rejected by callers. |
| Invalid public call order must be unrepresentable | Typestate | Dynamic or heterogeneous storage needs runtime state. |
| Open shared behavior or intentional backend boundary | Small trait | Prefer a concrete type or closed enum when it owns all implementations. |
| Independent composable capabilities | Typed set/flags | Coupled combinations require validation. |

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

Deserialization must cross the same validated construction boundary, for example
through a raw input type and `TryFrom`; a derived deserializer must not populate
invariant-bearing fields unchecked. Define strict schema behavior for missing,
unknown, and duplicate fields and enum tags. Reject malformed or ambiguous input;
for a closed schema, reject unknown fields. Defaults and permissive serialization
attributes must not bypass invariants or silently erase authored meaning and
diagnostic provenance. Builders, fixtures, and mutation paths obey the same rule.

| Operation | Owner and form |
| --- | --- |
| Intrinsic validation | Domain owner; `TryFrom` when conversion validates. |
| Lossless normalization | Domain owner; one canonical meaning-preserving form. |
| Contextual resolution | Named method such as `resolve_against`; explicit context and phase-specific result. |
| Lossy lowering | Named adapter; explicit target, loss, capability, failure, and diagnostics. |
| Total conversion | `From` only when infallible, unsurprising, and meaning-preserving. |

Never add a convenience conversion bypassing the canonical boundary. Check round
trips for preserved meaning and exact rejection/loss otherwise. Keep symbolic
values symbolic until their owner has all context; a resolved type has no
unresolved escape variant. Cache keys include every context identity or revision
that changes resolution. Missing context is explicit, never guessed.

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
wrapper) before release instead of erasing semantics into strings.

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
Never add production API solely for tests or accept a fake bypassing the
behavior. Assert calls/counts only when interaction is the observable contract;
otherwise assert resulting state, event, error, or effect. Wait on observable
conditions with bounded diagnostic deadlines.

## Public Surface And Evidence

Expose intentional front doors and keep implementation private. Public surface
includes types, constructors, fields, reexports, traits/impls, errors, defaults,
serialization, features, docs, examples, and MSRV. Classify compatibility for each
change; establish valid construction, error/capability behavior, enum/trait and
serialization evolution, supported features, and updates to owned docs/artifacts.
Configured API or semver checks remain part of the caller's applicable evidence.

For authorized tests of changed behavior, use `$pisct:testing` directly for
RED-GREEN-REFACTOR and execution discipline.
The model determines which evidence matters: construction boundaries, units/numerics,
allowed and rejected transitions, replay and cancellation,
conversion/resolution/loss, typed diagnostics, fake/real parity,
features/capabilities, concurrency/stale results, examples, and API checks.
Property tests supplement named behavior and failure cases for algebraic
invariants, normalization, round trips, and generated inputs.

Do not accept a model unless source and the selected design establish one owner
and explicit phase per type; invalid values/transitions prevented across every
creation path; owned resolution, loss, identity, units, revisions, commands,
capabilities, and errors; aligned fake/production behavior; intentional public
compatibility; directional adapters and dependencies without owned `unsafe`;
and focused normal, edge, invalid, and failure evidence. The boundary must reduce
rather than relocate cross-package coordination. Passing current tests does not
settle an unresolved model decision. In review, report the concrete missing
contract or evidence as a finding within the caller's review scope.

Return the selected model, invariants and transitions, public-surface impact,
material rejected alternatives, and relevant tests or compile-time checks,
distinguishing observed evidence from work still needed. Keep the result in the
answer or current authorized artifact; do not introduce unrelated delivery work.
