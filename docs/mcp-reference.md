# MCP Reference

This document maps the server's durable MCP responsibilities without copying
its generated request or response schemas. The tool router and annotations in
[`src/mcp.rs`](../src/mcp.rs), the typed contracts in
[`src/model.rs`](../src/model.rs) and
[`src/history_import.rs`](../src/history_import.rs), and the schemas exposed by
MCP tool discovery are authoritative for exact fields, enums, defaults,
requiredness, and structured results.

For product semantics, also see the [coordination model](coordination-model.md),
[storage and history](storage-and-history.md), and
[dashboard and launcher](dashboard-and-launcher.md).

## Transport And Read Modes

The server uses MCP over stdio JSON-RPC. Its read tools support a compact
human-readable summary and complete structured JSON. Summary is the default and
is intended for low-context inspection; request JSON when a decision needs a
field absent from the summary.

Summary output is one plain-text content block with tab-separated records.
Structured JSON is returned without duplicating it as text. Dynamic summary
values are escaped reversibly so tabs, line endings, controls, boundary
whitespace, empty strings, absent values, and empty lists remain
distinguishable. The canonical encoder and decoder live in
[`src/read_output.rs`](../src/read_output.rs).

The read-mode roster is:

- `validate_commit_message`
- `preview_repository_history_import`
- `get_review_commits`
- `get_work_queue`
- `get_workspaces`
- `get_workspace_cursor`
- `get_timeline`
- `get_coordination_runs`
- `open_dashboard`

The exact compact record layouts and JSON response shapes remain source-owned
and generated-schema-owned; they are intentionally not reproduced here.

## Tool Responsibilities

| Tool | Purpose |
| --- | --- |
| `validate_commit_message` | Validate authored message syntax without reading Git or coordination state. |
| `create_project` | Register an autonomous project and a repository unique within its workspace. |
| `create_initiative` | Create an ordered initiative under a project. |
| `publish_spec_revision` | Publish an immutable specification artifact revision and digest. |
| `create_sequence` | Create a sequence bound to an exact specification revision. |
| `create_cycle` | Create a cycle, optionally with ordered tasks and dependencies. |
| `add_task` | Add pending work to an open cycle and invalidate its current review. |
| `update_entity` | Move an entity to an unused same-parent path, retitle it, or both. |
| `set_entity_archived` | Archive or restore presentation while retaining history. |
| `adopt_spec_revision` | Change the revision a sequence adopts for future planning. |
| `rebase_cycle` | Rebind an open cycle while retaining it and invalidating its review. |
| `reopen_task` | Reopen completed work and active completed transitive dependents atomically. |
| `record_cycle_review` | Record holistic-review evidence for a complete open cycle. |
| `close_cycle` | Close a fully completed, reviewed, published, and attested cycle. |
| `check_out_next_task` | Atomically reserve the next eligible pending task. |
| `check_in_task` | Return reconciled checked-out or blocked work to pending. |
| `set_task_state` | Complete or block the currently checked-out task. |
| `record_git_commit` | Attribute a full Git object ID to one hierarchy entity. |
| `supersede_git_commit` | Retire a current attribution and optionally replace its SHA or target. |
| `get_review_commits` | Aggregate current Git attributions for a recursively inclusive review scope. |
| `get_work_queue` | Read hierarchy, current state, eligibility, blockers, and next work. |
| `get_workspaces` | Discover workspace IDs, cursors, and compact project metadata. |
| `get_workspace_cursor` | Read one workspace's sequence and incarnation without its hierarchy. |
| `purge_workspace` | Permanently remove one explicitly confirmed workspace partition. |
| `preview_repository_history_import` | Validate and resolve a complete format-3 history manifest without writes. |
| `apply_repository_history_import` | Apply an exact preview atomically as one event. |
| `get_timeline` | Read workspace or subject events in ledger order. |
| `create_coordination_run` | Create an optional run whose owner and participants share a workspace. |
| `set_coordination_run_state` | Advance an explicit run state. |
| `issue_handoff` | Issue a neutral handoff between run participants. |
| `publish_candidate` | Publish an immutable commit and report candidate for a handoff. |
| `set_handoff_state` | Accept, reject, integrate, or supersede a handoff. |
| `set_handoff_blocked` | Set or clear a reversible handoff blocker. |
| `get_coordination_runs` | Read runs, participants, handoffs, blockers, and candidates. |
| `open_dashboard` | Return and present the service-owned loopback dashboard URL. |
| `launch_dashboard` | Ask the bounded platform opener to open that service-owned URL. |

The source router is the final authority if this descriptive catalog ever
disagrees with runtime discovery.

## Normal Coordination Flow

Initial registration normally creates a project and initiative, publishes an
immutable specification revision, creates a sequence bound to that revision,
and creates its first cycle.

The coordinator then reads a fresh scoped queue, validates dependency
eligibility and assignment isolation, checks out the next task atomically, and
rereads state after each state-dependent transition. Workers and reviewers do
not write the coordination plane.

Ordinary mutation responses identify the immutable event and resulting
workspace cursor. Hierarchy events expose canonical subject paths; coordination
runs, handoffs, and candidates retain opaque IDs. Checkout and check-in do not
embed a mutable task snapshot. Read the projection again when current state is
required.

Queue summaries keep direct Git attribution at the level where it was recorded.
Use `get_review_commits` for recursive review scope, or request queue JSON when
the typed direct-attribution fields are needed.

## Errors And Retries

Expected domain failures are visible tool results with stable machine-readable
classification, retry guidance, and details. Protocol errors are reserved for
internal or transport-level failures. The generated output schemas and
[`src/mcp.rs`](../src/mcp.rs) own their exact shape.

Workspace mutations use optimistic sequence guards. A stale decision is
rejected rather than applied against changed state. A command ID is idempotent
only within its workspace and only for identical normalized input; a changed
payload under the same ID is rejected.

History import, purge, cycle review/closure, commit validation, and dashboard
launch add operation-specific constraints described in their focused documents
and source. Clients should consume MCP-discovered schemas instead of encoding a
prose copy of those contracts.

## Registration And Source Authority

The plugin's server registration is [`.mcp.json`](../.mcp.json). It invokes the
`surgeist-agent-mcp` binary with Cargo in offline, locked mode and permits only
the local database and loopback dashboard environment variables.

Public Rust entry points are reexported from [`src/lib.rs`](../src/lib.rs).
MCP tool definitions, descriptions, annotations, generated schema expansion,
resource metadata, and visible error mapping live in
[`src/mcp.rs`](../src/mcp.rs). Commit-message validation is implemented in
[`src/commit_message.rs`](../src/commit_message.rs).
