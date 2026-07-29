---
name: coordination
description: "Use for live path-driven Surgeist coordination: starting or inspecting a project, selecting the next action, compiling role prompts, editing and publishing planning documents, running registered verification, submitting outcomes, generating plans, opening the dashboard, or performing an explicitly authorized administrative operation."
---

# Surgeist Coordination Plane

Operate the local coordination MCP server by canonical `Pxx/Ixx/Sxx/Cxx/Txx` paths. This
skill owns plane operation only. It grants no product-code, review-verdict,
publication, purge, or direct-database authority.

## Authority

- Turso documents and their immutable revisions own planning semantics.
- The append-only command ledger owns accepted coordination history.
- Rebuildable projections own current lifecycle, assignment, evidence, and
  dashboard views.
- Git owns source objects, topology, repository history, and commit identity.
- `plans/Pxx-*` is a deterministic Git projection of one reviewed planning
  snapshot, never an editing surface or mutable status record.
- Repository policy and the accepted-tree `.surgeist/checks.json` own available
  verification.
- Focused skills own stable role discipline; frozen prompt envelopes own current
  task data, Git basis, checks, and return contracts.

The coordinator is the sole plane writer. Workers and reviewers are transient
read-only plane clients. Use MCP operations exclusively; never query or edit the
Turso file directly.

## User Runtime Boundary

For user-facing operation, `surgeist-agent` exists only as the installed Codex
plugin. Codex starts and owns its MCP process from the plugin registration. Open
the visual interface by calling `dashboard_open` against that process.

Codex may start a plugin process for each coordinator, worker, or reviewer
session. Processes for the same database converge automatically: one leader
owns Turso and the dashboard, and authenticated followers proxy their stdio MCP
transport to it. A follower never opens another database or dashboard. On
leader loss, followers exit so Codex can restart them against the surviving or
newly elected runtime. This requires no coordinator or user action.

Never ask or instruct a user to run Cargo, invoke the MCP binary or its
subcommands, set `SURGEIST_*` environment variables, choose a port, or manage a
server process. Direct Cargo, binary, and subcommand startup is permitted only
inside an explicitly authorized task developing or testing `surgeist-agent`
itself. It is development instrumentation, never a user runtime or fallback.

If the installed plugin process or tools are unavailable, report the exact
plugin startup or registration blocker. Do not start another process or
substitute a development checkout.

Only the coordinator may install or update the plugin or ask the user to restart
Codex. A worker or reviewer must return that requirement as a blocker. Install
only the reviewed, published artifact; make a required Codex restart the final
remaining action rather than continuing work against mixed plugin generations.

## Identity And Isolation

The hierarchy is:

```text
Workspace -> Project -> Initiative -> Sequence -> Cycle -> Task
```

Address every entity with its complete canonical path. P/I/S/C/T paths are
**action paths** and are the only paths accepted by lifecycle, prompt,
verification, and submission tools. Append `Vxx` only to form a **document
revision path**, and use that address only with `document_read` or as immutable
evidence returned by the plane. Never dispatch, infer, or call a role tool with
a document revision path. Internal UUIDs, section numbers, runtime record keys,
and repository paths are not the addressing surface.

A workspace is a local coordination and concurrency partition. A project is a
logical planning and review scope independent from repository, branch, worktree,
task, thread, or Codex-project identity. The installed MCP process runs from the
plugin cache; its process directory is never the target repository. Coordinator,
document, dashboard, and administrative operations resolve the caller's current
canonical Git worktree from per-request Codex workspace context. A worker or
reviewer call without that context resolves only one exact active assignment
matching its path and role across the shared plane; zero or multiple matches fail
closed. Its frozen assignment supplies the canonical worktree and Git basis.
Multiple projects may target one Git repository. One canonical worktree may have
only one active assignment; concurrent assignments in one repository require
distinct registered worktrees.

## Tool Discovery

The finalized router and `tools/list` own the exact no-alias operation inventory.
Treat any mismatch between discovery and an expected operation as a registration
failure. Compact text is the default for reads; request typed JSON only when the
current decision requires fields omitted from the compact view.

When an operation or parameter is unclear, call `tool_help` with its exact tool
name before acting. Its compact response states parameters, accepted path kinds,
preconditions, effects, next action, recovery, and a minimal example;
`format: "json"` returns the exact finalized descriptor exposed by `tools/list`.
Never inspect the plugin cache, repository source, or database to discover an
MCP contract.

## Normal Coordinator Flow

1. For a new project, call `coordinator_create` with no parent or authorization
   and the exact current workspace cursor; then call `coordinator_start` with
   the allocated project path. For an existing or imported project, call
   `coordinator_start` with only its path. Start validates the accepted-tree
   check declaration and never creates a project.
2. Call `coordinator_status` at the smallest sufficient canonical scope for a
   status-only decision.
3. Call `coordinator_next` with the intended scope. It returns the existing
   assignment or atomically selects and reserves one deterministic next action.
   No caller chooses or transports an internal identity.
4. For a coordinator action, call `coordinator_prompt` with the returned action
   path and obey its frozen envelope. For a child action, give a fresh required
   profile only an explicitly labeled `Assignment path: <P/I/S/C/T path>`; the
   child calls its own prompt tool. Finding locations and `Vxx` revision evidence
   never replace that assignment path.
5. Perform only the operation authorized by the envelope:
   `coordinator_create` with the prompt's exact creation context for one child,
   `coordinator_edit` for a typed document/dependency batch,
   `coordinator_publish` for an immutable revision, snapshot, or externally
   attested publication, `coordinator_verify` for persisted
   coordinator-gate evidence, or `coordinator_generate` for deterministic
   generated-plan preview/application.
6. Consume the role result and call `coordinator_submit` with the envelope's
   generation and context guards. Submission derives the repository observation,
   changed paths, commit span, and attribution from the reserved worktree. Never
   ask an agent to author that Git evidence.
7. Read fresh status or select the next action. Do not reconstruct state from
   chat, generated planning files, prior responses, or local bookkeeping.

Prompts and outcomes retain the exact assignment generation, planning revisions,
context digest, accepted check-set digest, and Git basis supplied by the plane.
A stale result fails closed and returns to the coordinator for a fresh action.
A returned result releases its reservation; the next `coordinator_next`
automatically creates and checks out a fresh generation. Do not use
administrative recovery for an ordinary worker or reviewer return.

Every completed implementation task is reviewed immediately. Its task-review
action must be accepted before any dependent task becomes eligible; never defer
task reviews until the cycle's implementations are complete. A reviewed
planning revision may interrupt implementation, but the plane invalidates only
actions whose frozen planning context changed and their dependent closure,
releases their reservations, and requires the replacement planning review before
work resumes.

## Role Flow

Workers receive one canonical task/action path, call `worker_prompt`, obey the
frozen envelope, implement and commit only its write scope, then call
`worker_verify` for non-persisting bounded evidence. They never mutate the plane,
publish, or choose another action. They do not need coordinator workspace
metadata: the exact active path and worker role resolve the assignment or return
an ambiguity blocker.

Reviewers receive one canonical review-action path, call `reviewer_prompt`, obey
the frozen envelope, inspect read-only, then call `reviewer_verify` for
non-persisting bounded evidence. They never mutate the plane, source, or Git.
They do not need coordinator workspace metadata: the exact active path and
reviewer role resolve the assignment or return an ambiguity blocker.

The coordinator dispatches every child with the exact checked-in custom profile
required by the prompt and uses a fresh context. A role result is evidence for
`coordinator_submit`; it is not a plane mutation by the child.

Workers and reviewers return any required plugin install, update, or Codex
restart as a blocker. Only the coordinator performs or requests that action.

## Documents, Verification, And Git

Use `document_read` for one bounded draft or immutable revision and
`document_search` for headings and bodies under the smallest canonical scope.
Section IDs are stable review anchors; displayed ISO 2145 numbers are derived.

Create one initiative, sequence, cycle, or task with `coordinator_create`, the
existing parent path, a normalized title, and the exact cursor and frozen
authorization returned by the current coordinator prompt. The server allocates
the new path. Author its document with a subsequent atomic section batch. An
authored planning assignment may publish and submit against the replacement
snapshot it created itself; every worker and reviewer remains bound to its
original frozen snapshot and fails closed when that snapshot becomes stale.

Verification runs only typed providers from the accepted Git tree. Agents never
supply shell strings, arbitrary executables, or replacement check definitions.
A mutable worktree edit cannot redefine its own gates. `worker_verify` and
`reviewer_verify` return evidence without persisting it; `coordinator_verify`
persists completed coordinator-gate evidence through the command boundary.

Git basis and spans come from the registered worktree. The plane verifies
ancestry, branch/worktree identity, clean assignment-owned scope, planning and
check-set freshness, and conflicting assignment ownership. Hook execution,
signing, explicit integrity checks, and push remain fixed canonical Git
operations. Publication requires an exact, caller-supplied, unused attestation;
implementation or coordinator authority never implies publication authority.
The prompt's `repository_basis.authorized_write_paths` is the exact enforced Git
write scope. Treat an absent field as a contract failure; never infer write scope
from the task path, repository layout, prior work, or source implementation.

## Administrative Boundary

- `admin_correct` performs only a modeled recovery transition guarded by exact
  path, generation, and context. It exposes no raw database mutation.
- `admin_import` accepts one strict canonical PISCT project folder as an atomic
  bootstrap. It validates the complete packet before writing, creates the
  hierarchy and immutable initial revisions in one transaction, and writes
  nothing on any error. It is not ordinary authoring or a history migration.
- `admin_purge` is destructive whole-workspace administration. Use it only when
  the user explicitly names the exact target and the tool's preview and
  confirmation contract is satisfied.

Use `dashboard_open` for the loopback visual front end. It grants no alternate
business rules or direct SQL surface.

If required tools are unavailable, the accepted Git basis conflicts with the
requested scope, one worktree is already reserved, or a frozen result is stale,
return the exact blocker. Do not fall back to manual planning or coordination.
