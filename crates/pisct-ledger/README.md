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

The crate does not own scripts, import formats, test runs, workflow state, MCP,
Git, process control, or raw SQL. A caller may translate external data into one
ordinary typed batch, but receives no alternate storage or authority path.

Purge is semantic rather than secure erasure: it retracts the selected current
and historical facts, leaves immutable document bytes unreachable, and makes
the vacated codes available again at `V01`. The composing host is responsible
for establishing workspace-wide quiescence before invoking purge.
