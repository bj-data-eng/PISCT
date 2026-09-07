# PISCT Dashboard

A read-only native viewer for registered PISCT workspace databases. The packaged
dashboard targets Apple Silicon/macOS with Wgpu/Metal, default fonts, and
accessibility enabled.

```sh
pisct dashboard
pisct-dashboard --registry /absolute/path/to/registry.db
```

The installed `pisct dashboard` command launches its validated
`pisct-dashboard` companion from the same directory; direct invocation also
requires `pisct-dashboard` on `PATH`. Both launchers use the shared application
resolver: explicit `--registry`, absolute `PISCT_REGISTRY`, absolute
`XDG_DATA_HOME` plus `pisct/registry.db`, then the platform user-data default. An
absent registry displays an empty directory without creating files or
directories. Workspace registration is an explicit CLI operation.

The CLI checks the bounded launcher protocol independently of both binaries'
display versions. It returns after the dashboard validates the registry, creates
its own session, detaches terminal streams and closes its session-ready frame.
This confirms process readiness, not a rendered window. The native application
then owns its lifetime, and closing its one window drains owned reads. Direct
`pisct-dashboard` invocation remains attached to its terminal.

## Reading

Select a workspace, project, and initiative in the resizable sidebar. Projects
show their document and initiative summaries. Initiatives show a continuous
document: initiative, sequences, each cycle, then its tasks. Headers never fold.
Accepted content is the default; draft and current candidate are explicit choices.
Current activity is labelled as current authority, not draft readiness.

The address box accepts workspace-qualified paths, exact versions and clauses,
and W/R attempts. Clause addresses use `workspace/P01/I01/V02@1.2`. Document search
is local to the selected view. Copy buttons retain exact addresses. Repository
reads require a known workspace-local logical name; there is no filesystem scan.

Sequence graphs show owner-declared dependency edges. Positions use longest
predecessor ranks with canonical path tie-breaking, not readiness calculations.
Graphs support pan/zoom and have ordinary navigable cycle links. Ledger tables
show exact owner-provided schemas, values, revisions, pages, and progress counts.
Frozen assignments, findings, candidate packages, and completion evidence remain
linked to their exact original identities. The dashboard exposes no mutation controls.

## Snapshot refresh

Each complete workspace view is assembled from one captured database snapshot.
The database read transaction closes before domain reconstruction and rendering.
The registry is a separate directory; an unavailable member does not prevent
listing it or reading another workspace.

Only a complete assembly replaces the displayed content. Read failures retain
the last view and mark it stale. Exact continuation guards remain visible in
navigation; a stale continuation requires a fresh read. Cache entries never cross
snapshot refreshes, including database relocation or replacement.

Late replies cannot replace a newer selection. Periodic reads refresh every two
seconds without overlap, pause while unfocused, and refresh on focus. Explicit
navigation loads immediately regardless of focus; focus changes do not cancel it.
Navigation expansion, scroll, table widths, and graph viewport are session-local.
Background replacement waits while text remains selected. Explicit navigation ends
the previous view's selection. Superseded reads are cancelled and drained.

The default retained-source limit is 64 MiB. Library configuration can change this
positive bound. Domain page limits bound collections. These are source-content
policies, not a total RAM guarantee. Excess content fails explicitly rather than
being truncated.

Markdown is read-only. Images and automatic asset loading are disabled; HTML
does not execute. Only explicitly clicked HTTP(S) links may open externally.
Unsupported schemes are rejected. There is no persistent content cache or
cross-launch preference storage.

## Boundaries

Presentation and ephemeral UI state belong here. The shared application opens
query-only workspace snapshots; core and ledger own their projections and all
domain invariants. The dashboard uses no MCP connection, service, election,
mutation owner, database initialization, or attached-database operation. Database
engine WAL coordination sidecars are the only permitted read-path writes.

Closing the window drains its owned snapshot reads and passive Git resources.
See [validation](validation.md) for the evidence boundary.
