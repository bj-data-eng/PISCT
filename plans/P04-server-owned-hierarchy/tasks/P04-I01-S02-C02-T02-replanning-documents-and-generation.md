# P04/I01/S02/C02/T02 Replanning Documents And Generation

## 01. Outcome

Prove active planning revision, document authority, deterministic generation,
restart equivalence, and bounded compact/JSON reads through strict public MCP
scenarios.

## 02. Dependency

Accepted `P04/I01/S02/C02/T01`, including its immediate task review.

## 03. RED Evidence

Add scenarios exposing missing planning-state variants, imprecise invalidation,
old assignment submission, unsupported document operations, paging drift,
mutable revisions, heading/file-order drift, orphaned documents, edited
generated output, and summary/JSON semantic or size mismatch.

## 04. Work

Own replanning, document, generation, restart, and read-format scenario files;
test-only assertions and fixtures needed by those cases; and parity migration of
equivalent imperative cases.

Cover proposal, review, accept, reject, interruption, resumption, seeding,
pending/checked-out/completed/reviewed invalidation states, insert/replace/move/
archive/restore, dependency add/remove, ISO headings, ordering, search, paging,
revision immutability, snapshot digest, preview/apply/verify, drift, orphan
prevention, accepted replanning generation, and normalized restart.

## 05. Acceptance

1. Rejected planning changes leave execution unchanged.
2. Accepted changes invalidate only affected assignments and dependency closure.
3. Superseded assignments cannot submit.
4. Every document operation and boundary is deterministic and revision-safe.
5. Generated folder, filenames, headings, manifest, sections, and bytes match
   the accepted snapshot.
6. Edited, missing, extra, or orphaned generated artifacts fail.
7. Every read-only tool has semantic summary/JSON parity, deterministic paging,
   smallest-scope bounds, and small/medium/large byte measurements.
8. Restart preserves normalized planning, document, generation, and read state.

## 06. Evidence

Run strict replanning/document/generation/read scenarios, renderer and document
focused tests, comprehensive conformance filters, coverage meta-tests, and
accepted Rust gates.

## 07. Commit

Commit only replanning, document, generation, read-format scenarios, helper
extensions, parity migrations, and evidence.
