# PISCT Planning Gate

Load this reference while authoring, reviewing, or confirming planning.

Use the already-loaded plane coordinator for scoped inspection, draft selection and editing,
identity and lineage rules, frozen review, affected confirmation, and recovery.
Planning publication, candidate confirmation, and external file generation are
separate transitions. Review acceptance alone does not promote a candidate;
affected owners govern confirmation while unaffected work may continue.

Specifications settle desired behavior, boundaries, ownership, public APIs,
models, compatibility, non-goals, and acceptance. Sequences describe cohesive,
reviewable cycle outcomes and explicit dependencies. Cycles and tasks carry
enough implementation detail to establish ownership, acceptance, and meaningful
verification. Prefer detailed near-term work, but author future cycle or task
detail when supported by settled decisions. Do not impose a just-in-time-only
ban, fixed task count, line budget, or arbitrary implementation-size cap.

Task boundaries follow a complete observable outcome, shared invariants,
dependencies, and reviewer context. Split independent outcomes; keep coupled
changes together when splitting would leave a knowingly incomplete contract.
Numeric path order creates no dependency. Planning future work does not make it
eligible for implementation; current declared readiness remains authoritative.

Published documents use an unnumbered H1 title and permanent ISO 2145 clause
locators for H2 and deeper sections. Named references resolve on publication to
exact immutable clauses. Use references for actual dependencies rather than
copying ancestor documents into every child contract.

Planning review covers the complete frozen candidate package: affected documents
and their before state, scopes, dependencies, lineage, expanded references,
source basis, and active conflicts. Do not reconstruct or supplement it with
newer planning. Guarded rebase, candidate replacement, or abandonment follows
current state and the authorized planning decision. Assigned planning reviewers
enter through `$pisct:plane-protocols`, not through this coordinator gate.
