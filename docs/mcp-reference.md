# Coordination MCP Reference

The running server is the schema authority. Tool definitions and annotations
live in [`src/coordination/mcp.rs`](../src/coordination/mcp.rs); public request and result models
are reexported by [`src/lib.rs`](../src/lib.rs). Every tool schema is fully
inlined before discovery.

## Tools

| Tool | Responsibility |
| --- | --- |
| `coordinator_start` | Validate accepted-tree policy and initialize the project lifecycle. |
| `coordinator_next` | Return or reserve the next dependency-eligible action. |
| `coordinator_prompt` | Compile the frozen coordinator prompt for one path. |
| `coordinator_edit` | Create one hierarchy entity or atomically edit structured sections and action dependencies. |
| `coordinator_publish` | Publish a revision, snapshot, lifecycle decision, or publication attestation. |
| `coordinator_verify` | Run and persist coordinator-owned verification evidence. |
| `coordinator_submit` | Apply a generation- and context-bound assignment outcome. |
| `coordinator_status` | Read current scoped lifecycle and assignment state. |
| `coordinator_generate` | Preview or commit generated plans from an exact snapshot. |
| `worker_prompt` | Read the frozen worker prompt. |
| `worker_verify` | Run bounded worker verification without writing coordination state. |
| `reviewer_prompt` | Read the frozen reviewer prompt. |
| `reviewer_verify` | Run bounded reviewer verification without writing coordination state. |
| `document_read` | Read one draft or immutable revision with bounded sections. |
| `document_search` | Search bounded headings and bodies under a canonical scope. |
| `commit_validate` | Validate a Surgeist commit message without reading Git or Turso. |
| `dashboard_open` | Return the service-owned loopback dashboard URL. |
| `tool_help` | Describe one operation from the exact finalized MCP router. |
| `admin_correct` | Apply one modeled recovery transition. |
| `admin_import` | Validate and atomically import the canonical bootstrap packet. |
| `admin_purge` | Preview or execute one confirmation-bound project purge. |

The inventory is fixed at twenty-one.

## Structured Authoring

`coordinator_edit` accepts either one standalone `create` object or one atomic
batch of document and dependency operations. Creation targets the exact new
initiative, sequence, cycle, or task path, requires `expected_generation: 0`,
and accepts only its normalized title:

```json
{
  "path": "P01/I02/S01/C01/T01",
  "expected_generation": 0,
  "create": {
    "title": "Incremental Authoring"
  },
  "document_operations": [],
  "dependency_operations": []
}
```

Creation cannot be combined with other edits. A later edit authors the new
document sections as one generation-guarded batch. An authored-planning
assignment may publish a replacement snapshot and submit against that snapshot;
all worker and reviewer assignments reject a changed planning snapshot.

## Request Repository Identity

Every path-based tool resolves the caller repository from
`_meta["x-codex-turn-metadata"]["workspaces"]`. The metadata must identify
exactly one absolute trusted Git worktree. The server validates it through
`gix`; it never treats the MCP process directory, plugin cache, repository
basename, project path, or reported metadata commit as repository authority.

The Git common directory selects the logical workspace. Assignment-bound calls
also require the exact caller worktree recorded in the frozen assignment basis.
`commit_validate`, `tool_help`, tool discovery, and widget resource discovery are
context-free.

## Read Modes And Errors

`coordinator_prompt`, `coordinator_status`, worker/reviewer prompts and
verification, document reads/searches, commit validation, dashboard opening,
and tool help
accept `ReadFormat`. Summary is the default. JSON returns the complete typed
result without duplicating it into text.

Expected domain failures are structured tool errors with a stable code, message,
retryability, path, and generation details where applicable. Protocol errors
represent transport or internal serialization failures.

Submitting `returned` preserves the completed attempt in the ledger and releases
its worktree reservation. The next `coordinator_next` at that scope atomically
creates a new assignment generation and compiles a fresh prompt. Ordinary
worker or reviewer iteration therefore requires no administrative correction.

## Widget Resource

The server advertises one MCP application resource:

```text
ui://surgeist/dashboard-launcher.html
```

Its MIME type is `text/html;profile=mcp-app`. `dashboard_open` carries the
resource metadata and returns only a canonical loopback URL owned by the
runtime.
