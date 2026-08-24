# PISCT Coordination Plane

`pisct` is the local coordination plane for PISCT work. It
serves typed MCP operations over stdio, stores structured PISCT documents and
current coordination state in local Turso, binds decisions to authoritative Git
observations, and serves one loopback dashboard and MCP widget.

The public Rust front door is [`src/lib.rs`](src/lib.rs). `CoordinationService`
and `CoordinationRuntime` are the only public server and runtime types. Backend types,
including the Turso store and `gix` integration, remain private.

## Authority

Turso owns:

- structured project, initiative, sequence, cycle, and task documents;
- immutable document revisions and generated planning snapshots;
- current planning session, lifecycle, assignment, dependency, finding, issue,
  verification, sprawl, resolution, cycle-cleanup, project-finalization,
  generation, publication, and purge state;
- receipt-backed issue mutations plus immutable issue attachment and history;
- append-only coordination and Git event ledgers; and
- rebuildable current-state projections.

Git owns repository identity and topology, accepted-tree check policy, branch,
HEAD, trees and commits, worktree status, changed paths, and publication facts.
The coordination plane records typed Git bases, spans, operations, and
attestations without replacing Git as source of truth.

Generated plans are derived from the accepted structured documents and an exact
planning snapshot. A canonical `plans/Pxx-*` project folder is a strict
bootstrap packet; that explicit-path packet enters coordination state only
through `admin_import`, not by editing Turso or maintaining a separate manual
workflow.

See [coordination authority](docs/coordination-authority.md), the
[MCP reference](docs/mcp-reference.md), [storage](docs/storage.md), the
[dashboard](docs/dashboard.md), and the
[MCP conformance harness](docs/conformance.md).

## Server-Owned Hierarchy

The current local schema identity is `pisct:coordination:v10`, with
compiled schema contract digest
`sha256:79842b1989042b5137c1512f40b0398c6f14856c9216a51126306ea42058bad6`.
Family metadata also stores `workflow_contract_digest` as
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`,
derived from the validated compiled definition in
[`src/coordination/workflow.rs`](src/coordination/workflow.rs).
A completely absent database family initializes directly as that exact catalog.
Every pre-v10, partial, extra, altered, future, unavailable, workflow-mismatched,
or corrupt family
fails closed without migration, reset, overwrite, or a published store/runtime
handle. Fresh workspace bootstrap creates its zero issue cursor with the
workspace projection in one transaction; rebuild reseeds it from replayed
workspaces, and purge removes it with every other workspace-owned issue row.
Ordinary hierarchy creation has one public operation,
`coordinator_create`; the server allocates the next canonical path and no caller
supplies a new code or path. Parentless project creation reads the current
allocation cursor from unscoped `coordinator_status`. Child creation copies the
exact authorization and live target allocation cursor from `coordinator_prompt`.

`admin_import` is the sole explicit-path creation surface. It accepts only a
strict manifest v2 packet, validates the complete allocation history, and
commits one receipt-backed import or no state. A successful create or import
advances the target workspace allocation cursor exactly once; document,
lifecycle, verification, and Git operations do not advance it.

### Reviewed Sequence Declarations

`coordinator_edit` authors a reviewed sequence graph at an existing S path. A
closed batch contains one through 128 `declare_cycle`, `revise_cycle`,
`remove_cycle`, `add_predecessor`, or `remove_predecessor` operations and may include
document edits in the same generation and transaction. The exact live workspace
cursor is required when any operation declares a cycle and must otherwise be
omitted. Task-only dependency operations are inapplicable to sequence authoring;
stale, invalid, or inapplicable batches write nothing. Success returns only the
`sequence_edited` path, generation, resulting workspace cursor, allocated paths,
and `sequence_digest`. Declarations reserve canonical cycle paths but create no cycle
entity, document, action, assignment, or file.

Publishing the S document revision freezes one candidate identity: sequence
generation, immutable revision path, graph digest, and deterministic Markdown
rendering. Planning review reads that exact frozen candidate; a clean decision
accepts that identity, while replacement authoring produces a different
candidate. Restart and projection rebuild reproduce the same graph and candidate,
and whole-workspace purge removes their ledger and projection rows. Publication
availability is an internal derived partition over explicit graph edges and
exact verified predecessor receipts. There is no public availability tool or
materialized availability authority.

Canonical Git common-directory identity derives the full `WorkspaceProvenanceKey`,
a `repo-sha256:` value with 64 lowercase hexadecimal digits. That full value
selects workspace state in APIs, dashboard routes, and structured results.
Human display labels never select state or establish authority. Linked
worktrees share one provenance key.

Every completed implementation task is reviewed immediately. A dependent task
remains ineligible until that task review is accepted.

## MCP And Dashboard Contract

The exact no-alias 28-tool inventory is stated once in the
[MCP reference](docs/mcp-reference.md) and checked against the compiled router.
Requests and results are typed Rust models with generated, fully inlined MCP
schemas. The concise reads `document_search`, `document_read`, `git_evidence`,
generation preview, `commit_validate`, and `tool_help` have one concise text
result and reject presentation selectors. Search emits copyable source/locator
rows and one complete `--next` JSON request; read emits exact byte-counted UTF-8
body frames. `tools/list` remains the descriptor/schema authority, while
`tool_help` provides semantic purpose, example, precondition, effect, recovery,
and related tools without a structured mirror or prescriptive next action.
Workspace, scope, and review-record status plus all three prompts are concise-only;
recovery status, verification, dashboard reads, and generation apply are structured-only.
Every successful operation has one canonical representation. The development binary exposes the same contract
through an operation name followed by `--help`. Role prompts and submissions retain their exact
generation and context digest.

`Cargo.toml` pins RMCP `=3.1.2`, disables default features, and enables
only `server`, `macros`, `transport-io`, and `schemars`. MCP `2026-07-28` is the
sole protocol. A client calls `server/discover`; `initialize`,
`notifications/initialized`, legacy `ping`, and `prompts/list` are unavailable.
Discovery returns the exact server information, instructions, tool/resource and
MCP Apps capabilities, `resultType: "complete"`, and private zero-TTL cache
hints documented in the MCP reference. Prompts are not advertised.

Every JSON-RPC request constructs a fresh `_meta` containing exact protocol
version and a `ClientCapabilities` object. Optional standard client information
is display/debug data only and never selects authority. Discovery, `tools/list`,
`resources/list`, the fixed launcher resource read, `commit_validate`, and
`tool_help` are context-free after request-metadata admission. The other 26 tools
also require exactly one current absolute Git worktree in
`_meta["x-codex-turn-metadata"].workspaces`; no request inherits metadata from a
prior call or process state. Request shape, method, metadata, and version failures
are partitioned as `-32600`, `-32601`, `-32602`, and `-32022` respectively.

Cancellation notifications are not requests and bypass request-metadata
admission.
They carry `requestId`, optional `reason`, and optional notification `_meta` only;
request-only protocol version, client capabilities, client information, or
worktree metadata are rejected. Valid cancellation notifications remain
context-free and open no store or Git state. Successful discovery, list,
resource, tool, and structured tool-failure results carry `resultType:
"complete"`.

Stateless request envelopes do not create a store per request. One elected leader
continues to own the v10 Turso writer and dashboard while authenticated followers
proxy requests. Request cancellation, stdin close, leader failure, replacement,
and verification cancellation synchronously reap or retain ownership until peers,
readers, leases, writers, and child processes are terminal. The v10 persistence
catalog and all 28 tool semantics are identical through leaders and followers.

At every review-decision boundary, `coordinator_submit` records one atomic
decision from the checked-out assignment. A frozen sequence candidate receives
planning review before its declaration graph can expose work; sequences do not
add a boundary or code-review level beside task, cycle, initiative, and project
review. An accepted decision uses `outcome.disposition:
"accepted"` with a clean `planning` or `boundary` report; a changes-requested
decision uses `outcome.disposition: "changes_requested"` with one through 64
findings. `completed` is forbidden for review assignments. Each planning finding
targets an immutable revision and section from the assignment's frozen planning
snapshot and carries a severity, bounded summary, and bounded detail. The server
normalizes finding order, owns evidence and finding identities, and returns a
`review_receipt` inside the complete submit receipt, including the frozen basis,
evidence identity, normalized finding identities and targets, invalidation, and
reseed effects.

Repeating the same normalized decision for the same path, generation, and
context digest returns the original byte-equivalent structured result, including
its cursor and identities. Changing the outcome or report for that occupied
retry key returns non-retryable `coordination_rejected` without mutation.
Invalid reports return non-retryable `invalid_input`; stale review-page cursors
return retryable `stale_review_cursor`. Domain failures use the structured
`ToolFailure` result with MCP `isError: true` rather than a protocol error.

Administrative `return_assignment` and `release_reservation` recovery for a
planning reviewer is deliberately report-free. It returns
`planning_review_administratively_returned`, creates no review evidence or
findings, and has no review receipt.

`coordinator_status` selects exactly one concern. `workspace`, `scope`, and
`review_records` are bounded concise-only reads; `recovery` is structured-only.
Scoped status and the dashboard include bounded current planning-session,
sprawl, resolution, cycle-cleanup, and project-finalization facts without
replacing their ledgers or receipts as authority.
Review-record pages pin independent finding and evidence traversal to one
`review_cursor`; omit the whole `page` object for the first page and copy the
complete `--next coordinator_status` request unchanged. A role mutation makes
that cursor stale and returns retryable `stale_review_cursor`.

The central loop is inspect, select, prompt, verify, submit, and inspect again.
`coordinator_next` inspection is read-only and returns every bounded eligible
task plus any current scope action and ready cycle-materialization affordance.
Checkout revalidates and reserves only the copied selection. Independent task
roots and independent ready cycles remain selectable while peers are in
progress; task dependencies wait for accepted review receipts, not implementation
completion. Boundary review closes at task, cycle, initiative, and project
levels as applicable; sequences are accepted planning and dependency-graph
authority, never an independent boundary-review level. A reviewed sequence
declaration becomes ready only after every declared predecessor is published
and remotely verified, then becomes cycle work through the exact `materialize_cycle`
request returned by inspection. Exact retries return the original receipt;
stale materialization bases write nothing and require fresh inspection.

The existing `scope.findings` list is a deterministic current-only prefix of at
most 128 rows. `finding_count` and `findings_truncated` describe the complete
current partition. Compact status reports those values plus current clean and
changes-requested evidence counts, while complete authored finding detail stays
in JSON review pages. The loopback dashboard remains a bounded, read-only
current-finding consumer. It is not authority for authored report history,
review cleanliness, paging, finding resolution, or submission.

### First-Class Issues

Issues are independent coordination records attached immutably to any existing
project, initiative, sequence, cycle, or task, including completed and archived
entities. Search before creating: `issue_search` performs literal,
ASCII-case-insensitive current-content search at one exact or descendant scope,
combines its closed filters, sorts the complete matching set deterministically,
and returns one concise page with at most one complete copyable `--next`
request. Omit `issue_cursor` and `after` on the first page; use both values from
the continuation exactly.

`issue_create` creates one through 512 ordered rows atomically. Every row carries
complete title, body, priority, labels, attributes, and references, while the
batch carries the current workspace issue cursor. Complete preflight precedes
allocation or writing. Success advances the issue cursor once and returns
recognizable summaries plus complete next mutation guards for every server-owned
issue identity.

`issue_read` takes one issue identity and returns its complete current content,
exact mutation guard, and an ascending immutable activity page of 1 through 128
rows as one closed structured result. The first page omits `activity_after` and
`issue_cursor`; a continuation repeats the pinned cursor and returned activity
position. `issue_update` applies one through 128 distinct issue rows atomically,
each with the current revision and one through 16 ordered edit, comment, or
transition actions. Complete preflight and receipt lookup precede all writes;
one invalid action rolls back the whole batch. Success advances each revision
per action and the workspace issue cursor once. Requests and successful results
are each limited to 1 MiB.

Receipt lookup precedes live concurrency guards. Repeating the same normalized
request therefore returns the original byte-equivalent result even after later
progress makes its submitted guards old. A changed request with a stale issue
cursor or revision returns retryable `stale_generation` with the current guard
and writes nothing. A mutation stales any outstanding search or activity
continuation; restart the read and rebuild a mutation only from returned guards.
Never guess a cursor or revision.

An issue is not a planning-review finding, lifecycle task, or structured
document. Findings remain immutable review evidence tied to frozen planning
revisions; tasks and documents remain the implementation authority.
Issue text is never implementation authority: convert accepted issue intent
into canonical planning or an eligible normalized one-task brief before
implementing it.
Creating, editing, commenting on, transitioning, or resolving an issue does not advance,
block, reopen, invalidate, or otherwise drive lifecycle, assignment, planning
review, finding, or action-eligibility state.

### Direct PISCT Reuse And Selective Reclosure

`coordinator_reopen` directly reuses exactly one closed project, initiative,
sequence, cycle, or task generation. Its closed request is `path`, positive
`expected_generation`, and a normalized nonempty `reason`. The complete
structured receipt identifies the selected kind and generation, containing
P/I/C reconciliation, invalidated reviews, deterministically reseeded actions,
and the exact `retained_sibling_receipt_count`. It never allocates a hierarchy
path, rewrites a document or Git object, or grants publication authority.

History stays immutable. Direct reuse marks only the selected current document
generation stale, opens only the containing C/I/P reconciliation required by
that selection, invalidates the exact affected closure, and preserves unrelated
accepted siblings. A reopened task returns to fresh task-scoped work; it does
not create parent implementation. A reopened sequence returns to reviewed
sequence authoring, may change only declarations that have not materialized,
and must carry its next immutable candidate through planning review.

Use the exact generation from fresh scoped status. Preserve the normalized
request until success is confirmed: an exact retry returns the byte-equivalent
receipt even after restart or later progress. A changed occupied request returns
non-retryable `coordination_rejected`; `stale_generation` or
`reopen_unavailable` requires fresh scoped inspection before rebuilding intent.
Reclose through fresh planning review where required, affected task and boundary
reviews in dependency order, generation, and explicit authorized publication.
Purge removes the whole workspace incarnation, including direct-reopen receipts.

### Dashboard Issue And Reconciliation Readback

The dashboard projects current issue summaries separately from review findings.
It sorts the complete selected set by state (`blocked`, `in_progress`, `open`,
`resolved`, `closed`), then priority (`critical`, `high`, `normal`, `low`),
updated role-event sequence descending, and canonical issue ID ascending. It
retains at most 100 summaries per project and 1,024 globally while reporting
exact pre-bound totals and truncation. Summaries contain attachment, title,
state, priority, revision, comment count, and updated sequence; complete current
content, mutation guards, and activity remain in `issue_read`.

The selected project shows bounded current reconciliation facts: selected path
and generation, open ancestor reconciliation, affected pending actions, and the
retained sibling count. It exposes no reopen eligibility or mutation affordance.
These issue and reconciliation views are loopback and read-only. Every dashboard
API route is a read-only `GET`/`HEAD` fact surface; it exposes no issue, document,
publication, review, materialization, or reopen mutation. `coordinator_reopen`
remains MCP-only.

The `dashboard_open` tool returns a service-owned loopback URL. A scoped URL
contains one full workspace provenance key, one project path, and one focus
path. The single MCP widget resource,
`ui://pisct/dashboard-launcher.html`, opens only a validated loopback URL
through the host link capability.

The package manifests are product source: `.mcp.json` registers the MCP server,
and `.codex-plugin/plugin.json` registers the bundled skills and MCP manifest.
MCP-facing custom profiles are maintained only under `agent-profiles/`; this
repository defines no second custom-profile directory.

Path-based calls resolve exactly one caller worktree from trusted request
metadata, validate it with `gix`, and map its Git common directory to the
logical workspace. Missing, malformed, non-Git, or ambiguous caller metadata
is rejected before mutation. The process directory, repository basename,
display label, and project code provide no caller authority.

## Verification

The package is `pisct 0.9.0`, compiled with Rust 1.97 and edition 2024.
`Cargo.toml` is authoritative for these values.

All commands use the checked-in lockfile and already-present dependencies:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
PISCT_CONFORMANCE_SCENARIO=atomic-issue-log-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
checks/guidance-validation 6da67c40de60c98c03f29597cbc91241e6da25d6
checks/plugin-validation
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin pisct-mcp
cargo run --offline --locked --bin pisct-mcp -- --help
cargo run --offline --locked --bin pisct-mcp -- coordinator_reopen --help
cargo run --offline --locked --bin pisct-mcp -- issue_create --help
cargo run --offline --locked --bin pisct-mcp -- issue_search --help
cargo run --offline --locked --bin pisct-mcp -- issue_read --help
cargo run --offline --locked --bin pisct-mcp -- issue_update --help
cargo run --offline --locked --bin pisct-mcp -- print-path
cargo doc --offline --locked --no-deps
```

`checks/node-tests` performs the locked offline release build, verifies the
current workspace executable, exports its absolute
`PISCT_MCP_BINARY` path, and then runs the Node suite. Direct Node test
invocations must provide that variable explicitly.

`checks/conformance-comprehensive` and `checks/conformance-stress` are fixed
locked offline gates for their corresponding ignored integration tests. The
accepted check policy requires each gate separately during holistic cycle review
and authorized publication.

PISCT-owned Rust forbids `unsafe` code.

The conformance guide documents current runner tiers, exact filtering, bounded
diagnostics, and cleanup from the executable harness. Scenario membership and
expected behavior come from current harness source, not a copied catalog or
planning ledger.

## Repository Boundary

This standalone, fresh-only repository owns the MCP implementation, local v10
storage contract, bundled guidance, profiles, UI assets, focused tests, and its
independent `main` candidate. Pre-P09 database families have no migration,
reset, alias, or compatibility mode. The repository adds no target-product
implementation, dependency, generated product API artifact, or alternate
presentation. The public exhaustive `ToolName` enum exposes the exact 28-operation surface,
including the four issue operations and direct P/I/S/C/T
reuse. PISCT derives product, language, package, workspace, integration,
generator, and hosting facts from each target repository's committed policy,
manifests, source, and configured checks; operating this plane requests no work
in another repository.
