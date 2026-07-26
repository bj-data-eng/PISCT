# P02/I01/S01/C01/T02 Document Authority

## 01. Objective

Make Turso the sole mutable authority for structured PISCT planning documents.

## 02. Work

- Create one document for every PISCT entity.
- Implement typed atomic section batches.
- Derive ISO section numbers from stable section identities and ordinals.
- Publish immutable terminal `Vxx` document revisions.
- Publish canonical planning snapshots over exact revision sets.
- Store and search individual headings and bodies.
- Record planning findings against snapshot, revision, and section identities.
- Invalidate only dependent prompts and reviews after revision changes.
- Implement the typed `admin_import` bootstrap operation for one canonical
  project folder. Parse canonical filenames and H1 paths, map ISO 2145 headings
  to stable section trees, assign `V01`, digest the normalized packet, and
  commit the complete hierarchy, revisions, and snapshot in one transaction.
- Reject links, unknown files, malformed paths or headings, duplicate or
  missing entities, invalid section depth, and partial imports.

## 03. Acceptance

1. Multi-operation edits commit completely or leave no event or projection
   change.
2. Section movement renumbers presentation without changing identity.
3. Revision numbers are store-allocated, one-indexed, and immutable.
4. Equal content produces deterministic digests.
5. Search returns bounded path, revision, section, heading, and excerpts.
6. Findings cannot target absent or mismatched sections.
7. Clean verdicts cannot survive changed dependent revisions.
8. Bootstrap import is deterministic, all-or-nothing, and produces one complete
   `V01` snapshot without requiring a pre-existing generated manifest.

## 04. Evidence

Cover section graph boundaries, generation conflicts, duplicate retry,
digest stability, search ordering, finding transitions, replay, strict
bootstrap parsing, packet-digest stability, and transaction rollback.
