# pisct-ledger

`pisct-ledger` is PISCT's standalone typed workspace-ledger authority. A
workspace may own many `Lnn` ledgers; each ledger owns flat `Dnn` defect rows.
Ledger definitions and rows have immutable logical revisions such as
`L01/V02` and `L01/D07/V03`.

The crate owns canonical paths, typed schemas, row validation, atomic batches,
derived progress projections, semantic purge, persistence recovery, and one
bounded FIFO actor. It stores authoritative facts and immutable documents in a
caller-owned `pisct-db::Database`; table pages and progress counts are derived.
`pisct-state-machine` independently validates the selected ledger/row
projection after loading and before every commit.

`LedgerReader::from_snapshot` provides synchronous query and navigation over one
captured `pisct_db::Snapshot`. It retains no database or mutation capability and
rejects an uninitialized ledger family without creating it. Exact documents,
current pointers, facts, and guards all come from that one snapshot; create a
fresh reader to observe later commits.

`LedgerOwner::open` explicitly initializes absent ledger storage.
`LedgerOwner::open_prepared` instead reconstructs existing authority from the
caller's shared preparation without I/O or initialization. Documents and write
batches remain bound to that preparation's database revision. A concurrent
commit rejects stale preparation before any ledger changes are applied. The
owner installs refreshed authority and preparation together after completion or
reconciliation, never attaches an old proposal to a newer snapshot.

After an apply acknowledgement is unknown, persistence reloads authoritative
state. An exact post-state reconciles success; an exact pre-state permits at
most one identical retry. If either authoritative readback fails, the result
remains `CommitOutcomeUnknown` so callers can retry the original request
unchanged without treating the write as known to have failed.
The exact retry retains its original database revision guard even when another
domain changes without changing the ledger projection. Native write contention
is reported distinctly as `Contention`; it does not authorize a rewritten retry.

The crate does not own scripts, import formats, test runs, workflow state, MCP,
Git, process control, or raw SQL. A caller may translate external data into one
ordinary typed batch, but receives no alternate storage or authority path.

Purge is semantic rather than secure erasure: it retracts the selected current
and historical facts, leaves immutable document bytes unreachable, and makes
the vacated codes available again at `V01`. The composing host is responsible
for establishing workspace-wide quiescence before invoking purge.

## Bounded navigation

`LedgerHandle::navigate` uses the same FIFO mailbox as commands and legacy
queries. It returns output-only snapshots, never new persisted state:

- `Workspaces` discovers names in lexical order with an exact name-set guard.
  Namespace changes invalidate continuation; ledger content changes do not.
- `Directory` discovers ledger titles, current definition revisions, row counts,
  and a workspace mutation guard; an absent workspace returns guard zero.
- `Status` reads the exact current definition reference and derived progress.
- `Definition` and `Defect` read current values or an explicit immutable revision.
- `Table` returns the definition, rows, progress, and guard in one actor turn.

Navigation pages default to 32 entries and permit 1–128, also bounded by a lower
configured page limit. Ledger-directory cursors freeze the workspace mutation
guard; table cursors additionally freeze the definition revision. A mutation
invalidates these continuations with `Stale`; restart from an initial query.
The workspace-name guard contains at most 4,096 exact names; a larger directory
returns `ResourceLimit` rather than omitting guard entries. This is an operational
navigation bound, not a new persisted allocation limit. Hosts that shorten a
page for presentation may construct the next cursor from its last delivered
entry and original guard. The host owns encoded response budgets and formatting;
this crate does not silently omit or truncate cell values.

The optional `json-schema` feature exposes owner-local schemas for public wire
types, using the same private wire structures as custom deserialization. It
does not alter serialization, accepted domain values, storage, or default
dependencies. Navigation inputs remain constructor-validated; produced views
remain serialize-only and cannot be submitted as authored authority.
`pisct_ledger::received::LedgerStatus` decodes the same field declaration into a
distinct read-only phase. It provides the same getters but no conversion into
an owner-produced snapshot, mutation input, or persisted authority.
