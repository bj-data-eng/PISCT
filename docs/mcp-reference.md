# Coordination MCP Reference

The running server is the schema authority. Tool definitions and annotations
live in [`src/coordination/mcp.rs`](../src/coordination/mcp.rs); public request and result models
are reexported by [`src/lib.rs`](../src/lib.rs). Every tool schema is fully
inlined before discovery.

## Stateless Protocol

The server uses exact RMCP `=3.1.2` with default features disabled and only
`server`, `macros`, `transport-io`, and `schemars`. MCP `2026-07-28` is the sole
supported version. Clients call `server/discover`; the session-oriented
`initialize` and `notifications/initialized` methods, legacy `ping`, and
`prompts/list` are unavailable and return `MethodNotFound` (`-32601`) when called
as well-formed requests. The server advertises no prompts capability.

`server/discover` accepts no parameter beside required `_meta` and returns this
result, with object field order immaterial:

```json
{
  "resultType": "complete",
  "supportedVersions": ["2026-07-28"],
  "capabilities": {
    "tools": {"listChanged": false},
    "resources": {"subscribe": false, "listChanged": false},
    "extensions": {
      "io.modelcontextprotocol/ui": {
        "mimeTypes": ["text/html;profile=mcp-app"]
      }
    }
  },
  "_meta": {
    "io.modelcontextprotocol/serverInfo": {
      "name": "surgeist-agent-coordination",
      "version": "0.8.0",
      "title": "Surgeist Coordination Plane",
      "description": "Local path-driven role coordination and verification"
    }
  },
  "instructions": "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex workspace; carry returned guards across calls.",
  "ttlMs": 0,
  "cacheScope": "private"
}
```

Every JSON-RPC request independently supplies
`_meta["io.modelcontextprotocol/protocolVersion"]` as `"2026-07-28"` and
`_meta["io.modelcontextprotocol/clientCapabilities"]` as an MCP
`ClientCapabilities` object. Optional
`_meta["io.modelcontextprotocol/clientInfo"]` is an MCP `Implementation`; it is
self-reported display/debug information and never affects dispatch, workspace
selection, or authority. Protocol-valid extensions remain open where MCP types
are open, but `server/discover` params remain closed.

Admission order is request-object shape, method availability, metadata shape,
and supported version. The corresponding JSON-RPC errors are `InvalidRequest`
(`-32600`), `MethodNotFound` (`-32601`), `InvalidParams` (`-32602`), and
`UnsupportedProtocolVersion` (`-32022`). The unsupported-version error data is
exactly `{"requested":"received-version","supported":["2026-07-28"]}`, where
`received-version` is the submitted string. P09 has no
`MissingRequiredClientCapability` (`-32021`) case.

Discovery, `tools/list`, `resources/list`, read of
`ui://surgeist/dashboard-launcher.html`, `commit_validate`, and `tool_help` are
context-free after request-metadata admission. Every other tool independently requires
the one-worktree product metadata described below. A valid earlier call
supplies nothing to a later request.

Cancellation notifications are not requests and bypass request-metadata
admission. Their params carry required `requestId`, optional string `reason`, and
optional notification `_meta`. That `_meta` remains open to valid notification
extensions; request-only protocol version, client capabilities, client
information, or worktree metadata are rejected. A valid cancellation remains
context-free, opens no store or Git state, and receives no JSON-RPC response.
Successful discovery, tool-list, resource-list, resource-read, tool-call, and
structured tool-failure results carry `resultType: "complete"`; discovery and
resource/list results also carry `ttlMs: 0` and `cacheScope: "private"`.

## Tools

| Tool | Responsibility |
| --- | --- |
| `coordinator_start` | Owner-select an execution workspace and atomically freeze the replayable lifecycle binding without Git work. |
| `coordinator_next` | Return or reserve the next dependency-eligible action. |
| `coordinator_prompt` | Compile the frozen coordinator prompt for one path. |
| `coordinator_create` | Allocate one server-owned project or authorized child path. |
| `coordinator_reopen` | Open one eligible completed P/I/S/C parent for scoped additive reauthoring with exact generation and retry guards. |
| `coordinator_edit` | Atomically edit structured sections and action dependencies. |
| `coordinator_publish` | Publish a revision or snapshot, or prepare and attest a publication operation. |
| `coordinator_verify` | Run and persist coordinator-owned verification evidence. |
| `coordinator_submit` | Apply a generation- and context-bound assignment outcome. |
| `coordinator_status` | Read current scoped lifecycle and assignment state. |
| `coordinator_generate` | Preview or commit generated plans from an exact snapshot. |
| `worker_prompt` | Read the frozen worker prompt. |
| `worker_verify` | Run bounded worker verification without writing coordination state. |
| `reviewer_prompt` | Read the frozen reviewer prompt. |
| `reviewer_verify` | Run bounded reviewer verification without writing coordination state. |
| `document_read` | Read copied guarded selectors as outlines or exact UTF-8 body frames. |
| `document_search` | Search one closed basis and return copyable guarded locator pages. |
| `issue_create` | Atomically create one bounded ordered issue batch after complete authority and receipt preflight. |
| `issue_search` | Search current issue meaning with literal filters and return one concise deterministic page. |
| `issue_read` | Read one issue's complete current content, mutation guard, and bounded immutable activity. |
| `issue_update` | Atomically apply one bounded ordered issue update batch after complete authority and receipt preflight. |
| `git_evidence` | Read one selected direct or recursive captured Git aggregation. |
| `commit_validate` | Validate a Surgeist commit message without reading Git or Turso. |
| `dashboard_open` | Return the service-owned loopback dashboard URL. |
| `tool_help` | Describe one operation from the exact finalized MCP router. |
| `admin_correct` | Apply one modeled recovery transition. |
| `admin_import` | Validate and atomically import the canonical bootstrap packet. |
| `admin_purge` | Preview or execute one confirmation-bound whole-workspace purge selected by project path. |

The inventory is fixed at exactly twenty-eight (28) tools. This table is the
sole human-maintained inventory and is checked against the compiled
`ToolName::ALL` registry.

## Operation Help

Call `tool_help` with one exact operation name before inspecting implementation
or storage for usage. Its one semantic text result states purpose, a schema-valid
minimal example, precondition, effect, recovery, and related tools. It omits
schemas, descriptor mirrors, presentation selectors, and a prescriptive next
action; `tools/list` alone owns finalized closed schemas and annotations.

`document_search` accepts a closed basis/query/filter request and emits line-safe
copyable source/locator rows plus at most one complete `--next document_search`
JSON request. `document_read` consumes those selectors and emits minimal outlines
or exact byte-counted UTF-8 body frames; mutable guards stale while immutable
revision selectors remain stable. `git_evidence` requires exactly one
`direct|recursive` aggregation. Generation preview, `commit_validate`, and
`tool_help` return concise text only; generation apply stays structured. Status,
prompts, verification, dashboard reads, and apply remain explicitly
transitional until C07.

For development of this crate, pass one operation name followed by `--help` to
`surgeist-agent-mcp`. The binary renders the same compact contract without
opening Turso or starting the runtime. An operation name without `--help` is
rejected.

## Reviewed Sequence Declarations

`coordinator_edit` accepts `sequence_operations` only at an existing S path.
The closed one-through-128 operation union is `declare_cycle`, `revise_cycle`,
`remove_cycle`, `add_predecessor`, and `remove_predecessor`. Document operations may share
the batch and its live `expected_generation`; task-only dependency operations
are inapplicable and make the whole request fail with `invalid_input` and no
write. `expected_workspace_cursor` is required exactly when a declaration
allocates a canonical cycle path and must otherwise be omitted. A stale
generation or allocation cursor returns its typed stale failure without writes.

The sequence success branch is exactly `operation: "sequence_edited"`, `path`,
`generation`, `workspace_cursor`, `allocated_paths`, and `sequence_digest`; the alternative
document-edit receipt remains closed and distinct. A declaration reserves an
identity inside the reviewed graph but does not create lifecycle cycle work,
documents, actions, assignments, or files.

Publishing the sequence document freezes the candidate's exact generation,
immutable revision, graph digest, and deterministic Markdown rendering.
`reviewer_prompt` reads that identity, restart and rebuild preserve it, and a
clean planning-review submission accepts it exactly. Replacement authoring
supersedes the old candidate. Availability remains an internal derivation from
accepted explicit edges and exact verified predecessor receipts; the 28-tool
catalog deliberately has no availability or materialization operation.

## Completed-Parent Reauthoring

`coordinator_reopen` accepts a closed request containing one canonical P/I/S/C
`path`, the current nonnegative `expected_generation` from scoped
`coordinator_status`, and a normalized nonempty `reason` of at most 2,048 UTF-8
bytes. A task path, incomplete or archived parent, stale generation, foreign
workspace, active reauthoring session, or checked-out/blocked project assignment
is rejected without lifecycle, allocation, or session effect.

Success opens one receipt-backed, parent-scoped reauthoring session, advances
that parent's reopen generation once, sets project lifecycle to `reauthoring`,
and returns `parent_reopened` with the unchanged hierarchy allocation cursor.
Receipt lookup precedes live guards: an exact normalized retry returns the
original byte-equivalent result even after later lifecycle progress, while a
changed request must satisfy current state and a stale request returns
`stale_generation` without effect.

Call `coordinator_next` at the reopened parent or project and then
`coordinator_prompt`. The frozen scope permits one complete additive descendant
branch. P requires `I/S/C/T`, I requires `S/C/T`,
S requires `C/T`, and C requires `T`. The author must publish a complete
replacement planning snapshot. Replacement planning review and reconciliation
preserve unaffected accepted history, create work for new tasks, and reopen the
affected closure: cycle holistic review, containing initiative sprawl/SemVer,
project generation, and authorized publication as applicable. Publication still
requires its ordinary explicit authority; reopen and implementation operations
cannot publish.

For repeated eligible one-task briefs, reuse one persistent project. Normalize
the accepted brief, reopen the smallest appropriate completed P/I/S/C parent,
author one complete single-task descendant branch, review the replacement,
execute only new or affected work, and complete authorized publication. Prior
briefs, revisions, reviews, Git evidence, allocations, and publications remain
immutable history. An issue can inform this resolution, but issue text is not
implementation authority; first resolve it into canonical planning or the
eligible normalized brief.

## First-Class Issues

Search before creating. `issue_search` requires one existing P/I/S/C/T `scope`,
an explicit `include_descendants`, `sort`, and `limit`, and accepts closed
optional literal query, state, priority, label, and scalar-attribute filters.
Literal matching is ASCII-case-insensitive and treats `%` and `_` as ordinary
characters. The complete filtered set is ordered before pagination. A first
request omits both `issue_cursor` and `after`; a later page uses the complete
copyable `--next issue_search` request. The result is concise text only.

`issue_create` accepts `expected_issue_cursor` and one through 512 ordered
`rows`. Each row contains an immutable P/I/S/C/T attachment plus complete title,
body, priority, labels, attributes, and file/commit/issue/hierarchy/HTTPS
references. Attachments include completed and archived entities. The server
allocates UUIDv7 identities only after request-local authority and complete
structured receipt preflight. One failed row writes nothing; success advances
the workspace issue cursor once and returns ordered recognizable summaries with
complete next mutation guards.

`issue_read` accepts one server-owned `issue_id`, a limit from 1 through 128,
and optional activity continuation fields. It authorizes the immutable
attachment before returning the issue's complete current title, body, state,
priority, labels, attributes, references, exact mutation guard, and ascending
immutable activity. The first request omits `activity_after` and `issue_cursor`;
a later page repeats the pinned cursor and returned activity position. Its one
representation is a closed structured result without duplicate text.

`issue_update` accepts `expected_issue_cursor` and one through 128 distinct issue
rows. Each row carries its current positive `expected_revision` and one through
16 ordered closed actions: `edit`, `comment`, or `transition`. Edit replaces any
present complete content field and rejects a no-op. Comments append bounded
immutable bodies. Transitions use one closed state plus a non-empty reason.
Request-local authority, every guard, every action, and the complete receipt are
preflighted before writing. One failing action rolls back the whole batch;
success advances each issue revision once per action and the workspace cursor
once. Requests and successful structured results are each limited to 1 MiB.

Priority is one of `low`, `normal`, `high`, or `critical`. State is one of
`open`, `in_progress`, `blocked`, `resolved`, or `closed`. Later mutation cannot
move an issue from its immutable attachment.

The request receipt is resolved before live cursor and revision guards. An
exact normalized retry returns the original byte-equivalent result. A changed
request using an old issue cursor or revision returns retryable
`stale_generation` with the current complete mutation guard and no effect.
Exact retry remains byte-equivalent after unrelated progress. Any mutation
stales an outstanding search or activity continuation before partial rows are
returned; restart from the supplied fresh first-page request. A stale, no-op,
invalid transition, unauthorized attachment, or malformed request writes
nothing.

Issues, planning-review findings, tasks, and documents are distinct. Findings
are immutable reviewer evidence against frozen revisions. Tasks and structured
documents own lifecycle and implementation direction. Issue text is never
implementation authority; translate accepted issue intent into canonical
planning and task authoring before implementation. Issue creation, editing,
comments, transitions, and reads do not advance, block, reopen, invalidate, or
otherwise change lifecycle, assignments, action eligibility, planning-review
evidence, or findings.

## Structured Authoring

`coordinator_create` allocates the next canonical path; callers never choose its
numeric code. Omit `parent` and `authorization` only for project creation and
copy the current allocation cursor from unscoped `coordinator_status`. Child
creation uses the exact authorization and live target allocation cursor from
the current eligible `coordinator_prompt` creation context:

```json
{
  "parent": "P07/I02/S01/C01",
  "title": "Incremental Authoring",
  "expected_workspace_cursor": 7,
  "authorization": {
    "path": "P07",
    "generation": 1,
    "context_digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
  }
}
```

After `stale_generation`, refresh only through the same unscoped status or
eligible coordinator prompt and retry with the newly observed cursor; no caller
guesses it. An exact retry returns the same five-field result: inferred kind,
allocated path, resulting cursor, full actor `WorkspaceProvenanceKey`, and full
target `WorkspaceProvenanceKey`. A later `coordinator_edit` authors the new
document sections as one generation-guarded batch. An authored-planning
assignment may publish a replacement snapshot and submit against that snapshot;
all worker and reviewer assignments reject a changed planning snapshot.

`admin_import` is the sole explicit-path creation surface. It accepts strict
generated-plans manifest v2, including retired allocation history, and applies
one receipt-backed transaction or no state.

## Structured Planning-Review Decisions

`coordinator_submit` changes a planning-review assignment only through one of
two closed authored decisions. Both require `summary` to be omitted or JSON
null. A normal clean flow first submits `completed` without a report, then
submits the accepted clean decision against that completed assignment. A
changes-requested decision returns the checked-out assignment directly.

| Outcome | Required report | Result detail |
| --- | --- | --- |
| `accepted` | `{"disposition":"clean","findings":[]}` | `clean` |
| `returned` | `changes_requested` with one through 64 closed finding objects | `changes_requested` |

Each changes-requested finding requires `revision_path`, `section_id`,
`severity`, `summary`, and `detail`. Severity is `low`, `medium`, `high`, or
`critical`. Obtain each immutable revision path and section ID from the
reviewer's frozen planning snapshot and its immutable documents. Do not invent
an identifier, select an equal-looking section outside that snapshot, or submit
an internal evidence, finding, assignment, or snapshot identity.

The server normalizes newlines and finding order, rejects duplicate revision and
section targets, and binds the report to the frozen candidate. Summary text is
trimmed and limited to 512 UTF-8 bytes. Detail is limited to 16,384 UTF-8 bytes
after CRLF and CR normalization to LF. The complete normalized report is limited
to 1 MiB. A clean report must have no findings; a changes-requested report must
have at least one.

Success returns the ordinary `OperationResult` plus this closed receipt shape:

```text
review_report: {
  evidence_id: server-owned canonical UUID,
  snapshot_id: server-owned canonical UUID,
  disposition: clean or changes_requested,
  finding_ids: server-owned UUIDs in normalized order
}
```

The receipt fields are non-null when present, and clean has an empty
`finding_ids` array. Repeating a semantically equal request for the same path,
generation, and context digest returns the original byte-equivalent structured
result, including its cursor and identities. Wire-order changes alone do not
change the normalized request. A changed outcome, severity, text, or target for
that occupied retry key returns non-retryable `coordination_rejected` without
effect.

Missing, forbidden, mismatched, duplicate, out-of-snapshot, or out-of-bounds
report content returns non-retryable `invalid_input` without effect. Domain
failures are MCP tool results with `isError: true` and a bounded structured
`ToolFailure`; parameter-decoding failures remain protocol errors.

`admin_correct.return_assignment` and `admin_correct.release_reservation` are
separate report-free recovery operations. When either returns a mutable
planning-review assignment, the result operation is
`planning_review_administratively_returned`; the transition records no review
disposition, evidence, findings, or review receipt. Administrative recovery is
not a substitute for an authored reviewer decision and does not gain exact
receipt retry semantics.

## Scoped Review Readback

Scoped JSON `coordinator_status` accepts this optional closed page input:

```json
{
  "path": "P07/I02",
  "format": "json",
  "review_page": {
    "finding_after": null,
    "evidence_after": null,
    "limit": 128,
    "review_cursor": null
  }
}
```

Omitting `review_page` or sending JSON `null` uses the values shown above. A
non-null page is forbidden for compact status and pathless workspace discovery;
limits outside 1 through 128, non-canonical lowercase UUIDs, item cursors without
a review cursor, and cursors outside the selected parsed hierarchy scope return
non-retryable `invalid_input` without mutation.

The response adds `scope.review_records.review_cursor` and independent
`findings` and `evidence` pages. Each page contains `items`, a total that ignores
its item cursor, and nullable `next_after`. Continue both walks with the returned
review cursor. A still-current cursor with both item cursors null restarts the
walk; after any role-ledger mutation, `stale_review_cursor` is retryable and the
caller must request a fresh first page.

Finding items include complete authored summary/detail, current or invalidated
state, nullable legacy assignment/evidence links, and nullable planning-only
snapshot/revision/section bindings. Evidence items expose disposition, state,
and only the report-linked finding IDs that belong to the selected scope, in
report order. Linked changes-requested evidence follows its matching report
links. Authored clean evidence belongs to its frozen candidate snapshot and
every selected descendant scope. Historical unlinked evidence belongs only to
its exact snapshot scope and never receives an inferred association. Workspace,
project, and sibling records remain isolated.

`scope.findings` keeps its existing item shape and deterministic current-only
order, but is now an at-most-128 prefix. `finding_count` is the complete current
count and `findings_truncated` says whether the prefix is partial. Compact status
adds only current finding count/shown/truncation and current clean and
changes-requested evidence counts; it does not emit authored detail. Complete
text is available through the JSON pages. These reads expose the current
planning-review projection
and the records created by structured planning-review submission. The dashboard
remains a bounded current-finding consumer; it is not authority for report
history, review cleanliness, page traversal, finding resolution, or mutation.

## Project Start And Execution

`coordinator_start` is owner-only. Its request is a project path plus optional
`execution_workspace`; omitted or JSON `null` selects the owner, while a
canonical `WorkspaceProvenanceKey` selects one active executor:

```json
{
  "path": "P07",
  "execution_workspace": "repo-sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
}
```

The first start appends one atomic `ProjectStarted` event that freezes the
executor workspace ID, incarnation, provenance, canonical repository, and
stable repository identity. Start does not load check policy, inspect or
register a worktree, or freeze Git/prompt basis; its context digest is null and
the allocation cursor is unchanged. An exact repeated selection is idempotent
only while that same frozen workspace incarnation remains active. A different
selection is rejected before lookup, and a purged or replaced matching executor
is stale.

The selected execution repository performs policy loading, worktree
registration, Git-basis capture, and assignment checkout on its first eligible
`coordinator_next`. Path-based calls check replayed foreign bindings before
local same-path fallback: one exact foreign owner wins, multiple exact owners
are denied, and any stale foreign identity fails closed without checkout or
local fallback.

## Request Repository Identity

Every stateful tool resolves the caller repository from
`_meta["x-codex-turn-metadata"]["workspaces"]`. The metadata must identify
exactly one absolute trusted Git worktree. The server validates it through
`gix`; it never treats the MCP process directory, repository basename, display
label, project path, or reported metadata commit as repository authority.

The canonical Git common directory derives the full
`repo-sha256:<64-lowercase-hex>` `WorkspaceProvenanceKey` that selects the
logical workspace. Display labels remain human text only. Assignment-bound
calls also require the exact caller worktree recorded in the frozen assignment
basis.
Every assignment prompt exposes the enforced repository-relative write roots as
`repository_basis.authorized_write_paths`; compact prompts render the same list.
Workers must choose changed paths from that field, and submission rejects every
derived commit path outside it.
Worker and reviewer prompt/verify calls require this same fresh workspace
metadata; an assignment path and role never replace current caller authority.
Only the context-free set in the Stateless Protocol section may omit it.

## Shared Runtime Cleanup

Protocol statelessness preserves one leader-owned Turso v8 writer and dashboard.
Authenticated followers proxy each self-describing request and never open a
second store. Request cancellation is a distinct notification contract and does
not carry request-only protocol/capability fields or workspace authority.
Cancellation, stdin close, peer failure, leader shutdown/drop, replacement,
verification cancellation, and timeout retain ownership until every accepted
peer, pipe reader, transaction, lease, writer, and child process is terminal.
Successful replacement leaves no owner from the old runtime generation.

## Read Modes And Errors

`coordinator_prompt`, `coordinator_status`, worker/reviewer prompts and
verification, document reads/searches, Git evidence, commit validation,
dashboard opening, and tool help accept `ReadFormat`. Summary is the default.
JSON returns the complete typed result without duplicating it into text.

Expected domain failures are structured tool errors with a stable code, message,
retryability, path, provenance, and generation details where applicable.
Closed-schema and wrong-JSON-type requests are rejected during MCP parameter
decoding before domain handling and have no structured domain failure.

Submitting `returned` preserves the completed attempt in the ledger and releases
its worktree reservation. The next `coordinator_next` at that scope atomically
creates a new assignment generation and compiles a fresh prompt. Ordinary
worker or reviewer iteration therefore requires no administrative correction.
Every completed implementation task is reviewed immediately; a dependent task
cannot become eligible from an unreviewed completion.

## Widget Resource

The server advertises one MCP application resource:

```text
ui://surgeist/dashboard-launcher.html
```

Its MIME type is `text/html;profile=mcp-app`. `dashboard_open` carries the
resource metadata and returns only a canonical loopback URL owned by the
service. A scoped URL contains one full workspace provenance key, one canonical
project path, and one owned focus path.
