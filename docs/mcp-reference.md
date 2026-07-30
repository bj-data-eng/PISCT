# Coordination MCP Reference

The running server is the schema authority. Tool definitions and annotations
live in [`src/coordination/mcp.rs`](../src/coordination/mcp.rs); public request and result models
are reexported by [`src/lib.rs`](../src/lib.rs). Every tool schema is fully
inlined before discovery.

## Tools

| Tool | Responsibility |
| --- | --- |
| `coordinator_start` | Owner-select an execution workspace and atomically freeze the replayable lifecycle binding without Git work. |
| `coordinator_next` | Return or reserve the next dependency-eligible action. |
| `coordinator_prompt` | Compile the frozen coordinator prompt for one path. |
| `coordinator_create` | Allocate one server-owned project or authorized child path. |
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
| `document_read` | Read one draft or immutable revision with bounded sections. |
| `document_search` | Search bounded headings and bodies under a canonical scope. |
| `git_evidence` | Read bounded direct and recursive Git evidence for one canonical scope. |
| `commit_validate` | Validate a Surgeist commit message without reading Git or Turso. |
| `dashboard_open` | Return the service-owned loopback dashboard URL. |
| `tool_help` | Describe one operation from the exact finalized MCP router. |
| `admin_correct` | Apply one modeled recovery transition. |
| `admin_import` | Validate and atomically import the canonical bootstrap packet. |
| `admin_purge` | Preview or execute one confirmation-bound whole-workspace purge selected by project path. |

The inventory is fixed at exactly twenty-three (23) tools. This table is the
sole human-maintained inventory and is checked against the compiled
`ToolName::ALL` registry.

## Operation Help

Call `tool_help` with one exact operation name before inspecting implementation
or storage for usage. Compact output states parameters, accepted path kinds,
preconditions, effects, next action, recovery, one minimal JSON example, and
router behavior annotations. `"format": "json"` returns the exact finalized
descriptor exposed by `tools/list`.

For development of this crate, `surgeist-agent-mcp <operation> --help` renders
the same compact contract without opening Turso or starting the runtime. An
operation name without `--help` is rejected.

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

Every path-based tool resolves the caller repository from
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
`commit_validate`, `tool_help`, tool discovery, and widget resource discovery are
context-free.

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
