# PISCT DB

`pisct-db` owns the local Turso database, its schema, and its transaction
boundary. It presents a small crate-owned API: callers do not receive SQL,
Turso connections, or backend transaction handles.

The initial schema stores relations and set-valued facts, immutable document
revisions with a current revision pointer, and stable entity addresses. Its
identities are compact database-local integers and composite keys. UUIDs,
cryptographic digests, workflow policy, rule evaluation, replication, and
leader election belong to callers or later adapters when their requirements
justify them.
