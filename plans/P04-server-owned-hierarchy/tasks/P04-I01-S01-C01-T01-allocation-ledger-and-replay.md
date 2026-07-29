# P04/I01/S01/C01/T01 Allocation Ledger And Replay

## 01. Outcome

Implement one typed, immutable, transactionally allocated hierarchy command
with owner-scoped monotonic codes, retry receipts, workspace-safe revisions, and
exact-parent replay.

## 02. Dependency

None. The accepted source base is
`f63c8810082f34f41566e780d6f7c89bbb2cfcd1`. Existing uncommitted edits in the
authorized files are incomplete input and carry no evidence.

## 03. RED Evidence

Add focused failures for skipped caller codes, absent owner allocation, exact
retry duplication, changed intent, rollback consumption, historical code reuse,
workspace revision collision, textual/internal parent mismatch, overflow, purge
incarnation, and concurrent retry.

## 04. Work

Own `src/coordination/path.rs`, `document.rs`, `planning_store.rs`, `store.rs`,
`schema.rs`, and focused `tests.rs` coverage.

Define private normalized creation intent and result types, typed actor and
target workspace identities, immutable receipts, checked path construction, and
one transaction that allocates, creates, appends, applies, and records. Preserve
strict import as a separate explicit-path transaction. Replay validates the
event's textual parent path and internal parent ID against the same exact entity.

## 05. Acceptance

1. Projects allocate per workspace and each child kind per immediate parent.
2. Codes start at one, advance monotonically, and include historical siblings.
3. Exact retries return one path, receipt, event, and result after later events.
4. Changed intents receive normal cursor and conflict validation.
5. Rollback consumes no code or cursor and leaves no partial row.
6. Revision identity is workspace-scoped in one shared database.
7. Replay rejects textual/internal parent disagreement.
8. Seventeen concurrent exact retries converge on one semantic effect.
9. Purged incarnation intents cannot affect the replacement incarnation.
10. Numeric exhaustion is typed and atomic.

## 06. Evidence

Run focused model, schema, store, replay, rollback, purge, workspace, and
concurrency tests, then accepted-tree formatting, Rust tests, and Required
Clippy through the worker verification boundary.

## 07. Commit

Commit only the allocation ledger, receipt, revision, replay implementation,
and focused evidence. Preserve all coordinator planning changes.
