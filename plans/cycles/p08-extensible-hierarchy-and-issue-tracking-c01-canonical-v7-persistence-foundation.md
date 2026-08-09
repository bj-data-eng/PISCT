# P08-C01 Canonical v7 Persistence Foundation

## Header

- Cycle ID: P08-C01
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `426f058c9e98a358217875a3a459d553909a2829`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Specification revision: commit
  `d7661766bf0406561a9fcac8bba68e4504e31303`, normalized SHA-256
  `6d5306547a7de47185e1daa48c26b3f433895f99400b11309186a514759dbf04`
- Specification sections: P08-S01 through P08-S04 for ownership and current
  evidence; persistence identities in P08-S06 and P08-S11; P08-S14.1 and
  P08-S14.3; P08-S15; applicable impacts in P08-S20; and P08-S21 clauses 3, 4,
  6, 8, and 9.
- Reviewed sequence:
  `plans/sequences/p08-extensible-hierarchy-and-issue-tracking.md`
- Sequence revision: commit
  `2122eb794d6a129e97c56da083fb9823eb03f9fb`, normalized SHA-256
  `3536c270de9495ded9244493e803755cb4b8fe9bf42fed0c04f47e06c2f80764`
- Sequence entry: P08-C01, Canonical v7 persistence foundation.
- Bounded outcome: canonical v7 provides exact reauthoring and issue storage,
  fresh stores initialize v7, exact v6 and v5 families migrate atomically,
  issue cursor zero is deterministic across workspace bootstrap, migration,
  rebuild, purge, and reincarnation, and focused private storage boundaries are
  ready for later event/reducer cycles without exposing incomplete behavior.

## Boundary

### Current evidence

- `coordination::schema` compiles canonical v6 from the full v5 DDL plus one v6
  addition and exposes one current and one predecessor contract. It has no
  separately named v7 addition or second supported predecessor contract.
- `coordination::database_family` classifies only exact v6 and exact v5 as
  admitted present families. Diagnostics, store opening, and tests name v6 as
  current.
- `coordination::schema_migration` owns a single hard-wired v5-to-v6 mutation.
  `CoordinationStore::open` dispatches directly to that path and cannot migrate
  v6 or compose v5-to-v6-to-v7 under one write transaction.
- Workspace bootstrap writes `coordination_workspace_projection` without an
  issue metadata row. Projection rebuild and workspace purge contain long
  in-place table inventories and know nothing about P08 relations.
- `skills/coordination/SKILL.md` tells MCP-facing coordinators that v6 is current
  and canonical v5 is its sole automatic predecessor. That product guidance
  becomes false as soon as C01 publishes v7.
- Canonical v6 has no parent-session, session-created-entity, reopen-receipt,
  issue-metadata, issue-current, issue-history, or issue-receipt relation.
- Existing family tests already cover absent initialization, exact catalog
  identity, malformed and relationally corrupt families, interrupted migration,
  concurrent openers, and lost acknowledgement. C01 extends those behaviors;
  it does not replace them with test-only schema manipulation.

### Resolved decisions, constraints, and non-goals

- Keep exact canonical v5 and v6 DDL and compiled contracts as private migration
  inputs. Canonical v7 is the only current identity. Callers select no arbitrary
  migration source, DDL fragment, or compatibility mode.
- Compile v7 as exact v5 plus exact v6 additions plus one exact v7 addition.
  Version-specific additions have explicit private identities, and contract
  comparison continues to use the sorted live SQLite catalog rather than an
  authored table-name inventory.
- The v7 addition creates exactly the seven relations named by P08-S14.1:
  parent reauthoring projection, reauthoring entities, reopen receipts, issue
  metadata, current issues, issue history, and issue receipts.
- Parent projection rows carry workspace/project/parent/session identities,
  canonical parent path/kind, generation, accepted snapshot basis, interrupted
  stage, author action, state, and opening/last sequences. A partial unique index
  permits at most one `authoring` or `candidate_review` session per project.
- Session-created entity rows bind one session to stable entity identity,
  canonical path/kind, and creation sequence. Reopen receipts bind the normalized
  request key to immutable event/session/result data.
- Issue metadata contains exactly one nonnegative signed-64-bit cursor per
  workspace. Current issue rows carry immutable attachment identity/path/kind,
  normalized content, priority, state, positive revision, comment count, and
  created/updated role sequences. History is keyed by issue and resulting
  revision and carries operation, actor provenance, ledger/workspace sequences,
  normalized payload, and resulting priority/state. Receipts bind normalized
  request identity to event, issue, operation, and result.
- Closed CHECK domains cover P/I/S/C parent kinds; P/I/S/C/T issue kinds;
  session states; issue operations, priorities, and states; positive revisions;
  positive recorded role/workspace sequences; nonnegative counters and cursor;
  and cursor overflow bounds. Indexes cover
  active project session lookup, parent/session lookup, workspace cursor,
  parsed-scope candidate lookup inputs, state/priority filtering, canonical
  IssueId ordering, and ascending issue-history revisions.
- Current projections remain reducer-mutable. History and both receipt tables
  receive unconditional no-update and purge-guarded no-delete triggers.
  Cross-row identity/workspace/transition invariants remain explicit reducer
  checks in later cycles; C01 does not pretend SQLite foreign keys replace them.
- Fresh path and memory databases initialize exact v7. Exact v6 migrates by the
  v7 addition. Exact v5 applies the compiled v6 and v7 additions in that order
  inside one immediate transaction. Catalog validation precedes metadata writes,
  and v7 metadata is written last.
- Migration inserts an issue metadata cursor of zero for every existing
  workspace. Normal workspace bootstrap does the same atomically. Rebuild seeds
  zero after workspace projection replay and before later issue-event replay.
  Purge removes every P08 row; a new workspace incarnation starts at zero.
- Extract extension-specific workspace bootstrap, rebuild clearing/seeding, and
  purge behavior from the large store/lifecycle functions into focused private
  storage modules. Later cycles add semantic events and readers there; C01 adds
  no placeholder public command, event variant, or permissive decoder.
- Update only current storage/schema facts in `README.md`, `docs/storage.md`,
  `skills/coordination/SKILL.md`, and the plugin manifest description if it
  names v6. Complete tool, lifecycle, dashboard, and coordinator workflow
  guidance remains C05 work.
- Preserve ignored user-owned `tmp/`; do not inspect, edit, stage, or publish it.
  Use installed locked/offline tooling only. Surgeist-owned Rust contains no
  `unsafe`.

## Impacts

- Public API: no Rust reexport, MCP method, request, result, error envelope,
  lifecycle stage, status shape, resource, or help change.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged; no root-owned API artifact.
- Documentation/examples: repository and bundled-skill storage identity plus
  automatic v5/v6 migration facts only; no issue or reopen usage instructions.
- MSRV: unchanged at the value declared in `Cargo.toml`.
- Schema/migrations/serialization: canonical v7 replaces v6; exact v6 and v5
  are migration inputs. Role-event serialization remains byte-equivalent.
- Root follow-up/API artifacts: none for this internal persistence cycle.
- Unsafe: prohibited in production, tests, fixtures, examples, build scripts,
  and generated Rust.

## Tasks

### P08-C01-T01. Define exact canonical v7 and its admitted schema family

- Files/area: `src/coordination/schema.rs`, focused versioned-schema helpers if
  extraction improves ownership, `src/coordination/database_family.rs`, fresh
  store initialization in `src/coordination/store/mod.rs`, and directly coupled
  schema/family tests.
- Intended behavior/outcome: fresh stores and catalog classification use one
  exact v7 contract containing all seven bounded P08 relations, while canonical
  v6 and v5 remain distinguishable migration inputs and every other present
  family remains rejected without mutation.
- RED evidence:
  - `exact_v7_catalog_contains_bounded_extension_storage` fails because the
    current identity is v6 and none of the seven relations exists;
  - `extension_storage_rejects_invalid_domains_and_immutable_row_mutation`
    fails because v7 CHECK, uniqueness, and immutability constraints do not
    exist;
  - `family_classifies_exact_v7_v6_and_v5_without_accepting_partial_v7` fails
    because exact v7 and a second predecessor are not modeled;
  - `family_absent_initializes_atomically_as_exact_v7` fails because absent
    families initialize v6.
- Acceptance criteria:
  - current, immediate-predecessor, and legacy-predecessor contracts are distinct
    private types/values and cannot be confused by an open or migration caller;
  - v7 contains exactly the specified tables, columns, domains, keys, indexes,
    and guarded triggers, with no semantic command or event behavior;
  - invalid session kinds/states, issue kinds/priorities/states/operations,
    negative or overflowing cursors, nonpositive revisions, duplicate issue
    revisions, duplicate immutable receipts, and a second active project session
    are rejected by the catalog boundary;
  - fresh path and memory stores write the exact v7 identity/digest only after
    the catalog exists and reopens classify as exact v7;
  - exact v6 and exact v5 fixtures remain available only as migration inputs;
    altered metadata/catalog, partial v7, unknown, future, and corrupt families
    retain bounded fail-closed diagnostics and unchanged bytes;
  - no public API, role event, dependency, feature, root artifact, or unsafe
    change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::tests::exact_v7_catalog_contains_bounded_extension_storage -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::extension_storage_rejects_invalid_domains_and_immutable_row_mutation -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::family_classifies_exact_v7_v6_and_v5_without_accepting_partial_v7 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::family_absent_initializes_atomically_as_exact_v7 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: clean reviewed P08 planning authority; no implementation task
  precedes T01.
- Intended commit: `feat(storage): define canonical v7 extension schema`

### P08-C01-T02. Migrate exact v6 and v5 to v7 atomically

- Files/area: `src/coordination/schema_migration.rs`, minimal versioned schema
  helpers, `src/coordination/database_family.rs`,
  `src/coordination/store/mod.rs`, `src/coordination/transaction_boundary.rs`,
  and focused migration/family/store tests.
- Intended behavior/outcome: opening canonical v6 applies only v7 additions;
  opening canonical v5 applies exact v6 then v7 additions; both transitions
  commit once and publish no handle until exact-v7 revalidation succeeds.
- RED evidence:
  - `canonical_v6_migrates_atomically_to_exact_v7_with_zero_issue_cursors`
    fails because v6 currently opens unchanged;
  - `canonical_v5_migrates_through_v6_to_v7_in_one_transaction` fails because
    the migration stops at v6;
  - `failed_v5_or_v6_migration_rolls_back_catalog_rows_and_metadata` fails
    because no v7 interruption path exists;
  - `concurrent_predecessor_openers_observe_only_complete_v7` fails because v7
    reclassification and composed migration are absent;
  - `committed_unacknowledged_v7_migration_reopens_without_reapplying_ddl`
    fails because no v7 lost-acknowledgement recovery exists.
- Acceptance criteria:
  - exact v6 and exact v5 are the only migration sources; every other present
    family is rejected before DDL and remains byte-equivalent;
  - migration revalidates source identity, metadata, catalog, relational ledger,
    and concurrent state under one immediate write boundary;
  - v6 applies one compiled addition and v5 applies two compiled additions in
    order, validates exact v7, inserts exactly one zero issue cursor for every
    existing workspace, and updates the two schema metadata values last;
  - interruption before commit leaves the complete source family unchanged;
    commit-before-acknowledgement leaves exact v7 and retry performs no DDL;
  - concurrent openers return exact-v7 stores or the existing retryable backend
    result, never a usable v5/v6/mixed handle or duplicate addition;
  - all existing user rows, ledgers, projections, receipts, documents, findings,
    review associations, Git evidence, and runtime bindings survive with equal
    logical values; no issue or reauthoring row is fabricated beyond cursor zero;
  - migration remains one focused private owner and introduces no public API,
    dependency, root artifact, or unsafe code.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::database_family::tests::canonical_v6_migrates_atomically_to_exact_v7_with_zero_issue_cursors -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::canonical_v5_migrates_through_v6_to_v7_in_one_transaction -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::failed_v5_or_v6_migration_rolls_back_catalog_rows_and_metadata -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::concurrent_predecessor_openers_observe_only_complete_v7 -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests::committed_unacknowledged_v7_migration_reopens_without_reapplying_ddl -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C01-T01.
- Intended commit: `feat(storage): migrate canonical predecessors to v7`

### P08-C01-T03. Make extension projection maintenance deterministic

- Files/area: focused new private issue/reauthoring storage-maintenance modules,
  minimal wiring in `src/coordination/store/mod.rs` and
  `src/coordination/lifecycle.rs`, `src/coordination/transaction_boundary.rs`,
  focused lifecycle/store tests, `README.md`, `docs/storage.md`, the narrowly
  scoped storage paragraph in `skills/coordination/SKILL.md`, and only the
  schema wording in `.codex-plugin/plugin.json` when applicable.
- Intended behavior/outcome: workspace bootstrap, projection rebuild, purge,
  and reincarnation own all P08 rows through focused helpers and preserve the
  zero-cursor invariant without adding issue/reopen events or public operations.
- RED evidence:
  - `workspace_bootstrap_initializes_issue_cursor_zero_atomically` fails because
    workspace creation does not write issue metadata;
  - `projection_rebuild_reseeds_zero_issue_cursor_for_every_workspace` fails
    because rebuild neither clears P08 rows nor reconstructs metadata;
  - `workspace_purge_removes_all_extension_rows_and_receipts` fails because the
    purge inventory omits every v7 table;
  - `purged_workspace_reincarnation_starts_issue_cursor_at_zero` fails because
    cursor lifecycle is not modeled;
  - `extension_projection_maintenance_rolls_back_as_one_boundary` fails when an
    injected error leaves extension rows out of sync with workspace state.
  - `test "$(rg -c 'surgeist-agent:coordination:v7' skills/coordination/SKILL.md)" -eq 1`
    fails because bundled product guidance still names v6 as current and v5 as
    the sole automatic predecessor.
- Acceptance criteria:
  - new workspace creation inserts its zero metadata row in the same transaction
    as the workspace projection, with duplicate or partial bootstrap rejected;
  - rebuild clears all P08 current/history/receipt rows under the purge guard,
    replays the base workspace projection, seeds exactly one zero cursor per
    rebuilt workspace, and is ready for C02/C03 role-event replay without
    scanning event JSON on reads;
  - purge deletes session-created links before sessions, issue history/receipts
    before current rows/metadata, and every remaining P08 row before removing the
    workspace; failure rolls back all deletion;
  - a later workspace incarnation has cursor zero and cannot observe a purged
    receipt, session, current issue, or history row;
  - focused private modules own extension bootstrap/rebuild/purge SQL so the
    existing large store and lifecycle functions delegate rather than duplicate
    table-specific rules;
  - storage documentation names canonical v7, exact v6 and v5 automatic
    predecessors, zero-cursor initialization, atomic failure, and fail-closed
    unknown families without documenting not-yet-public issue/reopen workflows;
  - the bundled coordination skill states the same v7/v6/v5 storage facts and
    changes no tool inventory, lifecycle instruction, issue workflow, reopen
    workflow, publication authority, or other C05-owned guidance;
  - all existing rebuild, purge, runtime admission, and plugin validation tests
    remain green; no public API, event serialization, dependency, root artifact,
    or unsafe change lands.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::tests::workspace_bootstrap_initializes_issue_cursor_zero_atomically -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::projection_rebuild_reseeds_zero_issue_cursor_for_every_workspace -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::workspace_purge_removes_all_extension_rows_and_receipts -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::purged_workspace_reincarnation_starts_issue_cursor_at_zero -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests::extension_projection_maintenance_rolls_back_as_one_boundary -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::tests -- --nocapture`
  - `test "$(rg -c 'surgeist-agent:coordination:v7' skills/coordination/SKILL.md)" -eq 1`
  - `test "$(rg -c 'canonical v6 and v5 databases are its automatic predecessors' skills/coordination/SKILL.md)" -eq 1`
  - `checks/plugin-validation`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  - `cargo doc --offline --locked --no-deps`
- Dependencies: P08-C01-T02.
- Intended commit: `refactor(storage): own v7 projection maintenance`

## Completion

### Observable cycle acceptance

- Fresh path and memory databases are exact canonical v7 with all seven P08
  relations and the complete catalog constraints, indexes, and triggers.
- Exact canonical v6 and v5 databases migrate once to exact v7 under one
  transaction; failures and concurrent/lost-acknowledgement openings expose only
  complete predecessor-before or complete v7-after states.
- Existing rows and event history survive migration unchanged, and only one
  zero issue cursor is created for each existing workspace.
- Workspace bootstrap, rebuild, purge, and reincarnation preserve the exact
  zero-cursor and extension-row lifecycle through production boundaries.
- Every altered, partial, corrupt, unknown, or future family remains rejected
  without mutation through store, runtime, and CLI admission.
- Focused private modules own P08 projection maintenance; no issue or reopen
  event, reducer, reader, public operation, lifecycle stage, or placeholder is
  exposed.
- Storage documentation agrees with canonical v7. Public API, dependencies,
  features, root artifacts, and role-event serialization remain unchanged, and
  no Surgeist-owned `unsafe` exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture
cargo test --offline --locked --lib coordination::tests -- --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
test "$(rg -c 'surgeist-agent:coordination:v7' skills/coordination/SKILL.md)" -eq 1
test "$(rg -c 'canonical v6 and v5 databases are its automatic predecessors' skills/coordination/SKILL.md)" -eq 1
git fsck --full --strict
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

The configured `generated-plans` provider remains confined to its declared
publication stage and is not invoked through the product coordination plane.
Final evidence also includes the exact cycle-range diff, tracked-file inventory
excluding ignored `tmp/`, exact schema identity/digest and migration-source
readback, an owned-Rust unsafe scan, clean task reviews, and one clean holistic
cycle review.

### Handoff

Publish and remotely verify the clean C01 candidate from authority `main`.
Report the candidate and observed remote-main SHA, compiled v7 identity/digest,
retained exact v6/v5 migration bases, seven-relation catalog contract,
row-preservation/concurrency outcomes, deterministic zero-cursor lifecycle,
unchanged public/dependency/root effects, and C02's ready issue-storage entry
state.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- User-owned repository state overlaps an owned C01 path and cannot be isolated
  safely.
- Safe Rust and the current Turso immediate-transaction surface cannot provide
  atomic exact v5/v6-to-v7 migration or deterministic rollback evidence.
- Canonical v5 or v6 source state cannot be distinguished from an altered,
  partial, relationally corrupt, or future family without broadening admission.
