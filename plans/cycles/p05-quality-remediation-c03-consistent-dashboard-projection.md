# P05/C03 Consistent Dashboard Projection

## 1. Header

- Cycle ID: `P05/C03`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `293606f2a8b5f0c90ccca9f81621f45fbbeafffd`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `713801100d40a47167e1e0b1e76f2f25dc6e0e50b538a73ab9e427621714589b`
- Specification sections: QR-4, QR-7, QR-11, QR-13.1, QR-13.5, QR-13.6,
  and QR-13.9
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `1fd0f09ee3f94bd6e4bdbd8339a0a5c733bc8f7e62e3fd9c01deffed94cbb84d`
- Sequence entry: `P05/C03 Consistent Dashboard Projection`
- Bounded outcome: one dashboard response uses one deferred database snapshot,
  bounded rows, bounded repository-provided bytes, one absolute five-second
  deadline, capped JSON serialization, and dependency loading whose query count
  is independent of assignment count.

## 2. Boundary

### 2.1 Included current evidence

- `src/coordination/command_boundary.rs` owns dashboard response models and about
  475 lines of dashboard SQL alongside edit, publish, document, search, status,
  and Git-evidence command handling.
- The current builder reads the complete revision table before discovering the
  selected workspaces and projects. It then performs workspace, per-workspace
  project, per-project detail, and per-assignment dependency queries through one
  connection without a read transaction.
- Because the projection queries are independent, a writer can commit between
  them and one response can combine rows from different database generations.
- Workspaces, projects, entities, revisions, assignments, dependencies, and
  aggregate multi-project history have no complete limits. Existing per-project
  `LIMIT 20` and `LIMIT 100` clauses silently truncate verification, Git,
  generation, and finding history instead of reporting an incomplete snapshot.
- Variable-width identifiers, paths, titles, messages, revision paths, and JSON
  are loaded before any cumulative byte check.
- `HttpResponse::json` calls `serde_json::to_vec` for the complete value and only
  compares its resulting allocation with the 1 MiB response limit.
- C02 published transport admission, request, write, header, body, shutdown, and
  fixed response limits at the recorded cycle base. C03 uses those bounds and
  does not redesign transport ownership.

### 2.2 Constraints and resolved decisions

- A private `coordination::dashboard_projection` module owns all dashboard
  projection models, SQL, bounds, snapshot errors, and capped snapshot
  serialization. `command_boundary` retains mutation and other command behavior,
  calls one projection entry point, and contains no dashboard SQL.
- One `TransactionBehavior::Deferred` read transaction begins before the first
  projection query. Every byte preflight and payload query uses it until the
  complete in-memory snapshot is built; success commits and every failure drops
  or rolls back the transaction.
- One Tokio absolute deadline of five seconds covers connection/transaction
  start, length preflight, every query, row decoding, grouping, and construction.
  Progress never resets it. Expiry is the typed
  `SnapshotDeadlineExceeded` outcome and releases the read transaction.
- Typed `SnapshotLimitExceeded` evidence names the collection and exact limit.
  Every query obtains at most its remaining limit plus one; the first excess row
  fails instead of returning a truncated status summary.
- Limits are exactly 32 workspaces; 128 projects per workspace and 512 total;
  4,096 entities total; 64 revisions per entity and 8,192 total; 2,048
  assignments per project and 4,096 total; 64 dependencies per assignment and
  16,384 total; 100 findings per project and 1,024 total; 20 verification rows
  per project and 1,024 total; 20 Git bases and 20 Git spans per project with
  2,048 Git rows total; and 20 generation rows per project and 1,024 total.
- A length-only preflight in the same transaction accounts byte-accurately for
  every selected variable-width database value: workspace IDs, provenance keys,
  canonical repositories, and titles; project paths, titles, repository roots,
  and lifecycle stages; entity paths, parent paths, kinds, titles, and revision
  paths; assignment/action IDs, target paths, roles, action kinds, lifecycle
  stages, states, and dependency paths; finding IDs, kinds, section IDs,
  severities, summaries, details, and dispositions; verification bundle JSON;
  Git basis JSON, span paths, and commit IDs; and generation states, snapshot
  digests, resulting commits, project folders, and failures. SQL measures UTF-8
  bytes with `length(CAST(column AS BLOB))` or an equivalent byte-accurate
  expression, treating nulls as zero, and Rust combines subtotals with checked
  arithmetic. More than 768 KiB produces `SnapshotByteBudgetExceeded` before
  any variable-width payload projection is loaded.
- Selected assignment dependencies are loaded in one bounded query and grouped
  in memory. Selected revision paths are limited per entity and are not read by
  scanning the complete revision table.
- A narrow crate-private query recorder may exist only around the projection
  query interface for fixed query-count evidence. Snapshot consistency, limits,
  byte preflight, transaction release, serialization, and HTTP behavior use the
  real Turso store or real dashboard route.
- Snapshot JSON is serialized through a private `std::io::Write` implementation
  retaining at most 1 MiB. The first excess byte returns typed
  `SnapshotOutputLimitExceeded`; the snapshot path never serializes the complete
  value into a larger temporary buffer.
- Deadline, row-limit, byte-budget, and output-limit errors retain distinct
  internal diagnostics and all map at the dashboard route to one fixed, bounded
  `503 Service Unavailable` body. Ordinary snapshot JSON meaning is unchanged.
- Focused tests use real product boundaries, deterministic synchronization, and
  finite diagnostic deadlines. They do not parse source, plans, TSVs, test
  inventories, or planning identifiers and do not assert workflow completion.
- Existing user-owned untracked `tmp/` remains untouched.

### 2.3 Non-goals

- No pagination, filtering, new dashboard route, protocol field, schema change,
  event, persistence state, dependency package, crate feature, task runner, CI
  workflow, generator, or test-only public API.
- No transport admission/read/write redesign from P05/C02, no public Rust
  front-door or error-source work from P05/C04, and no lifecycle or MCP module
  decomposition from P05/C05.
- No compatibility work for previous plans, current private layout, or incidental
  SQL ordering. The existing dashboard JSON meaning is preserved solely as
  observable product behavior.
- Strict missing-documentation remediation remains owned by P05/C04 and is not a
  C03 exit condition.

## 3. Impacts

- Public API: unchanged; all new projection types and errors remain private.
- Dependencies/features: unchanged.
- Persisted state/protocol: unchanged; projection reads do not mutate the ledger
  or rebuildable tables.
- Generated artifacts: none.
- Docs/examples: unchanged.
- MSRV: unchanged at Rust 1.97.
- Root follow-up: none for this cycle.
- Unsafe: all repository-owned Rust remains free of `unsafe`.

## 4. Tasks

### P05/C03/T01 Extract The Dashboard Projection Boundary

- Files/area: new private `src/coordination/dashboard_projection.rs`, module
  wiring, `src/coordination/command_boundary.rs`, and focused projection tests.
- Intended behavior: move dashboard response models, workspace provenance
  validation, query helpers, and snapshot construction behind one projection
  entry point without changing ordinary fixture JSON meaning. The command
  boundary contains no dashboard SQL and delegates only to that entry point.
- RED evidence: characterize ordinary fixture JSON through the current dashboard
  snapshot route before extraction; demonstrate that dashboard SQL and models are
  currently coupled to the mutation boundary.
- Acceptance criteria:
  - all dashboard projection models and queries reside in the private projection
    module;
  - `CoordinationCommandBoundary::snapshot` contains only delegation and error
    adaptation, with no dashboard query or row construction;
  - the same ordinary fixture produces semantically equal JSON through the real
    HTTP route before and after extraction;
  - no production-visible test seam or public API is added; and
  - direct edit, publish, document, search, status, and Git-evidence behavior
    remains passing.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::ordinary_fixture_preserves_dashboard_json_meaning_after_extraction -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard::tests -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `refactor(dashboard): extract projection boundary`

### P05/C03/T02 Read One Snapshot Within One Absolute Deadline

- Files/area: transaction/deadline ownership in
  `src/coordination/dashboard_projection.rs`, focused real-store concurrency and
  cleanup tests, and only the minimum private test synchronization required to
  place a writer between projection reads.
- Intended behavior: one deferred read transaction supplies every query for one
  response, and one five-second absolute deadline covers the entire projection.
  A concurrent mutation is wholly before or wholly after the observed response;
  deadline expiry returns `SnapshotDeadlineExceeded` and releases the read
  transaction so a writer can proceed.
- RED evidence: deterministically pause the current projection between two real
  reads, commit a real writer, and observe mixed generation; separately hold a
  projection operation past the deadline and show the read remains live.
- Acceptance criteria:
  - the deferred transaction opens before the first projection query and remains
    the sole query owner until the in-memory snapshot is complete;
  - a writer committing between instrumented reads cannot create mixed response
    state;
  - the deadline is computed once and is never extended by progress;
  - expiry is distinguishable as `SnapshotDeadlineExceeded`; and
  - success, store failure, decode failure, and deadline expiry commit, roll back,
    or drop the transaction so a subsequent writer completes within a bounded
    test deadline.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::concurrent_writer_cannot_mix_dashboard_snapshot_generations -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::snapshot_deadline_releases_read_transaction -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::snapshot_progress_does_not_reset_absolute_deadline -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C03/T01.
- Intended commit: `fix(dashboard): use one bounded read snapshot`

### P05/C03/T03 Reject Every Collection At Its First Excess Row

- Files/area: bounded selection and typed limit accounting in
  `src/coordination/dashboard_projection.rs` plus focused real-store fixtures for
  workspace, project, entity, revision, assignment, dependency, finding,
  verification, Git, and generation collections.
- Intended behavior: every per-parent and aggregate row limit is enforced by
  requesting no more than the applicable remaining limit plus one. The first
  excess record produces `SnapshotLimitExceeded` naming the collection and limit;
  no authoritative snapshot is silently truncated.
- RED evidence: seed exactly one excess row for each collection family against
  the current unbounded or silently truncating query and record its incomplete or
  over-limit success before adding enforcement.
- Acceptance criteria:
  - all limits enumerated in section 2.2 are represented by typed constants and
    checked at both per-parent and total scopes where specified;
  - exact-limit fixtures succeed and first-over-limit fixtures fail with the
    correct collection name and numeric limit;
  - SQL selection is itself bounded by remaining capacity plus one rather than
    loading an unbounded result and checking afterward;
  - limit failure does not return partial JSON and releases the transaction; and
  - separate behavior tests cover each collection family without catalog loops,
    test inventories, raw SQL-shape assertions, or planning identifiers.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::workspace_first_excess_row_names_limit -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::project_limits_reject_first_per_workspace_and_total_excess -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::entity_and_revision_limits_reject_first_excess_row -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::assignment_and_dependency_limits_reject_first_excess_row -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::history_limits_reject_first_finding_verification_git_and_generation_excess -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C03/T02.
- Intended commit: `fix(dashboard): enforce snapshot collection limits`

### P05/C03/T04 Batch Dependencies And Bound Revision Selection

- Files/area: projection query interface and grouping in
  `src/coordination/dashboard_projection.rs`, narrow crate-private query-count
  recorder, and real-store behavioral fixtures.
- Intended behavior: all dependencies for selected assignments are obtained by
  one bounded query and grouped in memory; revision paths are selected only for
  bounded entities and remain bounded per entity. Query count does not grow with
  assignment count, while dependency and revision JSON meaning remains unchanged.
- RED evidence: record that adding assignments currently adds one dependency
  query per assignment and that revisions are currently loaded by scanning the
  complete revision table before selected entities are known.
- Acceptance criteria:
  - dependency query count is identical for zero, one, and many assignments
    within the configured bounds;
  - the recorder wraps only the projection query interface and does not expose a
    production API or assert incidental global call order;
  - dependencies are grouped by selected assignment identity with deterministic
    product ordering and no cross-workspace or cross-project leakage;
  - revisions are queried only for selected bounded entities with at most 65 rows
    per entity and the total revision budget; and
  - real-store fixtures preserve dependency and revision JSON meaning.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::dependency_query_count_is_constant_with_assignment_count -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_dependencies_preserve_assignment_json_meaning -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::revision_selection_is_bounded_to_selected_entities -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C03/T03.
- Intended commit: `fix(dashboard): batch bounded projection dependencies`

### P05/C03/T05 Enforce The Field-Data Budget Before Payload Reads

- Files/area: same-transaction length preflight and cumulative byte accounting in
  `src/coordination/dashboard_projection.rs` plus real-store payload fixtures and
  the narrow projection query recorder where needed to prove the payload query
  was not entered.
- Intended behavior: length-only aggregate queries account in UTF-8 bytes for
  every selected variable-width database value enumerated in section 2.2 before
  any such payload is decoded. A cumulative total above 768 KiB returns
  `SnapshotByteBudgetExceeded` without loading the payload; exact-budget data
  proceeds normally.
- RED evidence: insert one within-row-count record whose stored payload exceeds
  768 KiB and show the current projection materializes it before any rejection.
- Acceptance criteria:
  - every variable field enumerated in section 2.2 contributes its UTF-8 byte
    length, including optional values when present and zero bytes when null;
  - SQL uses `length(CAST(column AS BLOB))` or equivalent byte semantics rather
    than character-counting `length(column)`, and Rust subtotal accumulation is
    checked;
  - length preflight uses the same deferred transaction and bounded selected-row
    predicates as payload loading;
  - real-store multibyte UTF-8 data totaling exactly 768 KiB succeeds and the
    first excess byte returns the typed budget error before a variable-width
    payload query is entered;
  - arithmetic overflow cannot become an accepted budget; and
  - failure releases the read transaction and returns no partial snapshot.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::field_budget_accepts_exact_limit_and_rejects_first_excess_byte -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::multibyte_utf8_field_budget_counts_encoded_bytes -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::field_budget_failure_precedes_payload_loading -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::field_budget_failure_releases_read_transaction -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C03/T03 and P05/C03/T04.
- Intended commit: `fix(dashboard): preflight snapshot field bytes`

### P05/C03/T06 Cap Snapshot Serialization And Map Resource Failures

- Files/area: capped snapshot serializer in
  `src/coordination/dashboard_projection.rs`, snapshot route and response
  construction in `src/coordination/dashboard.rs` and
  `src/coordination/dashboard_transport.rs`, plus focused serializer and real HTTP
  tests.
- Intended behavior: snapshot JSON writes incrementally into a buffer that never
  retains more than 1 MiB. The first excess byte returns
  `SnapshotOutputLimitExceeded`. Deadline, row, field-byte, and output failures
  keep distinct internal diagnostics but each produces the same fixed bounded
  `503 Service Unavailable` response.
- RED evidence: construct within-field-budget snapshot data whose JSON escaping
  or structural overhead crosses 1 MiB and show the current `serde_json::to_vec`
  path allocates the full result before returning its existing `507` response.
- Acceptance criteria:
  - the private `std::io::Write` sink accepts exactly 1 MiB, retains no excess
    byte, and stops serialization on the first byte beyond the cap;
  - the snapshot path does not call whole-value `serde_json::to_vec` and does not
    create another complete serialized copy;
  - exact-cap JSON succeeds and cap-plus-one escaping/structure returns the typed
    output-limit error;
  - all four resource failures map to an identical fixed `503` HTTP status,
    reason, JSON body, and retryability while internal error variants remain
    distinguishable; and
  - ordinary real-route snapshot JSON meaning and the C02 1 MiB transport write
    bound remain unchanged.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::snapshot_serializer_stops_at_first_byte_beyond_cap -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::snapshot_serializer_accepts_exact_output_cap -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard::tests::snapshot_resource_failures_return_fixed_service_unavailable -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard::tests::ordinary_snapshot_route_preserves_json_meaning -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
- Dependencies: P05/C03/T02, P05/C03/T03, and P05/C03/T05.
- Intended commit: `fix(dashboard): cap snapshot serialization`

## 5. Completion

### 5.1 Cycle acceptance

- All six task outcomes and focused RED/GREEN evidence are task-clean.
- Every response is built from one deferred transaction within one absolute
  five-second deadline; deterministic concurrent mutation cannot produce a mixed
  generation and every failure releases the transaction.
- Every specified per-parent and aggregate collection limit rejects the first
  excess record with a typed diagnostic rather than truncating or materializing
  an unbounded result.
- Variable-width payloads are rejected by the 768 KiB preflight before loading,
  dependency query count is independent of assignment count, and revisions are
  selected only for bounded entities.
- Snapshot serialization retains at most 1 MiB and all projection resource
  failures become one fixed bounded `503` response without losing distinct
  internal diagnostics.
- Dashboard projection is private and separate from command mutation, ordinary
  JSON meaning is preserved, and no P05/C04-or-later work is included.
- Task and holistic review follow the canonical installed `surgeist-agent`
  review protocol; landing and publication follow its publication gate.

### 5.2 Final commands

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- `checks/conformance-comprehensive`
- `checks/conformance-stress`
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTFLAGS='-Funsafe-code' cargo check --offline --locked --all-targets`
- `sh -c 'pattern='\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''; export pattern; git ls-files -z -- "*.rs" | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'`
- `cargo build --offline --locked --release --bin surgeist-agent-mcp`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
- `checks/node-tests`
- `checks/plugin-validation`
- `git fsck --no-progress`
- `sh -c 'rg -n "interruption_catalog|focused_test_id|InterruptionCatalogRow|every_catalog_row_invokes_its_real_owning_operation|catalog_classification_lookup_is_unique|each_point_owns_atomic_and_replay_predicates" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n "[A-Za-z_][A-Za-z0-9_]*p[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*|\\bp[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n -U --pcre2 "(?:read_to_string|read|include_str!|include_bytes!)\\([\\s\\S]{0,240}?plans/|include_str!\\([^)]*\\.rs|include_bytes!\\([^)]*\\.rs|\\.tsv" src tests; test "$?" -eq 1'`

### 5.3 Handoff and blockers

Publish P05/C03 and hand the private consistent dashboard projection boundary to
P05/C04. The handoff records the final leaf commit, exact projection limits,
focused consistency/query-count/serialization evidence, and the unchanged C02
provisional Windows evidence at
`293606f2a8b5f0c90ccca9f81621f45fbbeafffd`. Missing already-installed offline
Rust, Node, Git, or plugin-validation tooling is a blocker; software is not
acquired. No other unresolved blocker is known.
