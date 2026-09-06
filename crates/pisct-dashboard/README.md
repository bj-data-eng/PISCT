# PISCT Dashboard

A read-only native viewer for the current PISCT host. The packaged dashboard
initially targets Apple Silicon/macOS with Wgpu/Metal, default fonts, and
accessibility enabled.

```sh
cargo build --offline --locked --release -p pisct-dashboard
target/release/pisct-dashboard
```

With no arguments the dashboard uses the host application's shared state
resolver: absolute `PISCT_STATE`, absolute `XDG_DATA_HOME` plus
`pisct/state.db`, then the platform user-data default. An explicit
`--state /absolute/path` remains the highest-precedence selection. Start the
standalone host separately with that same state path. The dashboard never
creates a missing default or explicit directory; it opens in its waiting state
and observes a subsequently started host instead.

The dashboard uses the runtime's validated discovery sidecar and authenticated
attach-only connection. It does not require a stable TCP port. It never starts
a server, enters election, opens the database, or writes target repositories.

## Reading

Select a workspace, project, and initiative in the resizable sidebar. Projects
show their document and initiative summaries. Initiatives show a continuous
document: initiative, sequences, each cycle, then its tasks. Headers never fold.
Accepted content is the default; draft and current candidate are explicit choices.
Current activity is always labelled as current authority, not draft readiness.

The address box accepts workspace-qualified paths, exact versions and clauses,
and W/R attempts. Clause addresses use `workspace/P01/I01/V02@1.2`. Document search
is local to the selected view. Copy buttons retain exact addresses. Repository
reads require a known workspace-local logical name; there is no filesystem scan.

Sequence graphs show owner-declared dependency edges. Positions use longest
predecessor ranks with canonical path tie-breaking, not readiness calculations.
Graphs support pan/zoom and have ordinary navigable cycle links. Ledger tables
show exact owner-provided schemas, values, revisions, pages, and progress counts.
The dashboard exposes no edit, confirmation, checkout, or attestation controls.

## Connection and refresh

Absent hosts show “Waiting for PISCT host.” Disconnection retains the last view,
clearly marked stale. Reconnection repeats discovery/authentication and discards
old continuation cursors. Authentication, protocol, and malformed-response
failures remain visible rather than masquerading as an empty project.

Only a complete, consistently guarded assembly replaces the displayed content.
Late replies cannot replace a newer selection. Periodic reads refresh every two
seconds without overlap, pause while unfocused, and refresh on focus. Explicit
navigation loads immediately regardless of focus; focus changes do not cancel it.
Navigation expansion, scroll, table widths, and graph viewport are session-local.
Background content replacement waits while text remains selected. Explicit
navigation ends the previous view's selection instead of holding its result.

Default client limits are 64 MiB per encoded response and 64 MiB of retained
source content; library configuration can change these positive limits. These
are client resource policies, not domain limits or a total RAM guarantee. Large
or malformed content fails explicitly; it is not silently truncated.

Markdown is read-only. Images and automatic asset loading are disabled; HTML
does not execute. Only explicitly clicked HTTP(S) links may open externally.
Unsupported schemes are rejected. There is no persistent content cache or
cross-launch preference storage.

## Boundaries

Presentation and ephemeral UI state belong here. The host owns typed inspection
wire views; core and ledger retain all domain authority. MCP owns modern protocol
handling, and runtime owns discovery/authentication. The client API is read-only;
the shared local authentication mechanism does **not** provide a new server-side
read-only role. Closing the window drains this client's work and leaves the host
running. Repository packaging installs this native dashboard with the current host.

See [validation](validation.md) for measured coverage and native observations.
