# P05/C05 Responsibility-Aligned Modules

## 1. Header

- Cycle ID: `P05/C05`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `2c9dd3dd4f043923643a60b0dd06d5700c6dacab`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `713801100d40a47167e1e0b1e76f2f25dc6e0e50b538a73ab9e427621714589b`
- Specification sections: QR-4, QR-10, QR-11, QR-13.1, QR-13.8, and
  QR-13.9
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `1fd0f09ee3f94bd6e4bdbd8339a0a5c733bc8f7e62e3fd9c01deffed94cbb84d`
- Sequence entry: `P05/C05 Responsibility-Aligned Modules`
- Bounded outcome: lifecycle replay delegates each closed event family to one
  private projection applicator, MCP production routing is separated from six
  private test-contract modules, and the already-separated dashboard projection,
  command mutation, process execution, and transport boundaries remain intact.

## 2. Boundary

### 2.1 Included current evidence

- At the published C04 base, `src/coordination/lifecycle.rs` is about 7,700 lines.
  Its `apply_role_payload` reducer contains one exhaustive match whose twelve
  branches directly mix planning snapshots, assignments, dependencies, findings,
  verification, and lifecycle projection SQL.
- The reducer is protected by a `clippy::too_many_lines` expectation whose reason
  says every event must remain visibly centralized. QR-10 instead requires only
  the closed dispatch to remain centralized; each family transition belongs in a
  private sibling applicator.
- `src/coordination/mcp.rs` is about 14,000 lines. Production routing, request and
  result adaptation occupy roughly its first 3,600 lines, followed by one inline
  `#[cfg(test)]` module containing 87 behavior tests and shared fixtures.
- Existing real-store evidence already rebuilds role projections, detects corrupt
  dependency graphs, proves lifecycle advancement and replay, and exercises
  planning, review, verification, Git, dashboard, and runtime behavior through
  the MCP boundary.
- C01 through C04 already separated dashboard projection, command mutation,
  process execution, and dashboard transport and corrected the full retained test
  inventory. C05 preserves those boundaries and behaviors rather than redesigning
  them.

### 2.2 Constraints and resolved decisions

- `RoleEventPayload` and one compiler-exhaustive `match` remain in
  `lifecycle.rs`. The match has no wildcard and performs only variant destructuring
  and delegation; it contains no family SQL or partial fallback.
- Private family applicators live under
  `src/coordination/lifecycle/reducer/` as sibling modules. They accept only the
  decoded fields, transaction, workspace identity, and event sequence required by
  their variants; no applicator receives the complete event enum or silently
  ignores another family.
- Variant ownership is exact:
  - `hierarchy_documents`: `ProjectStarted` and `PlanningSnapshotProposed`;
  - `assignments_dependencies`: `AssignmentCheckedOut`,
    `AssignmentTransitioned`, `ReturnedRetried`, and `DependenciesEdited`;
  - `findings_reviews`: `PlanningSnapshotReturned`,
    `PlanningSnapshotAccepted`, `AcceptedReopened`, and `FindingResolved`;
  - `verification_git_publication`: `VerificationRecorded`; and
  - `lifecycle_generation`: `LifecycleTransitioned`.
- A private `reducer::common` module contains a helper only when at least two
  family applicators call it. Helpers used by one family move with that family or
  remain at an already-coherent owner; the common module is not a grab bag.
- The reducer extraction preserves serialized payload identity, validation order,
  failure atomicity, sequence recording, idempotency, replay, and projection
  bytes. Compiler exhaustiveness plus real ledger rebuild behavior is evidence;
  no test parses source or asserts function/file placement.
- `src/coordination/mcp.rs` remains the private production routing and conversion
  owner. Its test corpus moves under `src/coordination/mcp_tests/`; the production
  file contains only one `#[cfg(test)]` module declaration and no test bodies or
  fixture implementations.
- MCP tests are grouped by their primary observable product contract:
  `router_schema`, `workspace_admission`, `hierarchy_lifecycle`,
  `assignment_review`, `verification_git`, and `dashboard_runtime`. A scenario
  spanning contracts is owned by the module containing its principal stimulus
  and outcome rather than duplicated.
- Shared MCP fixtures, repository helpers, database seed/read helpers, and
  behavioral assertion helpers live in private `mcp_tests::support` only when
  used by more than one contract module. Contract-local helpers stay beside their
  tests. Support code does not contain tests, production routing, or alternative
  product behavior.
- Moving a test preserves its function name, stimulus, oracle, synchronization,
  and fixture semantics unless an import path or visibility must change for the
  new private module. A structural move gets before/after characterization, not a
  fabricated RED.
- No internal item becomes public or production-visible for test access. Child
  test modules use Rust privacy through the existing private `mcp` owner and
  narrowly shared test support.
- Existing public Rust exports, error display/source semantics, MCP schemas,
  protocol meaning, persisted state, and CLI/dashboard behavior remain unchanged.
- Existing user-owned untracked `tmp/` remains untouched.

### 2.3 Non-goals

- No new event, MCP operation, route, request or response field, public symbol,
  persisted state, schema, migration, dashboard behavior, runtime behavior,
  compatibility shim, dependency, feature, generator, task runner, CI workflow,
  or policy mechanism.
- No rewrite of lifecycle algorithms, planning/review policy, SQL meaning, test
  oracle, conformance scenario, or already-separated C01-C04 module.
- No source-layout, test-inventory, plan, TSV, raw-source, planning-ID, or workflow
  completion test. Source inspection remains review evidence only.
- No root facade, product API artifact, or gitlink work. Root acts separately from
  the final published leaf handoff.
- No local Windows pass claim. The existing reviewed Windows implementation and
  provisional handoff remain unchanged.

## 3. Impacts

- Public API: unchanged from the breaking C04 front door.
- Dependencies/features: unchanged.
- Persisted state/protocol: unchanged; event JSON and projections remain byte- and
  behavior-equivalent.
- Generated artifacts: none.
- Docs/examples: unchanged unless a private module comment is needed to state its
  responsibility.
- MSRV: unchanged at Rust 1.97.
- Root follow-up: final leaf SHA, full verification evidence, and the C04
  retained/removed symbol inventory are returned after publication.
- Unsafe: all repository-owned Rust remains free of `unsafe` and unsafe-enabling
  lint allowances.

## 4. Tasks

### P05/C05/T01 Establish The Exhaustive Reducer Boundary

- Files/area: `src/coordination/lifecycle.rs`; new private
  `src/coordination/lifecycle/reducer/mod.rs`, `common.rs`,
  `hierarchy_documents.rs`, and `lifecycle_generation.rs`; focused role/MCP replay
  tests only if imports require a narrow repair.
- Intended behavior: the central match remains exhaustive while project/snapshot
  proposal and lifecycle-transition projection work executes through the first
  two typed family applicators with identical validation, writes, failures, and
  replay.
- RED evidence: behavior-preserving extraction. Before edits, run the named real
  role-lifecycle and planning replay tests and record their values/results; no
  behavior RED or source-layout test is applicable.
- Acceptance criteria:
  - reducer module wiring is private and adds no public or test-only production
    surface;
  - the central match delegates the exact variants assigned to
    `hierarchy_documents` and `lifecycle_generation` without wildcard handling;
  - those applicators receive typed required fields and do not match on
    `RoleEventPayload`;
  - validation order, transaction ownership, lifecycle decision rows, planning
    projection, action seeding, event sequences, and errors are unchanged;
  - the existing too-many-lines expectation is narrowed or removed according to
    the resulting function rather than retained as a layout exception; and
  - real project start, planning proposal, lifecycle advancement, and rebuild
    evidence pass before and after extraction.
- Commands:
  - `cargo test --offline --locked coordination::role_tests::role_lifecycle_rebuild_selects_the_same_action -- --exact --nocapture`
  - `cargo test --offline --locked coordination::role_tests::lifecycle_stage_table_advances_once_and_replays_identically -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::imported_candidate_start_seeds_only_review_and_replays_stably -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `refactor(lifecycle): establish reducer family boundary`

### P05/C05/T02 Delegate Every Remaining Event Family

- Files/area: `src/coordination/lifecycle.rs`; private reducer modules
  `assignments_dependencies.rs`, `findings_reviews.rs`, and
  `verification_git_publication.rs`; existing reducer/common modules; focused
  real-store role and MCP replay tests.
- Intended behavior: every remaining reducer branch delegates to its one typed
  family applicator, leaving the central match as the sole exhaustive dispatcher
  and preserving failure-atomic projection replay.
- RED evidence: behavior-preserving extraction. Establish before-change results
  for dependency corruption, planning return/accept/reopen, finding resolution,
  and verification-gated completion; do not create structural RED.
- Acceptance criteria:
  - all twelve variants map exactly once to the five section 2.2 family modules;
  - `apply_role_payload` contains only exhaustive destructuring/delegation and no
    family SQL, wildcard, ignored branch, or duplicated interpretation;
  - family-local validation/apply helpers have one owner, and common helpers have
    at least two family callers;
  - event serialization, command digests, mutation classification, transaction
    rollback, action/dependency/finding/verification state, and recorded sequence
    behavior are unchanged;
  - byte-equivalent rebuild/idempotency and corrupt-event rollback tests exercise
    the real ledger and projections; and
  - no lint allowance, public seam, proxy test, or unrelated lifecycle rewrite is
    introduced.
- Commands:
  - `cargo test --offline --locked coordination::role_tests::dependency_replay_accepts_valid_events_and_rejects_corrupt_graphs -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::accepted_candidate_invalidates_ancestor_and_dependency_closures -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::resolving_reserved_planning_finding_requests_authored_correction -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::complete_passed_required_bundle_advances_worker_completion_and_replays -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C05/T01.
- Intended commit: `refactor(lifecycle): delegate closed event families`

### P05/C05/T03 Extract The MCP Test Corpus Intact

- Files/area: inline test module in `src/coordination/mcp.rs`; new private
  `src/coordination/mcp_tests/mod.rs`; module wiring only.
- Intended behavior: production MCP routing and conversion code is separated from
  test implementation while every existing test and fixture remains behaviorally
  identical under the same `coordination::mcp::tests` module boundary.
- RED evidence: behavior-preserving mechanical move. Run the complete MCP test
  module and external MCP conformance target before moving code; preserve all test
  bodies and oracles rather than adding structural evidence.
- Acceptance criteria:
  - the complete former inline test corpus resides outside `mcp.rs` in the private
    test tree and compiles under `#[cfg(test)]` only;
  - `mcp.rs` contains one private test-module declaration and no test function,
    fixture type, seed helper, or test-only import block;
  - test names, stimuli, assertions, deadlines, fixtures, cleanup, and parallel
    isolation are unchanged except necessary private import paths;
  - production visibility and normal-build MCP schemas, routes, and conversions
    are unchanged; and
  - no test parses source or asserts that the extraction or inventory is complete.
- Commands:
  - `cargo test --offline --locked coordination::mcp::tests:: -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
  - `cargo check --offline --locked --all-targets`
- Dependencies: P05/C05/T02.
- Intended commit: `refactor(mcp): extract private test corpus`

### P05/C05/T04 Separate Router Workspace And Hierarchy Contracts

- Files/area: `src/coordination/mcp_tests/mod.rs`; new private
  `router_schema.rs`, `workspace_admission.rs`, `hierarchy_lifecycle.rs`, and
  shared support used by these and remaining tests.
- Intended behavior: router/schema, caller workspace admission, and hierarchy
  lifecycle tests reside with their primary product contract while retaining the
  same real MCP/store/CLI stimuli and outcomes.
- RED evidence: behavior-preserving test organization. Run each selected test at
  its pre-move path, then run each destination module after the move; no runtime
  change or source-layout oracle is applicable.
- Acceptance criteria:
  - router/schema owns compiled inventory, schema, annotations, ToolHelp, and
    stateless conversion contracts;
  - workspace admission owns worktree/provenance resolution, ambiguity,
    registration, import/purge, and workspace-scoped authorization contracts;
  - hierarchy lifecycle owns start/create/edit/publish/document and project
    planning-lifecycle contracts whose primary outcome is hierarchy state;
  - helpers used only by one group move with it, while genuinely shared fixtures
    are private support with unchanged behavior;
  - moved tests retain names, stimuli, oracles, deadlines, and cleanup; and
  - the entire MCP and library suites remain passing under normal parallel test
    execution.
- Commands:
  - `cargo test --offline --locked coordination::mcp::tests::router_schema:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::workspace_admission:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::hierarchy_lifecycle:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C05/T03.
- Intended commit: `refactor(tests): group MCP routing and hierarchy contracts`

### P05/C05/T05 Complete The MCP Contract Modules

- Files/area: `src/coordination/mcp_tests/mod.rs`; private
  `assignment_review.rs`, `verification_git.rs`, `dashboard_runtime.rs`, and
  `support.rs`; previously created contract modules.
- Intended behavior: every MCP test and helper has one primary contract owner;
  the test facade contains only module declarations and narrowly shared support.
- RED evidence: behavior-preserving test organization. Characterize every moved
  test at its prior path and run all destination modules plus the full MCP suite
  after the move; do not change or weaken an oracle to accommodate layout.
- Acceptance criteria:
  - assignment/review owns prompt, assignment transition, dependency, submit,
    review, finding, and recovery behavior;
  - verification/Git owns check-policy, verification bundle, Git evidence,
    committed/uncommitted drift, publication evidence, and gated completion;
  - dashboard/runtime owns service opening, dashboard URLs, HTTP/MCP parity, and
    runtime/error behavior;
  - `mcp_tests/mod.rs` contains module declarations/reexports only, `support.rs`
    contains no tests, and every shared helper has callers in at least two contract
    modules;
  - all 87 baseline MCP behavior tests remain represented exactly once with
    unchanged product meaning, but no runtime test asserts that count;
  - production `mcp.rs` contains no test bodies/helpers and no production item is
    widened for test access; and
  - normal parallel library, external runtime, fast conformance, strict docs,
    format, and lint behavior remain green.
- Commands:
  - `cargo test --offline --locked coordination::mcp::tests::assignment_review:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::verification_git:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::dashboard_runtime:: -- --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests:: -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
  - `RUSTDOCFLAGS='-D missing-docs' cargo doc --offline --locked --no-deps`
- Dependencies: P05/C05/T04.
- Intended commit: `refactor(tests): align MCP contract modules`

## 5. Completion

### 5.1 Observable acceptance

- One no-wildcard central lifecycle dispatcher delegates every closed payload
  variant exactly once to the five private typed family applicators, and real
  ledger rebuild/idempotency/corruption evidence remains green.
- MCP production routing contains no test bodies or fixtures. Every MCP test is in
  one of the six required private contract modules, with only genuinely shared
  helpers in support and no production visibility widening.
- Dashboard projection, command mutation, process execution, transport, public
  front door, error sources/display, schemas, persisted state, and protocol
  behavior remain unchanged.
- The complete P05 verification matrix passes; only user-owned `tmp/` remains
  untracked; and no owned Rust contains unsafe or unsafe-enabling allowances.
- The published final handoff records the immutable leaf SHA, complete verification
  and review evidence, C04 retained/removed API inventory, and provisional Windows
  command/rule for separately owned root and Windows follow-up.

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

- Publish the reviewed C05 candidate to leaf remote `main`. Return its immutable
  SHA, the retained ten-item C04 Rust front door, the removed C04 export inventory,
  strict-rustdoc and complete P05 verification evidence to root for separately
  owned facade, API-artifact, and gitlink follow-up.
- Carry forward the provisional Windows command paired with the final compatible
  leaf SHA:
  `powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::process::tests::windows_tree_timeout_reaps_child_and_drains_pipes -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::process::tests::windows_failed_terminator_reaps_direct_child_and_reports_incomplete -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::dashboard_transport::tests:: -- --nocapture"`.
  This is not a local pass; a later Windows failure reopens the corresponding
  executor or dashboard finding.
- No unresolved implementation blocker exists at planning time. Missing cached
  tooling, required unsafe, or unowned worktree/remote state blocks rather than
  authorizing acquisition, bypass, or overwrite.
