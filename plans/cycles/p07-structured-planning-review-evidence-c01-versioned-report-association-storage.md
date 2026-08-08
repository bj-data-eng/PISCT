# P07-C01 Versioned Report-Association Storage

## Header

- Cycle ID: P07-C01
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `d4708027fb04f374af3746312780f714cbe2b3bb`
- Reviewed specification:
  `plans/specs/p07-structured-planning-review-evidence.md`
- Specification revision: commit
  `44c5d40bb97cc345278951c29dee67a1b5932fc1`, normalized SHA-256
  `3ea522041632a43b49719f6cf491536fcf68d9937bca85fe36161d7f39188096`
- Specification sections: P07-S01 through P07-S04 for storage ownership and
  current evidence; P07-S07.3; P07-S09.1 and P07-S09.2 migration compatibility;
  storage rows in P07-S12; persistence boundaries in P07-S13; migration evidence
  in P07-S14.3; P07-S15; P07-S16; P07-S18.
- Reviewed sequence:
  `plans/sequences/p07-structured-planning-review-evidence.md`
- Sequence revision: commit
  `1fb074dbd09c0ac28d6f67120294029eeb7d4b6d`, normalized SHA-256
  `5734060e8379ec9b8dce1e6964bffbe488089ec12d2d401ba214b106ce45da56`
- Sequence entry: P07-C01, Versioned report-association storage.
- Bounded outcome: canonical v6 adds the immutable ordered report association;
  empty databases create v6 directly; exact v5 databases migrate atomically
  before handle publication; legacy records remain explicitly unlinked; altered
  or partial schemas fail closed; persistence responsibilities use one focused
  migration boundary.

## Boundary

### Current evidence

- `coordination::schema` owns one `SCHEMA_V5` string, one v5 identity, and one
  compiled `SchemaContract`; the exact current and migration-source contracts
  cannot be named independently.
- `coordination::database_family` accepts only the compiled identity/contract and
  classifies that state as `ExactV5`. A different identity is rejected before
  the store opens, even when it is the canonical predecessor of a supported
  additive migration.
- `CoordinationStore` initializes absent or in-memory databases from `SCHEMA_V5`
  and opens an exact v5 path without a write transaction or post-open schema
  revalidation.
- v5 contains `coordination_findings` and
  `coordination_planning_review_evidence`, but no durable association identifies
  which evidence record originated a planning finding.
- Database-family tests already prove byte preservation for malformed, altered,
  partial, mismatched, and corrupt families and exercise store, runtime, and CLI
  admission. C01 must preserve those failure boundaries while adding exactly one
  admitted predecessor.

### Resolved decisions, constraints, and non-goals

- `schema.rs` retains the exact canonical v5 DDL and identity as private migration
  input and makes v6 the only current schema/identity. Contract construction must
  name the desired version explicitly; no caller selects arbitrary schema text or
  treats any older identity as migratable.
- v6 adds only
  `coordination_planning_review_report_findings(workspace_id, evidence_id,
  finding_id, ordinal)`, with the primary/unique/ordinal constraints, lookup
  indexes, and purge-guarded append-only triggers required by P07-S16. No existing
  table or column changes meaning.
- `database_family` classifies exact current v6 and exact canonical v5 as separate
  accepted states. Every other identity, metadata set, catalog, sidecar, or
  relational-ledger failure remains rejected without mutation and keeps its
  bounded diagnostic.
- A new private `schema_migration` module owns the sole v5-to-v6 transition. Store
  opening uses one immediate mutation transaction, revalidates exact identity,
  metadata, and catalog after acquiring the write boundary, applies the additive
  DDL, validates the resulting v6 catalog, and updates identity/digest metadata
  last. A concurrent opener that observes v5 before the first commit revalidates
  the now-exact v6 state and opens it without replaying DDL.
- Empty path and memory stores initialize directly as v6. A v5 migration creates
  no association for existing rows; exact pre-migration findings/evidence and all
  other data remain byte-equivalent at the logical row level.
- Add a distinct schema-migration mutation procedure/classification so existing
  before-commit and after-commit-before-acknowledge interruption evidence uses the
  production transaction boundary.
- Update only existing schema/storage authority wording in `README.md` and
  `docs/storage.md`. P07 report submission, status pages, dashboard changes,
  event variants, MCP schemas, root API artifacts, and later-cycle documentation
  remain out of scope.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it. Use only
  already-installed locked/offline tooling. Surgeist-owned Rust remains free of
  `unsafe`.

## Impacts

- Public API: internal-only for Rust and MCP; no request, result, tool, resource,
  reexport, or error-envelope change.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged; root-owned API artifacts are not
  touched.
- Documentation/examples: update current schema and automatic v5 migration facts
  in `README.md` and `docs/storage.md`; no report-usage example in C01.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations/serialization: storage identity changes from v5 to v6 through
  the sole additive migration above; role-event serialization is unchanged.
- Root follow-up/API artifacts: none for this internal storage cycle; the reviewed
  P07 sequence retains the later leaf-to-root handoff.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P07-C01-T01. Define exact current-v6 and predecessor-v5 schema contracts

- Files/area: `src/coordination/schema.rs`, schema/store catalog assertions in
  `src/coordination/tests.rs`, exact-version classification and fixtures in
  `src/coordination/database_family.rs`, and fresh initialization in
  `src/coordination/store/mod.rs`.
- Intended behavior/outcome: current databases are created and recognized as the
  exact v6 contract with one immutable ordered report-association relation, while
  exact v5 remains a separately named predecessor and all noncanonical schemas
  remain rejected.
- RED evidence:
  - `exact_v6_catalog_and_storage_contract` fails because fresh stores identify
    themselves as v5 and lack the report-association table/index/triggers;
  - `review_report_association_rejects_invalid_links_and_mutation` fails because
    no relation or append-only constraint exists;
  - `family_absent_initializes_atomically_as_exact_v6` fails because path
    initialization creates and recognizes only v5.
- Acceptance criteria:
  - current and predecessor identities, DDL, and compiled contracts have explicit
    private names and cannot be confused by callers;
  - the v6 relation has exact workspace/evidence/finding/ordinal columns,
    uniqueness, 1-through-64 ordinal bound, lookup indexes, and guarded no-update/
    no-delete triggers;
  - fresh path and memory stores write exactly two current metadata rows whose
    digest equals the observed v6 catalog;
  - classification distinguishes exact v6, exact canonical v5, and every rejected
    family state without changing rejected bytes or diagnostics beyond the
    expected current-identity wording;
  - existing v5 fixtures remain available only as migration inputs, and no report
    write/read behavior, public API, dependency, documentation, or unsafe change
    lands in this task.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::tests::exact_v6_catalog_and_storage_contract -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::review_report_association_rejects_invalid_links_and_mutation -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::family_absent_initializes_atomically_as_exact_v6 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: clean reviewed P07 planning authority; no implementation task
  precedes T01.
- Intended commit: `feat(storage): define v6 review association schema`

### P07-C01-T02. Migrate only canonical v5 atomically before store publication

- Files/area: new private `src/coordination/schema_migration.rs`, minimal module
  wiring, `src/coordination/transaction_boundary.rs`,
  `src/coordination/store/mod.rs`, version-aware admission in
  `src/coordination/database_family.rs`, focused database-family/store tests,
  `README.md`, and `docs/storage.md`.
- Intended behavior/outcome: opening an exact v5 family produces exact v6 once
  and publishes no handle until migration is committed and revalidated; failures,
  concurrent openers, and lost acknowledgement never expose mixed schema state or
  invent legacy report associations.
- RED evidence:
  - `canonical_v5_migrates_atomically_to_exact_v6_without_row_loss` fails because
    exact v5 currently opens unchanged;
  - `failed_v5_migration_rolls_back_catalog_rows_and_metadata` fails because no
    migration transaction or interruption classification exists;
  - `concurrent_v5_openers_observe_only_complete_v6` fails because openers do not
    serialize and revalidate a migration;
  - `committed_unacknowledged_v5_migration_reopens_as_exact_v6` fails because no
    idempotent post-commit recovery path exists;
  - `migrated_legacy_review_rows_remain_unlinked` fails because the v6 relation
    and preservation rule are not applied to an existing v5 family.
- Acceptance criteria:
  - exact v5 is the only migration source; altered catalog/metadata, v4, unknown,
    partial v6, and future identities are rejected before DDL;
  - the migration revalidates under its write transaction, creates only the v6
    relation/index/triggers, validates the exact resulting catalog, and changes
    the two metadata values last before one commit;
  - before-commit interruption leaves the complete logical v5 catalog, metadata,
    and rows unchanged; after-commit-before-acknowledge leaves exact v6 and a retry
    opens it without another mutation;
  - simultaneous openers return usable exact-v6 stores or a retryable backend
    result, never a usable v5/mixed handle, duplicate DDL, or destructive error;
  - every pre-existing row survives with identical values and no report link;
    fresh and migrated v6 reopen through store, runtime, and CLI family admission;
  - schema/storage documentation names v6 as current, exact v5 as the sole
    automatic predecessor, failure atomicity, and unlinked legacy review data;
  - all prior malformed/corrupt-family rejection evidence remains green, and no
    report submission/readback, public API, dependency, root artifact, or unsafe
    change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::database_family::tests::canonical_v5_migrates_atomically_to_exact_v6_without_row_loss -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::failed_v5_migration_rolls_back_catalog_rows_and_metadata -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::concurrent_v5_openers_observe_only_complete_v6 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::committed_unacknowledged_v5_migration_reopens_as_exact_v6 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::migrated_legacy_review_rows_remain_unlinked -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::exact_v6_catalog_and_storage_contract -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P07-C01-T01.
- Intended commit: `feat(storage): migrate canonical v5 to v6`

## Completion

### Observable cycle acceptance

- Fresh databases are exact v6 and contain the immutable ordered report
  association with its complete catalog contract.
- Exact canonical v5 databases migrate once to exact v6 before handle
  publication; faulted and concurrent openings expose only complete v5-before or
  complete v6-after states.
- Existing findings, evidence, ledgers, receipts, documents, and projections
  survive unchanged, and no association is fabricated for legacy review rows.
- Every malformed, altered, partial, corrupt, unknown, or future family remains
  rejected without mutation through store, runtime, and CLI admission.
- Storage source and documentation name v6 as current and keep migration ownership
  in one focused private module.
- No Rust/MCP public API, dependency, feature, role-event serialization, generated
  artifact, root artifact, later P07 behavior, or unsafe code change exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture
cargo test --offline --locked --lib coordination::tests::exact_v6_catalog_and_storage_contract -- --exact --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
git fsck --no-dangling
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

The configured `generated-plans` provider remains confined to its declared
publication stage and is not invoked through the product coordination plane.
Final evidence also includes the exact cycle-range diff, tracked-file inventory
excluding `tmp/`, an owned-Rust unsafe scan, task reviews, and one clean holistic
cycle review.

### Handoff

Publish and remotely verify the clean C01 candidate from `main`. Report the
candidate and observed remote-main SHA, compiled v6 identity/digest, retained
canonical v5 migration basis, additive relation contract, row-preservation and
concurrency outcomes, unchanged API/dependency/root effects, and C02's ready read-
projection entry state.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- User-owned repository state overlaps an owned C01 path and cannot be isolated
  safely.
- Safe Rust and the current Turso transaction surface cannot provide atomic,
  revalidated v5-to-v6 migration under concurrent opening.
