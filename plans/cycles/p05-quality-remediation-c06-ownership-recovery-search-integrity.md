# P05/C06 Ownership Recovery And Search Integrity

## 1. Header

- Cycle ID: `P05/C06`
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `646278ebc30c4ec40448589bf285828cf2ee249b`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `3e3436122a15d792e98d845fcdba736cf1fef26a2074ed48d990b424298499dd`
- Specification sections: QR-1, QR-2, QR-3.6, QR-4, QR-8.4, QR-11,
  QR-12 decisions 7 through 11, and QR-14 through QR-20
- Reviewed sequence: `plans/sequences/p05-quality-remediation.md`
- Sequence revision:
  `816da7ea7c07b20b088bc8b3881a5a6a98788bcb03feacfd9504f9615543329c`
- Sequence entry: `P05/C06 Ownership Recovery And Search Integrity`
- Bounded outcome: runtime lease and authenticated-session ownership are
  non-destructive and ordered, generated Git commit ambiguity is recoverable,
  check execution is repository-confined and cleanup-aware, and document search
  is literal, byte-bounded, and canonically ordered before pagination.

## 2. Boundary

### 2.1 Current evidence

- `shared_runtime.rs` opens the lease through a following path and calls
  `set_len(0)` after only target metadata validation. Its admission loop detaches
  authenticated peer tasks, while leader shutdown aborts only the accept task.
- `git_operation.rs::apply_and_commit` restores the prior tree on every commit
  command error. A post-commit hook can update `HEAD` before the command reports
  failure, so restoration removes the persisted candidate required by retry.
- `RepositoryRelativePath` rejects root, parent, and current components but not a
  Windows prefix. `WorkingDirectory::resolve` joins without a second confinement
  check.
- `verification.rs` discards `CleanupReport` and `TimeoutCleanup` state while
  mapping executor outcomes, then executes every later selected check.
- `search.rs` binds unescaped user text to `LIKE`, applies a lexical SQL order and
  caller limit, and only afterwards sorts the truncated rows by typed numeric
  path order.
- C05 is published at the cycle base. The specification and sequence amendments
  between the base and this plan are planning-only C06 range content.

### 2.2 Constraints and resolved decisions

- No product operation, dashboard capability, public Rust front-door item,
  dependency, feature, migration, CI, generator, task runner, or compatibility
  shim is added.
- The intentional ten-item C04 public Rust front door and opaque agent-readable,
  source-preserving open errors remain unchanged.
- Lease checks protect pre-existing and stably observable aliases. Unix validates
  owner-mode bits; Windows relies on the reviewed user-confined runtime-directory
  ACL precondition. Hostile same-user namespace races after a final check remain
  outside the explicit threat boundary.
- Runtime shutdown owns admission and peers under one five-second absolute
  deadline; the record and lease cannot drop before peer-task completion, and an
  unconfirmed cancellation retains ownership fail-closed for process lifetime.
- Generated commit errors branch on observed `HEAD` before tree restoration.
  Exact candidate effects continue durably; unchanged `HEAD` restores; an
  unexpected changed `HEAD` is non-destructive and fail-closed.
- Verification adds only the corrective cleanup and omitted-check evidence
  contract. Legacy bundles keep legacy digest framing; corrected evidence uses
  domain-separated v2 framing and deterministic replay.
- Search uses backslash escaping, ASCII-only case folding, non-ASCII exactness,
  and two-stage count/identity-byte/payload-byte preflight before materializing
  at most the canonical caller limit plus one.
- Existing user-owned untracked `tmp/` remains untouched.

### 2.3 Non-goals

- No authentication, authorization, hostile same-user filesystem defense,
  Unicode case-folding feature, search pagination capability, schema migration,
  Git hook policy, or new verification provider.
- No redesign of process termination, Git attribution, lifecycle gates, search
  result shape beyond the specified corrective fields, dashboard transport, or
  previously completed module boundaries.
- No source-layout, test-inventory, plan, TSV, raw-source, planning-ID, or
  workflow-completion test.
- No root facade, API artifact, gitlink, or Windows pass claim.

## 3. Impacts

- Public Rust API: unchanged; retain exactly `CoordinationRuntime`,
  `CoordinationRuntimeConfig`, `CoordinationRuntimeOpenError`,
  `DEFAULT_DASHBOARD_ADDRESS`, `default_database_path`, `CoordinationService`,
  `CoordinationServiceOpenError`, `ToolName`, `ToolNameParseError`, and
  `ToolHelpView`.
- MCP/persisted evidence: `CheckResult` gains closed cleanup state and
  `VerificationBundle` gains ordered omitted-check evidence. Default-empty legacy
  serialization and digest framing remain accepted; corrected bundles use the
  specified v2 framing.
- Dependencies/features/MSRV: unchanged; Rust 1.97; no acquisition.
- Generated artifacts: none.
- Docs/examples: strict rustdoc remains green; private comments only as needed to
  state ownership or threat boundaries.
- Follow-up: publish C06 and hand its immutable SHA, verification evidence, and
  both provisional Windows command/reopening contracts to P05/C07. Root/API
  follow-up remains deferred until C07 publishes the final leaf candidate.
- Unsafe: no owned Rust may contain `unsafe` or an unsafe-enabling allowance.

## 4. Tasks

### P05/C06/T01 Reject Unsafe Lease Objects Before Mutation

- Files/area: `src/coordination/shared_runtime.rs`; its focused tests.
- Intended behavior: lease creation is exclusive; existing paths are opened
  without truncation and pass platform path/descriptor identity, regular-file,
  link-count, content, permission where applicable, and lock checks before claim
  or record publication.
- RED evidence: add real filesystem regressions in which a pre-existing symbolic
  link, hard link, invalid-content file, and injected stable replacement retain
  exact target bytes and publish no record; demonstrate the current symlink or
  hard-link case fails by changing the target.
- Acceptance criteria:
  - no path is truncated before every applicable check and lock succeeds;
  - ordinary and database-family recovery acquisition share one checked owner;
  - invalid, oversized, linked, replaced, or Unix non-owner-mode lease state is
    rejected without database, target, lease, or record mutation;
  - descriptor/path identity and single-link checks repeat before claim and
    publication; and
  - Windows code uses only safe standard metadata plus existing `winapi-util` and
    retains the reviewed ACL precondition.
- Commands:
  - `cargo test --offline --locked coordination::shared_runtime::tests::preexisting_lease_aliases_preserve_target_bytes -- --exact --nocapture`
  - `cargo test --offline --locked coordination::shared_runtime::tests::stable_lease_replacement_is_rejected_before_claim_or_publish -- --exact --nocapture`
  - `cargo test --offline --locked coordination::shared_runtime::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `fix(runtime): reject unsafe lease objects`

### P05/C06/T02 End Peer Sessions Before Releasing Runtime Ownership

- Files/area: `src/coordination/shared_runtime.rs`; private shutdown owner and
  real-loopback shared-runtime tests.
- Intended behavior: one structured task set owns admission and authenticated
  peers; owner shutdown closes admission, signals peers, aborts non-responsive
  peers at four seconds, and observes task completion by five seconds before
  releasing record or lease.
- RED evidence: authenticate a peer, end the owner, and show the current peer can
  still communicate or retain its service after lease release; add a
  non-responsive peer proving current detached-task shutdown has no bounded join.
- Acceptance criteria:
  - no accepted peer is detached from the leader owner;
  - normal peers close cooperatively and a non-responsive peer is aborted and
    joined within the one absolute deadline;
  - replacement election cannot acquire the lease before the peer set is empty;
  - unconfirmed cancellation retains record/lease ownership fail-closed for
    process lifetime and returns the typed bounded diagnostic; and
  - saturation, handshake bounds, and follower forwarding remain unchanged.
- Commands:
  - `cargo test --offline --locked coordination::shared_runtime::tests::leader_shutdown_closes_authenticated_peers_before_releasing_lease -- --exact --nocapture`
  - `cargo test --offline --locked coordination::shared_runtime::tests::nonresponsive_authenticated_peer_is_aborted_before_shutdown_deadline -- --exact --nocapture`
  - `cargo test --offline --locked coordination::shared_runtime::tests:: -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C06/T01.
- Intended commit: `fix(runtime): own peer shutdown before lease release`

### P05/C06/T03 Recover Ambiguous Generated Commits Without Restoration

- Files/area: `src/coordination/git_operation.rs`;
  `src/coordination/git_generated_operation_tests.rs`.
- Intended behavior: a commit-command error inspects `HEAD` while candidate and
  backup remain intact, recovers one exact applied candidate, restores only an
  unchanged `HEAD`, and preserves evidence on an unexpected move.
- RED evidence: a real Unix post-commit hook terminates its parent Git process
  after `HEAD` changes; demonstrate current code restores the old tree and retry
  rejects the missing candidate.
- Acceptance criteria:
  - exact candidate recognition checks parent, message, tree, and derived span;
  - an exact effect advances the existing durable operation without a duplicate
    commit and aligns the caller index;
  - unchanged `HEAD` keeps existing restoration and bounded diagnostics;
  - unexpected changed `HEAD` returns typed ambiguity without deleting candidate
    or backup evidence; and
  - reconciliation and ledger rebuild remain idempotent.
- Commands:
  - `cargo test --offline --locked coordination::git_generated_operation_tests::post_commit_parent_termination_recovers_exact_generated_commit_without_restore -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests::unexpected_head_after_commit_error_preserves_candidate_and_backup -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests::failed_generated_commit_restores_owned_folder_and_unrelated_work -- --exact --nocapture`
  - `cargo test --offline --locked coordination::git_generated_operation_tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `fix(git): reconcile ambiguous generated commits`

### P05/C06/T04 Confine Repository-Relative Working Directories

- Files/area: `src/coordination/domain.rs`,
  `src/coordination/check_policy.rs`, verification path construction, and focused
  model/policy tests.
- Intended behavior: prefixed Windows paths are invalid relative paths and every
  resolved working directory is independently proven beneath the canonical root.
- RED evidence: the owning Windows test demonstrates `C:child` passes the current
  constructor and replaces the join base. This RED is provisional on the current
  non-Windows host; do not substitute source parsing or claim a local failure.
- Acceptance criteria:
  - `Component::Prefix`, rooted, parent, and current components are rejected;
  - fallible resolution rejects any joined path outside the root before process
    construction and serialization cannot bypass normalization;
  - ordinary Unix relative names and existing valid policies retain behavior;
  - the exact Windows test is implemented under `cfg(windows)` with real `Path`
    semantics; and
  - no public API, dependency, shell, or test-only production seam is added.
- Commands:
  - `cargo test --offline --locked coordination::tests::repository_relative_paths_remain_confined_to_root -- --exact --nocapture`
  - `cargo test --offline --locked coordination::role_tests::every_process_provider_maps_to_fixed_non_shell_arguments -- --exact --nocapture`
  - `cargo test --offline --locked coordination::verification::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `fix(paths): confine repository-relative checks`

### P05/C06/T05 Stop Verification After Incomplete Cleanup

- Files/area: `src/coordination/process.rs`, `verification.rs`, `role.rs`,
  `read_output.rs`, lifecycle persistence/replay, MCP verification schemas, and
  focused process/verification/role/MCP tests.
- Intended behavior: every process outcome maps to the specified closed cleanup
  state; incomplete cleanup is durable evidence, records the exact omitted suffix,
  fails the gate, and prevents every later selected check from starting.
- RED evidence: inject incomplete cleanup into required-then-required and
  advisory-then-required policies; demonstrate current bundles omit cleanup and
  the second check performs its marker effect.
- Acceptance criteria:
  - the exhaustive QR-17 matrix owns all outcome mappings;
  - `results` is the executed prefix and `omitted_checks` is the exact ordered
    remaining IDs/dispositions;
  - incomplete cleanup always yields `selected_passed=false` and
    `required_gate=failed`, independent of disposition;
  - legacy default-empty framing validates and replays byte-identically, while
    v2 cleanup/omission framing is domain-separated and deterministic;
  - compact/MCP readback and schemas expose the corrective evidence; and
  - complete cleanup and all existing ordinary check classifications remain
    unchanged.
- Commands:
  - `cargo test --offline --locked coordination::verification::tests::incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked coordination::verification::tests::advisory_incomplete_cleanup_stops_required_suffix_and_fails_gate -- --exact --nocapture`
  - `cargo test --offline --locked coordination::role_tests::legacy_verification_bundle_replays_with_original_digest -- --exact --nocapture`
  - `cargo test --offline --locked coordination::mcp::tests::verification_git:: -- --nocapture`
  - `cargo test --offline --locked coordination::verification::tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C06/T04.
- Intended commit: `fix(verification): preserve incomplete cleanup evidence`

### P05/C06/T06 Treat Search Metacharacters As Literal Text

- Files/area: `src/coordination/search.rs`;
  `src/coordination/document_tests.rs`; MCP document-search behavior tests only if
  needed to preserve the public boundary.
- Intended behavior: backslash, `%`, and `_` are escaped in the fixed order and
  ASCII-only folding is identical in SQL selection and excerpt-source selection.
- RED evidence: real-store searches for `%`, `_`, and backslash currently return
  unrelated rows; distinct non-ASCII case demonstrates the current SQL/Rust case
  mismatch.
- Acceptance criteria:
  - both draft and revision predicates use the one explicit escape character;
  - results contain the normalized literal under ASCII-insensitive,
    non-ASCII-exact semantics;
  - mixed text, escape character, and case boundaries have real-store evidence;
  - excerpt limits and returned wire shape remain unchanged; and
  - no source-shape or SQL-string assertion replaces behavior.
- Commands:
  - `cargo test --offline --locked coordination::document_tests::search_treats_sql_metacharacters_as_literal_text -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_ascii_case_and_non_ascii_exactness_match_selection_and_excerpt -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_is_canonical_and_bounded_across_drafts_and_revisions -- --exact --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: none.
- Intended commit: `fix(search): match literal document text`

### P05/C06/T07 Order A Byte-Bounded Complete Search Candidate Set

- Files/area: `src/coordination/search.rs`, store errors and command-boundary
  mapping as required, and `src/coordination/document_tests.rs`.
- Intended behavior: count and identity-byte preflight precede identity loading;
  typed candidates sort before caller truncation; payload-byte preflight precedes
  loading text for at most the canonical limit plus one.
- RED evidence: construct `I99` and `I100` in opposing insertion orders with a
  page boundary; demonstrate current lexical SQL limit omits the earlier numeric
  result. Add first-over-budget fixtures for candidate rows, identity bytes, and
  selected payload bytes.
- Acceptance criteria:
  - candidate count is at most 4,096 and candidate identity bytes at most 512 KiB;
  - selected heading/body payload is at most 1 MiB before text materialization;
  - each first excess returns its exact typed search error without a partial page;
  - entity, revision, and section identities sort by existing typed canonical
    order before `limit + 1`; and
  - insertion order, two/three-digit codes, and revision inclusion produce the
    same canonical prefix and truthful `truncated` flag.
- Commands:
  - `cargo test --offline --locked coordination::document_tests::bounded_search_sorts_three_digit_paths_before_pagination -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_candidate_count_and_identity_bytes_fail_before_materialization -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_payload_bytes_fail_before_text_materialization -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests::search_orders_the_complete_union_before_truncating_independent_of_insertion_order -- --exact --nocapture`
  - `cargo test --offline --locked coordination::document_tests:: -- --nocapture`
  - `cargo test --offline --locked --lib`
- Dependencies: P05/C06/T06.
- Intended commit: `fix(search): order bounded candidates before pagination`

## 5. Completion

### 5.1 Observable acceptance

- All seven QR-3.6 defects have focused RED/GREEN evidence through their real
  owning boundaries, except the explicitly provisional owning-Windows RED/pass.
- Lease targets remain byte-identical on every locally applicable rejected path;
  peer sessions end before lease ownership; ambiguous commits recover once;
  incomplete cleanup stops checks and replays; and literal search returns the
  byte-bounded numeric canonical prefix.
- Public Rust API, dependencies, features, dashboard behavior, unrelated MCP
  operations, and completed module boundaries remain unchanged.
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

- Publish the reviewed C06 candidate to leaf remote `main`. Hand its immutable
  SHA, full C01-C06 verification/review evidence, the unchanged C04 retained and
  removed Rust API inventories, and both Windows obligations to P05/C07. Root
  facade, API-artifact, and gitlink follow-up remains deferred until C07
  publishes the final leaf candidate.
- Carry the existing process/dashboard Windows command from QR-8.4:
  `powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::process::tests::windows_tree_timeout_reaps_child_and_drains_pipes -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::process::tests::windows_failed_terminator_reaps_direct_child_and_reports_incomplete -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::dashboard_transport::tests:: -- --nocapture"`.
  A process-test failure reopens the executor finding; a dashboard-transport
  failure reopens the dashboard finding.
- Carry the new path/lease Windows command from QR-16 and its rule:
  `powershell.exe -NoProfile -Command "cargo test --offline --locked coordination::tests::windows_repository_relative_paths_reject_drive_prefixes_and_escape -- --exact --nocapture; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo test --offline --locked coordination::shared_runtime::tests::windows_lease_aliases_preserve_target_bytes -- --exact --nocapture"`.
  The first failure reopens path confinement; the second reopens lease safety.
- Neither Windows command is a local pass. Missing cached tooling, required
  unsafe, or unowned worktree/remote state blocks rather than authorizing
  acquisition, bypass, or overwrite.
