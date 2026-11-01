# PISCT DB

`pisct-db` is PISCT's domain-neutral local persistence boundary. It owns one
Turso database, its versioned schema, and atomic typed writes without exposing
SQL, connections, cursors, or transactions.

## Stored model

| Store | Identity | Behavior |
| --- | --- | --- |
| Input facts | relation name + opaque tuple | Set-valued assertion/retraction with optional opaque provenance |
| Documents | compact local integer + integer revision | Immutable history and compare-and-swap current revision |
| Entities | compact local integer + opaque unique address | Stable lookup by either identity or address |

All opaque bytes are interpreted by a caller-owned adapter. The schema does not
encode workflow stages, hierarchy, paths, serialization formats, or rules.

## Ownership

Independent processes open the same file with Turso's multiprocess WAL enabled.
`Database::open` explicitly creates/initializes storage; `open_existing` never
initializes it. `ReadDatabase::open` opens existing regular files only and offers
only immutable snapshot capture. It does not expose allocation or mutation.
Every file-backed open, including query-only opens, briefly acquires the OS lock
on an empty `<database>.open.lock` sidecar. Admission was introduced for Turso
pre.8's shared WAL bootstrap race and remains part of the opening contract with
Turso 0.8.3. Acquisition remains nonblocking; a contended opener waits
asynchronously between attempts, at 20 ms intervals for up to one second.
Waiting requires a Tokio runtime with time enabled. If admission stays occupied,
the open returns `ErrorKind::Contention`; the caller may retry the original
request unchanged. Other errors return immediately. This retries only admission,
never a database operation or whole command, and provides no FIFO ordering.
Admission ends after connection/schema startup, before snapshot capture or
domain work. Already-open readers/writers and different databases remain
independent. Explicit unlock releases admission on completion, error, or
cancellation; kernel descriptor closure covers process exit. Cancelling a waiting
opener drops its pending acquisition without starting the backend. None of this
repairs an incomplete or corrupt database.

The sidecar is retained, never deleted or replaced during normal use. Its
existence does not indicate ownership. Symlink, nonregular, and nonempty lock
targets are rejected. Unix checks also enforce single-link database/lock files,
owner-only lock permissions, and matching descriptor/path identity. Canonical
parent paths share one opening gate. Locking is advisory: all PISCT opening
paths participate, but an external Turso user may not. The engine may maintain
WAL sidecars too; query-only access does not promise an unchanged filesystem or
hostile same-user path-race isolation. Windows selects Turso's IOCP backend;
macOS retains its existing backend. Windows rejects hard-linked database and
lock files, reparse points, and changed volume/file identities. New Windows
locks receive a protected DACL for the current user, SYSTEM, and administrators;
existing locks granting other identities access are rejected rather than repaired.
The native Windows persistence, multiprocess, snapshot, and admission tests cover
these cooperating-process contracts. These checks do not claim hostile-path
containment against another process with the same user credentials.

`Database::prepare` captures facts, every immutable document revision, current
pointers, entities, and the database commit revision in one read transaction.
The returned `Preparation` releases that transaction before callers evaluate
rules or inspect Git. Its clones share one document allocator. All collaborating
stores prepare from the same value; batches and document creations reject
mixing with another preparation, even at the same database revision.

`apply` acquires the native writer transaction, checks the captured database
revision before any batch changes, and commits the next revision atomically.
A competing commit makes the preparation stale; discard it and re-evaluate the
original request from a new snapshot. Never relabel an old proposed batch.
Document/entity CAS remains independently enforced. Empty batches check their
basis without advancing the revision. No whole-command lock is held.

Snapshots currently retain all immutable records for correctness-first owner
reconstruction; memory is proportional to retained database content, not merely
the current selected documents. No transaction remains open during processing.
The fresh storage schema is version 2; version 1 is rejected without migration.

## Use

```rust,no_run
use pisct_db::{Database, DocumentBody};

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let database = Database::open("state/pisct.db").await?;
let preparation = database.prepare().await?;
let create = preparation.prepare_document(DocumentBody::new(b"first".as_slice()))?;
let document_id = create.document_id();

let mut changes = preparation.write_batch();
changes.create_document(create)?;
database.apply(&changes).await?;

let document = database.document(document_id).await?.expect("committed document");
assert_eq!(document.body().as_bytes(), b"first");
# Ok(())
# }
```

Writes are normalized before execution and commit atomically across stores.
Read transactions enable SQLite's query-only guard; raw SQL is nevertheless a
private trusted implementation boundary, not a public or compile-time SQL
capability system. Schema mismatch, stale revisions, conflicts, exhaustion,
native contention, cleanup failure, and unknown commit outcomes remain distinct
typed failures. Unknown commit acknowledgement is reconciled by the caller from
durable natural identities and exact snapshot revisions; the database does not
invent command receipts or claim universal exactly-once execution.

The read capability has no write or preparation entry point:

```compile_fail
# async fn example(reader: pisct_db::ReadDatabase) {
let preparation = reader.prepare().await;
# }
```

## Non-goals

This crate does not own rule evaluation, derived facts, state-machine hooks,
replication, leader election, workflow policy, migrations, UUIDs, content
digests, retry receipts, or application cutover policy.
