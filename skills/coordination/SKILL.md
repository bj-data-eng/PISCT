---
name: coordination
description: "Use for live path-driven PISCT coordination: starting or inspecting a project, selecting the next action, compiling role prompts, editing and publishing planning documents, running registered verification, submitting outcomes, generating plans, opening the dashboard, or performing an explicitly authorized administrative operation."
---

# PISCT Coordination Plane

Operate the callable coordination MCP by canonical `Pxx/Ixx/Sxx/Cxx/Txx`
paths. This skill grants plane-operation authority only, never product-code,
review-verdict, publication, purge, or direct-database authority.

## Authority And Admission

- Turso documents and immutable revisions own planning semantics; the append-only
  ledger owns accepted coordination history; rebuildable projections own current
  lifecycle, assignment, evidence, issue, and dashboard views.
- Git owns source objects, topology, history, and commit identity. Generated
  `plans/Pxx-*` files are deterministic projections, never planning or status
  authority. Accepted-tree repository policy owns available verification.
- The coordinator is the sole plane writer. Workers and reviewers are transient
  read-only clients. No role queries or edits storage directly.
- Every stateful call derives its workspace from the request's current trusted
  worktree map. A path, role, process directory, client label, or frozen prompt
  never supplies caller authority. The frozen prompt supplies task data and Git
  basis only after admission.
- Use the already-callable tools only. Do not configure a server, process,
  database, transport, or host registration. If an operation is absent, return
  the tool-unavailable blocker; do not reconstruct it from source or storage.

Contract identity is MCP `2026-07-28`, RMCP `=3.1.2`, workflow catalog v10,
persistence family `pisct:coordination:v12`, schema digest
`sha256:79842b1989042b5137c1512f40b0398c6f14856c9216a51126306ea42058bad6`,
`workflow_contract_digest`
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`,
and the exact 28-tool surface. The validated compiled source definition owns the
workflow digest and lifecycle-stage schemas.

The hierarchy is `Workspace -> Project -> Initiative -> Sequence -> Cycle ->
Task`. Lifecycle, prompt, verification, and submission tools accept complete
P/I/S/C/T **action paths**. Append `Vxx` only for immutable document revisions
used by `document_read` or returned evidence. Never dispatch a revision path,
internal ID, section number, record key, or repository path.

A workspace is a local coordination and concurrency partition identified by its
full `WorkspaceProvenanceKey`; display labels never authorize or select it. A
project is a logical planning scope independent of repositories, branches,
worktrees, tasks, and Codex projects. Multiple projects may target one repository,
but one canonical worktree may hold only one active assignment. Parallel writes
require independent actions, distinct registered worktrees, and disjoint scope.

## Choose The Operation

Use `tool_help` when an operation or parameter is unclear. Live discovery owns
tool schemas, result representations, bounds, continuations, retry details, and
error recovery; copy returned continuation and recovery requests exactly.

| Intent | Operation |
| --- | --- |
| Inspect workspace or scoped state | `coordinator_status` |
| Select or reserve eligible work | `coordinator_next` |
| Start or bind a project | `coordinator_start` |
| Compile current coordinator authority | `coordinator_prompt` |
| Compile worker or reviewer authority | `worker_prompt`, `reviewer_prompt` |
| Allocate one modeled entity | `coordinator_create` |
| Edit documents, declarations, or dependencies | `coordinator_edit` |
| Freeze a revision or record authorized publication | `coordinator_publish` |
| Run typed accepted-tree checks | `coordinator_verify`, `worker_verify`, `reviewer_verify` |
| Submit a bounded role outcome | `coordinator_submit` |
| Search or read documents | `document_search`, `document_read` |
| Search, create, read, or update issues | `issue_search`, `issue_create`, `issue_read`, `issue_update` |
| Reuse a completed generation | `coordinator_reopen` |
| Preview or apply deterministic plans | `coordinator_generate` |
| Validate a commit message | `commit_validate` |
| Obtain or copy the loopback UI URL | `dashboard_open` |
| Perform explicit recovery, import, or purge | `admin_correct`, `admin_import`, `admin_purge` |

## Canonical Lifecycle

1. For a new project, obtain the allocation cursor from unscoped
   `coordinator_status`, call `coordinator_create`, then call
   `coordinator_start` from the owner repository. For an existing project, start
   its path and name a separate execution workspace only when current evidence
   requires one. Start binds repository identity and execution workspace; it
   does not allocate, load policy, reserve work, or freeze Git basis.
2. Call `coordinator_next` in inspect mode at the smallest intended scope.
   Inspection is read-only. Copy one returned checkout request; checkout alone
   revalidates eligibility, registers the selected worktree when necessary,
   freezes Git basis, and reserves the action. Never choose an internal identity.
3. For coordinator work, call `coordinator_prompt`. For child work, dispatch the
   exact checked-in role profile with only `Assignment path: <action-path>` in a
   fresh context. The child calls its own prompt operation. A finding or revision
   path never substitutes for the action path.
4. Obey the frozen envelope. Coordinator actions use only its authorized create,
   edit, publish, verify, or generate operation. Workers implement and commit
   only their write scope, then call `worker_verify`; reviewers inspect read-only
   and call `reviewer_verify`. Child verification does not persist plane state.
5. The coordinator consumes the role result and calls `coordinator_submit` with
   the exact generation and context guards. The plane derives changed paths,
   Git spans, and attribution from the reserved worktree; agents never author
   that evidence.
6. Inspect again. Dependencies become eligible only after accepted task review.
   Review every completed task immediately rather than batching at cycle end.
   Read fresh state for each decision; never reconstruct it from chat, generated
   files, old responses, or local bookkeeping.

The nine checked-in profiles are source artifacts, not proof that the host can
dispatch them. When exact profile dispatch is rejected, return this diagnostic
exactly:

`P14-EXT01: this Codex host does not expose plugin-relative agent-profile registration, so exact PISCT profile dispatch is unavailable.`

Do not substitute a generic agent, copy profiles into a target
`.codex/agents/` directory, edit global Codex configuration, or add an installer
hook. Do not attempt registration or installation from a plane operation.

A newly launched PISCT server reopens valid durable state, but it cannot write on
or rebind an already-closed Codex stdio channel. The host must invoke its existing
MCP reload facility. Do not start a PISCT supervisor or promise automatic
reconnection. Report the blocker exactly:

`P14-EXT02: PISCT can reopen durable state, but cannot rebind an already-closed Codex stdio transport; the host must invoke MCP reload.`

Stale prompts, changed Git bases, superseded revisions, and mismatched worktrees
fail closed. Refresh the prompt or status and rebuild the guarded request; never
guess a generation or cursor. A returned child result releases its reservation,
and the next checkout creates a fresh generation. Administrative recovery never
substitutes for an ordinary return.

### Reviewed Sequence Declarations

At an existing sequence, one atomic `coordinator_edit` batch may declare, revise,
or remove cycles and add or remove task predecessors. Use the live allocation
cursor only when allocating. Publish the sequence document to freeze its exact
generation, revision, graph digest, and Markdown candidate; planning review
accepts or rejects that identity.

The accepted sequence planning review freezes this candidate. Every declared
predecessor must have accepted publication evidence; numeric path order creates
no edge. Independent ready cycles may proceed in parallel. A declaration is not
work, assignment, document, or file. Copy the exact ready `materialize_cycle`
request returned by inspection into `coordinator_create`. Any stale generation,
graph, predecessor, availability, or cursor writes nothing and requires fresh
inspection. A materialized declaration cannot later be revised or removed.

## Issues And Reuse

Search before creating an issue at the smallest useful scope. Issue mutations
use the returned workspace cursor and per-issue guards; preserve a normalized
request until its result is confirmed so an exact retry remains idempotent.
After a stale result, reread and rebuild from the returned guard. Batch
preflight is atomic.

Issues may attach to completed or archived entities, but issue text is neither a
finding, task, document, nor implementation authority. It never changes
lifecycle, eligibility, reviews, assignments, or planning evidence. Convert
accepted intent into canonical planning and task authoring before implementation.

Use `coordinator_reopen` only for direct reuse of one completed project,
initiative, sequence, cycle, or task. Read fresh scoped status, submit its exact
generation and one reason, and preserve the request for retry. The receipt owns
the reopened ancestors, invalidated reviews, reseeded actions, and retained
sibling proof. Reopen never allocates paths, rewrites immutable history, grants a
role, or implies planning, implementation, review, or publication authority.
Task reuse creates task-scoped work; sequence reuse returns to graph authoring
without revising materialized declarations. Complete every reseeded gate in
dependency order.

## Reviews, Documents, And Git

A planning reviewer evaluates only revision paths and section IDs in its frozen
snapshot. Submit one atomic authored decision: accepted with a clean planning
report, or changes requested with bounded findings tied to those exact frozen
targets. Preserve the complete request for idempotent retry; never alter an
occupied retry. Read authoritative history with `coordinator_status` review
records. The dashboard is a bounded current view, not review-history authority.

Task, cycle, initiative, project, planning, and integration reviews remain
distinct. A sequence receives planning review only. Review decisions never use
`completed`; their accepted or changes-requested disposition closes the decision.
A role result is evidence for coordinator submission, not a child plane mutation.

Use `document_search` before `document_read`; copy returned source and
continuation tokens exactly. Immutable revision sources remain stable while
draft guards stale after change. Create one child with `coordinator_create`, then
author it with a separate atomic section edit. Generated plans are applied only
from their matching preview.

Verification runs only registered providers from the accepted Git tree. Agents
never supply shell strings, executables, or replacement checks, and a worktree
edit cannot redefine its gates. Git evidence must prove ancestry, identity,
scope, planning/check freshness, and assignment ownership. The prompt's
`repository_basis.authorized_write_paths` is exact; absence is a contract
failure. Hook execution, signing, integrity checks, and push remain canonical Git
operations. Publication requires separate explicit authority and an unused
attestation; implementation or coordinator authority never implies it.

Registered verification selects the action's explicit profile: exact task
RED/GREEN and deterministic checks, affected cycle component unit plus necessary
focused integration, complete initiative repository gate, or project-finalization
SemVer/lockfile/manifest/generated-artifact/Git/publication checks. Reuse requires
the exact tree, planning snapshot, check-policy digest, and toolchain basis; no
path-impact graph is modeled.

Current status and dashboard projections expose bounded planning-session,
sprawl, resolution, cycle-cleanup, and project-finalization facts. These are
current read models only; closure events and receipts retain authority.

## Administration And Stop Conditions

- `admin_correct` performs only its modeled, guarded recovery. Returning or
  releasing a planning-review assignment creates no review decision or evidence.
- `admin_import` atomically accepts only its strict canonical project packet and
  complete allocation history. It is bootstrap, not ordinary authoring or
  migration.
- `admin_purge` destroys one whole workspace. Use it only when the user names the
  exact target and the tool's preview and confirmation contract passes.
- `dashboard_open` is URL-only and never launches a browser. For obtain/copy
  intent, return its URL. For explicit open/show intent, use an already-callable
  system-default-browser facility after retrieving the URL; never use the Codex
  embedded browser or panel. If that facility is unavailable, return the URL and
  the exact presentation blocker. Do not install an opener, invent a shell
  command, or start a development server. The loopback dashboard remains a
  read-only `GET`/`HEAD` surface with no alternate business, review, SQL, or
  mutation authority.

If a required tool is unavailable, Git basis conflicts with scope, a worktree is
reserved, or frozen evidence is stale, return the exact blocker. Never fall back
to manual coordination, direct storage, or generated-plan bookkeeping.
