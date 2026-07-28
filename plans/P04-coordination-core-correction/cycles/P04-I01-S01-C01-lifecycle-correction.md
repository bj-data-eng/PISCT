# P04/I01/S01/C01 Lifecycle Correction

## 01. Outcome

Replace batch task review and dead-end planning revisions with one deterministic
execution and replanning state machine.

## 02. Scope

The cycle owns lifecycle selection and advancement, review derivation,
dependency eligibility, planning-snapshot invalidation and resumption, initial
author prompt construction, role-event replay, and focused integration tests.

## 03. Tasks

1. `P04/I01/S01/C01/T01` implements the complete foundational correction.

## 04. Integration Invariants

1. Task completion never satisfies a dependency.
2. Task-review acceptance is the only transition that accepts its
   implementation.
3. A pending task review outranks new implementation selection.
4. Replanning never creates a second hierarchy entity for an existing path.
5. Replanning preserves unaffected accepted work and invalidates every changed
   frozen planning input.
6. Initial authoring is the only role allowed to compile without immutable
   planning revisions.
7. Every event and projection remains deterministic under replay.

## 05. Evidence

Use focused lifecycle tables, dependent and independent task fixtures,
mid-implementation snapshot revisions, changed and unchanged section
dependencies, newly added tasks, stale checked-out work, failure rollback, and
projection rebuild tests.

## 06. Final Gate

Required Rust checks, the complete runtime contract suite, Git diff checks, and
the absolute unsafe scan must be clean before holistic review.
