# P02/I01/S01/C01/T03 Deterministic Rendering

## 01. Objective

Generate a complete Git planning-tree candidate from one clean reviewed
snapshot without mutating the repository.

## 02. Work

- Render project, initiative, sequence, cycle, and task Markdown documents.
- Derive canonical folder and file names from paths and titles.
- Render ISO-numbered headings from section structure.
- Generate one manifest containing revision, section, renderer, path, and digest
  evidence.
- Preview drift against an existing project folder.
- Return a validated candidate tree and digest for T05 to apply through its
  durable Git operation journal.
- Reject manual edits, stale snapshots, missing files, and extra generated files.

## 03. Acceptance

1. Repeated rendering is byte-identical.
2. File ordering is platform-independent.
3. Rendering and drift preview never mutate the repository tree.
4. Generation never touches another project folder or unrelated work.
5. The manifest is sufficient to verify the exact source snapshot and output.
6. Generated documents contain no mutable execution state.

## 04. Evidence

Use golden byte tests, cross-order property tests, drift cases, non-mutation
tests, and a complete bootstrap-tree fixture.
