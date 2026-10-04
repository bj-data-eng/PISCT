---
name: task-review
description: Independently review one bounded implementation result and its complete derived change span against supplied acceptance criteria, source, and verification evidence. Use for focused correctness review from an ordinary caller brief.
---

# Focused Implementation Review

Load [the neutral review protocol](../coordination/references/review-protocol.md)
directly. Review the complete caller-supplied implementation basis and resulting
source against the objective, acceptance criteria, repository policy, and
affected contracts. Use `$pisct:testing` when behavior or test evidence is in
scope, then apply this rubric.

Return `accepted` only when every applicable item has sufficient evidence and no
blocking finding. Any demonstrated violation is a blocking finding even when
tests are green:

1. Every acceptance criterion is implemented without placeholder or silent scope
   reduction.
2. Resulting behavior handles relevant normal, edge, invalid, and failure paths.
3. Behavior work satisfies `$pisct:testing`'s focused evidence and applicable
   committed-checkpoint evidence review, including its conditional replay criteria.
   Tests assert outcomes through a real front door, introduce no production
   surface solely for testing, and characterization covers affected
   behavior-preserving refactors.
4. Types encode intended semantics and phases; invalid states, conversions, and
   errors are constrained and explicitly owned.
5. Repository ownership, component roles, dependency direction, adapters, and
   host/backend separation remain correct.
6. Reexports, errors, traits, documentation, examples, defaults, features,
   compatibility, and API checks are correct where affected.
7. Diagnostics, cancellation, lifecycle and state behavior, fake/real parity,
   capabilities, test-double semantics, and bounded observable waits are correct.
8. Dependencies are justified; feature commands are valid; generated, snapshot,
   and fixture changes come from their authoritative owner.
9. Applicable safety invariants hold. PISCT-governed Rust contains no unsafe;
   Required Clippy is clean; new Advisory sites and affected review markers were
   inspected; no policy change or suppression hides a defect.
10. The complete diff is minimal, intentional, formatted, residue-free, and,
    when commits are in scope, represented by coherent commits.
11. Focused and configured verification matches the task and is credible.

Within the changed code and affected callers, look for newly introduced unused
flexibility, delegating layers, duplicate helpers, and functionality already
provided by the standard library, platform, or an existing repository owner.
Check actual use and protected semantics before suggesting a concrete
replacement; a single implementation or fewer lines does not establish an
improvement. Simplification opportunities remain advisory unless evidence
establishes a defect or violated requirement. Keep them within the supplied
change boundary rather than initiating a repository-wide architectural audit.

For instruction changes, also verify one owner per decision, discriminating
triggers, direct routing only where a real condition exists, exact skill or role
bindings when the system defines them, preserved authority and safety boundaries,
complete evidence, and independent realistic route tests. Configuration presence
or matching prose is not behavioral proof. Do not invent a separate instruction
review merely because instructions changed.

Return the self-contained neutral report required by the shared protocol.
