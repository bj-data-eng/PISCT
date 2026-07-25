# I02 Workspace-Scoped Dashboard Project Routing

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I02`
- Owning repository: `surgeist-agent`

## I02-O1 Outcome

A dashboard project selection is identified by both its workspace ID and its
canonical project path. Selecting or reloading `P01` in one workspace cannot
select the same project path in another workspace.

The browser URL is a stable, deterministic representation of that selection.
Project URLs contain both `workspace` and `project`; workspace scope contains
only `workspace`. Navigation state and per-scope UI state use the same compound
identity.

## I02-N1 Non-Goals

- No visual redesign, hierarchy mutation, dashboard write path, or new
  coordination-plane concept.
- No change to project-path syntax, workspace identifiers, Turso data, MCP
  tools, loopback binding, or dashboard snapshot shape.
- No third-party JavaScript package, frontend framework, build step, or network
  acquisition.
- No general client-side router.

## I02-E1 Current Evidence

The dashboard currently writes a selected project as:

```text
?view=current&project=P01
```

Project paths are unique only within a workspace. The current selection code
searches every workspace for the first matching project path, deletes
`workspace` from project URLs, marks project buttons active using only the
project path, and keys collapsed state using only the project path. With
`surgeist-agent/P01` and `surgeist-generator/P01` present, reloading the URL can
select the wrong workspace.

The inline dashboard script has no executable routing test. Existing Rust tests
cover loopback binding but do not execute selection, URL normalization, active
state, or scope-key behavior.

## I02-B1 Boundary And Authority

`surgeist-agent` owns the loopback dashboard HTML, its static assets, route
selection logic, read-only HTTP asset routes, and focused tests. The telemetry
projection remains authoritative for which workspaces and projects exist.

A canonical project path has meaning only inside one explicit workspace. The
dashboard must not infer a project across workspace boundaries. Invalid URL
selection is normalized from the current snapshot without changing telemetry.

## I02-R1 Route Contract

The selected scope is represented as:

```text
workspace scope: ?workspace=<workspace_id>&view=<queue_view>
project scope:   ?workspace=<workspace_id>&project=<project_path>&view=<queue_view>
```

The parameter order is not semantic. The values are.

Workspace ordering uses the ECMAScript relational string order, which compares
UTF-16 code units and is independent of host locale. `localeCompare` does not
define fallback order.

Selection resolves as follows:

1. If `workspace` names a current workspace and `project` names a project in
   that workspace, select that project.
2. If `workspace` names a current workspace but `project` is absent or does not
   exist there, select that workspace and remove `project` from the URL.
3. If `workspace` is absent or does not name a current workspace, select the
   first workspace in UTF-16 code-unit order, remove `project`, and normalize to
   that workspace-only URL.
4. If no workspace exists, clear both selectors and serialize one valid
   `view`, producing `?view=<queue_view>` apart from unrelated parameters.

A project-only URL is invalid selection input, even when its project path exists
in one or more workspaces. It follows rule 3 and cannot trigger a global project
lookup.

`current`, `ready`, and `blocked` are the only valid queue views. An absent,
empty, or unsupported `view` normalizes to `current`. For repeated `view`,
`workspace`, or `project` parameters, the first occurrence is the input and
serialization removes every occurrence before writing at most one canonical
value. An empty first `workspace` or `project` is absent. Unknown query
parameters and the URL path and fragment are preserved.

Project clicks always set both selectors. Workspace clicks clear `project`.
Queue-view changes preserve the selected compound scope.

## I02-S1 State Isolation

All project-sensitive browser state uses the compound identity:

- project lookup requires both workspace ID and project path;
- active project navigation requires both values;
- the selected workspace remains the project context;
- remembered project state remains partitioned by workspace;
- collapse and expansion keys include the workspace ID and project path.
- coordination runs must match the selected workspace before any participant
  project-path comparison;
- activity events must match the selected workspace before subject comparison,
  and run/handoff/candidate subjects come only from runs that satisfy that same
  compound scope.

Two workspaces containing `P01` therefore have independent selection and
collapse state, coordination runs, and activity.

## I02-T1 Executable Proof

The exact helper source is `assets/dashboard-routing.js`. It is one classic UMD
script with no dependency: browser loading installs one frozen
`globalThis.SurgeistDashboardRouting` object, while Node CommonJS loading returns
that same API through `module.exports`. `assets/dashboard.html` loads
`<script src="/dashboard-routing.js"></script>` before its existing classic
application script. `tests/dashboard-routing.test.cjs` loads the production file
with `require("../assets/dashboard-routing.js")` and runs with:

```sh
node --test tests/dashboard-routing.test.cjs
```

The frozen API contains only these pure functions:

```text
compareText(left, right)
readUrlState(href)
resolveScope(workspaces, requestedState)
serializeUrl(href, resolvedScope, queueView)
isProjectActive(resolvedScope, workspaceId, projectPath)
scopeStateKey(resolvedScope, level, entityPath)
coordinationRunMatches(scope, run)
activityEventMatches(scope, subjectIds, event)
```

Their exact value contract is:

```text
RequestedState = {
  workspaceId: string | null,
  projectPath: string | null,
  queueView: "current" | "ready" | "blocked"
}

ResolvedScope =
  { kind: "empty", workspaceId: null, projectPath: null }
  | { kind: "workspace", workspaceId: string, projectPath: null }
  | { kind: "project", workspaceId: string, projectPath: string }

FilterScope = {
  workspaceId: string,
  projectPaths: string[]
}
```

No function returns `undefined`. Empty selectors use `null`; empty collections
use `[]`.

- `compareText(left, right)` accepts two strings and returns exactly `-1`, `0`,
  or `1` from ECMAScript relational UTF-16 code-unit order.
- `readUrlState(href)` accepts one absolute URL string and returns
  `RequestedState`. It applies the first-occurrence and queue-view rules from
  `I02-R1`.
- `resolveScope(workspaces, requestedState)` accepts the dashboard's
  `WorkQueue[]` shape, using only each `workspace_id` and each project's `path`,
  and returns one `ResolvedScope`. It sorts a copy and never mutates the
  snapshot.
- `serializeUrl(href, resolvedScope, queueView)` accepts one absolute URL string,
  one `ResolvedScope`, and any string queue-view candidate. It normalizes the
  view, rewrites the three owned parameters as `I02-R1` requires, preserves the
  remaining URL components, and returns one absolute URL string.
- `isProjectActive(resolvedScope, workspaceId, projectPath)` returns `true` only
  when the scope kind is `project` and both strings exactly equal its selectors;
  otherwise it returns `false`.
- `scopeStateKey(resolvedScope, level, entityPath)` accepts two additional
  strings and returns exactly
  `JSON.stringify([workspaceId, projectPath, level, entityPath])`, preserving
  the scope's `null` sentinel.
- `coordinationRunMatches(scope, run)` accepts one `FilterScope` and the current
  `CoordinationRunSnapshot` shape. It returns `true` only when
  `run.workspace_id === scope.workspaceId` and at least one participant has both
  that same `workspace_id` and a `project_path` present in
  `scope.projectPaths`; otherwise it returns `false`.
- `activityEventMatches(scope, subjectIds, event)` accepts one `FilterScope`, one
  `string[]` containing only hierarchy and already-filtered coordination
  subjects, and the current `EventRecord` shape. It returns `true` only when
  `event.workspace_id === scope.workspaceId` and `event.subject` is present in
  `subjectIds`; otherwise it returns `false`.

The application derives `FilterScope` from the selected `ResolvedScope` and its
selected queue projects. It delegates ordering, request parsing, scope
resolution, URL serialization, active-project comparison, scope keys,
coordination-run filtering, and activity-event filtering to this API.

`src/dashboard.rs` embeds and serves the exact helper at
`/dashboard-routing.js`.

Focused Rust dashboard tests prove:

- the helper route returns success, JavaScript content type, and the exact
  embedded production body;
- the dashboard HTML loads the exact helper route before the application script;
- existing loopback and read-only route behavior remains intact.

A tracked Node built-in test imports the exact production helper and uses no
installed package. It exercises:

- selecting the second of two workspaces that both contain `P01`, serializing
  the URL, reparsing it, and restoring that exact project;
- active-state and scope-key isolation for both `P01` values;
- absent `workspace` with `project=P01`;
- invalid `workspace` with `project=P01`;
- valid non-first workspace with a nonexistent project;
- no workspaces, empty and unsupported `view`, repeated selection/view
  parameters, empty first selectors, and preservation of unrelated parameters,
  path, and fragment;
- UTF-16 fallback using `Z-workspace` and `a-workspace`, where `Z-workspace`
  must sort first.
- duplicate-`P01` coordination runs and activity events, proving foreign
  workspace runs, handoffs, candidates, and events are excluded.

Final acceptance also reloads the real loopback dashboard in the in-app browser
with the existing duplicate-`P01` workspaces and observes the selected workspace,
project, and URL.

`README.md` adds `/dashboard-routing.js` to the documented local read-only HTTP
surface and identifies it as the dashboard's static routing helper.

## I02-C1 Acceptance

1. Selecting `surgeist-agent/P01` produces a URL containing
   `workspace=surgeist-agent` and `project=P01`.
2. Selecting `surgeist-generator/P01` produces a URL containing
   `workspace=surgeist-generator` and `project=P01`.
3. Reloading either URL restores only that exact workspace and project.
4. Project-only, absent-workspace, invalid-workspace, and invalid-project URLs
   normalize exactly as `I02-R1` specifies.
5. Active navigation and per-scope state do not collide across duplicate project
   paths; project scope shows no coordination run or activity from another
   workspace's same-path project.
6. The production helper, server linkage tests, dependency-free JavaScript test,
   and real browser exercise all pass.
7. Malformed, repeated, empty-snapshot, and unrelated query cases normalize
   exactly as `I02-R1` specifies.
8. README documents the complete local HTTP route surface.
9. Existing dashboard rendering, read-only HTTP behavior, loopback binding,
   telemetry behavior, Rust `1.97`, and no-unsafe invariants remain green.

## I02-X1 Selected Design

A small production helper is preferable to duplicating routing rules in tests or
introducing a frontend toolchain. Serving that exact helper makes the browser
and Node test consume one implementation. The Rust linkage test prevents a
correct but unused helper from producing false confidence.

The workspace/project pair follows the coordination model directly: workspace
is the storage partition, while project paths are deterministic only inside that
partition.
