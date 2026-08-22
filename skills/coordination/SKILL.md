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
- The local store uses exact `surgeist-agent:coordination:v8`, with compiled
  schema contract digest
  `sha256:b63a85cd149be8a15099263666e6990b6c33ed78efe8c8f481c430f1812a6047`.
  A completely absent database family initializes directly as that exact
  catalog. Every pre-v8, partial, extra, altered, future, unavailable, or corrupt
  family fails closed without migration, reset, overwrite, or a published store
  or runtime handle. Fresh workspace bootstrap and rebuild seed one zero issue
  cursor per workspace; purge removes every workspace-owned issue row so a new
  incarnation starts at zero.
- Rebuildable projections own current lifecycle, assignment, evidence, issue,
  and dashboard views.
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

## MCP Surface Boundary

This skill begins with the finalized coordination tools already callable in the
current host context. It configures no MCP server, process, database, transport,
or host registration. If a required operation is absent, return the exact
tool-unavailable blocker without reconstructing the contract from source or
storage. Open the visual interface only through `dashboard_open`.

The registered server uses RMCP `=3.1.2` and MCP `2026-07-28`. Hosts discover it
with `server/discover`; there is no initialization session, legacy ping, or
prompts surface. Every request carries fresh standard protocol-version and
client-capability metadata. Optional client information is display/debug data,
not authority. Discovery, `tools/list`, `resources/list`, fixed launcher-resource
read, `commit_validate`, and `tool_help` are context-free after request-metadata
admission. Every other tool carries exactly one current trusted worktree map on
that same request. Never rely on an earlier call, stream, process directory, or
client label to supply protocol or workspace authority.

Cancellation notifications are not requests and bypass request-metadata
admission. They carry required `requestId`, optional `reason`, and optional
notification `_meta`; request-only protocol version, client capabilities, client
information, or worktree metadata are rejected. Valid cancellation remains
context-free and opens no store or Git state. Successful MCP results use the
complete result envelope; discovery and resource reads are private and
immediately stale.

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

A workspace is a local coordination and concurrency partition. Its canonical
Git common directory derives the full `WorkspaceProvenanceKey`,
`repo-sha256:<64-lowercase-hex>`. APIs, structured results, dashboard routes,
receipts, and authorization use that full value. Workspace display labels are
human text only and never authority or selectors.

A project is a logical planning and review scope independent from repository,
branch, worktree, task, thread, or Codex-project identity. The MCP process
directory is never the target repository. Every stateful operation, including
worker and reviewer prompt/verify calls, resolves the caller's current canonical
Git worktree from per-request Codex workspace context. An exact path, role, or
frozen assignment never substitutes for request-local caller authority. The
frozen assignment supplies the canonical worktree and Git basis only after
admission. Multiple
projects may target one Git repository. One canonical worktree may have only
one active assignment; concurrent assignments in one repository require
distinct registered worktrees.

## Tool Discovery

The finalized router and `tools/list` own the exact 28-tool surface with no aliases.
Treat any mismatch between discovery and an expected operation as a contract
failure. Every operation has one fixed concise or structured representation;
there is no caller-selected read format, alternate output, or transitional
compact view. Copy the returned continuation or recovery exactly.

When an operation or parameter is unclear, call `tool_help` with its exact tool
name before acting. Its concise response states purpose, a minimal example,
precondition, effect, recovery, and related tools without a structured mirror or
prescriptive next action. `tools/list` alone exposes the finalized descriptor.
Never inspect repository source or the database to discover an MCP contract.

## First-Class Issue Flow

Search before creating. Call `issue_search` at the smallest exact P/I/S/C/T
scope, opt into parsed descendants only when needed, and combine its closed
literal content, state, priority, label, and scalar-attribute filters. `%` and
`_` are literal characters and matching is ASCII-case-insensitive. Omit
`issue_cursor` and `after` on the first page; copy the complete `--next
issue_search` request unchanged. The result is concise text without a structured
mirror.

Use `issue_create` for one through 512 complete ordered rows on existing
P/I/S/C/T attachments, including completed or archived entities. Supply the
current workspace issue cursor plus each row's title, body, priority, labels,
attributes, and references. Complete preflight makes the batch all-or-nothing.
Success returns recognizable summaries and a complete next mutation guard for
every allocated server-owned issue identity.

Use `issue_read` with one issue identity to obtain complete current content, its
exact mutation guard, and ascending immutable activity in pages of 1 through
128. Omit `activity_after` and `issue_cursor` on the first page; repeat the
returned cursor and activity position for continuation. Its one representation
is a closed structured result.

Use `issue_update` for one through 128 distinct issues with the workspace cursor,
each current positive revision, and one through 16 ordered edit, comment, or
transition actions per issue. Complete authority, guards, actions, and receipt
preflight make the batch atomic; one failed action rolls back every row.
Preserve a normalized create or update request until its response is confirmed:
an exact retry returns the original byte-equivalent receipt after later progress.
A changed stale request returns retryable `stale_generation` without effect;
re-read and rebuild only from the returned mutation guard. Any mutation stales
outstanding search and activity continuations. Requests and successful results
are each limited to 1 MiB.

An issue is not a planning-review finding, task, or document. Findings remain
immutable review evidence, while tasks and structured documents own lifecycle
and implementation direction. Issue text is never implementation authority.
Convert accepted issue intent into canonical planning and task authoring before
implementation. No issue mutation advances, blocks, reopens, invalidates, or
otherwise changes lifecycle, assignments, action eligibility, planning-review
evidence, or findings.

## Direct PISCT Reuse

Use `coordinator_reopen` only to reuse one closed project, initiative, sequence,
cycle, or task generation. Read fresh scoped `coordinator_status`, then submit
the exact canonical `path`, positive `expected_generation`, and one normalized
reason. Preserve that request until its response is confirmed. An exact retry
returns the byte-equivalent receipt after progress or restart; a changed
occupied request returns non-retryable `coordination_rejected`. After
`stale_generation` or `reopen_unavailable`, inspect the returned scope and
rebuild intent from current authority. Never guess a generation.

Read the complete receipt. `opened_reconciliation` contains only the necessary
containing C/I/P ancestors, `invalidated_reviews` and `reseeded_actions` define
the affected closure, and `retained_sibling_receipt_count` proves unrelated
accepted work remains current. Direct reuse never allocates a path, rewrites
immutable documents, reviews, Git spans, or publications, or grants another
role. Task reuse creates only fresh task-scoped work, never parent
implementation. Sequence reuse returns to reviewed graph authoring; do not
revise or remove a declaration that has materialized as a cycle.

Inspect the smallest selected scope and follow only fresh guarded actions.
Complete replacement planning review where required, affected implementation
and task review, containing cycle and initiative/project boundary reviews in
dependency order, generated planning, and explicit authorized publication.
Reopen, authoring, implementation, review, and publication authority remain
distinct. Keep reusable project history immutable; issue text can inform a new
canonical planning decision or normalized one-task brief but is never direct
implementation authority.

## Normal Coordinator Flow

1. For a new project, call `coordinator_create` with no parent or authorization
   and the exact current allocation cursor from unscoped
   `coordinator_status`; then call `coordinator_start` with the allocated
   project path from its owner repository. For an existing or imported project,
   the owner calls `coordinator_start` with its path and, only when execution
   belongs in another active repository, that repository's exact
   `WorkspaceProvenanceKey` as `execution_workspace`. Omission or JSON `null`
   selects the owner. Start freezes the execution workspace/incarnation and
   repository identity atomically; it never creates a project, loads policy,
   registers a worktree, or freezes Git basis.
2. Call `coordinator_status` with exactly one `workspace`, `scope`,
   `review_records`, or `recovery` concern. The first three are bounded
   concise-only results; recovery is structured-only. Copy complete `--next`
   continuation requests unchanged.
3. Call `coordinator_next` in `inspect` mode at the smallest intended scope.
   Inspection never mutates and returns all bounded eligible tasks, the current
   scope action, and ready cycle-materialization affordances. Select one copied
   checkout request; checkout alone revalidates and reserves that action.
   The selected execution repository makes this call; its first eligible
   checkout loads accepted-tree policy, registers that exact worktree, and
   freezes Git basis. Path calls select one exact foreign binding before a
   same-path local project and fail closed on stale or ambiguous bindings. No
   caller chooses or transports an internal identity.
4. For a coordinator action, call `coordinator_prompt` with the returned action
   path and obey its frozen envelope. For a child action, give a fresh required
   profile only an explicitly labeled `Assignment path: <P/I/S/C/T path>`; the
   child calls its own prompt tool. Finding locations and `Vxx` revision evidence
   never replace that assignment path.
5. Perform only the operation authorized by the envelope:
   `coordinator_create` with the prompt's exact authorization and live target
   allocation cursor for one child,
   `coordinator_edit` for a typed document/dependency batch,
   `coordinator_publish` for an immutable revision, snapshot, or externally
   attested publication, `coordinator_verify` for persisted
   coordinator-gate evidence, or `coordinator_generate` for deterministic
   generated-plan preview/application.
6. Consume the role result and call `coordinator_submit` with the envelope's
   generation and context guards. For a planning-review decision, also follow
   the closed report procedure below. Submission derives the repository
   observation, changed paths, commit span, and attribution from the reserved
   worktree. Never ask an agent to author that Git evidence.
7. Inspect again. Independent roots remain selectable while peer work is in
   progress; a dependency becomes eligible only after its precedent's review is
   accepted. Read fresh status only for a status decision. Do not reconstruct state from
   chat, generated planning files, prior responses, or local bookkeeping.

Prompts and outcomes retain the exact assignment generation, planning revisions,
context digest, accepted check-set digest, and Git basis supplied by the plane.
A stale result fails closed and returns to the coordinator for a fresh action.
A returned result releases its reservation; the next `coordinator_next`
automatically creates and checks out a fresh generation. Do not use
administrative recovery for an ordinary worker or reviewer return.

After a child `stale_generation`, call `coordinator_prompt` again and retain its
exact frozen authorization while using the refreshed live target allocation
cursor. After a parentless stale result, re-read unscoped
`coordinator_status`. Never guess a cursor.

Every completed implementation task is reviewed immediately. Its task-review
action must be accepted before any dependent task becomes eligible; never defer
task reviews until the cycle's implementations are complete. A reviewed
planning revision may interrupt implementation, but the plane invalidates only
actions whose frozen planning context changed and their dependent closure,
releases their reservations, and requires the replacement planning review before
work resumes.

### Reviewed Sequence Declaration Flow

At an existing S path, use `coordinator_edit` with one through 128 closed
`declare_cycle`, `revise_cycle`, `remove_cycle`, `add_predecessor`, or `remove_predecessor`
operations. Document edits may be included in the same atomic generation.
Dependency edits are task-only and inapplicable to this batch. Copy the exact
live allocation cursor when a declaration is present and omit it otherwise;
after `stale_generation` or `stale_workspace_cursor`, reread authority and
rebuild the complete request. Invalid, stale, and inapplicable requests write
nothing. Retain the returned `sequence_edited` generation, workspace cursor,
allocated paths, and sequence digest. A declaration does not create cycle work, a document, an
assignment, or a file.

Publish the S document revision to freeze one candidate identity containing the
sequence generation, immutable revision, graph digest, and deterministic
Markdown. The accepted sequence planning review evaluates that exact identity; a clean decision
accepts it and revised authoring supersedes it. Availability is internal derived
state from explicit accepted edges and exact verified predecessor receipts.
Every declared predecessor must be published and remotely verified; numeric
path order never creates an edge. Independent ready cycles may be selected and
implemented in parallel paths without speculative future cycle detail.
Inspection returns each ready declaration as an exact `materialize_cycle`
request; copy it to `coordinator_create`. Exact retry returns the original
receipt, while any stale generation, graph, predecessor, availability, or cursor
basis writes nothing and requires fresh inspection. There is no separate
availability or materialization tool and no caller-owned status to persist.

## Role Flow

Workers receive one canonical task/action path, call `worker_prompt`, obey the
frozen envelope, implement and commit only its write scope, then call
`worker_verify` for non-persisting bounded evidence. They never mutate the plane,
publish, or choose another action. Both role calls carry fresh protocol metadata
and the worker's one current trusted worktree map; the path and role then resolve
the exact active assignment or fail closed.

Reviewers receive one canonical review-action path, call `reviewer_prompt`, obey
the frozen envelope, inspect read-only, then call `reviewer_verify` for
non-persisting bounded evidence. They never mutate the plane, source, or Git.
Both role calls carry fresh protocol metadata and the reviewer's one current
trusted worktree map; the path and role then resolve the exact active assignment
or fail closed.

### Planning-review report procedure

A planning reviewer evaluates only immutable revision paths and section IDs in
the assignment's frozen planning snapshot. Read the frozen prompt and immutable
documents to obtain those targets. Never invent a revision, section, evidence,
finding, assignment, or snapshot identity, and never move a finding to an
equal-looking section outside the snapshot.

Submit exactly one atomic closed authored decision from the checked-out review:

- Clean uses outcome disposition `accepted` with a `planning` clean report.
- Changes requested uses outcome disposition `changes_requested` with a
  `planning` report and one through 64 findings. Each finding supplies its
  frozen `revision_path`, `section_id`, severity, bounded summary, and bounded
  detail.

The server normalizes report order and owns evidence/finding IDs. Preserve the
exact path, generation, context digest, outcome, and authored report until the
response is confirmed. If a success response is lost, resend that semantically
equal request; an equal retry returns the original byte-equivalent structured
result. Do not alter severity, text, target, disposition, or outcome for the
occupied retry key: a changed retry returns non-retryable
`coordination_rejected` without mutation.

After success, call `coordinator_status` with concern `review_records` and the
canonical scope for authoritative concise readback. Omit the whole `page` on a
first request; copy its complete continuation for independent finding and
evidence traversal. If the pinned `review_cursor` becomes stale, restart from a
fresh first page. Scope status supplies bounded current counts, not authored
report detail. The dashboard is only a bounded current-finding
consumer and is never authority for report history, review cleanliness, page
traversal, resolution, or submission.

The coordinator dispatches every child with the exact checked-in custom profile
required by the prompt and uses a fresh context. A role result is evidence for
`coordinator_submit`; it is not a plane mutation by the child.

## Documents, Verification, And Git

Use `document_search` with a closed basis/query/filter under the smallest
canonical scope, then copy its source token and numeric or archived locator
directly into `document_read`. Copy a complete `--next` JSON request unchanged.
Read exact byte-counted UTF-8 body frames; concatenate chunk ranges rather than
scanning for apparent delimiters. Mutable draft guards stale after basis change,
while immutable revision sources remain stable. `git_evidence` selects one
`direct|recursive` aggregation. Generation preview, `commit_validate`, and
semantic `tool_help` have one concise text result and no structured mirror.
`tools/list` is schema authority. Status concerns and prompts have concise-only
representations where specified; verification, dashboard reads, recovery, and
generation apply use their closed structured representations.

Task, cycle, initiative, and project boundary reviews are distinct review levels.
A sequence receives planning review of its frozen candidate but is never an
additional boundary/code-review level. `completed` is forbidden
for every review-decision assignment; accepted or changes-requested closes the
decision atomically and returns its complete invalidation/reseed receipt.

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
  path, generation, and context. Planning-review `return_assignment` and
  `release_reservation` are report-free administrative recovery: they create no
  review disposition, evidence, findings, or receipt, and a success reports
  `planning_review_administratively_returned`. They never substitute for an
  authored reviewer decision. The tool exposes no raw database mutation.
- `admin_import` accepts one canonical PISCT project folder with strict manifest v2
  as an atomic bootstrap. It validates complete active and retired allocation
  history before writing, creates the hierarchy and immutable initial revisions
  in one receipt-backed transaction, and writes nothing on any error. It is not
  ordinary authoring or a history migration.
- `admin_purge` is destructive whole-workspace administration. Use it only when
  the user explicitly names the exact target and the tool's preview and
  confirmation contract is satisfied.

Use `dashboard_open` for the loopback visual front end. It grants no alternate
business rules, review authority, report-history surface, direct SQL surface, or
mutation route. The dashboard is bounded, current, and a read-only `GET`/`HEAD`
surface.

This exact MCP uses RMCP `=3.1.2`, MCP `2026-07-28`, the v8 catalog and digest
above, and the standalone leaf boundary. Pre-P09 stores have no migration or
alias, and operating this plane requests no root or sibling work.

If required tools are unavailable, the accepted Git basis conflicts with the
requested scope, one worktree is already reserved, or a frozen result is stale,
return the exact blocker. Do not fall back to manual planning or coordination.
