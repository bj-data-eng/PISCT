# P08-C02 First-Class Issue Mutation And Readback

## Header

- Cycle ID: P08-C02
- Owning repository: `surgeist-agent`
- Status: in_progress
- Cycle base: `172f7d3abb6717523688f2a4095f62bdde133612`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Specification revision: commit
  `d7661766bf0406561a9fcac8bba68e4504e31303`, normalized SHA-256
  `6d5306547a7de47185e1daa48c26b3f433895f99400b11309186a514759dbf04`
- Specification sections: P08-S01 issue outcome; issue non-goals in P08-S02;
  P08-S03 and P08-S04 issue ownership/evidence; P08-S11 through P08-S15;
  P08-S17.1 and P08-S17.2; P08-S18; P08-S19.2 and public issue portions of
  P08-S19.3; applicable P08-S20; and P08-S21 clauses 4 through 6, 8, and 9.
- Reviewed sequence:
  `plans/sequences/p08-extensible-hierarchy-and-issue-tracking.md`
- Sequence revision: commit
  `2122eb794d6a129e97c56da083fb9823eb03f9fb`, normalized SHA-256
  `3536c270de9495ded9244493e803755cb4b8fe9bf42fed0c04f47e06c2f80764`
- Sequence entry: P08-C02, First-class issue mutation and readback.
- Bounded outcome: first-class issues can be normalized, created, edited,
  commented on, transitioned, rebuilt, purged, listed, and read through two
  closed MCP tools on every P/I/S/C/T attachment, with exact receipts,
  revision/cursor concurrency, immutable history, workspace/scope isolation,
  bounded paging, no lifecycle effect, and a source-aligned 25-tool contract.

## Boundary

### Current evidence

- Published C01 provides exact canonical v7 and four issue relations with
  constraints/indexes/triggers, automatic v6/v5 migration, one zero issue cursor
  per workspace, rebuild clearing/reseeding, ordered purge, and reincarnation.
  The compiled v7 digest is
  `sha256:7063e729b54fe0b53e255872e944299ecee145b40117b37f7fb1a26dd14d3124`.
- `issue_storage.rs` owns only low-level bootstrap/rebuild/purge SQL. No semantic
  issue identity, content, command, transition, event, reducer, receipt lookup,
  mutation service, current/history reader, or public protocol exists.
- `RoleEventPayload` has no issue variants. `lifecycle.rs` still centralizes role
  orchestration and dispatch, while focused reducers already establish the
  required responsibility boundary for new issue replay logic.
- `role.rs`, `tool_registry.rs`, and `mcp.rs` expose 23 closed tools. Existing
  status/finding pages are review evidence and are not an issue API.
- `HierarchyPath::is_descendant_of` supplies parsed ancestry. Several lifecycle
  entity helpers filter archived rows, so issue attachment/readback needs its own
  workspace/entity resolver that intentionally admits archived P/I/S/C/T rows.
- `ToolFailure` has one existing expected/observed generation pair. It can carry
  the first failed issue cursor or revision guard without widening the common
  error envelope when the message names the failed guard.
- `docs/mcp-reference.md` and `checks/guidance-validation` still contain retired
  v6 facts, and repository/plugin guidance still pins 23 tools. C02 must leave
  published source and guidance aligned at v7 and 25 tools.

### Resolved decisions, constraints, and non-goals

- Add private `issues` for semantic identity/content/state/commands and private
  `issue_status` for bounded reads. Add `lifecycle::reducer::issues` for replay.
  `lifecycle`, `role`, and `mcp` remain thin orchestration/protocol adapters.
- `IssueId` is server-generated UUIDv7. Attachment stores stable entity ID,
  canonical path, kind, and workspace and never changes. Resolution accepts
  active or archived P/I/S/C/T entities without lifecycle, assignment, snapshot,
  worktree, or document guards.
- Dedicated content types implement the exact normalization/control/UTF-8 byte
  bounds from P08-S11. Generic planning `Title`/`Body` types are not reused.
- Private closed priority, state, operation, and history types own the full
  transition matrix, no-op rejection, positive revision, nonnegative cursor,
  comment count, and signed-64-bit overflow rules. Public role shapes deny
  unknown fields at every tagged layer and convert once into normalized commands.
- Add four closed role-event variants: created, edited, commented, and
  state-changed. Payloads contain normalized commands, server identities,
  expected/result cursor/revision, projection/history definitions, and exact
  result receipts. Unknown or malformed historical variants remain corruption.
- Every mutation acquires the existing role writer and one named immediate
  transaction. It resolves an exact receipt before live cursor/revision guards;
  otherwise it appends the role event, advances role metadata, applies current
  and history projection changes, inserts the receipt, and advances issue cursor
  once. The reducer validates all pre-state and cross-workspace relations.
- Guard order after receipt lookup is workspace/entity/attachment, issue cursor,
  issue revision when applicable, then operation transition/no-op validation.
  The first stale cursor or revision maps to existing `stale_generation`
  expected/observed fields with a guard-specific message and no effect.
- Reads use one deferred transaction and pin the workspace issue cursor before
  selection. First pages may omit it; any `after` or history continuation
  requires it. List rows stream in canonical IssueId order, filter parsed
  hierarchy ancestry/state/priority without SQL `LIKE`, retain at most the
  requested page, and compute exact total without materializing the full set.
- Detail scope must equal immutable attachment before returning content or
  history. Same-workspace path mismatch is `coordination_rejected`; foreign
  workspace issues use non-leaking authority/not-found behavior.
- The output page is bounded by limit 1 through 128 and the semantic per-field
  byte maxima. Summary and JSON expose identical cursor/count/continuation facts;
  only detail returns full content/history.
- Add `coordinator_issue` and `issue_read` with no aliases. C02's exact compiled
  inventory is 25; existing 23 descriptors remain byte-equivalent. Raw stdio
  scenarios spanning all three P08 tools and the final 26-tool closure remain
  C05 work, but ordinary compiled/runtime/conformance inventory must be truthful.
- Update the exact six guidance-validation artifacts in a dedicated final task,
  including the validator's v7 digest, 25-tool, issue-schema/help, and executable
  command predicates. Issue text is explicitly not implementation authority.
- Dashboard issue presentation, external integrations, labels/dates/estimates,
  issue-to-task conversion, lifecycle blocking, reopen behavior, root artifacts,
  dependencies/features, and unsafe are out of scope.
- Preserve ignored user-owned `tmp/`; do not inspect, edit, stage, or publish it.

## Impacts

- Public MCP: additive `coordinator_issue` and `issue_read`; exact inventory 25.
  Existing 23 requests/results/descriptors remain unchanged.
- Public Rust API: unchanged; issue types remain behind the service boundary.
- Dependencies/features/MSRV: unchanged.
- Schema/migration: canonical v7 DDL, identity, digest, and v5/v6 migration are
  unchanged. Role-event serialization gains four strict additive variants.
- Generated/root artifacts: none.
- Dashboard: unchanged in C02; issue presentation remains C05.
- Documentation/plugin/guidance: source-aligned v7, 25 tools, issue mutation/read
  semantics, retries/paging, issue/finding distinction, and non-authority warning.
- Unsafe: prohibited in every Surgeist-owned Rust surface.

## Tasks

### P08-C02-T01. Define closed semantic and protocol issue contracts

- Files/area: new private `src/coordination/issues.rs`, private module wiring,
  issue request/result/read view shapes in `src/coordination/role.rs`, focused
  model tests, and the directly coupled standalone-shape assertion in
  `src/coordination/mcp_tests/router_schema.rs` only.
- Intended outcome: one semantic model owns IssueId, bounded normalized content,
  priority/state/operation/history, transition/no-op rules, mutation commands,
  deterministic request keys, filters, and conversions from closed public shapes.
- RED evidence:
  - `issue_content_normalizes_and_enforces_exact_utf8_bounds` fails because no
    dedicated content types or 512/16,384/2,048-byte boundaries exist;
  - `issue_state_transition_matrix_is_closed_and_requires_reason` fails because
    issue states and transitions do not exist;
  - `issue_mutation_normalization_rejects_noops_and_server_owned_fields` fails
    because no normalized command boundary exists;
  - `issue_public_shapes_are_closed_tagged_and_bounded` fails because serde and
    compiled schemas expose no exact commands/queries/results.
- Acceptance criteria:
  - normalization and byte/control boundaries are exact for ASCII, multibyte,
    CRLF, tab/newline, empty, first-excess, and forbidden controls;
  - all and only specified state transitions succeed; self/unlisted transitions,
    empty reasons/comments, and no-op edits reject before storage;
  - public create has no issue ID and all results expose only server-derived
    identity/revision/cursor; every nested object denies unknown fields;
  - request-key framing distinguishes operation, path, cursor, issue, revision,
    and normalized content without JSON/key ambiguity;
  - no storage event, route, dependency, schema, lifecycle, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::issues::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema::issue_protocol_shapes_are_closed_tagged_and_bounded -- --exact --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: clean published P08-C01 and clean reviewed C02 planning.
- Intended commit: `feat(issues): define closed issue contracts`

### P08-C02-T02. Commit issue mutations and replay atomically

- Files/area: focused new issue mutation/orchestration module,
  `src/coordination/lifecycle/reducer/issues.rs`, minimal `lifecycle.rs` dispatch,
  `issue_storage.rs`, `transaction_boundary.rs`, and focused issue replay tests.
- Intended outcome: private create/edit/comment/transition operations commit one
  event/current/history/receipt/cursor result, recover exact retries, and replay,
  rebuild, purge, rollback, restart, and corruption boundaries deterministically.
- RED evidence:
  - `issue_mutations_commit_event_current_history_receipt_and_cursor_atomically`;
  - `issue_retry_is_byte_equal_and_changed_stale_intent_has_no_effect`;
  - `issue_transition_revision_cursor_and_comment_effects_are_exact`;
  - `issue_mutation_accepts_every_entity_state_without_lifecycle_effect`;
  - `planning_review_invalidation_does_not_modify_issue_state_or_cursor`;
  - `zero_cursor_first_create_succeeds_after_fresh_migration_rebuild_purge_and_reincarnation`;
  - `issue_rebuild_purge_and_corrupt_replay_are_fail_closed`;
  - `issue_interruption_and_lost_ack_recover_without_duplicates` each fails for
    absent event/reducer/orchestration behavior.
- Acceptance criteria:
  - attachment resolution covers P/I/S/C/T active/completed/archived rows and
    rejects malformed, missing, cross-workspace, or mismatched identities;
  - exact retry lookup precedes guards and returns stored bytes; changed old
    cursor/revision, overflow, no-op edit, invalid transition, or attachment
    mismatch writes no ledger/projection/receipt state;
  - each success advances revision/cursor once and records exact operation
    history/comment/state/priority effects; issues never change lifecycle/actions;
  - planning-review publication, invalidation, correction, and finding resolution
    do not alter current issues, history, receipts, revisions, or issue cursor;
  - before-commit failure rolls back everything; commit-before-response retry
    recovers; rebuild is byte-equivalent; purge/reincarnation removes authority;
  - a first create submitting cursor zero succeeds and returns cursor one after
    fresh bootstrap, exact v6 migration, exact v5 migration, full rebuild,
    workspace purge, and new workspace incarnation, with no stale receipt leak;
  - replay validates cursor/revision continuity, entity binding, transition,
    history, receipt, and workspace sequence before any projection mutation;
  - existing migration/rebuild/purge/planning-review suites remain green; no
    public route, dependency, schema, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::issue_tests::mutation -- --nocapture`
  - `cargo test --offline --locked --lib coordination::issue_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C02-T01.
- Intended commit: `feat(issues): persist atomic issue mutations`

### P08-C02-T03. Read cursor-pinned issue pages and history

- Files/area: new private `src/coordination/issue_status.rs`, read helpers in
  `issue_storage.rs`, compact rendering in `read_output.rs`, and focused reader
  tests.
- Intended outcome: one bounded reader returns canonical list/detail/history
  pages from one issue-cursor epoch with parsed hierarchy scope and exact detail
  attachment isolation.
- RED evidence:
  - `issue_list_filters_exact_and_descendant_scope_without_sibling_leakage`;
  - `issue_list_pages_limits_one_128_and_129_with_exact_total_and_cursor`;
  - `issue_page_rejects_cursor_drift_and_foreign_continuations`;
  - `issue_detail_requires_exact_attachment_and_pages_history`;
  - `zero_cursor_first_read_is_empty_after_fresh_migration_rebuild_purge_and_reincarnation`;
  - `empty_archived_and_task_scopes_have_exact_summary_json_parity` fail because
    no current/history reader exists.
- Acceptance criteria:
  - absent filters mean all; present empty/duplicate/unknown filters reject;
    exact and parsed-descendant scope never use textual prefix matching;
  - ordering, continuation membership, total, next token, and cursor rules are
    exact at 0/1/128/129 and stable across insertion order;
  - any intervening mutation rejects continuation before rows are returned;
  - a first read after fresh bootstrap, exact v6/v5 migration, rebuild, purge,
    and workspace reincarnation returns cursor zero, empty items, total zero,
    and no continuation before the corresponding first-create test advances it;
  - detail validates exact path before content/history; ancestor, descendant,
    sibling, and foreign workspace requests reveal no alternate content;
  - reader streams/counts in one deferred transaction and retains no more than
    the requested bounded page; summary reports every truncation/next fact;
  - no mutation, route, schema, dependency, dashboard, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::issue_tests::reader -- --nocapture`
  - `cargo test --offline --locked --lib coordination::read_output::tests::issue_reads_preserve_summary_json_cursor_and_truncation_facts -- --exact --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C02-T02.
- Intended commit: `feat(issues): read cursor-pinned issue pages`

### P08-C02-T04. Expose the two exact public issue tools

- Files/area: `role.rs`, `mcp.rs`, `tool_registry.rs`, direct MCP/router/role
  tests, runtime contract, and compiled conformance contract/oracle assertions.
- Intended outcome: `coordinator_issue` and `issue_read` expose the private
  mutation/reader through closed schemas, exact workspace authority, typed errors,
  truthful annotations/help, compact/JSON responses, and a 25-tool no-alias router.
- RED evidence:
  - `issue_tools_have_closed_inline_schemas_annotations_and_help` fails because
    neither route/descriptor exists;
  - `coordinator_issue_public_matrix_preserves_receipts_and_failures` fails for
    absent mutation transport;
  - `issue_read_public_matrix_preserves_scope_pages_and_formats` fails for absent
    read transport;
  - fixed registry/runtime/conformance inventory fails at 23 instead of 25.
- Acceptance criteria:
  - finalized router, `ToolName::ALL`, tools/list, CLI help, runtime contract, and
    compiled conformance agree on exactly 25 canonical methods with no aliases;
  - original 23 descriptors remain byte-equivalent; both additions are closed,
    fully inlined, correctly annotated, and have actionable compact help;
  - public P/I/S/C/T create/update/read behavior and archived/workspace isolation
    match direct service behavior; read format defaults to summary and JSON is
    structured-only;
  - stale cursor/revision maps deterministically to existing generation fields;
    invalid input, rejected scope, authority/not-found, retry, and backend errors
    retain exact structured framing and no unintended effect;
  - tests assert responses/persistence, not source text, plan IDs, inventory
    completion tokens, or scenario-name bookkeeping;
  - no `coordinator_reopen`, dashboard, dependency, schema, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::mcp::tests::issue_tools -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C02-T03.
- Intended commit: `feat(mcp): expose issue mutation and readback`

### P08-C02-T05. Align issue contract guidance and validation

- Files/area: exactly `.codex-plugin/plugin.json`, `README.md`,
  `docs/conformance.md`, `docs/mcp-reference.md`,
  `skills/coordination/SKILL.md`, and `checks/guidance-validation`.
- Intended outcome: durable repository/plugin guidance describes current v7,
  25 exact tools, issue/finding/task separation, retries, paging, nonblocking
  lifecycle semantics, and the requirement to convert issue intent into planning.
- RED evidence:
  - `checks/guidance-validation 172f7d3abb6717523688f2a4095f62bdde133612`
    fails on retired v6/digest/23-tool predicates and missing issue operations;
  - CLI/document readback finds no `coordinator_issue` or `issue_read` guidance.
- Acceptance criteria:
  - the validator proves the exact six-file task inventory, v7 identity/digest,
    25-tool compiled discovery/help, issue schema/help tests, executable CLI help,
    formatting/placeholders/links, and plugin JSON/skill validity;
  - README/MCP/conformance/plugin/skill agree on both tool responsibilities,
    exact retry versus changed stale requests, cursor-pinned pages, immutable
    attachment/history, archived support, and no lifecycle effect;
  - guidance distinguishes issues from findings/tasks/documents and says issue
    text is never implementation authority;
  - no dashboard/reopen/final-26 claim, profile change, source behavior,
    dependency, root artifact, or unsafe change.
- Exact commands:
  - `checks/guidance-validation 172f7d3abb6717523688f2a4095f62bdde133612`
  - `checks/plugin-validation`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_issue --help`
  - `cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C02-T04.
- Intended commit: `docs(mcp): document first-class issue operations`

## Completion

### Observable cycle acceptance

- Issues create/edit/comment/transition on every P/I/S/C/T state with immutable
  attachment/history, exact revision/cursor effects, receipts, and no lifecycle
  or planning-review coupling.
- Rebuild, restart, rollback, interruption, lost response, purge, reincarnation,
  overflow, stale guards, and corrupt replay preserve or fail closed exactly.
- List/detail/history readback is cursor-pinned, bounded, canonically ordered,
  parsed-scope isolated, filterable, and summary/JSON truthful.
- The exact public inventory is 25 with two closed issue tools, unchanged prior
  descriptors, direct/runtime/conformance agreement, and source-aligned guidance.
- Canonical v7 schema/digest/migrations, dependencies/features/MSRV, public Rust,
  dashboard, root artifacts, and existing product behavior remain unchanged;
  no Surgeist-owned `unsafe` exists.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::issues::tests -- --nocapture
cargo test --offline --locked --lib coordination::issue_tests -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::issue_tools -- --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/node-tests
checks/plugin-validation
checks/guidance-validation 172f7d3abb6717523688f2a4095f62bdde133612
git fsck --full --strict
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- coordinator_issue --help
cargo run --offline --locked --bin surgeist-agent-mcp -- issue_read --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
sh -c 'pattern='\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'
```

The configured generated-plans provider remains publication-stage-only. Final
evidence also includes the exact cycle diff, tracked inventory excluding ignored
`tmp/`, compiled schema/tool readback, task reviews, one clean holistic review,
and an exact owned-Rust unsafe scan.

### Handoff

Publish and remotely verify the clean C02 candidate from authority `main`.
Report candidate/remote SHA, exact 25-tool inventory and descriptors, issue event
and receipt vocabulary, revision/cursor and reader contracts, v7 digest
preservation, unchanged lifecycle/dependency/root effects, and C03's clean
parent-session foundation entry state.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  installed equivalent supplies the evidence.
- User-owned state overlaps an owned C02 path and cannot be isolated safely.
- Existing v7 columns cannot encode the specified normalized commands,
  receipts/history, or cursor/revision continuity without changing canonical v7.
- Workspace/path authority cannot admit archived entities without weakening
  cross-workspace isolation or leaking foreign issue existence.
