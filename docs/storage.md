# Coordination Storage

Concise document and evidence reads add no relation or migration. Copyable document source tokens bind existing
draft generation/basis facts or immutable revision paths; continuations bind the
same read snapshot and cursor. Dependency display and eligibility consume one
validated stored graph, and selected Git evidence pages only captured immutable
commits. Concise preview, commit validation, and semantic help add no authoritative
write or structured mirror. Status concerns and prompts use their specified
concise-only forms; recovery and verification remain structured-only.

The coordination plane uses the local `turso` Rust crate. The runtime opens
`coordination.db`; `PISCT_COORDINATION_DB` is the explicit path override. No cloud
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

The current schema identity is `pisct:coordination:v10`, with compiled
schema contract digest
`sha256:79842b1989042b5137c1512f40b0398c6f14856c9216a51126306ea42058bad6`.
The same family metadata stores `workflow_contract_digest` as
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`,
computed from the validated compiled definition in
[`../src/coordination/workflow.rs`](../src/coordination/workflow.rs).
Before any write-capable open, the primary database and its WAL/SHM sidecars are
classified as one family. A completely absent family initializes directly as
the exact v10 catalog. An exact catalog with matching schema and workflow metadata
reopens read-only for typed ledger and receipt validation before a handle is
published. Every pre-v10, partial, extra, altered, future, unavailable,
workflow-mismatched, or corrupt family fails closed without migration, reset,
overwrite, or service startup.

Normal workspace bootstrap inserts its zero issue cursor in the same transaction
as the workspace projection. Projection rebuild clears issue current, activity,
search, and receipt rows under the purge guard, replays the base workspace
projection, and reseeds one zero cursor per workspace before later issue events
can be replayed. Whole-workspace purge removes every workspace-owned issue row
before the workspace row, so a later incarnation starts at zero and cannot
observe an old receipt. Interruption rolls back the issue rows and workspace
state as one boundary.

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
- append-only closure events and rebuildable planning, correctness, sprawl,
  resolution, cycle-cleanup, version-decision, and project-finalization state;
- Git worktree, basis, span, commit, operation, file, and append-only Git event
  records; and
- projection metadata and bounded purge guards.

Reviewed sequence declaration storage is an append-only
`coordination_sequence_events` ledger whose only event kind is `edited`, plus
immutable edit receipts and rebuildable graph, declaration, edge, and candidate
projections. That reducer-supported `edited` event is the complete sequence
event vocabulary. A successful edit records the exact generation, resulting workspace
cursor, graph digest, and normalized declaration/edge payload. The catalog does
not admit reducer-unsupported candidate or status event vocabulary. Candidate
state (`draft`, `under_review`, `accepted`, or `superseded`) is derived from the
authoritative document-revision and planning-review ledgers and pins the exact
sequence generation, immutable revision, digest, and deterministic rendering.
Restart and projection rebuild replay those facts; whole-workspace purge removes
every sequence ledger, receipt, and projection row atomically.

Publication availability is not stored as an independent status or public
materialization. It is derived from the accepted explicit edge graph and exact
verified predecessor receipts, partitioning declarations into available,
blocked, withdrawn, and already-created work without creating cycle entities.

Canonical v10 contains append-only direct-reopen and unified closure command/receipt authority and
rebuildable currentness, review-invalidation, reseed-lineage, reconciliation,
and receipt projections plus one workspace issue cursor, current issue content,
normalized labels, attributes, references, immutable issue activity,
deterministic search projection, and create/update receipts. Exact
`coordinator_reopen` retries resolve their durable canonical receipt before live
generation guards; changed occupied intent fails closed. Replay validates the
selected generation, containing C/I/P closure, affected action census, retained sibling count,
exact Git/publication basis, and immutable replacement lineage.
Whole-workspace purge removes every direct-reopen ledger/projection row before a
new incarnation can reuse the path. `issue_create` and
`issue_update` resolve exact complete
receipts before live cursor/revision guards and mutate their whole bounded batch
atomically. `issue_search` is the concise literal current-content search owner;
`issue_read` is the closed complete-content, mutation-guard, and activity read
owner. Both reads pin continuation to the workspace issue cursor and perform no
mutation. Issues remain separate from findings, tasks, and documents and never
affect lifecycle eligibility. These responsibilities are part of the compiled
exact 28-tool no-alias surface; the ledger and typed projections, not prose or
issue text, remain implementation authority.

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
