# P08-C04 Scoped Additive Reauthoring And Resumed Closure

## Header

- Cycle ID: P08-C04
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `392cf913e255f35554da50ac4d4a50d7e5c80f71`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Specification revision: commit `36a890e7f282fa7c195c84fd358d23d7db616ad3`,
  normalized SHA-256
  `d2078a4dc600f83601f08d620b94342fdc204cf9e5330837cd6dbe94b07a17f3`
- Specification sections: P08-S01 parent outcome; P08-S02 through P08-S10;
  reauthoring persistence in P08-S14; P08-S16 guidance facts; P08-S17.3;
  P08-S18; P08-S19.1 and P08-S19.3; applicable P08-S20; and P08-S21 clauses
  1 through 3 and 7 through 9.
- Reviewed sequence:
  `plans/sequences/p08-extensible-hierarchy-and-issue-tracking.md`
- Sequence revision: commit `40ba99c260d02f42ba95ae6c72ba6fdc3964f2c7`,
  normalized SHA-256
  `255aba0c20dcdcbaac5513a9c275b4b8005906da42d69ca17089d37d3c0adfa6`
- Sequence entry: P08-C04, Scoped additive reauthoring and resumed closure.
- Bounded outcome: expose closed `coordinator_reopen`, carry a strictly additive
  P/I/S/C extension through candidate review, reconcile only affected work, and
  resume normal closure while preserving unaffected accepted evidence.

## Boundary

### Current evidence

- P08-C03 is published and remotely verified at
  `392cf913e255f35554da50ac4d4a50d7e5c80f71`; local `main` and
  `origin/main` agree and the tracked worktree is clean.
- Canonical v7 already stores parent sessions, immutable open/return receipts,
  session-created entity provenance, and reserved planning-projection columns
  `candidate_origin` and `resume_stage`. C04 changes event/projection behavior,
  not the v7 catalog, migration chain, dependencies, or features.
- Exact P/I/S/C completion, generation, open retry, project exclusivity,
  selection/prompt authority, session-scoped creation, full unpublished return,
  startup admission, and rebuild are private and reviewed. Public MCP has 25
  tools and no `coordinator_reopen`; scoped status has no `reopen` field.
- Planning snapshot publication admits initial authoring and active
  implementation replanning, creates review authority during publication, and
  stores one overloaded interrupted stage. It rejects `reauthoring` and does not
  validate a complete additive branch or bind a candidate to a parent session.
- Generic submit deliberately rejects completed or accepted reauthoring authors.
  Structured planning-review return creates a generic replacement author at the
  interrupted stage, while acceptance uses broad active-replanning
  reconciliation. Neither transition understands a parent session.
- C03 preserved accepted snapshots/actions, assignments, Git spans, findings,
  reviews, issues, allocation history, and sibling lifecycle work. C04 may alter
  them only through the reviewed candidate/review/reconciliation rules.

### Resolved decisions, constraints, and non-goals

- `coordinator_reopen` is a normal additive MCP mutation backed by the existing
  private open command. Request/result and status readback are closed typed
  protocol shapes; exact receipt lookup remains before mutable eligibility and
  generation checks. The compiled registry becomes exactly 26 tools.
- Scoped status computes `reopen` in the same read transaction as lifecycle and
  action state. Tasks return null; P/I/S/C return `incomplete`, `eligible`, or
  `reauthoring` with exact generation and only specified public fields.
- Reauthoring publication accepts exactly one complete additive replacement
  snapshot. It may revise only the reopened-parent document among pre-existing
  entities, may add only session-created descendants and permitted dependency
  edges, and must contain a direct new child plus task-bearing completion of each
  new branch. Invalid publication has no observable effect.
- Publication records `candidate_origin = parent_reauthoring` and the frozen
  original stage as `resume_stage`, binds the candidate to the active session,
  and leaves the author/project at `reauthoring`. Author `completed` then
  `accepted` is the sole transition into `planning_review`.
- A structured changes-requested decision returns to the same session and parent
  with a fresh author generation. A report-free administrative reviewer return
  stays in `planning_review`; neither path advances reopen generation. Full
  session return remains limited to checked-out or blocked reauthoring authors.
- Clean planning-review acceptance promotes the candidate, marks the session
  resumed, clears current candidate-origin/resume fields, enters
  `implementation`, and applies P08-S17.3 in one event transaction. It preserves
  every unaffected accepted action and all immutable history.
- Normal post-acceptance lifecycle machinery owns new task implementation,
  affected holistic/sprawl/SemVer review, generation, publication, and return to
  `complete`; C04 adds no alternate closure path.
- C05 owns dashboard/UI, new reopen raw-stdio scenarios, and final plugin/guidance
  reconciliation. C04 still runs every `.surgeist/checks.json` gate and updates
  only inventory oracles needed to describe the implemented 26-tool source.
- Preserve active replanning and all existing 25 tool descriptors except
  intentional nested stage/status dependencies and the additive reopen
  descriptor. Adding `CoordinatorReopen` to the existing exhaustive public
  `ToolName` enum is Rust-breaking; no other public Rust export changes. Schema,
  MSRV, dependencies, root artifacts, dashboard, guidance, and `tmp/` are unchanged.
- Surgeist-owned Rust remains free of unsafe constructs. Cargo/check gates run
  one at a time, are awaited to terminal exit, and end with an explicit
  zero-descendant process audit. After clean review/publication/readback, the
  coordinator runs `cargo clean` and reports the removed size.

## Impacts

- Public MCP: additive `coordinator_reopen`; exact inventory 25 to 26; additive
  required `ScopedStatusView.reopen`; existing lifecycle-stage shapes retain the
  already-published `reauthoring` variant.
- Public Rust API: breaking only through additive `ToolName::CoordinatorReopen`;
  all other reopen/session/candidate/reconciliation types remain private.
- Persistence: canonical v7 DDL, identity, digest, and migration chain unchanged;
  role-event vocabulary and existing candidate/session projections grow under
  strict replay/startup validation.
- Existing evidence: unaffected accepted actions, assignments, Git spans,
  findings/reviews, issues, revisions, allocations, generated operations, and
  publications remain immutable and current where inputs did not change.
- Dependencies/features/MSRV/root/generated artifacts: unchanged.
- Dashboard/docs/plugin/guidance/new reopen stdio behavior: deferred to C05; all existing gates remain required.
- Unsafe: prohibited in every Surgeist-owned Rust surface.

## Tasks

### P08-C04-T01. Expose closed reopen and scoped status contracts

- Files/area: `role.rs`, `tool_registry.rs`, MCP routing/error/help/schema,
  lifecycle status/read output, the private parent open service, and focused
  public-contract tests.
- Intended outcome: an authorized caller can invoke `coordinator_reopen` for an
  eligible P/I/S/C parent with exact retry semantics, and scoped status reports
  the same transactional completion/generation/session state.
- RED evidence:
  - `coordinator_reopen_routes_closed_request_and_result_with_exact_retry`;
  - `coordinator_reopen_rejects_task_incomplete_archived_foreign_stale_and_active`;
  - `scoped_status_reports_null_incomplete_eligible_and_active_reopen_states`;
  - `compiled_registry_adds_only_coordinator_reopen_as_tool_26`
    fail because public method, view, route, and registry entry are absent.
- Acceptance criteria:
  - request/result deny unknown fields and enforce canonical P/I/S/C path,
    signed-64-safe generation, normalized reason, fixed operation, unchanged
    allocation cursor, annotations, help, and structured errors;
  - route resolves owning workspace/incarnation and delegates to the private
    atomic open boundary without duplicating eligibility or receipt logic;
  - exact retry remains byte-equal after checkout or later progress; changed
    intent writes nothing when stale or ineligible;
  - status reads task null and exact P/I/S/C completion, generation, interrupted
    stage/open sequence, with compact/JSON parity and no private IDs;
  - inventory and source/runtime schema oracles are exactly 26; existing
    descriptors change only for the additive status dependency where required;
  - the exhaustive public `ToolName` addition is classified breaking; no other
    public Rust, candidate, review, dashboard, schema, dependency, or root change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::mcp::tests::parent_reopen -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::status -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: published and remotely verified P08-C03.
- Intended commit: `feat(reopening): expose scoped parent reopening`

### P08-C04-T02. Publish one complete additive session candidate

- Files/area: focused parent candidate model/validator, planning publication and
  document/dependency authority, candidate/session event and reducer storage,
  startup/rebuild admission, and focused candidate tests.
- Intended outcome: a checked-out session author can edit only allowed
  documents/dependencies and publish one valid complete additive replacement
  snapshot without creating review authority or leaving `reauthoring`.
- RED evidence:
  - `candidate_requires_direct_child_and_task_complete_session_branches`;
  - `candidate_rejects_preexisting_descendant_sibling_and_dependency_mutation`;
  - `candidate_records_parent_origin_resume_stage_and_session_binding`;
  - `candidate_publication_is_atomic_retryable_restartable_and_rebuildable`
    fail because publication rejects `reauthoring` and has no session candidate.
- Acceptance criteria:
  - P/I/S/C candidates admit exactly `I/S/C/T`, `S/C/T`, `C/T`, and `T`
    complete suffixes, including multiple direct branches, published documents,
    immutable revisions, and at least one task per new branch;
  - only the reopened-parent pre-existing document may receive a new selected
    revision; no sibling, ancestor, other pre-existing descendant, reparent,
    archive/restore, existing-task outgoing dependency, or out-of-project edge
    is admitted;
  - new tasks may depend on any same-project task and every accepted snapshot is
    structurally complete and deterministically ordered;
  - success stores candidate/session/base/parent binding,
    `candidate_origin=parent_reauthoring`, and exact non-reauthoring
    `resume_stage`; lifecycle/session/author remain reauthoring/authoring/checked
    out and no review action is eligible;
  - invalid candidate, duplicate candidate, stale context, interruption, or
    changed retry has no partial effect; exact retry, restart, rebuild, and
    corruption checks are deterministic;
  - initial planning and active replanning publication behavior remain compatible;
    issues and unrelated evidence remain unchanged;
  - no dashboard, guidance, dependency, schema, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::candidate -- --nocapture`
  - `cargo test --offline --locked --lib coordination::role_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::issue_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C04-T01.
- Intended commit: `feat(reopening): publish additive session candidates`

### P08-C04-T03. Transition authors and recover structured review

- Files/area: reauthoring author submission service/event/reducer, structured
  planning-review orchestration and administration, action/session projections,
  retry receipts, startup/rebuild validation, and focused review tests.
- Intended outcome: candidate-backed author completion/acceptance creates one
  session-bound planning review; changes requested returns to the same session
  with fresh author authority, while administrative recovery remains in review.
- RED evidence:
  - `candidate_author_completes_then_accepts_into_bound_planning_review`;
  - `changes_requested_returns_to_same_session_with_fresh_author_generation`;
  - `administrative_reviewer_return_stays_candidate_review`;
  - `review_transition_retry_rollback_restart_and_rebuild_are_deterministic`
    fail because C03 blocks terminal author submissions and generic review
    recovery has no session binding.
- Acceptance criteria:
  - without a valid candidate, author completion/acceptance remains rejected;
    with one, checked-out to completed and completed to accepted are separate
    existing submission intents with exact verification/reservation/retry rules;
  - author acceptance atomically moves project to `planning_review`, session to
    `candidate_review`, and creates one pending reviewer bound to candidate/base/
    session/parent/generation/resume stage;
  - structured changes requested records report/findings/evidence, returns the
    reviewer, clears only current candidate selection, restores
    reauthoring/authoring, and creates a fresh parent-scoped author in the same
    session without advancing reopen generation;
  - corrected candidates may be republished; prior candidate, report, findings,
    action, and revisions remain immutable history;
  - administrative return/release stays at `planning_review`, retains candidate/
    session state, and permits only a fresh reviewer generation;
  - exact/changed retry, incompatible report/outcome, stale context, rollback,
    lost acknowledgement, restart, rebuild, and drift are deterministic;
  - initial/active-replan review, issues, unrelated evidence, schema/dependencies,
    dashboard/guidance/root, and unsafe remain unchanged.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::review -- --nocapture`
  - `cargo test --offline --locked --lib coordination::planning_review_replay_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::planning_review_recovery -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::replay -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C04-T02.
- Intended commit: `feat(reopening): review parent replacement candidates`

### P08-C04-T04. Reconcile acceptance and resume affected closure

- Files/area: parent-session planning acceptance and reconciliation model,
  planning/action/session reducers, lifecycle action generation, immutable
  evidence preservation, startup/rebuild validation, and focused matrix tests.
- Intended outcome: a clean replacement review promotes the candidate and
  resumes implementation with only new or materially affected actions pending.
- RED evidence:
  - `accepted_cycle_extension_reseeds_exact_c_i_and_project_closure`;
  - `accepted_sequence_initiative_and_project_extensions_follow_scope_matrix`;
  - `acceptance_preserves_unaffected_actions_git_reviews_findings_and_issues`;
  - `acceptance_rollback_retry_restart_rebuild_and_corruption_are_deterministic`
    fail because generic reconciliation does not close a parent session.
- Acceptance criteria:
  - acceptance atomically accepts review, promotes candidate, marks session
    resumed, clears current candidate origin/resume, applies reconciliation,
    releases only specified reservations, and advances to implementation;
  - new tasks receive implementation/review; new cycles receive holistic review;
    an existing reopened cycle always receives a fresh holistic review; only
    initiatives containing changed/new cycles receive fresh sprawl/SemVer; project
    generation/publication are reseeded exactly once;
  - unchanged accepted task/cycle/initiative actions preserve identity, state,
    Git spans, verification/review evidence, and eligibility; immutable history
    remains queryable and issues are byte-equivalent;
  - dependency or prompt-input changes invalidate only transitive affected
    actions; parsed hierarchy, not lexical prefixes, determines scope;
  - retained open findings block acceptance; receipt, reconciliation, lifecycle,
    action, session, reservation, and evidence share one rollback boundary;
  - exact retry after later progress, changed retry, lost acknowledgement,
    restart, rebuild, multi-generation history, and corruption are deterministic;
  - initial planning/active replanning remain green; no dashboard/guidance/schema/
    dependency/root/unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::reconciliation -- --nocapture`
  - `cargo test --offline --locked --lib coordination::planning_review_replay_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::issue_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C04-T03.
- Intended commit: `feat(reopening): reconcile resumed parent work`

### P08-C04-T05. Prove direct resumed closure for every parent kind

- Files/area: direct coordination/MCP fixtures, compiled contracts, existing
  conformance/Node/plugin inventory oracles, and focused end-to-end tests.
- Intended outcome: direct service behavior proves every P/I/S/C suffix through
  review, affected work, generation/publication, repeated completion, and later
  reopen generation without C05 dashboard or raw-stdio coverage.
- RED evidence:
  - `public_cycle_reopen_appends_task_and_republishes_to_complete`;
  - `public_sequence_initiative_and_project_reopen_complete_valid_suffixes`;
  - `child_reopen_preserves_pending_sibling_and_repeated_generation_history`;
  - `active_replanning_and_preexisting_tool_contracts_remain_compatible`
    fail until T01-T04 composition reaches normal closure.
- Acceptance criteria:
  - direct MCP calls execute valid C, S, I, and P suffixes, including multiple
    branches, correction then clean acceptance, new task review, affected
    enclosing reviews, generated planning, authorized publication, and final
    `complete` with the replacement snapshot;
  - a completed child reopened while sibling closure remains pending restores/
    resumes exact project stage and preserves sibling action/evidence;
  - an extended parent becomes eligible again and generation +1 opens with every
    earlier session/candidate/review/publication immutable;
  - invalid suffixes, scope escape, incomplete branches, stale/changed retries,
    and session/assignment conflicts have no effect;
  - compiled discovery, closed schemas, annotations, help, compact output, and
    direct structured errors agree on exactly 26 tools; existing fingerprints
    change only for reviewed additive dependencies;
  - active implementation replanning and all C01-C03 issue/reopen/startup/rebuild
    suites remain green; tests assert behavior rather than inventories of tests;
  - required comprehensive, stress, Node, and plugin checks pass; only coupled
    inventory fixtures change before C05 dashboard/stdio/guidance implementation.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::closure -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::parent_reopen -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked --lib coordination::role_tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C04-T04.
- Intended commit: `test(reopening): prove public resumed closure`

## Completion

### Observable cycle acceptance

- Closed reopen/status contracts expose exact P/I/S/C eligibility, generation,
  active-session state, structured errors, and byte-equal retry; inventory is 26.
- A session author can construct only a complete additive branch and publish a
  session-bound candidate without premature review authority.
- Author completion/acceptance creates one bound review. Structured correction
  returns to the same session; administrative reviewer recovery stays in review.
- Clean acceptance applies the parent-kind reconciliation matrix, preserves
  unaffected accepted/history evidence, and resumes normal implementation through
  affected reviews, generation, publication, and final complete state.
- Every valid suffix, pending-sibling preservation, multiple branches, repeated
  generations, retry/rollback/restart/rebuild/corruption, and active replanning
  are covered through direct behavior.
- Canonical v7, issues, dependencies/MSRV, other public Rust, root, deferred surfaces, and unsafe remain unchanged.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::parent_reauthoring::tests -- --nocapture
cargo test --offline --locked --lib coordination::parent_reauthoring_tests -- --nocapture
cargo test --offline --locked --lib coordination::planning_review_replay_tests -- --nocapture
cargo test --offline --locked --lib coordination::issue_tests -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::parent_reopen -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture
cargo test --offline --locked --test coordination_runtime_contract -- --nocapture
cargo test --offline --locked --all-targets
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/plugin-validation
git fsck --full --strict
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_reopen --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_issue --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
sh -c 'pattern='\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); if test -z "$cwd"; then kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2; continue; fi; case "$cwd" in "$repo"|"$repo"/*) command=$(ps -p "$pid" -o command=); case "$command" in /Applications/ChatGPT.app/Contents/Resources/cua_node/bin/node_repl*) continue;; esac; ps -p "$pid" -o pid=,ppid=,command=; found=1;; esac; done; test "$found" -eq 0'
```

Run commands serially to terminal exit. Run the process audit before every task,
review, publication, and final handoff; pass is exit zero with no printed PID.
Final evidence includes the cycle diff, tracked inventory excluding `tmp/`, clean
reviews, local/remote SHA readback, and post-push `cargo clean` size. C05 owns new
dashboard/stdio/guidance implementation, not C04's required regression gates.

### Handoff

Publish and remotely verify clean C04 from authority `main`. Report candidate/
remote SHA, reopen request/result/status schemas and 26-tool descriptor,
candidate origin/resume/session vocabulary, exact suffixes, correction/admin
recovery, reconciliation and preserved evidence, final closure/generation,
unchanged v7 digest, breaking `ToolName::CoordinatorReopen`, deferred C05/root
handoffs, zero processes, and `cargo clean` removal size.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  installed equivalent supplies the evidence.
- User-owned state overlaps an owned C04 path and cannot be isolated safely.
- Existing v7 reserved columns and parent-session relations cannot bind and
  replay candidate origin/resume/session facts strictly without schema change.
- Existing planning/action events cannot reconcile and preserve unaffected
  evidence atomically without weakening replay admission.
- Normal lifecycle cannot complete valid replacement work through existing
  review/generation/publication stages without alternate unreviewed authority.
