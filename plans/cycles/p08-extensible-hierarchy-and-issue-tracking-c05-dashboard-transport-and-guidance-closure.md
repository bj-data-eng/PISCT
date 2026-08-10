# P08-C05 Dashboard, Transport, And Guidance Closure

## Header

- Cycle ID: P08-C05
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `ce30ab9f9c1fb889f2fc306f0ba8cad337eeaf95`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Specification revision: commit `36a890e7f282fa7c195c84fd358d23d7db616ad3`,
  normalized SHA-256
  `d2078a4dc600f83601f08d620b94342fdc204cf9e5330837cd6dbe94b07a17f3`.
- Specification sections: P08-S01 and P08-S02 completion boundary; P08-S04;
  readback portions of P08-S05; public contracts in P08-S07, P08-S12, and
  P08-S13; P08-S16 through P08-S21.
- Reviewed sequence:
  `plans/sequences/p08-extensible-hierarchy-and-issue-tracking.md`
- Sequence revision: commit `40ba99c260d02f42ba95ae6c72ba6fdc3964f2c7`,
  normalized SHA-256
  `255aba0c20dcdcbaac5513a9c275b4b8005906da42d69ca17089d37d3c0adfa6`.
- Sequence entry: P08-C05, Dashboard, transport, and guidance closure.
- Bounded outcome: present the already-implemented v7 issue and completed-parent
  reopening behavior consistently through the read-only dashboard, raw MCP
  transport, compiled contract, repository documentation, plugin metadata, and
  bundled coordinator guidance, then publish one remotely verified leaf handoff.

## Boundary

### Current evidence

- P08-C04 is published and remotely verified on authority `main` at
  `ce30ab9f9c1fb889f2fc306f0ba8cad337eeaf95`; local `main`, `origin/main`, and
  the remote reference agree, the tracked worktree is clean, and post-cycle
  `cargo clean` removed the prior build artifacts.
- The published lineage contains canonical v7 migration and persistence,
  first-class issue mutation/readback, durable parent sessions, additive
  `coordinator_reopen`, and direct resumed closure for P/I/S/C.
- The compiled registry already contains exactly 26 operations and the direct
  service contract is task-clean and holistic-clean. C05 reconciles remaining
  presentation, raw-transport, lifecycle-oracle, documentation, and guidance
  consumers; it does not redesign those operations.
- The dashboard currently projects review findings and lifecycle stages but
  omits separate bounded issue summaries and selected-item reopening state.
  Existing findings remain a separate review-evidence model.
- Repository and bundled guidance still describe a 25-tool issue-only surface
  in places and do not yet teach persistent one-task-brief projects through
  explicit completed-parent reopening.

### Included

- Rebuildable dashboard projection loading and snapshot models for bounded
  current issue summaries, exact totals/truncation, and selected-item reopening
  state derived from authoritative v7 projections.
- Read-only dashboard API and UI presentation for issues and reopen state,
  including P/I/S/C/T selection, deterministic ordering, clear distinction from
  findings, and no dashboard mutation route.
- Raw stdio behavior for `coordinator_issue`, `issue_read`, and
  `coordinator_reopen`, including discovery, closed schemas, annotations, help,
  compact/JSON output, structured failures, retries, and representative entity
  kinds.
- Complete lifecycle-oracle treatment of explicit reopen intents: `Complete`
  remains inert until a successful reopen, then normal reviewed closure resumes.
- Source-aligned README, storage/MCP/dashboard/conformance documentation,
  plugin metadata, bundled coordination guidance, and fail-closed validators.
- Final leaf verification, holistic review, authority-main publication, remote
  SHA readback, post-publication cleanup, and a root handoff that identifies the
  breaking exhaustive `ToolName` expansion without mutating root.

### Excluded

- New issue states, priorities, transitions, mutation authority, lifecycle
  effects, search semantics, or external tracker integration.
- New parent-reopening semantics, candidate/review/reconciliation behavior, or
  alternate child-allocation rules.
- Dashboard write routes, issue history loading into snapshots, cloud/network
  service, authentication, or non-loopback exposure.
- Schema v8, migration changes, dependency/feature/MSRV changes, unsafe code,
  product-domain work, root gitlink promotion, or root-owned API artifacts.
- Compatibility aliases, a second issue/finding representation, or tests that
  assert authored test inventories, plan names, or completion bookkeeping.

## Invariants

- Source remains authoritative. Dashboard, raw stdio, compiled discovery,
  documentation, plugin metadata, and guidance must agree with implemented
  closed contracts rather than restating a planned approximation.
- Issues remain first-class durable records distinct from findings, tasks, and
  documents. Dashboard presentation never grants issue mutation or treats issue
  text as implementation authority.
- Dashboard issue ordering is exactly state rank (`blocked`, `in_progress`,
  `open`, `resolved`, `closed`), priority rank (`critical`, `high`, `normal`,
  `low`), updated role-event sequence descending, then IssueId ascending.
- Dashboard projection loads bounded current summaries only. Full issue detail
  and immutable history remain owned by `issue_read`.
- Reopen eligibility and generation are computed from the same lifecycle and
  parent-session projections as MCP status. `Complete` never advances merely
  because the dashboard or lifecycle oracle observes it.
- Raw stdio and direct service behavior are equivalent. Exact successful retry
  is byte-equal; changed/stale/wrong-scope input is structured and has no effect.
- Existing 23 operation descriptors remain unchanged except where the reviewed
  additive status/stage dependency requires a fingerprint update. The three new
  operations are closed and the registry has no aliases.
- The public Rust API effect remains limited to the already-reviewed breaking
  three-variant expansion of exhaustive `ToolName`; C05 adds no public Rust API.
- Canonical v7 identity/digest, v5/v6 atomic migration, issue and parent replay,
  dependency/features, root, and unsafe absence remain unchanged.
- Every command runs from the repository root, one Cargo/check process at a
  time. A yielded process is polled to explicit terminal exit; no duplicate,
  piped, `--quiet`, or redundant all-target run is permitted.
- Ignored `tmp/` remains uninspected, unedited, and unstaged.

## Process Audit

Before each task, review, publication, and final handoff, run this exact audit
from the repository root. It must exit zero with no PID output:

```sh
sh -c 'for tool in lsof ps sed tr; do command -v "$tool" >/dev/null || exit 2; done; repo=/Users/codex/Development/surgeist-agent; ancestors=" $$ "; pid=$$; while :; do pid=$(ps -p "$pid" -o ppid= | tr -d " "); test -n "$pid" && test "$pid" -gt 1 || break; ancestors="$ancestors$pid "; done; found=0; for pid in $(ps -x -o pid=); do case "$ancestors" in *" $pid "*) continue;; esac; cwd=$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n "s/^n//p"); if test -z "$cwd"; then kill -0 "$pid" 2>/dev/null || continue; ps -p "$pid" -o pid=,ppid=,command=; found=2; continue; fi; case "$cwd" in "$repo"|"$repo"/*) command=$(ps -p "$pid" -o command=); case "$command" in /Applications/ChatGPT.app/Contents/Resources/cua_node/bin/node_repl*) continue;; esac; ps -p "$pid" -o pid=,ppid=,command=; found=1;; esac; done; test "$found" -eq 0'
```

If the audit reports a live repository process, stop. Resolve and terminate only
the exact owned Cargo/test/check tree when safe, then rerun the audit. Never kill
an unverified process or start a competing gate.

## Implementation Sequence

### P08-C05-T01. Project bounded issue and reopen dashboard state

- Files/area: `src/coordination/dashboard_projection/model.rs`, `loading.rs`,
  focused projection test support/tests, and the minimal private dashboard read
  adapter.
- Intended outcome: each project snapshot carries a separate bounded issue
  summary collection plus exact total/truncation, and hierarchy summaries expose
  reopen eligibility, generation, and active-session state without duplicating
  lifecycle authority.
- RED evidence:
  - `dashboard_issue_projection_orders_bounds_and_separates_findings`;
  - `dashboard_issue_projection_isolates_projects_and_hierarchy_scope`;
  - `dashboard_reopen_projection_matches_status_for_p_i_s_c_t`; and
  - `dashboard_issue_projection_rejects_corrupt_rows_without_partial_output`
    fail because the current snapshot has no issue or reopen read model.
- Acceptance criteria:
  - load current issue rows with the exact state/priority/sequence/IssueId tuple;
  - preserve exact numeric hierarchy ordering and parsed P/I/S/C/T attachment;
  - sort the complete selected set before retaining at most 100 issue summaries
    per project and 1,024 issue summaries globally, while returning exact totals
    over the pre-bound selected set and exact truncation flags;
  - include title, state, priority, attachment, revision, comment count, and
    updated sequence, but never detail text or full history;
  - preserve findings byte-for-byte as an independently named collection;
  - derive reopen eligibility/generation/active session from current lifecycle
    and parent-session projections, agreeing with `coordinator_status`;
  - workspace/project isolation, malformed persisted values, overflow, exact
    boundaries, stable ordering, and rollback fail closed without partial output;
  - query and field budgets remain bounded and deterministic;
  - no schema, mutation, route, UI, docs, plugin, dependency, root, or unsafe
    change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::dashboard_projection::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::dashboard::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: none beyond published C04.
- Intended commit: `feat(dashboard): project issue and reopen state`

### P08-C05-T02. Render separate read-only issue and reopen views

- Files/area: `src/coordination/dashboard.rs`, dashboard snapshot JSON adapter,
  `assets/dashboard.html`, routing assets only if required, and behavioral Node
  and dashboard fixture tests.
- Intended outcome: the loopback dashboard renders issues and selected-item
  reopen state clearly and deterministically, without conflating review findings
  or introducing write authority.
- RED evidence:
  - dashboard fixture cannot observe bounded issue summaries or reopen state;
  - UI behavior cannot select/filter P/I/S/C/T issues independently of findings;
  - blocked/in-progress/open/resolved/closed order and truncation are absent; and
  - no-mutation-route assertions fail until the read-only surface is explicit.
- Acceptance criteria:
  - snapshot JSON preserves the T01 totals, truncation, order, and selected-item
    reopen fields without re-sorting or omitting canonical identifiers;
  - the UI provides an Issues view/filter with title, state, priority,
    attachment, revision, comment count, and truncation indication;
  - findings remain under Review with their existing vocabulary and behavior;
  - selected P/I/S/C shows eligibility, current generation, and active-session
    state; T and ineligible states are explicit and non-actionable;
  - empty, exact-bound, truncated, escaped-content, narrow-window, and selection
    changes are behaviorally tested;
  - the new issue/reopen presentation is loopback/read-only and exposes no issue
    or reopen mutation endpoint; existing dashboard document edit and revision-
    publication routes remain unchanged;
  - dashboard routing, shared-runtime recovery, numeric hierarchy order, and
    existing verification/Git evidence presentation remain green;
  - no schema, MCP behavior, docs, plugin, dependency, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::dashboard::tests -- --nocapture`
  - `checks/node-tests`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C05-T01.
- Intended commit: `feat(dashboard): render issue and reopen views`

### P08-C05-T03. Close raw stdio and lifecycle conformance

- Files/area: MCP conformance client/scenarios/fixtures, compiled descriptor and
  help fingerprints, lifecycle oracle/model/observations, and directly coupled
  26-tool runtime fixtures.
- Intended outcome: real stdio, compiled discovery, and the lifecycle oracle
  prove the same issue/reopen behavior already accepted through direct service
  tests.
- RED evidence:
  - raw issue mutation/read paging and retry scenario is absent;
  - raw completed-parent reopen/correction/acceptance/resumed closure is absent;
  - lifecycle oracle still has no explicit reopen intent from `complete`; and
  - compiled operation/help/fingerprint oracles are not reconciled as one exact
    26-tool contract.
- Acceptance criteria:
  - real stdio discovers exactly 26 no-alias tools and validates closed schemas,
    annotations, compact help, and intentional fingerprints;
  - representative P/I/S/C/T issue create/edit/comment/transition/list/detail
    covers exact retry, stale cursor/revision, paging continuation, malformed and
    wrong-scope failure, and unchanged lifecycle state;
  - representative completed C plus P/I/S reopening covers exact retry, scoped
    candidate, changes-requested correction, clean acceptance, affected closure,
    generation/publication, and final complete;
  - raw compact and JSON readback match direct result semantics and carry no
    permissive `isError` success marker;
  - lifecycle oracle models `Complete` as inert until explicit successful reopen,
    then observes the restored stage and normal closure without a synthetic
    automatic transition;
  - existing 23 tool descriptors remain pinned except reviewed additive nested
    dependencies; stable error/rejection coverage includes all three new tools;
  - fast, comprehensive, stress, runtime, and Node process metrics end with zero
    live subprocesses and no completion-inventory assertion;
  - no dashboard/docs/guidance/schema/dependency/root/unsafe change.
- Exact commands:
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `checks/conformance-comprehensive`
  - `checks/conformance-stress`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `checks/node-tests`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C05-T02.
- Intended commit: `test(mcp): close issue and reopen transport`

### P08-C05-T04. Reconcile guidance and validator closure

- Files/area: `README.md`, `docs/mcp-reference.md`, `docs/storage.md`,
  `docs/dashboard.md`, `docs/conformance.md`, `.codex-plugin/plugin.json`,
  `skills/coordination/SKILL.md`, `checks/guidance-validation`, and only directly
  coupled validation fixtures.
- Intended outcome: every source-owned explanation and validator describes the
  implemented v7, exact 26-tool surface, issues, completed-parent reopening,
  dashboard readback, and reusable one-task-brief project pattern accurately.
  Publication and immutable-SHA handoff remain cycle-completion responsibilities
  after independent task and holistic review.
- RED evidence:
  - guidance validation rejects the C05 publication range because required
    artifacts still name 25 tools or omit reopen/dashboard behavior;
  - plugin validation and source-to-help comparisons disagree on the 26th tool;
  - documentation lacks the persistent one-task-brief project workflow and
    breaking `ToolName` handoff classification.
- Acceptance criteria:
  - all listed sources say exactly 26 tools and assign exact responsibilities to
    `coordinator_issue`, `issue_read`, and `coordinator_reopen`;
  - issue retry/paging/non-blocking semantics and distinction from findings,
    tasks, and documents agree with source;
  - completed-parent reopening guidance requires a scoped complete descendant
    branch, replacement review, affected closure, and authorized publication;
  - persistent one-task-brief guidance reuses one project by reopening the
    appropriate completed P/I/S/C parent for each normalized brief and retains
    earlier history;
  - guidance says issue text is not implementation authority: accepted intent is
    first resolved into canonical planning or an eligible normalized brief;
  - storage docs pin canonical v7 identity/digest and exact v5/v6 migration;
  - dashboard docs describe bounded current summaries, exact order, totals,
    truncation, findings separation, and read-only authority;
  - validators derive exact owned artifact inventory from the reviewed C05 base,
    fail closed on mixed/out-of-scope commits, and compare compiled schemas/help
    and executable CLI output rather than self-consistent prose alone;
  - plugin JSON, links, paths, commands, release help, print-path, and docs build
    are clean;
  - guidance classifies persistence v7, additive MCP methods, the breaking
    three-variant exhaustive `ToolName` expansion, unchanged dependencies/MSRV/
    unsafe, and separately authorized root pointer/API-audit work without
    claiming a not-yet-published immutable leaf SHA or mutating root.
- Exact commands:
  - `checks/guidance-validation ce30ab9f9c1fb889f2fc306f0ba8cad337eeaf95`
  - `checks/plugin-validation`
  - `cargo build --offline --locked --release --bin surgeist-agent-mcp`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- --help`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_reopen --help`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_issue --help`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- print-path`
  - `cargo doc --offline --locked --no-deps`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C05-T03.
- Intended commit: `docs(coordination): close p08 guidance`

## Cycle Verification

After every task is independently reviewed clean:

1. change only this plan status from `in_progress` to `complete` and commit the
   status-only change;
2. run one holistic review over the exact C05 base-to-head range;
3. resolve every actionable holistic finding with a focused worker and fresh
   review until clean;
4. run serially, on final source, without duplicate processes:

```sh
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
checks/plugin-validation
checks/guidance-validation ce30ab9f9c1fb889f2fc306f0ba8cad337eeaf95
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_reopen --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_issue --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
git fsck --full --strict
sh -c 'pattern='\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'
```

5. run the canonical repository-owned Rust unsafe-absence scan and the exact
   process audit;
6. publish clean `main`, fetch/read back local, tracking, and remote SHAs, and
   require exact equality;
7. run `cargo clean`, report removed file count and size, then rerun the process
   audit and clean-worktree check;
8. provide the immutable leaf handoff only. Do not mutate root or root-owned API
   artifacts without a separate explicit authorization.

## Observable Cycle Acceptance

- Dashboard JSON and UI expose bounded, ordered, current issue summaries and
  selected-item reopen state while findings remain visibly independent and all
  writes remain MCP-only.
- Raw stdio, direct service behavior, compiled discovery/help, runtime fixtures,
  and lifecycle oracle agree on exact issue and explicit completed-parent reopen
  semantics across 26 tools.
- Repository docs, storage facts, plugin metadata, dashboard/conformance docs,
  bundled coordinator guidance, and executable validators agree with source.
- A coordinator can maintain one persistent project for normalized one-task
  briefs by reopening the appropriate completed parent, authoring a complete
  descendant branch, reviewing/publishing it, and retaining immutable history.
- Canonical v7 and v5/v6 migration remain exact; dependencies, features, MSRV,
  root, and unsafe absence remain unchanged.
- The remotely verified final leaf handoff explicitly classifies the additive
  MCP surface and the breaking exhaustive `ToolName` expansion for later root
  pointer promotion/API-audit refresh.
