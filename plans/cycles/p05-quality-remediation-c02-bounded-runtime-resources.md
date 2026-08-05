# P05/C02 Bounded Runtime Resources

## 1. Header

- Cycle ID: `P05/C02`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `a6b40e782cb4ccf8994f29a0af21618d9d9f843a`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `713801100d40a47167e1e0b1e76f2f25dc6e0e50b538a73ab9e427621714589b`
- Specification sections: QR-4, QR-5, QR-6, QR-11, QR-13.1, QR-13.4, QR-13.5,
  and QR-13.9
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `1fd0f09ee3f94bd6e4bdbd8339a0a5c733bc8f7e62e3fd9c01deffed94cbb84d`
- Sequence entry: `P05/C02 Bounded Runtime Resources`
- Bounded outcome: Git children have finite deadlines and bounded output without
  retaining database write serialization; dashboard transport enforces all
  specified admission, read, write, header, and cleanup limits.

## 2. Boundary

### 2.1 Included current evidence

- `src/coordination/verification.rs` stops draining after `limit + 1`, kills only
  the direct child, and can block when a descendant retains an output pipe.
- `git_operation.rs` and `git_publication.rs` use unbounded `Command::output` for
  Git work while advancement can retain the writer or an open transaction.
- Generated-operation `prepared` and publication `attestation_consuming` plus
  `external_before` records are durable before their external effects.
- Some current paths acquire the coordination writer before awaiting a
  repository mutation guard. A three-phase external operation that retains the
  repository guard while reacquiring the writer would deadlock unless the order
  is made uniform.
- `dashboard.rs` spawns untracked connections, resets its timeout for each read,
  can admit a delimiter beyond 16 KiB, and has no write deadline or task owner.
- The request body limit is 64 KiB and JSON response limit is 1 MiB. C02 preserves
  those limits and their product behavior; C03 owns pre-materialization snapshot
  and serialization resource work.
- C01 left interruption catalogs and `focused_test_id` test linkage, raw
  repository-plan Markdown reads, and one tracked plan-path bootstrap fixture.
  They violate QR-4.7 and the user's absolute prohibitions.

### 2.2 Constraints and resolved decisions

- One private `coordination::process` module owns child execution. Git uses typed
  30/120/300-second inspection/local/remote deadlines, 64 KiB per stream, a
  one-second terminator budget, and a five-second absolute cleanup budget.
- The Tokio executor uses safe `process_group` plus fixed `kill` on Unix and safe
  `creation_flags` plus private `CREATE_NEW_PROCESS_GROUP` and fixed
  `taskkill.exe /T /F` on Windows. Callers cannot choose a terminator.
- A timeout outcome distinguishes complete from incomplete cleanup. The outer
  cleanup deadline includes terminator launch/wait, direct-child kill and reap,
  and output-task drain or abort; no descendant-held pipe can extend it.
- Existing durable generated-operation and publication records are the phase-one
  attempt markers. C02 adds no event, state, schema family, protocol field, or
  migration. Exact retries preserve the current persisted-state semantics.
- Every affected mutation path acquires the repository guard before the global
  writer. The writer and database transaction are scoped to durable phase one and
  result-recording phase three; only the repository guard spans external phase
  two. No path may await a repository guard while retaining the writer.
- Dashboard admission uses one 32-permit semaphore acquired without waiting
  before connection-task creation. The accept loop owns and shuts down all
  accepted tasks. A permit is held through complete request/response cleanup and
  released by normal completion, parse error, timeout, write failure,
  cancellation, or task drop.
- C02 extracts listener, connection, request parsing, and response writing into a
  private `dashboard_transport` module. `dashboard` retains product routes and
  handlers behind one narrow private callback; route behavior remains unchanged.
- One request deadline begins at accept and covers the terminating header
  delimiter plus the declared body. One separate write deadline covers response
  headers, body, and socket shutdown. Overload and request failures remain small,
  bounded responses when the socket can accept them, followed by closure.
- Focused fixtures remain crate-private or test-private, use unique roots and
  loopback port zero, subscribe before stimulus, and use bounded diagnostic
  deadlines. Tests do not parse source, plans, TSVs, test inventories, or
  catalog receipts and do not assert workflow completion.
- Windows executor behavior follows the authorized provisional rule: the current
  non-Windows host does not claim a pass; the final handoff pairs the exact
  owning-platform command with the published commit, and a later failure reopens
  the finding.
- Existing user-owned untracked `tmp/` remains untouched.

### 2.3 Non-goals

- No dashboard projection transaction, query, collection, field-byte, or
  serialization redesign from P05/C03.
- No public Rust front-door or error-source work from P05/C04 and no broad
  lifecycle or MCP module decomposition from P05/C05.
- No new product route, MCP operation, protocol field, persistence state, schema
  migration, dependency package, general task runner, CI workflow, or test-only
  public API.
- No compatibility work for earlier plans, internal module layout, or the current
  broad public Rust surface.

## 3. Impacts

- Public API: unchanged; the process executor and all bounds are private.
- Dependencies/features: add only `process` to the existing Tokio feature list;
  no dependency package, version, crate feature, or other dependency feature
  changes.
- Persisted state/protocol: unchanged; existing durable operation records remain
  authoritative attempt markers.
- Generated artifacts: none.
- Docs/examples: unchanged.
- MSRV: unchanged at Rust 1.97.
- Root follow-up: none for this cycle.
- Unsafe: all repository-owned Rust remains free of `unsafe`.

## 4. Tasks

### P05/C02/T01 Remove Remaining Catalog-Linked Test Proxies

- Files/area: test-only catalogs and consumers in `transaction_boundary.rs`,
  `interruption_tests.rs`, `transaction_boundary_tests.rs`, and `tests.rs`; raw
  repository-plan reads in `git_tests.rs` and `bootstrap_tests.rs`; orphaned
  proxy-only test helpers.
- Intended outcome: delete `focused_test_id`, interruption inventory rows, and
  tests whose oracle is catalog completeness or metadata. Retain direct named
  behavioral tests of rollback, committed retry, replay, and external recovery;
  replace plan-path fixtures with synthetic non-repository inputs where product
  behavior needs evidence, and remove raw Markdown assertions where Git tree,
  status, commit, or restoration evidence proves the outcome.
- RED evidence: record the current catalog-linked symbols and focused test names
  as the failing before-state predicate. No product RED is created for proxy-only
  deletion.
- Acceptance criteria:
  - no test iterates an interruption or focused-test inventory;
  - direct interruption tests stimulate real owning operations and assert state,
    retry, replay, cleanup, or externally visible recovery rather than metadata;
  - no test opens tracked repository plans or asserts raw generated Markdown;
  - catalog/proxy-only helpers and imports are absent; and
  - the retained library suite passes without reducing direct behavior coverage
    needed by later C02 tasks.
- Commands:
  - `sh -c 'rg -n "interruption_catalog|focused_test_id|InterruptionCatalogRow|every_catalog_row_invokes_its_real_owning_operation|catalog_classification_lookup_is_unique|each_point_owns_atomic_and_replay_predicates" src tests; test "$?" -eq 1'`
  - `sh -c 'rg -n -U --pcre2 "(?:read_to_string|read|include_str!|include_bytes!)\\([\\s\\S]{0,240}?plans/" src tests; test "$?" -eq 1'`
  - `cargo test --offline --locked --lib`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
- Dependencies: none.
- Intended commit: `test(evidence): remove interruption catalog proxies`

### P05/C02/T02 Execute Child Processes Within Absolute Resource Bounds

- Files/area: new private `src/coordination/process.rs`, private module wiring in
  `src/coordination/mod.rs`, `Cargo.toml`, and focused executor tests/fixtures.
- Intended behavior: one Tokio executor returns typed outcomes for success,
  non-zero exit, spawn failure, wait failure, timeout with complete or incomplete
  cleanup, and independent stdout/stderr truncation. Process-tree termination,
  direct-child reap, and pipe cleanup finish within the single absolute cleanup
  budget on every supported platform.
- RED evidence: add focused child and descendant fixtures; prove the current
  runner cannot bound descendant-held pipes, independent stream capture, failed
  termination, and a non-completing terminator before implementing the executor.
- Acceptance criteria:
  - input owns executable, arguments, working directory, wall deadline,
    independent stream limits, and diagnostic label;
  - output tasks keep only their configured bytes while draining excess data;
  - the fixed terminator cannot exceed one second or be selected by callers;
  - outer cleanup never exceeds five seconds and reports incomplete cleanup when
    terminator, reap, or drain completion fails;
  - Unix tests exercise a real process group, while Windows-specific tests define
    the real new-group and `taskkill.exe /T /F` behavior without a local-pass
    claim; and
  - only Tokio's existing `process` feature is added and all code remains safe.
- Commands:
  - `cargo test --offline --locked coordination::process::tests::deadline_kills_and_reaps_owned_child -- --exact --nocapture`
  - `cargo test --offline --locked coordination::process::tests::descendant_held_pipes_finish_cleanup_within_deadline -- --exact --nocapture`
  - `cargo test --offline --locked coordination::process::tests::stdout_and_stderr_limits_are_independent -- --exact --nocapture`
  - `cargo test --offline --locked coordination::process::tests::failed_terminator_reports_incomplete_cleanup_within_deadline -- --exact --nocapture`
  - `cargo test --offline --locked coordination::process::tests::hung_terminator_reports_incomplete_cleanup_within_deadline -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C02/T01.
- Intended commit: `fix(process): bound child execution and cleanup`

### P05/C02/T03 Preserve Verification Results Through The Shared Executor

- Files/area: `src/coordination/verification.rs` and its focused tests.
- Intended behavior: every process-backed verification provider uses the shared
  executor while preserving accepted-executable validation, invocation evidence,
  check-result classes, caller-configured deadline/output limits, and bounded
  diagnostics.
- RED evidence: characterize current passed, non-zero, invalid-directory, spawn,
  timeout, and truncation results; add the descendant-pipe case that the blocking
  runner cannot finish within its cleanup bound.
- Acceptance criteria:
  - the blocking runner, reader threads, polling sleep, and direct-child-only kill
    path are removed;
  - stdout and stderr truncation are independent internally and map to the
    existing combined result flag without unbounded display conversion;
  - timeout remains `TimedOut`; invalid working directory, rejected executable,
    spawn failure, success, and non-zero exit retain their existing classes; and
  - accepted repository executables still run from immutable accepted bytes and
    reject worktree drift or symlinks before spawn.
- Commands:
  - `cargo test --offline --locked coordination::verification::tests -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C02/T02.
- Intended commit: `refactor(verification): use bounded process execution`

### P05/C02/T04 Release The Writer During Generated Git Execution

- Files/area: `src/coordination/git_operation.rs`, repository-guard acquisition shared with `src/coordination/git_store.rs` when required, and a new private
  `src/coordination/git_generated_operation_tests.rs` split from `git_tests.rs`.
- Intended behavior: generated Git inspection and mutation use the shared
  executor and the durable `prepared` operation as the attempt marker. Phase one
  commits intent, phase two retains only the repository guard while Git runs,
  and phase three reacquires the writer to reconcile and record exactly once.
- RED evidence: use a bounded blocking Git hook/fixture to show an unrelated
  coordination writer cannot currently complete; add bounded non-zero diagnostic
  and post-effect/pre-record recovery cases before changing lock lifetimes.
- Acceptance criteria:
  - no generated-operation Git subprocess uses `Command::output`;
  - existing and new generated-operation evidence resides only in its dedicated private test module rather than the mixed Git test module;
  - no writer or database transaction remains live across external Git work;
  - no path awaits a repository guard while holding the writer;
  - an unrelated writer completes while generated Git is deliberately blocked;
  - timeout and non-zero Git errors contain only bounded stdout/stderr context;
    and
  - interruption before execution and after the commit but before recording
    reconciles without a duplicate commit or partial index/worktree residue.
- Commands:
  - `cargo test --offline --locked coordination::git_generated_operation_tests::blocked_generated_git_allows_unrelated_writer -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests::generated_git_failure_preserves_bounded_diagnostics -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests::generated_plan_operation_reconciles_prepared_and_recorded_boundaries -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests::generated_plan_operation_recovers_commit_before_journal_without_duplication -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C02/T02.
- Intended commit: `fix(git): release the writer during generated operations`

### P05/C02/T05 Bound And Reconcile Publication Git Execution

- Files/area: `src/coordination/git_publication.rs`, shared guard acquisition when required, and a new private `src/coordination/git_publication_tests.rs` split
  from `git_tests.rs`.
- Intended behavior: publication inspection, remote observation, push, and fsck
  use the shared executor and preserve the durable consuming/external-before
  protocol while the global writer is absent from external phase two.
- RED evidence: block a local publication remote or hook and prove the unrelated
  writer is currently serialized; add timeout/truncation and post-push/pre-record
  recovery cases before changing execution.
- Acceptance criteria:
  - push, fsck, cat-file, and remote observation use typed inspection, local, or
    remote bounds and no `Command::output`;
  - existing and new publication evidence resides only in its dedicated private test module rather than the mixed Git test module;
  - the repository guard is retained across the external effect while writer and
    transaction scopes are limited to phases one and three;
  - rejected, timed-out, or truncated Git results retain bounded semantic
    diagnostics and the existing retryable/no-mutation distinction;
  - unrelated coordination writes complete during blocked publication; and
  - consuming, external-applied, rejected-push, and already-applied recovery
    remain idempotent without duplicate remote mutation.
- Commands:
  - `cargo test --offline --locked coordination::git_publication_tests::blocked_publication_allows_unrelated_writer -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_publication_tests::publication_failure_preserves_bounded_diagnostics -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_publication_tests::publication_reconciles_every_durable_external_boundary_idempotently -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_publication_tests::rejected_non_force_push_enters_explicit_retryable_state -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C02/T02 and P05/C02/T04.
- Intended commit: `fix(publication): bound Git execution outside the writer`

### P05/C02/T06 Isolate And Bound Dashboard Connection Ownership

- Files/area: route-only `dashboard.rs`, new private `dashboard_transport.rs`,
  module/runtime wiring, and focused real-socket tests.
- Intended behavior: transport is isolated from product routing; at most 32
  loopback workers exist, the 33rd receives bounded `503 Service Unavailable`
  when writable and closes without a waiting worker, and shutdown drains all
  accepted tasks.
- RED evidence: hold 32 partial real requests, show a 33rd worker is currently
  admitted, and show dropping the server leaves detached connection work.
- Acceptance criteria:
  - admission obtains an owned permit before spawning and never queues for one;
  - overload response and closure use the response-write budget;
  - routing remains in `dashboard`, while listener, connection, parse, write, and
    shutdown ownership reside only in `dashboard_transport`;
  - accepted tasks have one supervisor/shutdown owner and cannot outlive server
    cleanup;
  - permits release after success, parse error, cancellation, and shutdown; and
  - tests use real loopback sockets with readiness events rather than arbitrary
    sleeps or a fake handler.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_transport::tests::saturation_returns_bounded_overload_without_spawning -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_transport::tests::shutdown_closes_workers_and_releases_capacity -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `refactor(dashboard): isolate bounded transport ownership`

### P05/C02/T07 Enforce One Absolute Dashboard Request Deadline

- Files/area: header/body reading and real-socket tests in the private
  `src/coordination/dashboard_transport.rs`.
- Intended behavior: one two-second deadline begins at accept and covers all
  header and declared-body bytes. The inclusive header delimiter ends at or
  before 16 KiB, and body admission remains exact at 64 KiB.
- RED evidence: show that a delimiter ending at 16 KiB plus one and trickled
  header/body input are accepted or extended by the current resetting reads.
- Acceptance criteria:
  - each read is capped by both the remaining time and remaining byte allowance;
  - a delimiter ending at byte 16,384 reaches normal routing and byte 16,385
    returns bounded `431`;
  - a complete 64 KiB body reaches normal route handling and 64 KiB plus one
    returns bounded `413`;
  - header and body trickle cannot reset the accept-time deadline; and
  - request timeout closes the connection, releases its permit, and allows a
    subsequent healthy request.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_transport::tests::header_limit_accepts_exact_boundary_and_rejects_next_byte -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_transport::tests::header_and_body_trickle_share_one_request_deadline -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_transport::tests::body_limit_accepts_exact_boundary_and_rejects_next_byte -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C02/T06.
- Intended commit: `fix(dashboard): enforce absolute request limits`

### P05/C02/T08 Bound Dashboard Response Writes And Reuse Capacity

- Files/area: response/error writing, connection completion, and real-socket tests
  in private `src/coordination/dashboard_transport.rs`.
- Intended behavior: one separate two-second absolute deadline covers response
  headers, body, and shutdown. A non-reading peer cannot retain a worker or
  permit, and all transport failure paths leave capacity reusable.
- RED evidence: use safe Tokio `TcpSocket` configuration to set and read back a
  4 KiB listener send buffer and client receive buffer, then issue a real 1 MiB
  response after an explicit writer-start notification to a client that does not
  read; show the current write exceeds its deadline and retains its slot.
- Acceptance criteria:
  - success, request failures, and overload writes use the same absolute write
    budget and bounded error bodies;
  - stalled response consumption reaches the deadline, closes the socket, and
    releases its permit without waiting on peer progress;
  - the stalled-write fixture runs on Unix and Windows loopback, verifies both
    effective socket buffers remain below the response size, and exercises the
    real parser, worker, writer, timer, and permit rather than a mock writer;
  - capacity is reusable after success, parse failure, request timeout, write
    timeout, and shutdown;
  - the existing 1 MiB JSON response behavior remains exact; and
  - any large response fixture is test-private but exercises the real parser,
    connection worker, writer, and permit lifetime rather than a product route or
    fake transport.
- Commands:
  - `cargo test --offline --locked coordination::dashboard_transport::tests::stalled_response_write_times_out_and_releases_capacity -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_transport::tests::successful_response_releases_capacity -- --exact --nocapture`
  - `cargo test --offline --locked coordination::dashboard_transport::tests::parse_failure_releases_capacity -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
- Dependencies: P05/C02/T06 and P05/C02/T07.
- Intended commit: `fix(dashboard): bound response writes and release capacity`

## 5. Completion

### 5.1 Cycle acceptance

- All eight task outcomes and focused RED/GREEN evidence are task-clean.
- All affected production children use one private executor with finite execution,
  terminator, reap, drain, and output bounds; no Git child retains the global
  writer or a transaction.
- Generated and publication external operations retain repository serialization
  and reconcile every durable boundary without duplicate external mutation.
- Dashboard admission is capped at 32, request and write deadlines are absolute,
  header/body edges are exact, overload/error responses are bounded, and every
  completion or failure path releases capacity and shuts down owned work.
- No catalog/test-inventory proxy remains, no production-visible test surface is
  added, and no P05/C03-or-later work is included.
- Task and holistic review follow the canonical installed `surgeist-agent` review protocol; landing and publication follow its publication gate.
- Unix process-group behavior passes locally. Windows executor and dashboard transport behavior are implemented and reviewed, recorded as provisional rather
  than passed, and a later owning-platform failure reopens the affected finding.

### 5.2 Final commands

- `cargo fmt --check`
- `cargo test --offline --locked --all-targets`
- `checks/conformance-comprehensive`
- `checks/conformance-stress`
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- `RUSTFLAGS='-Funsafe-code' cargo check --offline --locked --all-targets`
- `sh -c 'pattern='\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'`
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

Publish P05/C02 and hand the bounded process and dashboard transport substrate to
P05/C03. The handoff records the final leaf commit, the locally executed Unix
process behavior, and this exact provisional Windows executor and dashboard
transport command:

`powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::process::tests::windows_tree_timeout_reaps_child_and_drains_pipes -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::process::tests::windows_failed_terminator_reaps_direct_child_and_reports_incomplete -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::dashboard_transport::tests:: -- --nocapture"`

The Windows command is later run from the handed-off commit; a process-test failure
reopens the Windows executor finding and a dashboard-transport failure reopens the
corresponding dashboard finding. Missing already-installed offline Rust, Node,
Git, or plugin-validation tooling is a blocker; software is not acquired. No
other unresolved blocker is known.
