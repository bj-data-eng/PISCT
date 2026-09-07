# Architecture And Boundaries

## One Authority Per Concern

Core combines compiled rules, immutable storage, and passive Git evidence.
Ledger owns typed tables over the same workspace database. The library-only
host composes these owners for short-lived CLI invocations and query-only
dashboard snapshots. There is no MCP transport, loopback port, leader/follower
service, or daemon to start.

Stored facts and immutable documents are authoritative. Readiness, blockers,
closure, and presentation are derived, not separately persisted authorities.
The registry owns only workspace names and absolute database locations. Each
database binds one workspace and can contain many planning projects and ledgers.

## Snapshots And Concurrency

A command captures authoritative facts, immutable documents, guards, internal
commit revision, and allocation basis in one read transaction, then releases it.
Reconstruction, Git observation, and transition preparation occur outside the
transaction. A short immediate write compares that revision before atomically
applying facts, documents, and existing domain guards. Intervening writes reject
the old preparation without partial effects; the storage revision is not another
caller argument.

Readers and writers may overlap. A separate nonblocking OS lock covers only
Turso open/connection/schema startup, including query-only open, to prevent its
coordination-file initialization race. It releases before snapshot or domain
work. Contention returns to the caller; there is no waiting service, whole-command
lock, or automatic authority-changing retry. Query-only access permits
engine-managed WAL sidecars and does not claim filesystem immutability.

## Planning Is Not Implementation

Coordinators choose P/I/S/C/T identities and edit drafts. Incomplete drafts are
valid working state while intrinsic bounds and issued-prefix rules remain
enforced. Publication validates the complete draft and freezes a candidate;
reviewer acceptance supplies evidence, and separate confirmation selects it.
Exact workspace-qualified W/R identities constrain roles. Scoped guards and
immutable packages stop late callers silently changing what was reviewed.
Ledger rows organize observations, not implementation authority.

Skills perform authorized repository work externally. The plane observes Git and
records Boolean attestations; it does not claim to have executed tests, published,
or cleaned processes. `pisct plan generate` writes one deterministic document,
not arbitrary effects. It reports its captured accepted revision even if planning
changes later; the caller may rerun it, but no export reservation is introduced.

Repository preview files freeze intent and observed evidence between invocations.
They grant no authority. Confirmation reobserves the repository and checks the
original guards and live-owner blockers without a retained server cache.

## Read-Only Presentation And Explicit Recovery

The dashboard uses the same owner projections as CLI reads, not direct SQL or
copied readiness rules. Each workspace view comes from one captured snapshot;
different workspaces remain independent. Refresh builds a complete replacement
view while preserving selection and navigation state. An unavailable workspace
does not prevent reading another, and stale data remains visibly labelled.

The CLI validates one launcher-protocol revision independently of either
component's display version. It returns after the dashboard validates its
registry, creates an independent session, detaches terminal streams, and closes a
bounded readiness acknowledgement. That boundary proves process readiness only;
window rendering and later application failures belong to the dashboard. Direct
`pisct-dashboard` invocation remains attached to its terminal.

A retry is a new command with original arguments and unchanged input files.
Contention and snapshot conflicts discard preparation. Stale domain authority
requires the relevant read; it is never silently upgraded. Uncertain commits
reconcile through existing natural identities where possible, without promising
universal exactly-once recovery or creating a replay daemon.

Standalone coordination needs no plane. Explicit plane coordination uses the
plane-protocols adapter to add assignment mechanics to independent engineering
skills. Custom Codex role profiles are unnecessary.

## Distribution Is Separate From State

A release bundles prebuilt executables and skills. After manual removal of any
existing PISCT plugin and registration, the installer registers a fresh local
catalog through Codex; a separately trusted startup hook manages the CLI and
dashboard on PATH. The installer recognizes existing PISCT identity without
validating its historical payload and automatically recovers only an unchanged
retry of its own current transaction. Installation never rebuilds dependencies
or silently resets planning. Databases live outside the plugin and its cache.

The CLI-first baseline does not migrate prior databases or keep the retired
transport as an alternate authority. Existing state is preserved unless the user
separately authorizes removal. Historical source and validation remain in Git.
The native distribution targets Apple Silicon macOS; signing/notarization,
other-platform native validation, automatic updates, and cloud synchronization
are not supplied.
