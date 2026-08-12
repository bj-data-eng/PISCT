# Coordination Storage

C03 adds no relation or migration. Copyable document source tokens bind existing
draft generation/basis facts or immutable revision paths; continuations bind the
same read snapshot and cursor. Dependency display and eligibility consume one
validated stored graph, and selected Git evidence pages only captured immutable
commits. Concise preview, commit validation, and semantic help add no authoritative
write or structured mirror. Unconverted presentation remains explicitly
transitional until C07.

The coordination plane uses the local `turso` Rust crate. The runtime opens
`coordination.db`; `SURGEIST_COORDINATION_DB` is the explicit path override. No cloud
URL, token, replica, synchronization, or upload path is configured.

Codex may launch multiple stdio MCP processes for the same database. Exactly one
leader process owns Turso and the dashboard. Followers authenticate over
loopback and proxy their stdio transports to that shared service without
opening the database. The adjacent `.runtime.lock` lease and `.runtime.json`
record are owner-only ephemeral state. `.runtime.json` is the bearer-token
authentication and discovery authority for the current shared runtime; it
contains no planning data and does not replace the database or append-only
ledger as coordination authority. On Windows, shared-runtime startup rejects a
normalized database path unless it is a strict descendant of the canonical,
existing `LOCALAPPDATA` directory, before inspecting database-family or runtime
sidecars. Database paths are canonical and may not be symbolic links or multiply
linked files, so aliases cannot elect independent owners.

The shared transport has these exact observable bounds:

- at most 32 accepted loopback sessions; an overflow connection is closed
  immediately without an MCP response;
- a handshake is at most 512 bytes and must complete within 5 seconds; invalid,
  oversized, or timed-out peers are closed before RMCP and the leader records a
  rejection diagnostic;
- each newline-delimited MCP message is at most 2 MiB; an oversized line closes
  that authenticated session and the leader records a session diagnostic; and
- the owner-only runtime record is at most 4096 bytes; an oversized or malformed
  record is ignored for follower discovery and never opened as coordination
  state.

If a leader closes an authenticated connection, the follower exits nonzero with
`shared runtime leader closed the MCP connection`. A later process replaces the
stale runtime generation before opening Turso. Leader election therefore
preserves one database owner while allowing independent sessions to receive the
same MCP tool surface.

RMCP `=3.1.2` and MCP `2026-07-28` make those sessions stateless at the protocol
boundary: each follower request carries fresh protocol/capability metadata and,
for every stateful tool, one fresh trusted-worktree map. This does not create a
request-local store, writer, lease, or dashboard. Cancellation, stdin close,
peer failure, leader shutdown, replacement, and verification cancellation keep
runtime ownership until accepted peers, pipe readers, transactions, children,
and the one writer are terminal. Successful replacement leaves no owner from the
old generation and never exposes a second writer.

The current schema identity is `surgeist-agent:coordination:v7`, with compiled
schema contract digest
`sha256:7063e729b54fe0b53e255872e944299ecee145b40117b37f7fb1a26dd14d3124`.
The stateless protocol migration changes no v7 table, ledger, projection,
migration, replay, rebuild, receipt, or purge behavior.
Before any
write-capable open, the primary database and its WAL/SHM sidecars are classified
as one family. A completely absent family initializes directly as v7. Exact
canonical v6 and v5 families with valid typed ledgers are the automatic
predecessors: one immediate transaction revalidates the source under the write
boundary, applies the compiled v7 addition to v6 or the compiled v6 and v7
additions in order to v5, validates exact v7, updates metadata last, and commits
before a store or runtime handle is published. Migration creates exactly one
zero issue cursor for every existing workspace. A failed transaction leaves the
complete predecessor catalog, metadata, and rows unchanged; a committed but
unacknowledged migration reopens as exact v7 without replaying DDL. Pre-v6
planning-review evidence and findings remain readable but explicitly unlinked
because migration never invents an association. Every other legacy, partial,
mismatched, unavailable, or corrupt family fails closed without mutation or
service startup.

Normal workspace bootstrap inserts its zero issue cursor in the same transaction
as the workspace projection. Projection rebuild clears all v7 extension current,
history, and receipt rows under the purge guard, replays the base workspace
projection, and reseeds one zero cursor per workspace before later extension
events can be replayed. Whole-workspace purge removes every extension row before
the workspace row, so a later incarnation starts at zero and cannot observe an
old receipt. Interruption rolls back the extension rows and workspace state as
one boundary.

The storage model contains:

- `coordination_events` and immutable command receipts for structured coordination
  commands;
- `coordination_workspace_cursor` and immutable
  `coordination_allocation_history` for one workspace allocation cursor and
  owner-scoped non-reusable codes;
- immutable `coordination_create_receipts` and
  `coordination_import_receipts` for exact receipt-backed retries;
- workspace, repository, hierarchy, document, section, immutable revision, and
  planning-snapshot projections;
- action, dependency, assignment, frozen role-context, finding, verification,
  lifecycle, and publication state;
- Git worktree, basis, span, commit, operation, file, and append-only Git event
  records; and
- projection metadata and bounded purge guards.

Canonical v7 adds durable parent reauthoring sessions and receipts plus one
workspace issue cursor, current issue records, immutable issue history, and
issue receipts. Exact successful `coordinator_reopen` and `coordinator_issue`
retries read those immutable receipts before live generation/cursor guards.
`issue_read` is the bounded cursor-pinned read owner and performs no mutation.
Issues remain separate from findings, tasks, and documents and never affect
lifecycle eligibility. These responsibilities are part of the compiled exact
26-tool no-alias surface; the ledger and typed projections, not prose or issue
text, remain implementation authority.

Workspace runtime identity stores the full `WorkspaceProvenanceKey` and its
unique canonical Git common directory, not a process directory, display label,
project code, or worktree. Project-repository links and independently
registered worktrees model repository and execution resources separately.
Parentless `coordinator_create` commits workspace bootstrap and P01 allocation
inside one `entity_created` event; strict import uses one
`bootstrap_imported` event. P01 is the first allocation, not a privileged
selector or authority value.

Coordination events and Git events are append-only. Ordinary writes update the
ledger and current projection inside one Turso transaction. Replay tests reduce
the persisted ledgers and compare the rebuilt projections with the live
projection without consulting the filesystem or Git. Only `entity_created` and
`bootstrap_imported` carry the next allocation cursor; every other event leaves
that cursor unchanged. Revision identity is scoped by workspace.

`admin_import` accepts only canonical generated-plans manifest v2. Validation
proves active and retired owner history before one atomic import advances the
allocation cursor and records its immutable receipt. Any parse, validation,
collision, stale-state, or pre-commit failure leaves no partial workspace,
history, receipt, or projection.

`admin_purge` is the only hard-delete boundary. A canonical project path selects
its owning whole workspace; deletion is previewed, cursor- and
incarnation-bound, and requires the exact generated confirmation. All ordinary
corrections preserve audit evidence.
