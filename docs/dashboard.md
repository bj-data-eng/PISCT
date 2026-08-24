# Coordination Dashboard And Widget

The dashboard does not redefine concise reads. `document_search` and
`document_read` use copyable guarded selectors and exact UTF-8 frames through
MCP; `git_evidence` selects one aggregation, and preview, validation, and semantic
help have no structured mirror. Workspace, scope, and review-record status plus
role prompts are concise-only; recovery, verification, issue detail, dashboard,
and generation apply use their closed structured representations.

`CoordinationRuntime` binds the dashboard only to a loopback address.
`PISCT_DASHBOARD_ADDR` defaults to `127.0.0.1:0`, selecting an ephemeral
port. A non-loopback address is rejected before binding.

The HTTP surface is read-only and supports `GET` and `HEAD`:

- `/` and `/dashboard` for the accessible application;
- `/dashboard-routing.js` for the frozen status-presentation helper;
- `/healthz` for local health;
- `/api/snapshot`, `/api/document`, `/api/search`, and `/api/status` for typed
  current-fact reads.

Every other route or method fails closed. The dashboard has no coordination
mutation route.

The page keeps workspace, project, and entity path explicit in the URL. A
scoped route selects exactly one workspace and project with the full
`WorkspaceProvenanceKey`, canonical project path, and an entity path owned by
that project. Missing, duplicate, malformed, or unknown selectors leave the
dashboard unselected; it does not select a fallback or rewrite the invalid
route. API requests repeat the exact full provenance key and project path, and
document paths are rejected when outside that project.

Workspace display labels and project titles are human text only. They may be
equal across workspaces and never become URL, API, or state selectors. The
navigation keeps the complete provenance key on a contained single line so the
workspace row cannot overlap its project rows. Selecting a project writes its
full key and project path to the route; navigation, data refresh, and browser
refresh restore only that exact pair.

The interface provides keyboard-operable tabs, roving focus, labeled tab
panels, live status notices, workspace disclosure controls, responsive layout,
bounded search, assignment and verification views, and Git and generation
evidence. Planning and Closure views expose the current planning session,
initiative sprawl verdicts, resolution targets, cycle-cleanup receipt, and
project-finalization/version decision as bounded read-only facts. Dynamic
content is written through DOM text properties. It renders
facts only and offers no checkout, materialization, reopen, submission,
document-edit, or publication control.

The Issues view is a bounded current-summary read model separate from Review
findings. For every selected project, the projection sorts the complete selected
issue set by state rank (`blocked`, `in_progress`, `open`, `resolved`, `closed`),
priority rank (`critical`, `high`, `normal`, `low`), updated role-event sequence
descending, and canonical IssueId ascending. It retains at most 100 summaries
per project and 1,024 summaries globally. Project `issue_total` values count the
pre-bound selected set exactly, and `issues_truncated` states whether the
retained project prefix is incomplete. Each summary exposes only issue ID,
attachment, title, state, priority, revision, comment count, and updated
sequence. Complete current content, mutation guards, and immutable activity
remain owned by cursor-pinned
`issue_read`.

P/I/S/C/T selection filters issue summaries by parsed hierarchy scope without
merging them into findings. The selected project may expose one bounded current
direct-reopen reconciliation: selected path/generation, open containing C/I/P
rows, affected pending actions, and retained sibling-receipt count. Decimal
counters remain strings so values above JavaScript's safe integer range render
exactly. The dashboard exposes no reopen request or eligibility affordance.

The issue and reconciliation presentation is read-only and loopback-only. It
adds no issue or reopen mutation endpoint: `issue_create` and `issue_update` own
atomic issue mutation, `coordinator_reopen` owns direct P/I/S/C/T reuse, and
neither is available through dashboard HTTP. `coordinator_reopen`,
`issue_create`, `issue_search`, `issue_read`, and `issue_update` belong to the
exact compiled 28-tool MCP
surface; dashboard state is not lifecycle, review, or implementation authority,
and issue text must first become canonical planning or an eligible normalized
one-task brief before implementation.

The selected project projection also shows only bounded current central-loop
facts: eligible action summaries; current task, cycle, initiative, and project
review state; reviewed sequence declaration availability/materialization;
current planning, sprawl, resolution, cleanup, and finalization state; and direct
reopen reconciliation. These are read-only hints
derived from the same server projection. The dashboard cannot inspect or
checkout an action, accept a review, or materialize a cycle; those mutations
remain exclusive to the guarded MCP operations.

The MCP widget is served as
`ui://pisct/dashboard-launcher.html`. It accepts a bare canonical loopback
dashboard URL or a route with one complete full-provenance workspace/project
scope from `dashboard_open`, then asks the MCP host to open that link. It
rejects partial, duplicate, label-based, and non-loopback routes and does not
execute a platform launcher.

MCP `2026-07-28` discovery advertises this fixed resource through the
`io.modelcontextprotocol/ui` extension without a prompts capability.
`resources/list` and `resources/read` are context-free only after fresh standard
request metadata admission; both return `resultType: "complete"`, `ttlMs: 0`,
and `cacheScope: "private"`. `dashboard_open` remains stateful and requires one
fresh trusted worktree map because it selects current coordination state.
