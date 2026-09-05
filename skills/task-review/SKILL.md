---
name: task-review
description: Use only under the PISCT task-reviewer profile to review one task's complete derived implementation span read-only against its acceptance and resulting source.
---

# PISCT Task Review

Load `../workflow/references/review-protocol.md` and follow it for the supplied
task-review path. Load `../workflow/references/testing.md` when behavior or test
evidence is in scope, then apply this rubric.

Return `accepted` only when all applicable items pass without blocking findings:

1. Every acceptance criterion is implemented without placeholder or silent scope
   reduction.
2. Resulting behavior handles relevant normal, edge, invalid, and failure paths.
3. Behavior work has focused test-first evidence that failed for the expected
   missing behavior and now passes through a real front door. Tests assert
   outcomes, introduce no production surface solely for testing, and
   characterization covers affected behavior-preserving refactors.
4. Types encode intended semantics and phases; invalid states, conversions, and
   errors are constrained and explicitly owned.
5. Repository ownership, component roles, dependency direction, adapters, and
   host/backend separation remain correct.
6. Reexports, errors, traits, documentation, examples, defaults, features,
   compatibility, and API checks are correct where affected.
7. Diagnostics, cancellation, lifecycle/state behavior, fake/real parity,
   capabilities, test-double semantics, and bounded observable waits are correct.
8. Dependencies are justified; feature commands are valid; generated, snapshot,
   and fixture changes come from their owner.
9. Applicable safety invariants hold. PISCT-owned Rust contains no unsafe;
   Required Clippy is clean; new Advisory sites and affected review markers were
   inspected; no policy change or suppression hides a defect.
10. The complete diff is minimal, intentional, formatted, residue-free, and
    represented by logical commits.
11. Focused and configured verification matches the task and is credible.

Green tests alone never establish a clean result.

For instruction changes, also verify one owner per decision, discriminating
triggers, direct conditional routing, exact role/skill bindings, preserved
authority and safety boundaries, complete evidence, and independent realistic
route tests. Configuration presence or matching prose is not behavioral proof.
No additional instruction-review action is required.
