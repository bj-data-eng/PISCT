# P06-C02 Cancellation-Owned Process Execution

## Header

- Cycle ID: P06-C02
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `8f946960567980274325e70fa740b52fa97804d3`
- Reviewed specification:
  `plans/specs/p06-failure-ownership-remediation.md`
- Specification revision: commit
  `a826336f6d7b85ab06eb50cfca51128c0e8aab69`, normalized SHA-256
  `059494abdf5b3202aa9cc3fe70f09e223c37fef8fd53831f153b479b088023f8`
- Specification sections: P06-S01, P06-S02, P06-S03 process row, P06-S04.1,
  P06-S05, process decomposition in P06-S12, process rows in P06-S13,
  process and Windows evidence in P06-S14 and P06-S15, P06-S16, P06-S17.
- Reviewed sequence:
  `plans/sequences/p06-failure-ownership-remediation.md`
- Sequence revision: commit
  `a204d84f4dc8e97106cad4ddafbc16241d44868f`, normalized SHA-256
  `b6d3f2880f287c251e5a547972e05e512246cde8d58655c606624eeb6195473c`
- Sequence entry: P06-C02, Cancellation-owned process execution.
- Bounded outcome: a private cancellation-neutral supervisor owns the child tree,
  terminator, reap, output drains, and terminal disposition independently of the
  awaiting caller; process responsibilities use the reviewed directory-backed
  module boundaries and supply typed cleanup dispositions to C03.

## Boundary

### Current evidence

- `coordination::process::execute_with_policy` directly owns the
  `tokio::process::Child` and stdout/stderr reader `JoinHandle`s in the future
  awaited by each caller.
- Dropping that future invokes `kill_on_drop(true)` only for the direct child and
  detaches both reader tasks. Process-group termination, child/terminator reap,
  and bounded drain closure occur only on normal wait and timeout branches.
- Shared-runtime peer shutdown can abort a request task that is awaiting process
  execution, so the defect is reachable through the production service boundary.
- The 1,015-line `src/coordination/process.rs` also mixes the request/outcome
  model, execution state machine, platform commands, stream capture, and tests.
- Production consumers are generated Git, Git publication, and verification.
  Verification already treats incomplete timeout cleanup as a failed gate and
  stops later checks; Git's fail-closed recovery policy belongs to P06-C03.

### Resolved decisions, constraints, and non-goals

- `execute` spawns one private supervisor and awaits it through a
  cancellation-neutral completion boundary. Dropping the receiver cannot abort
  the supervisor or obtain an abort handle.
- The supervisor owns the child, process-group identity, terminator, direct-child
  reap, stdout/stderr drains, and final `ProcessOutcome` through one terminal
  disposition.
- Normal cleanup joins both drains. Cleanup exhaustion aborts and then joins both
  drains before reporting their state. `Drop` aborts residual handles only as a
  backstop.
- Unexpected supervisor termination maps to a closed, typed executor-owner-loss
  state with unproven cleanup. Verification records it as incomplete and stops
  dependent checks.
- Generated Git and publication remain behaviorally unchanged in this cycle
  except for exhaustive handling of the new private typed state. P06-C03 owns
  fail-closed mutation admission, durable ambiguity, and recovery changes.
- Runtime-record and leader ownership changes remain in P06-C04.
- Tests synchronize on channels, fixture output/state, task completion, or fresh
  bounded process queries. Arbitrary sleeps, source parsing, and task/inventory
  assertions are not evidence.
- No production-visible test hook or process API is added. Test-only policy
  variants remain typed and traverse the same ownership boundary.
- Preserve user-owned `tmp/`; do not inspect, edit, stage, or publish it.
- Use only already-present locked/offline tooling. Owned Rust remains free of
  `unsafe`.

## Impacts

- Public API: internal-only; no `src/lib.rs` reexport or semver change.
- Dependencies/features: unchanged.
- Generated artifacts/snapshots: unchanged.
- Documentation/examples: unchanged in this cycle; Windows runtime-authority
  documentation remains P06-C04 work.
- MSRV: unchanged at Rust 1.97.
- Schema/migrations: unchanged.
- Root follow-up/API artifacts: none.
- Unsafe: prohibited in production, tests, fixtures, and generated Rust.

## Tasks

### P06-C02-T01. Separate process responsibilities without behavior drift

- Files/area: replace `src/coordination/process.rs` with
  `src/coordination/process/mod.rs`, `execution.rs`, `stream_capture.rs`,
  `platform.rs`, and `tests.rs`; minimum unchanged module wiring in
  `src/coordination/mod.rs`.
- Intended behavior/outcome: establish the P06-S12 directory-backed private
  boundary while preserving the current request, output, timeout-cleanup,
  platform-command, failed-terminator, and caller behavior byte-for-byte.
- RED/characterization evidence: this is a behavior-preserving extraction, so no
  artificial structural RED is authored. Before the move, record the focused
  process suite and affected verification tests as green characterization; after
  the move, the identical behavior commands must remain green and no test may
  assert source layout.
- Acceptance criteria:
  - `process/mod.rs` owns the crate-private request, output, cleanup disposition,
    outcome, `execute`, and test-only failed-terminator front doors;
  - `execution.rs` owns child execution, timeout, termination, and reap flow;
  - `stream_capture.rs` owns bounded capture and drain-task lifecycle;
  - `platform.rs` owns Unix and Windows process-group setup and terminator command
    construction;
  - `tests.rs` owns focused process behavior and platform-gated fixtures;
  - generated Git, publication, and verification imports and ordinary outcomes
    are unchanged;
  - no compatibility shim, duplicate implementation, dead monolith, broad lint
    suppression, public API, dependency, or unsafe construct is introduced.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::process::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::wall_deadline_is_classified_as_timed_out -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::advisory_incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::descendant_held_pipe_finishes_within_cleanup_watchdog -- --exact --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: none inside C02.
- Intended commit: `refactor(process): separate execution ownership modules`

### P06-C02-T02. Keep child-tree and drain cleanup owned after caller cancellation

- Files/area: `src/coordination/process/mod.rs`, `execution.rs`,
  `stream_capture.rs`, `platform.rs`, and `tests.rs`; exhaustive private caller
  matches only where required to keep the intermediate commit compiling.
- Intended behavior/outcome: make `execute` cancellation neutral by transferring
  all live process and drain resources to a private supervisor before awaiting
  completion. A cancelled caller loses only its receiver; cleanup continues to a
  typed terminal disposition.
- RED evidence:
  - add
    `coordination::process::tests::caller_cancellation_keeps_supervisor_until_child_tree_and_drains_are_clean`;
    after the fixture reports both the direct child and descendant, cancelling
    the awaiting task leaves the current descendant or detached drain alive;
  - add
    `coordination::process::tests::terminal_cleanup_owns_every_drain_task`; the
    current dropped reader handles detach while a synchronized test-only pending
    drain remains live, so the awaiting caller can finish without terminal drain
    ownership.
- Acceptance criteria:
  - the supervisor, not the awaiting caller, owns the child, group identity,
    terminator, child reap, drains, and final outcome after successful spawn;
  - caller cancellation cannot abort or detach the supervisor;
  - normal, nonzero, spawn failure, wait failure, output bounds, timeout, failed
    terminator, and hung terminator outcomes retain their current semantics;
  - timeout cleanup remains bounded and reports complete only after successful
    group termination, direct-child/terminator reap, and both drains finish;
  - incomplete drain cleanup aborts and joins both reader tasks before return,
    and `DrainTasks::drop` aborts any residual owned handles as a backstop;
  - a private `cfg(test)` drain-lifecycle probe travels in `ExecutionPolicy` and
    is consumed by the production `DrainTasks` ownership path: each reader first
    announces readiness over a channel, then waits on a test-controlled gate;
    task-local drop guards announce exit and the owner announces each completed
    `JoinHandle` await;
  - the pending-drain test waits for both readiness announcements, leaves the
    gates closed, and awaits the typed process outcome under a bounded diagnostic
    deadline; before accepting that outcome it observes two reader exits and two
    completed joins, proving abort-and-join rather than detached abort;
  - Unix evidence waits for observable direct-child and descendant readiness,
    cancels the awaiting task, and uses fresh bounded process queries to prove
    neither remains live;
  - the `cfg(windows)` equivalent exercises the existing `taskkill.exe /PID ...
    /T /F` tree path and is recorded only as a Windows handoff command, not a
    local Windows pass claim;
  - no production test hook, arbitrary timing oracle, dependency, unsafe code,
    or public surface is added.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::process::tests::caller_cancellation_keeps_supervisor_until_child_tree_and_drains_are_clean -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::process::tests::terminal_cleanup_owns_every_drain_task -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::process::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::descendant_held_pipe_finishes_within_cleanup_watchdog -- --exact --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C02-T01.
- Intended commit: `fix(process): supervise cancellation through cleanup`

### P06-C02-T03. Preserve executor owner loss across every direct caller

- Files/area: `src/coordination/process/mod.rs`, `execution.rs`, `tests.rs`,
  `src/coordination/verification.rs` and its focused test module,
  `src/coordination/git_operation.rs`, `src/coordination/git_publication.rs`, and
  private focused mapping tests in those two direct caller modules.
- Intended behavior/outcome: close the supervisor completion channel into a
  distinct private executor-owner-loss outcome with unproven cleanup;
  verification records incomplete cleanup, fails the required gate, and omits
  later dependent checks. C03 receives a closed typed state rather than prose.
- RED evidence:
  - add `coordination::process::tests::executor_owner_loss_is_unproven_cleanup`;
    the current direct-owner implementation has no owner-completion boundary or
    distinct owner-loss outcome;
  - add
    `coordination::verification::tests::owner_loss_stops_required_suffix_and_fails_gate`;
    the current verification execution seam cannot inject or classify owner loss
    and therefore cannot prove the required suffix is stopped.
- Acceptance criteria:
  - a completion-channel close maps only to typed owner loss with unproven
    cleanup and never to spawn, wait, nonzero, or ordinary timeout failure;
  - verification persists incomplete cleanup evidence, fails the required gate,
    and marks the unexecuted required suffix omitted for that outcome;
  - the test-only owner-loss policy uses the same `execute` ownership boundary and
    adds no production-visible hook;
  - generated Git maps owner loss to its existing `GitFailed` boundary with a
    fixed bounded diagnostic and does not alter candidate restoration, durable
    state, retry, or repository admission in C02;
  - publication maps owner loss to the existing timeout-class execution failure
    with a fixed bounded diagnostic, preserving `known_no_mutation = false`, and
    does not alter attestation, retry, or repository admission in C02;
  - private direct mapping tests construct the typed owner-loss outcome and prove
    those exact interim classifications, while the existing generated-operation
    and publication suites prove ordinary recovery/admission behavior remains
    unchanged; C03 replaces these temporary classifications with its reviewed
    fail-closed ambiguity model rather than parsing their diagnostics;
  - existing complete/incomplete timeout verification evidence and corrected
    bundle replay remain green;
  - no string parsing reconstructs cleanup disposition and no public API,
    serialization, schema, dependency, or unsafe code changes.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::process::tests::executor_owner_loss_is_unproven_cleanup -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::owner_loss_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests::advisory_incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_operation::tests::executor_owner_loss_uses_bounded_c02_failure_mapping -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication::tests::executor_owner_loss_preserves_unknown_external_outcome -- --exact --nocapture`
  - `cargo test --offline --locked --lib coordination::process::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::verification::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_generated_operation_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::git_publication_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P06-C02-T02.
- Intended commit: `fix(verification): retain executor owner loss evidence`

## Completion

### Observable cycle acceptance

- Cancelling an awaiting process caller cannot bypass process-group termination,
  direct-child/terminator reap, or owned drain cleanup.
- The private supervisor reaches one typed terminal disposition independently of
  its receiver; unexpected owner loss remains distinct and unproven.
- Verification stops dependent checks and records incomplete cleanup for owner
  loss as it already does for other incomplete cleanup.
- The process implementation is split into the reviewed front-door, execution,
  stream-capture, platform, and focused-test modules without behavior duplication.
- Existing Git recovery remains unchanged pending C03, while its process input is
  typed for the fail-closed work.
- No public API, dependency, schema, feature, generated artifact, root artifact,
  arbitrary timing oracle, or unsafe code change exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::process::tests -- --nocapture
cargo test --offline --locked --lib coordination::verification::tests -- --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo clippy --offline --locked --all-targets -- -A warnings -W clippy::pedantic -W clippy::nursery
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
git fsck --no-dangling
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
```

The configured `generated-plans` verification provider also applies at its
declared publication stage; it supplies repository-check evidence only and has no
planning authority for P06.

Final evidence also includes an explicit owned-Rust manifest and unsafe scan,
exact cycle-range diff and tracked-file inspection excluding `tmp/`, and clean
task and holistic reviews under the installed Surgeist profiles.

### Handoff

Publish the reviewed C02 candidate from `main`, read back the authority remote,
and provide its verified SHA plus the typed complete, incomplete, and owner-loss
process dispositions as P06-C03's entry state. Provide the focused process-module
command to the Windows machine and do not claim Windows behavior locally.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  already-installed equivalent supplies the evidence.
- Unowned repository state overlaps an owned C02 path and cannot be isolated
  safely.
