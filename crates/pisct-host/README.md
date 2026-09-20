# pisct-host

Library-only composition for short-lived ledger commands and the native read-only
dashboard. The host resolves registered workspace storage and calls the ledger
owner. It does not execute agents, tests, process cleanup, Git mutations, or remote
publication.

## Registration and storage

`Application` selects a `Registry` from an explicit absolute path, then
`PISCT_REGISTRY`, then the XDG-first/platform data location beneath
`pisct/ledger/registry.db`. Selection itself creates nothing. The registry contains
workspace names, absolute database locations, optional project names, and a guarded directory revision.
Listing an absent registry returns an empty directory without creating storage.

`create_workspace` initializes fresh ledger storage, binds it to one logical
workspace, and registers it. An unchanged retry can register an initialized but
unregistered workspace without resetting its history. `register_workspace`
validates an existing binding and ledger namespace; it does not initialize the
database. Missing registered databases remain unavailable. Relocation changes the
registered path without moving files, and unregistration preserves the workspace
database. Registry mutations use the caller's exact expected revision.

An existing empty database whose creator has not committed its binding returns
contention without initializing over it. Retry the unchanged request after the
creator completes; abandoned unbound storage is not silently adopted or repaired.

Registry and workspace bindings use the v2 storage contract. Old plane storage is
rejected by reads, registration, and creation attempts. It is not migrated,
repaired, or reset; retain those databases as archives and select fresh storage.

`set_workspace_project` assigns or clears optional project membership under the
exact registry revision, including unchanged assignments. It never opens the
workspace database. Project groups have no independent records; names follow
workspace-name constraints. Existing registrations omit membership and read as
ungrouped without rewriting; older executables reject registrations containing
the new field. Membership leaves names, bindings, database locations, and ledger
revision guards unchanged.

## Ledger invocations

`command_ledger` accepts a selected workspace and a typed ledger command. The
command guard must name that workspace. The host resolves its registration once,
prepares one database snapshot, validates the binding and ledger namespaces, then
runs and shuts down the ledger owner. Ledger guards and the database revision
reject stale work. The host never refreshes a rejected guard or silently retries
a command with different authority.

Every database open, including a query-only open, first takes the database
kernel's nonblocking startup admission lock, with asynchronous retries every
20 ms for up to one second on opening contention. Admission is explicitly released
after connection/schema startup, before ordinary snapshots and domain work. The
stable lock file remains in place. Admission contention is an explicit retryable
outcome; there is no whole-command lock.

## Captured reads

`read_workspace` captures one database snapshot through `ReadDatabase` and builds
a `WorkspaceRead` backed only by `LedgerReader`. `query_ledger` and
`navigate_ledger` expose ledger-owned queries and bounded navigation. A captured
read stays coherent when another invocation commits, while a fresh read observes
the new state. Each registered workspace has independent storage and history.

`WorkspaceRead` has no writable database, allocation capability, command sender,
or initialization path. Its consuming `shutdown` completes the read lifecycle.
Engine-managed WAL sidecars may exist or change during reads; query-only access is
not a filesystem immutability guarantee.

## Evidence

Host acceptance tests cover fresh creation, workspace isolation, persistent
ledger commands, captured reads, namespace rejection, missing-storage reads,
registration guards, relocation, unregistration, and explicit creation retries.
Real child processes exercise concurrent registration with one shared expected
revision. Old-format tests compare database bytes before and after rejected reads
and creation attempts. The database and ledger crates retain storage and domain
behavior tests.
