# P05/C07 Deterministic Dashboard Projection Evidence

## 1. Header

- Cycle ID: `P05/C07`
- Owning repository: `surgeist-agent`
- Status: `draft`
- Cycle base: `a437be4b9f5983354ce6d942de1fbb2e7f385528`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `3e3436122a15d792e98d845fcdba736cf1fef26a2074ed48d990b424298499dd`
- Specification sections: QR-1, QR-2, QR-3.7, QR-4, QR-7, QR-11,
  QR-20.9, and QR-21
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `816da7ea7c07b20b088bc8b3881a5a6a98788bcb03feacfd9504f9615543329c`
- Sequence entry: `P05/C07 Deterministic Dashboard Projection Evidence`
- Bounded outcome: dashboard collection-limit and deadline evidence is
  independent of host scheduling speed, selected-project payload loading uses a
  fixed bounded query count, and the private projection implementation is split
  by model, loading, and behavioral-test responsibility without changing
  dashboard meaning or the production deadline.

## 2. Boundary

### 2.1 Current evidence

- `src/coordination/dashboard_projection.rs` is 3,146 lines and combines wire
  models and serialization, deadline ownership, bounded selection and payload
  loading, query recording, test synchronization, fixture construction, and the
  complete behavioral test suite.
- `snapshot` always computes a production five-second Tokio deadline. Ordinary
  exact-limit and first-excess correctness tests call that entry point, so host
  scheduling delay can replace their expected semantic result with
  `SnapshotDeadlineExceeded`.
- `snapshot_deadline_releases_read_transaction` and
  `snapshot_progress_does_not_reset_absolute_deadline` create a 150 ms
  wall-clock deadline before waiting for `WorkspacesSelected`. Under contention,
  the deadline can expire before the checkpoint and the receiver observes
  `None`; arbitrary sleep and elapsed-time assertions also couple the evidence
  to machine speed.
- After bounded workspace and project identity selection,
  `load_dashboard_project` runs entity/revision, assignment, finding,
  verification, Git-base, Git-span, generation, and lifecycle-stage queries for
  every selected project. A 512-project exact-limit snapshot therefore performs
  roughly nine queries per project before the one batched dependency query.
- Four concurrent module-test processes using independent in-memory stores
  reproduced exact-limit `SnapshotDeadlineExceeded` and pre-checkpoint `None`
  failures. Independent stores exclude a shared database lock as the cause;
  production wall-clock admission plus per-project query fan-out explains the
  scheduling-sensitive boundary.
- P05/C06 is published and remotely verified at the cycle base. Root facade,
  product API artifacts, and gitlink follow-up remain deferred until this final
  leaf cycle publishes.

### 2.2 Constraints and resolved decisions

- One private deadline-budget abstraction owns deadline checks and the outer
  operation bound. The production `snapshot` and serialized snapshot entry
  points retain one absolute deadline exactly five seconds after admission.
  Progress never creates or extends a deadline.
- Correctness tests select a private non-expiring budget and use a separate
  finite diagnostic watchdog only to stop a hung test. The watchdog may panic
  the test but cannot become a `DashboardSnapshotError` result.
- Deadline tests use Tokio paused time or an equivalent manually advanced
  private source. A task starts one absolute deadline, reaches a deterministic
  checkpoint, the test advances the same source beyond that deadline, resumes
  the task, and observes `SnapshotDeadlineExceeded`. No arbitrary sleep,
  subsecond race, or machine-speed assertion remains.
- The deadline-error path rolls back or drops the deferred read transaction
  before returning. A subsequent real writer and snapshot must complete within
  only the outer diagnostic watchdog.
- Workspace and project identities remain bounded and numerically ordered.
  Entities and revisions, assignments, findings, verification records, Git
  bases and spans, generation records, and lifecycle stages are each loaded in
  a fixed number of bounded queries independent of selected-project count.
- Batched rows carry typed workspace and project identity. In-memory grouping
  rejects missing, unmatched, duplicate, or cross-project identity rather than
  leaking data or returning partial output. Existing per-parent and aggregate
  `limit + 1` checks, byte preflight, dependency grouping, numeric order, and JSON
  meaning remain unchanged.
- The private query recorder counts only the projection-owned query categories
  needed to prove fixed selected-project payload query count. Tests compare one
  project with the maximum 512 selected projects; they do not inspect SQL text,
  source layout, incidental global call order, or query timing.
- `dashboard_projection` becomes a directory-backed private module. Snapshot
  models and capped serialization, bounded selection/loading, and behavioral
  test support each have one primary reason to change. The coordination store
  retains one private projection entry point.
- Focused evidence uses real Turso stores and product boundaries where behavior
  is under test. Test-only budget, checkpoint, fixture, and query-recorder seams
  remain private under `cfg(test)` and cannot alter production behavior.
- Tests do not parse plans, raw Rust source, TSVs, test inventories, or planning
  identifiers and do not assert plan, cycle, task, or test completion.
- Existing user-owned untracked `tmp/` remains untouched. No unsafe code,
  allowance, dependency acquisition, or external-software installation is
  authorized.

### 2.3 Non-goals

- No dashboard route, filter, pagination, wire field, HTTP behavior, schema,
  event, persisted state, migration, public Rust API, product capability,
  dependency, feature, task runner, generator, or CI workflow is added.
- No compatibility work for previous plans, private module paths, incidental SQL
  shape, or repository conventions is required. Existing dashboard JSON meaning
  and the five-second production deadline are preserved as product behavior.
- No C06 finding is reopened unless its named regression or Windows handoff rule
  fails. Windows verification remains a separate owning-platform obligation.
- Root facade composition, product API generation and audit artifacts, root
  tests, and gitlink promotion remain root-owned handoff work after publication.

## 3. Impacts

- Public API: unchanged; all projection types, budgets, loaders, recorders, and
  test controls remain private.
- Dependencies/features/MSRV: unchanged.
- Persisted state/protocol/dashboard JSON: unchanged.
- Generated artifacts/docs/examples: unchanged.
- Files: `src/coordination/dashboard_projection.rs` is replaced by a private
  `src/coordination/dashboard_projection/` module tree; only minimum parent
  module wiring changes if required.
- Unsafe: repository-owned Rust remains entirely free of `unsafe` and unsafe
  allowances.
- Root follow-up: consume the final published leaf SHA, retained/removed C04 Rust
  API inventory, complete P05 evidence, and provisional Windows obligations.

## 4. Tasks

### P05/C07/T01 Make Deadline Evidence Deterministic

- Files/area: private projection deadline/budget ownership, deterministic
  checkpoints, and focused deadline and collection-limit tests within
  `src/coordination/dashboard_projection.rs` before structural extraction.
- Intended behavior: production projection retains one absolute five-second
  deadline, correctness tests use a non-expiring budget, and manual-time deadline
  tests expire only after their intended checkpoint while proving transaction
  release.
- RED evidence: under four concurrent real-store boundary runs, retain the
  current exact-limit deadline substitution and pre-checkpoint receiver closure;
  separately show that current deadline tests depend on 100/150/300 ms
  wall-clock timing.
- Acceptance criteria:
  - production `snapshot` computes exactly one deadline at admission and every
    production query, decode, grouping, commit, and serialization transition
    remains covered by that unchanged five-second absolute bound;
  - exact-limit and first-excess project and history fixtures run through a
    non-expiring correctness budget and cannot return a deadline result;
  - a manual-time test waits for `WorkspacesSelected`, advances beyond the one
    existing deadline, resumes, and receives `SnapshotDeadlineExceeded`;
  - progress checkpoints do not reset or replace that deadline;
  - expiry releases the deferred read transaction, proven by a subsequent real
    writer and snapshot; and
  - no correctness or deadline test uses arbitrary sleep, elapsed-time success,
    or a subsecond wall-clock race. Outer watchdog expiry is a test panic, never
    a projection result.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::project_limits_use_non_expiring_correctness_budget -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::history_limits_use_non_expiring_correctness_budget -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::manual_deadline_expires_after_checkpoint_and_releases_transaction -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::manual_progress_does_not_reset_absolute_deadline -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `test(dashboard): make projection deadlines deterministic`

### P05/C07/T02 Batch Selected-Project Payload Loading And Split Production Concerns

- Files/area: replace `src/coordination/dashboard_projection.rs` with private
  `src/coordination/dashboard_projection/mod.rs`,
  `src/coordination/dashboard_projection/model.rs`, and
  `src/coordination/dashboard_projection/loading.rs`; minimum parent wiring and
  focused projection tests.
- Intended behavior: after one bounded workspace/project identity selection,
  every project payload family is loaded by a fixed bounded query and grouped by
  typed identity. Model/serialization and bounded loading live in separate
  focused modules while the private front door preserves dashboard meaning.
- RED evidence: the owned query recorder shows selected-project payload query
  count grows from one to the 512-project maximum before batching.
- Acceptance criteria:
  - entity/revision, assignment, finding, verification, Git-base, Git-span,
    generation, lifecycle-stage, and dependency loading each has fixed query
    count independent of selected-project population;
  - one-project and 512-project fixtures report the identical owned payload-query
    count, and no query is issued once per selected project;
  - all SQL is bounded by the existing selected identities, per-parent remaining
    capacity plus one, and aggregate remaining capacity plus one;
  - typed grouping preserves workspace/project ownership and numeric product
    order, rejects unmatched or cross-project rows, and preserves exact-limit and
    first-excess errors without partial JSON;
  - the existing 768 KiB preflight, 1 MiB capped serializer, single deferred
    transaction, five-second production deadline, and dependency semantics remain
    intact;
  - ordinary real-route JSON is semantically unchanged; and
  - `mod.rs` owns orchestration/error adaptation, `loading.rs` owns bounded query
    and grouping behavior, and `model.rs` owns snapshot models and capped
    serialization, with no circular responsibility or public/test-only API.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::selected_project_payload_query_count_is_fixed_at_maximum_population -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_payloads_preserve_project_identity_and_numeric_order -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_payloads_reject_first_per_parent_and_total_excess -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::ordinary_fixture_preserves_dashboard_json_meaning_after_extraction -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C07/T01.
- Intended commit: `refactor(dashboard): batch and split projection loading`

### P05/C07/T03 Isolate Behavioral Test Support And Prove Parallel Stability

- Files/area: move projection fixtures, manual controls, recorder support, and
  behavioral tests into focused private test children such as
  `src/coordination/dashboard_projection/tests.rs` and, where size warrants,
  `src/coordination/dashboard_projection/test_support.rs`; production modules
  receive no new product behavior.
- Intended behavior: behavioral evidence is maintainable and separated from
  production models/loaders; four concurrent real-store boundary runs agree on
  exact-limit and first-excess semantics; ordinary parallel Rust suites pass
  repeatedly without dashboard timing failure.
- RED evidence: retain a bounded reproduction showing the pre-T01/T02 four-run
  disagreement without using it as a permanent elapsed-time assertion.
- Acceptance criteria:
  - production projection files contain no fixture builders or test-only
    orchestration beyond narrow `cfg(test)` hooks at their owning boundary;
  - test support has one clear responsibility and behavior tests remain named
    by observable contract rather than planning IDs, inventories, or source
    layout;
  - one focused test launches four concurrent independent real-store exact-limit
    and first-excess project/history boundaries and all four return the same
    semantic outcomes under a finite outer diagnostic watchdog;
  - the focused test cannot pass by serial execution, shared state, production
    deadline changes, ignored tests, retries, or timing tolerance;
  - library and all-target suites each pass three consecutive ordinary parallel
    runs with no dashboard projection timing failure; and
  - formatting, Clippy, unsafe, missing-docs, conformance, Node, plugin, and test
    policy gates remain green with only `?? tmp/` untracked.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_projection::tests::four_concurrent_projection_boundaries_are_deterministic -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture`
  - `sh -c 'for run in 1 2 3; do cargo test --offline --locked --lib || exit 1; done'`
  - `sh -c 'for run in 1 2 3; do cargo test --offline --locked --all-targets || exit 1; done'`
- Dependencies: P05/C07/T01 and P05/C07/T02.
- Intended commit: `test(dashboard): isolate parallel boundary evidence`

## 5. Completion

### 5.1 Cycle acceptance

- All three task outcomes and focused RED/GREEN evidence are task-review CLEAN.
- Correctness limits cannot be replaced by production deadline errors, manual
  expiry occurs only after its deterministic checkpoint, progress does not reset
  the absolute deadline, and expiry releases the deferred transaction.
- Selected-project payload query count is identical for one and 512 projects;
  batched typed grouping preserves identity, numeric order, all existing bounds,
  and dashboard JSON meaning.
- Projection orchestration, bounded loading, models/serialization, and behavioral
  test support each have one primary reason to change behind the unchanged
  private front door.
- Four concurrent real-store boundary runs agree, and library/all-target suites
  each pass three consecutive ordinary parallel runs.
- Public API, dependencies, features, schema, persisted state, production
  five-second deadline, route behavior, and product capability remain unchanged.
- No forbidden proxy test, unsafe code, unsafe allowance, acquisition, or
  user-owned `tmp/` mutation exists.

### 5.2 Final commands

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- `checks/conformance-comprehensive`
- `checks/conformance-stress`
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTFLAGS='-Funsafe-code' cargo check --offline --locked --all-targets`
- `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps`
- `sh -c 'pattern='\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; git ls-files -z -- "*.rs" | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'`
- `cargo build --offline --locked --release --bin surgeist-agent-mcp`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
- `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
- `checks/node-tests`
- `checks/plugin-validation`
- `git fsck --no-progress`
- `sh -c 'rg -n "interruption_catalog|focused_test_id|InterruptionCatalogRow|every_catalog_row_invokes_its_real_owning_operation|catalog_classification_lookup_is_unique|each_point_owns_atomic_and_replay_predicates" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n "[A-Za-z_][A-Za-z0-9_]*p[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*|\\bp[0-9]{2}_c[0-9]{2}_t[0-9]{2}_[A-Za-z0-9_]*" src tests; test "$?" -eq 1'`
- `sh -c 'rg -n -U --pcre2 "(?:read_to_string|read|include_str!|include_bytes!)\\([\\s\\S]{0,240}?plans/|include_str!\\([^)]*\\.rs|include_bytes!\\([^)]*\\.rs|\\.tsv" src tests; test "$?" -eq 1'`
- `test "$(git branch --show-current)" = main`
- `test "$(git rev-parse HEAD)" = "$(git rev-parse refs/heads/main)"`
- `git rev-parse HEAD`
- `git diff --check`
- `test "$(git status --short)" = "?? tmp/"`

### 5.3 Handoff and blockers

- Publish the final reviewed leaf candidate to remote `main` and read its
  immutable SHA back. Hand root the complete C01-C07 verification/review
  evidence, the unchanged C04 retained and removed Rust API inventories, and the
  exact provisional Windows obligations. Root owns facade/API-artifact work,
  root tests, gitlink promotion, and publication.
- Carry the process/dashboard Windows command:
  `powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::process::tests::windows_tree_timeout_reaps_child_and_drains_pipes -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::process::tests::windows_failed_terminator_reaps_direct_child_and_reports_incomplete -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::dashboard_transport::tests:: -- --nocapture"`.
  A process-test failure reopens the executor finding; a dashboard-transport
  failure reopens the dashboard finding.
- Carry the path/lease Windows command:
  `powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::tests::windows_repository_relative_paths_reject_drive_prefixes_and_escape -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::shared_runtime::tests::windows_lease_aliases_preserve_target_bytes -- --exact --nocapture"`.
  The first failure reopens path confinement; the second reopens lease safety.
- Neither Windows command is a local pass. Missing cached tooling, required
  unsafe, or unowned worktree/remote state blocks rather than authorizing
  acquisition, bypass, overwrite, or a fabricated result.
