# Coordination Storage

The coordination plane uses the local `turso` Rust crate. The runtime opens
`coordination.db`; `SURGEIST_COORDINATION_DB` is the explicit path override. No cloud
URL, token, replica, synchronization, or upload path is configured.

Codex may launch multiple stdio MCP processes for the same database. Exactly one
leader process owns Turso and the dashboard. Followers authenticate over
loopback and proxy their stdio transports to that shared service without
opening the database. The adjacent `.runtime.lock` lease and `.runtime.json`
record are owner-only ephemeral discovery state. They contain a random token
and runtime generation but no coordination authority or planning data.
Database paths are canonical and may not be symbolic links or multiply linked
files, so aliases cannot elect independent owners.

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
`shared runtime leader closed the MCP connection`. Codex can then restart it; a
newly started process replaces the stale generation before opening Turso.
Leader election therefore preserves one database owner while allowing
independent Codex agent sessions to receive the same MCP tool surface.

The schema identity is `surgeist-agent:coordination:v4`. A non-empty database
must match the compiled schema definition and identity exactly. Runtime startup
does not rewrite an unrecognized schema.

The storage model contains:

- `coordination_events` and immutable command receipts for structured coordination
  commands;
- workspace, repository, hierarchy, document, section, immutable revision, and
  planning-snapshot projections;
- action, dependency, assignment, frozen role-context, finding, verification,
  lifecycle, and publication state;
- Git worktree, basis, span, commit, operation, file, and append-only Git event
  records; and
- projection metadata and bounded purge guards.

Workspace runtime identity stores one unique canonical Git common directory,
not a launch directory or worktree. Project-repository links and independently
registered worktrees model the repository and execution resources separately.
The `workspace_created` event and runtime binding commit in one transaction;
there is no separate workspace-binding role event.

Coordination events and Git events are append-only. Ordinary writes update the
ledger and current projection inside one Turso transaction. Replay tests reduce
the persisted ledgers and compare the rebuilt projections with the live
projection without consulting the filesystem or Git.

`admin_purge` is the only hard-delete boundary. A canonical project path selects
its owning whole workspace; deletion is previewed, cursor- and
incarnation-bound, and requires the exact generated confirmation. All ordinary
corrections preserve audit evidence.
