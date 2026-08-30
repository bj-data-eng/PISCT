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

One external leader opens a database once and distributes clones of that
`Database` handle. Independently opened owners for the same file are outside
the contract; leader election and follower routing remain above this crate.

`Database::prepare_document` allocates a compact identity synchronously. Keep
the returned command within that live owner session. Gaps from abandoned
commands are valid, and a new owner may reuse an uncommitted gap after reopen.
This gives every write a caller-retained identity for cancellation or
unknown-commit reconciliation without UUIDs, hashes, or receipt tables.

## Use

```rust,no_run
use pisct_db::{Database, DocumentBody, WriteBatch};

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let database = Database::open("state/pisct.db").await?;
let create = database.prepare_document(DocumentBody::new(b"first".as_slice()))?;
let document_id = create.document_id();

let mut changes = WriteBatch::new();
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
cleanup failure, and unknown commit outcomes remain distinct typed failures.

## Non-goals

This crate does not own rule evaluation, derived facts, state-machine hooks,
replication, leader election, workflow policy, migrations, UUIDs, content
digests, retry receipts, or the current PISCT coordination-store cutover.
