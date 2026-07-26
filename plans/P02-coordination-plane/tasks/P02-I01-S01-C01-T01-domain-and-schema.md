# P02/I01/S01/C01/T01 Domain And Schema

## 01. Objective

Define the final P02 domain types and replace the P01 database with one fresh
schema matching those types.

## 02. Work

- Model typed hierarchy, revision, section, snapshot, assignment, finding,
  verification, repository, Git span, and operation identities.
- Make invalid paths, parent combinations, section trees, revisions, and
  transitions unconstructable after normalization.
- Replace current event payloads, projection tables, and schema-upgrade code.
- Allow multiple projects in one workspace to reference the same repository.
- Retain local Turso, workspace-scoped idempotency, append-only events, and
  rebuildable projections.
- Expose no backend or `gix` type through the public crate surface.

## 03. Acceptance

1. A fresh database initializes exactly the P02 schema.
2. A non-P02 schema is rejected without mutation.
3. Every public authored request normalizes into typed owned domain values.
4. Invalid hierarchy, revision, identity, text, and transition inputs return
   semantic errors without panic.
5. Event replay reconstructs byte-equivalent current projections.
6. Two project paths may share one canonical repository root.
7. All owned Rust remains free of `unsafe`.

## 04. Evidence

Use focused construction, transition, idempotency, transaction rollback,
concurrency, and replay tests before the full Rust gate.
