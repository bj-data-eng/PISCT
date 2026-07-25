# P01-I08 Storage Responsibility Modules

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I08`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Evidence:
  `plans/P01-surgeist-agent/P01-I05-sprawl-review.md`
- Evidence revision:
  `sha256:dc5fcff866c3d0f1b2f986aec9d83208a1fa7dfea0a6dc881eb1e63ed8317484`
- Evidence:
  `plans/P01-surgeist-agent/P01-I06-sprawl-review.md`
- Evidence revision:
  `sha256:3ee16bb5cd39cbc9bdbe31bb2a0c1f5bb4175ca3c47c722e9e60c338f346e558`
- Evidence:
  `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`
- Evidence revision:
  `sha256:83c3cd5e8e422a53d86920457865d54600c92edb0961e9e27f0cbb8483e277c2`

## 1 Outcome

Split the private `store` implementation into responsibility-oriented child
modules while preserving every observable behavior and public contract.

`src/store.rs` remains the stable facade, schema owner, retry-shell owner,
public `TelemetryStore` and `StoreError` owner, and internal reexport boundary.
Private child modules own workspace purge, command preparation, projection and
rebuild, and read/query assembly. Store characterization tests are organized by
the same behavioral boundaries with one shared test-support module.

The resulting structure reduces unrelated navigation and edit contention
without changing storage semantics, adding an abstraction layer, or exposing a
new API.

## 2 Non-Goals

- No public Rust, MCP, compact-read, dashboard, widget, skill, profile, README,
  command-line, or plugin behavior change.
- No schema version, table, index, trigger, SQL predicate, transaction,
  isolation, retry, event, command, projection, replay, purge, hierarchy,
  dependency, Git attribution, coordination-run, handoff, candidate, archive,
  or error-contract change.
- No migration, compatibility layer, deprecated alias, feature, dependency,
  generator, hook, CI, cloud, remote-database, root-repository, or sibling-crate
  work.
- No redesign of `TelemetryStore`, domain models, request normalization,
  serialization, error taxonomy, or history import.
- No arbitrary utility layer, trait indirection, generic repository pattern,
  macro framework, or speculative reuse.
- No direct access to or mutation of the installed coordination database during
  implementation or review.

## 3 Reconciled Evidence

At cycle base `ef88d27432ad2044f60169414a811767ea3db124`,
`src/store.rs` is 9,774 physical lines. Its current responsibility clusters
are:

| Current range | Responsibility |
| --- | --- |
| `src/store.rs:42-300` | Schema and shared storage constants |
| `src/store.rs:302-768` | Store facade, initialization, retries, writes, purge entry point, and public reads |
| `src/store.rs:774-996` | Guarded workspace purge implementation |
| `src/store.rs:997-2317` | Event subjects, command preparation, and dependency validation |
| `src/store.rs:2323-3404` | Projection application, replay, and dependency audit/rebuild |
| `src/store.rs:3405-5711` | Read-model assembly, query loading, and domain lookup |
| `src/store.rs:5712-6155` | Runtime helpers and `StoreError` rendering |
| `src/store.rs:6157-9774` | Storage characterization tests and shared fixtures |

The I05 report identified the original module-boundary opportunity. The I06
report superseded that snapshot after guarded purge expanded the same module.
The I07 report carried the I06 opportunity against the current schema-eight
checkout implementation. P01/I08 accepts that one current opportunity; it does
not replay the superseded I05 boundary as separate work.

Current external and crate-internal consumers establish the stable boundary:

- `src/lib.rs` publicly reexports `TelemetryStore`, `StoreError`, and
  `default_database_path`;
- `src/mcp.rs` consumes `TelemetryStore` and `StoreError`;
- `src/dashboard.rs` consumes `TelemetryStore`, `StoreError`, and `now_ms`;
- `src/schema_upgrade.rs` consumes `apply_projection` and
  `audit_dependency_projection`; and
- `src/history_import_store.rs` consumes `rebuild_dependency_closure`.

Baseline characterization at the cycle base passes:

- `cargo test --offline --locked --all-targets`: 171 passed;
- `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs
  tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs`:
  27 passed;
- `cargo fmt --check`; and
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
  clippy::too_many_lines -D warnings`.

## 4 Ownership And Compatibility

`surgeist-agent` owns the local Turso store implementation, event ledger,
projection, replay, query assembly, purge behavior, and store tests. The
initiative changes only private source organization in that owning crate.

The public front door remains `src/lib.rs`. No new module is public and no
existing public item changes path, visibility, type, bounds, documentation, or
behavior. Existing `pub(crate)` store functions retain their current
`crate::store::<name>` paths through narrow reexports when their implementation
moves.

This is an internal behavior-preserving refactor. Its anticipated SemVer impact
is patch. Final classification occurs only after the published cycle and the
required whole-crate sprawl review.

## 5 Module Architecture

### 5.1 Store Facade

`src/store.rs` remains responsible for:

- the schema-eight DDL and shared store-wide constants;
- `TelemetryStore`, initialization, writer serialization, retry shells, and
  public or crate-visible store methods;
- `default_database_path`, `now_ms`, retry classification, and other genuinely
  store-wide runtime helpers;
- `StoreError`, its constructors, `Display`, and `Error`; and
- private child-module declarations and required narrow reexports.

Facade methods preserve their existing call order. They delegate only bounded
implementation phases to child modules and do not duplicate child logic.

### 5.2 Workspace Purge

`src/store/purge.rs` owns:

- purge count SQL and the private count model;
- target incarnation and cursor validation;
- bounded partition counting;
- relationship, coordination, hierarchy, event, and projection-marker
  deletion phases; and
- conversion of observed database counts into `WorkspacePurgeResult`.

`TelemetryStore::purge_workspace` and its immediate retry/transaction shell
remain facade methods. The child module receives the active connection and
normalized request; it does not open a second connection or own transaction
commit.

### 5.3 Command Preparation

`src/store/command.rs` owns:

- public event-subject resolution;
- dispatch and preparation of every command payload;
- new hierarchy-entity and task-definition assembly; and
- same-cycle dependency resolution and acyclicity validation performed before
  projection.

The module consumes existing normalized `Command` and domain types. It returns
the same `EventPayload`, subjects, IDs, and `StoreError` values without
introducing an intermediate command model.

### 5.4 Projection And Rebuild

`src/store/projection.rs` owns:

- event projection dispatch and all event-specific projection handlers;
- task and dependency row insertion;
- entity update application;
- projection rebuild detection and event replay;
- dependency-projection audit; and
- dependency-closure rebuild.

`apply_projection`, `audit_dependency_projection`, and
`rebuild_dependency_closure` retain their existing `crate::store` paths and
visibility. Event order, transaction ownership, row write order, replay
validation, and corruption diagnostics remain exact.

### 5.5 Read And Domain Queries

`src/store/read.rs` owns:

- work-queue, coordination-run, review-commit, and timeline assembly;
- row loading and snapshot construction;
- scalar and event receipt queries;
- canonical hierarchy, revision, subject, and scope resolution;
- active-ancestor, revision-binding, dependency, task-state, checkout-filter,
  and ready-task validation; and
- entity, project, run, handoff, Git-attribution, and domain lookup helpers.

The module returns existing model snapshots and errors. It does not add a
cache, alternate read model, query builder, ORM layer, or duplicate
normalization path.

### 5.6 Store Characterization Tests

`src/store/tests/` replaces the single inline store test module. It contains:

- `mod.rs` for shared imports and test-only module registration;
- `support.rs` for fixture construction and assertions used by more than one
  behavioral test module;
- responsibility-oriented test modules for hierarchy and revisions, Git
  attribution, coordination and handoffs, checkout and dependency behavior,
  projection and replay, workspace reads, and guarded purge.

A helper remains local to one test module when it has one consumer. Shared
support is test-only and exposes no production-visible surface. Existing test
function names and assertions remain intact unless a compile-safe move requires
an import-only adjustment.

## 6 Visibility And Dependency Rules

1. Child modules are private to `store`.
2. An item is `pub(super)` only when a sibling module, the facade, or store
   tests require it.
3. Existing `pub(crate)` items preserve their visibility and
   `crate::store::<name>` path through the facade.
4. Production code never depends on `store::tests` or test support.
5. Command preparation may call read/domain validation helpers but may not call
   projection handlers.
6. Projection may call read primitives required to validate replay but may not
   prepare a new command.
7. Purge may use shared scalar/audit helpers but owns its deletion sequence.
8. Read/query code does not mutate ledger or projection state except the
   existing explicitly named dependency rebuild operations owned by
   projection.
9. Cross-module cycles are resolved by moving a genuinely shared primitive to
   the facade, not by adding a trait, global state, or duplicate implementation.

## 7 Behavior Preservation Matrix

| Surface | Required invariant |
| --- | --- |
| Public Rust | Exact exports, signatures, visibility, and error types |
| MCP | Exact tools, schemas, annotations, compact/default output, and structured failures |
| Ledger | Exact command receipts, event kinds, payloads, subjects, sequence, idempotency, and actor workspace |
| Transactions | Exact immediate-write transaction boundaries, commit points, rollback behavior, and retry policy |
| Projection | Exact rows, replay order, rebuild marker, corruption checks, and dependency closure |
| Hierarchy | Exact canonical paths, ordering, archive rules, dependency eligibility, and checkout lifecycle |
| Git attribution | Exact uniqueness, recursive review scope, supersession, movement, retirement, and diagnostics |
| Coordination | Exact runs, participants, handoffs, candidates, filtering, and state transitions |
| Purge | Exact confirmation, incarnation/cursor guards, deletion order, counts, rollback, and recreation behavior |
| Reads | Exact work queues, cursors, timelines, snapshots, ordering, path population, and unknown-workspace behavior |
| Persistence | Fresh and reopened schema-eight databases remain equivalent; no schema migration occurs |
| Errors | Exact variants, attached paths, messages, retryability, and source chaining |

Moving SQL preserves each query and statement's text, parameter order, row
decode index, and execution order. Formatting-only movement must not silently
rewrite a query or error message.

## 8 Characterization And Test Contract

The refactor begins from passing characterization rather than new product RED
behavior. For each moved responsibility, the worker first identifies the
existing focused tests that exercise its observable boundary, runs them at the
task base, then runs the same tests after movement.

Named coverage must remain for:

- command idempotency, stale writers, hierarchy and revision validation, and
  cyclic or cross-cycle dependencies;
- schema-eight initialization, event replay, projection rebuild, corruption
  audits, and concurrent writes;
- queue ordering, checkout/check-in/block/complete transitions, active
  ancestors, workspace cursors, and compact workspace reads;
- Git rollup, duplicate rejection, supersession, movement, retirement, and
  archived history;
- multi-project coordination, run participants, handoffs, candidates, and
  cross-workspace corruption filtering; and
- every guarded purge success, rejection, rollback, reopen, recreation, and
  incarnation case.

The final test module layout must not reduce assertion count, delete a scenario,
weaken a predicate, ignore a test, add timing sleeps, or replace front-door
behavior with implementation-only assertions.

## 9 Implementation Constraints

- Use move-first edits. Any non-movement source change requires a direct
  compile, lint, visibility, or ownership reason and must preserve clause `7`.
- Keep every production and test function below the configured 100-line Clippy
  threshold without an allowance or expectation.
- Add no `unsafe`, lint suppression, dead-code allowance, wildcard public
  reexport, hidden compatibility path, or dependency.
- Keep imports local to the narrowest module that consumes them. Do not retain
  a broad facade import solely to make moved code compile through `super::*`.
- Keep module names responsibility-based and stable; do not encode cycle or
  task identities in source paths.
- Preserve source comments only where they still orient non-obvious behavior.
  Do not add narration for mechanical delegation.
- Run all commands offline and locked where Cargo supports it.

## 10 Product And Repository Impacts

| Concern | Impact |
| --- | --- |
| Public API | Unchanged |
| MCP and dashboard | Unchanged |
| Turso schema and data | Unchanged; installed database is not opened |
| Dependencies and features | Unchanged |
| Generated artifacts | None |
| Documentation and examples | Unchanged outside canonical initiative evidence |
| MSRV | Preserve Rust `1.97` |
| Root integration | None |
| Safety | All Surgeist-owned code remains free of executable `unsafe` |
| SemVer | Anticipated patch |

## 11 Rejected Alternatives

- Leaving all implementation in `src/store.rs` was rejected because three
  consecutive whole-crate reviews identify the same independently changing
  responsibility clusters and current source confirms them.
- Splitting only the inline tests was rejected because it leaves the production
  coupling and edit hotspot unchanged.
- Creating one module per command or table was rejected because it fragments
  cohesive responsibilities and increases cross-module plumbing.
- Introducing storage traits, a query-builder abstraction, or a repository
  layer was rejected because this initiative has no second implementation or
  behavior requirement that justifies a new abstraction.
- Performing the split across multiple initiatives was rejected because one
  private module graph, one crate, and one unchanged behavior matrix form one
  coherent reviewable outcome.

## 12 Initiative Acceptance

1. The I05, I06, and I07 sprawl reports are reconciled to one accepted current
   opportunity owned by `P01/I08`.
2. `src/store.rs` owns only the facade, schema/shared constants, store-wide
   runtime helpers, error contract, child-module declarations, and narrow
   internal reexports.
3. Purge, command preparation, projection/rebuild, and read/query assembly each
   have one private responsibility module matching clause `5`.
4. Store characterization tests are split by behavioral responsibility with
   bounded shared test support and no weakened coverage.
5. Every visibility and dependency rule in clause `6` holds without duplicate
   logic or an abstraction added only for movement.
6. Every invariant in clause `7` remains observable from the existing public,
   MCP, persistence, replay, purge, coordination, and review surfaces.
7. The complete Rust, Node, formatting, strict Clippy, release-build,
   command-line smoke, and diff checks pass.
8. Independent task reviews and the holistic cycle review are clean.
9. The final published cycle is followed by a fresh whole-crate sprawl review
   and the required patch version closure.
