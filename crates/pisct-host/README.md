# pisct-host

Library-only application composition for short-lived `pisct` commands and the
native read-only dashboard. There is no server, transport, leader election, or
host executable. CLI syntax and presentation belong to `pisct-cli`; domain
authority belongs to core and ledger.

## Registration and invocation

`Application` resolves a `Registry` from an explicit absolute path, then
`PISCT_REGISTRY`, then the XDG-first/platform data location. The registry stores
workspace names, absolute database locations, and one guarded directory revision.
It contains no planning or lifecycle state. Listing an absent registry is an
empty read and creates nothing.

Workspace creation initializes a database and binds it to exactly one logical
workspace before registration. An unchanged creation retry can finish an
initialized-but-unregistered database. Registering an existing database validates
that binding and both domain namespaces. Missing registered databases are
unavailable, never implicitly recreated. Relocation changes registration only;
unregistration preserves the database. A command keeps its resolved location
through completion even if another invocation changes registration.

`command_core` and `command_ledger` translate application access into existing
typed owner operations. They share one database preparation snapshot, including
cross-domain conditions. Ledger purge checks core live-owner quiescence from
that same snapshot. The database's internal commit revision rejects a preparation
invalidated by any intervening write, including a role checkout. There is no
whole-command lock, host mutation gate, authority-changing retry, or durable
command receipt.

Every database open, including a query-only open, first takes the database
kernel's nonblocking startup admission lock. It releases that lock after Turso
connection/schema startup, before snapshots or domain preparation. Admission
contention is a retryable error; it neither elects a leader nor serializes normal
application reads and writes.

The application owns and awaits domain shutdown and passive Git work. Core and
ledger preserve their command guards, natural retry identities, immutable
history, and atomic transition funnels. Typed application errors distinguish
invalid input, stale/domain authority, contention, unavailable storage, and
uncertain outcomes. A new invocation retries the original arguments; it never
silently substitutes a current epoch.

## Query-only composition

`read_workspace` captures one database snapshot through `ReadDatabase`, releases
the read transaction, and constructs `WorkspaceRead` from `CoreReader` and
`LedgerReader`. These readers have no database mutation or allocation capability.
They reuse owner-produced navigation, document, role/evidence, repository, and
ledger projections rather than received-response mirrors.

All reads made through that `WorkspaceRead` belong to its captured workspace
snapshot. The dashboard can assemble a complete view, then replace its displayed
view atomically. Separate workspaces remain independent snapshots. Engine-managed
WAL sidecars are allowed; query-only is not a claim of filesystem immutability.

Exact evidence reads preserve frozen assignments, findings, scopes, originating
outcomes, and historical documents. Navigation pages remain bounded and guarded;
they are not substitutes for complete exact review evidence. `WorkspaceRead` is
explicitly shut down after use to drain passive Git observation.

## Repository confirmation and generation

Repository previews are bounded typed files containing their exact intent,
observation, and optional span evidence. A separate confirmation invocation reads
the file, reobserves the repository, and checks the original guards and blockers.
The file grants no authority and needs no owner-local preview cache.

`generate` captures accepted planning and an explicitly named attachment, checks
the supplied project/attachment guards and conflicting owners, and writes only
`plans/<workspace>/Pnn.md` beneath that attachment. Rendering and filesystem work
use one awaited blocking job. Symlink/administrative/nested-repository traversal,
hard-linked destinations, and unsafe replacements are rejected. Same-directory
temporary files are owned and cleaned; pre-replacement failure preserves the old
document. Post-replacement uncertainty is reported honestly.

The generator-owned file overwrites local edits; identical bytes are a no-op.
The result reports the captured revision even if planning changes after capture.
There is no final revision fence, export reservation, persisted receipt, arbitrary
output destination, source adoption, commit, publication, or lifecycle mutation.
Snapshot and rendered-output bounds are each 64 MiB, separate from review and
navigation limits. The caller inspects and, when authorized, checks/commits the
result. Any lifecycle attestation remains separate external-work confirmation.

## Boundaries and evidence

`skill_name(GuidanceId)` retains the single application mapping from stable
logical guidance to source skill names. It invokes nothing. The host never
executes agents, tests, process cleanup, Git mutations, or remote publication.

Direct workspace and real multiprocess tests cover registration, retry,
read-only access, namespace isolation, and cross-domain commit conflicts. CLI
acceptance covers response-driven public workflows; core, ledger, generation,
and Git retain their domain tests. No MCP compatibility contract is maintained.
