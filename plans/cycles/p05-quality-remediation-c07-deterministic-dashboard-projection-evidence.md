# P05/C07 Deterministic Dashboard Projection Evidence

## 1. Header

- Cycle ID: `P05/C07`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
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

- One private `ProjectionBudget` abstraction owns cooperative deadline checks.
  Its production variant contains the one Tokio absolute deadline exactly five
  seconds after `snapshot` admission; production `snapshot` alone wraps the
  complete deferred-read projection operation in `timeout_at` at that same
  instant. Its test-only manual variant contains one shared, monotonic expiry
  state and a handle that can advance that state past its already-created
  deadline exactly once. Its test-only non-expiring variant never expires.
  Progress cannot create, reset, or replace any variant.
- `serialized_snapshot` keeps the existing boundary: it delegates to the one
  deadline-bound `snapshot` operation and then performs already-capped JSON
  serialization after the read projection returns. It creates no second
  deadline and this cycle neither moves serialization inside the five-second
  projection timer nor widens that timer's production scope.
- Correctness tests select a private non-expiring budget and use a separate
  finite diagnostic watchdog only to stop a hung test. The watchdog may panic
  the test but cannot become a `DashboardSnapshotError` result.
- Manual and non-expiring test budgets run on the normal Tokio runtime and never
  use `timeout_at`, paused Tokio time, or Tokio timer expiry, so Turso driver I/O
  continues normally. A manual-budget task starts one deadline, reaches a
  deterministic checkpoint, the test advances the shared source beyond that
  same deadline, resumes the task, and the next cooperative check observes
  `SnapshotDeadlineExceeded`. No arbitrary sleep, subsecond race, machine-speed
  assertion, Tokio `test-util` feature, or dependency/feature change remains.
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
  deadline, correctness tests use a non-expiring budget, and manual-budget tests
  expire only after their intended checkpoint while proving transaction release.
- Exact bounded RED procedure: first add the two focused tests using the required
  private `ProjectionBudget::manual`/`non_expiring` construction and
  `snapshot_with_budget_and_control` entry, without changing the production
  projection core. Running
  `cargo test --offline --locked coordination::dashboard_projection::tests::manual_deadline_expires_after_checkpoint_and_releases_transaction -- --exact --nocapture`
  fails to compile because the current entry accepts only a Tokio `Instant`, and
  running
  `cargo test --offline --locked coordination::dashboard_projection::tests::project_limits_use_non_expiring_correctness_budget -- --exact --nocapture`
  fails for the same missing non-expiring budget seam. Those are the exact RED
  predicates: manual post-checkpoint expiry and deadline-free correctness cannot
  be expressed through the current production-only clock. The previously
  recorded concurrent wall-clock failures remain diagnosis, not the RED oracle.
  The same exact commands are GREEN only when the new budget paths compile and
  return their asserted semantic outcomes.
- Acceptance criteria:
  - production `snapshot` computes exactly one deadline at admission and passes
    it to both `ProjectionBudget::production` and the sole outer `timeout_at`;
    every connection, deferred-transaction, query, decode, grouping,
    construction, commit, and rollback transition within the existing read
    projection remains covered by that unchanged five-second absolute bound;
  - `serialized_snapshot` delegates to that entry, creates no second budget or
    timer, and retains capped serialization outside the projection deadline;
  - exact-limit and first-excess project and history fixtures run through a
    non-expiring correctness budget and cannot return a deadline result;
  - on a normal runtime, a manual-budget test waits for `WorkspacesSelected`,
    advances the one shared monotonic source past its existing deadline, resumes,
    and receives `SnapshotDeadlineExceeded` at the next cooperative check;
  - progress checkpoints do not reset or replace that deadline;
  - expiry releases the deferred read transaction, proven by a subsequent real
    writer and snapshot; and
  - manual/non-expiring paths never enter `timeout_at`; no correctness or
    deadline test uses arbitrary sleep, paused time, elapsed-time success, or a
    subsecond wall-clock race. Outer watchdog expiry is a test panic, never a
    projection result.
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
- Fixed-query contract: every family query derives its selected projects from a
  bounded, numerically ordered `selected_workspaces`/`selected_projects` SQL CTE
  inside the same deferred transaction. It does not interpolate a 512-project
  `VALUES` list or consume driver bind variables proportional to population.
  Every returned row carries workspace ID, project path, project ordinal, and
  the family identity needed below. Rows are ordered by project ordinal and then
  the existing collection order so overflow precedence matches the current
  selected-project traversal.

  | Family | Grouping identity and existing order | Bounds and first-error rule | Fixed-query fixture |
  | --- | --- | --- | --- |
  | Entities | `(workspace_id, project_path, document_id)`; entity canonical path ascending | 4,096 aggregate; select aggregate `limit + 1` in project order | exact aggregate and first aggregate excess |
  | Revisions | entity identity plus revision path; revision number descending | 64 per entity, 8,192 aggregate; rank `<= per-parent + 1`, then aggregate `limit + 1`; per-entity excess is checked before aggregate excess for the same row | exact per-entity/aggregate, first per-entity, first aggregate excess |
  | Assignments | `(workspace_id, project_path, action_id)`; target path ascending then generation descending | 2,048 per project, 4,096 aggregate with the same ranked per-parent-before-aggregate rule | exact per-project/aggregate, first per-project, first aggregate excess |
  | Dependencies | selected assignment identity; dependency path ascending | 64 per assignment, 16,384 aggregate with ranked per-assignment-before-aggregate rule | exact per-assignment/aggregate, first per-assignment, first aggregate excess |
  | Findings | `(workspace_id, project_path, finding_id)`; recorded sequence descending | 100 per project, 1,024 aggregate with ranked per-project-before-aggregate rule | exact per-project/aggregate, first per-project, first aggregate excess |
  | Verification | `(workspace_id, project_path, verification row identity)`; recorded sequence descending | 20 per project, 1,024 aggregate with ranked per-project-before-aggregate rule | exact per-project/aggregate, first per-project, first aggregate excess |
  | Git bases | `(workspace_id, project_path, basis row identity)`; row ID descending | 20 bases per project and shared 2,048 Git aggregate | exact per-project/shared aggregate and first basis excess |
  | Git spans | `(workspace_id, project_path, span row identity)`; row ID descending | 20 spans per project and the same shared 2,048 Git aggregate; merge by project ordinal with bases before spans to preserve existing first-error precedence | exact per-project/shared aggregate, first span, and first shared aggregate excess |
  | Generation | `(workspace_id, project_path, operation row identity)`; row ID descending | 20 per project, 1,024 aggregate with ranked per-project-before-aggregate rule | exact per-project/aggregate, first per-project, first aggregate excess |
  | Lifecycle stage | `(workspace_id, project_path)`; last sequence descending | at most the first row per selected project; no collection overflow | one latest stage per project and absent stage |

  The query recorder exposes one owned category per table row above (Git bases
  and spans remain separately visible). Counts may be zero for an empty selected
  set but cannot grow with project population. Exact-limit and excess tests are
  behavior tests over real rows; they neither inspect SQL text nor loop over a
  catalog.
- Exact bounded RED procedure: add the owned category recorder and
  `selected_project_payload_query_count_is_fixed_at_maximum_population` test
  before changing loaders, then run its exact command below. It deterministically
  fails because the current one-project fixture records about nine per-project
  payload queries while the 512-project fixture records about 4,608; the failing
  predicate is inequality of the complete per-family count vector. GREEN is the
  same command returning identical vectors with each family count fixed. The
  test uses a non-expiring budget and an outer diagnostic watchdog, so scheduler
  timing cannot satisfy or fail the assertion.
- Acceptance criteria:
  - every family in the matrix has the stated fixed query count independent of
    selected-project population and uses the bounded selected-project CTE rather
    than population-sized bind inputs;
  - one-project and 512-project fixtures report the identical owned payload-query
    count, and no query is issued once per selected project;
  - all SQL is bounded by the selected identity relation, per-parent rank plus
    one, and aggregate capacity plus one exactly as stated in the matrix;
  - typed grouping preserves workspace/project ownership, project ordinal, and
    each stated collection order; rejects unmatched, duplicate, or cross-project
    rows; and preserves per-parent-before-aggregate first-error semantics without
    partial JSON;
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
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_entity_and_revision_limits_preserve_first_error -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_assignment_and_dependency_limits_preserve_first_error -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_history_limits_preserve_first_error -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_projection::tests::batched_git_limits_preserve_basis_span_and_aggregate_precedence -- --exact --nocapture`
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
- Exact bounded RED procedure has two parts. First, retain the already recorded
  cycle-base command that launched four independent
  `cargo test --offline --locked coordination::dashboard_projection::tests:: -- --nocapture`
  processes under an outer 30-second diagnostic watchdog; its observed deadline
  substitution and pre-checkpoint closure are diagnosis only and are never a
  required probabilistic failure or acceptance oracle. Second, before extraction
  add sibling `tests` and `test_support` children, move the new four-concurrent
  behavior test into `tests` and its required fixtures/controls into
  `test_support`, but initially leave those support items sibling-private. The
  exact focused command below deterministically fails to compile because the
  behavior child cannot access the support child. That missing deliberate owned
  test-support boundary is the T03 RED predicate. After exposing only the narrow
  items as `pub(super)` within the private projection module, the same focused
  command compiles and passes all four
  simultaneously started real-store futures; this is GREEN.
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
