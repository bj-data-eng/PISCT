# Implementation Review Rubrics

## Task Implementation Review Rubric

Inputs: task contract, exact ordered task range (one or more full-SHA spans), worker evidence, resulting source at the latest span head, current cycle plan, exact referenced specification/sequence sections and reviewed revisions, and repository invariants. For a one-task brief, verify the stable brief ID, full normalized text, and SHA-256 digest match the worker contract.

Scope the verdict to the effects of that task's complete ordered commit range. Inspect each span and the composed resulting source; intervening commits are context, not reviewed task scope. Return `CLEAN` only when all items pass:

1. **Contract completeness:** every task acceptance criterion is implemented, with no placeholder or silent scope reduction.
2. **Correctness:** the resulting behavior handles normal, edge, invalid, and failure paths relevant to the task.
3. **Test-first proof:** behavior work has a focused test named for its triggering condition and observable outcome that failed for the expected reason before implementation and now passes. It exercises real front-door behavior by default, asserts behavior rather than implementation trivia or substitute call counts, and introduces no production-visible surface solely for testing. For a behavior-preserving refactor, characterization assertions cover every observable behavior the changed structure could alter.
4. **Model integrity:** types encode the intended semantics and phases, invalid states are constrained, and conversions/errors are owned and explicit.
5. **Boundary integrity:** repository ownership, crate role, dependency direction, adapter placement, and host/backend separation are preserved.
6. **Public surface:** reexports, errors, traits, docs, examples, defaults, feature behavior, compatibility classification, and API checks are correct where affected.
7. **Operational quality:** diagnostics, cancellation/lifecycle/state behavior, fake/real parity, and capability handling are correct where relevant. Test doubles preserve every relevant side effect and semantic; asynchronous evidence waits on fresh observable conditions with bounded diagnostic deadlines rather than arbitrary sleeps.
8. **Dependencies and artifacts:** new dependencies are justified; feature commands are valid; generated/snapshot/fixture deltas come from their owner and are explained.
9. **Safety and lint discipline:** no Surgeist-owned unsafe or unsafe-enabling allowance exists; no broad lint suppression hides a defect.
10. **Change hygiene:** the diff is minimal, intentional, formatted, free of unrelated rewrites/residue, and represented by logical commits.
11. **Verification:** reported focused and configured checks match the task and their evidence is credible. A reviewer may rerun targeted commands.

Do not approve merely because tests are green. Tests are one evidence source, not the full rubric.

## Holistic Implementation-Cycle Review Rubric

Inputs: current cycle plan plus its exact referenced specification/sequence sections and reviewed revisions, or task brief; exact `cycle_base..cycle_head`; canonical task verdict artifacts (token, scope, and evidence checked, without worker/reviewer narrative summaries); final command evidence; and applicable invariants.

This is the final implementation gate. It is holistic because it reviews the complete cycle as one composed result rather than revisiting individual worker steps. It is still strictly scoped to the supplied commit range and effects caused by that range—not to the entire repository backlog.

The reviewer may inspect any surrounding source, dependency, call path, or test needed to understand the range. Unrelated pre-existing defects go under observations or an owning-repo handoff.

Return `CLEAN` only when all items pass:

1. **Whole cycle objective:** the cycle outcome, every cycle-plan acceptance criterion, and the applicable specification/sequence contract are satisfied without claiming later-cycle work.
2. **Composition:** task results fit together with no gaps, contradictions, duplicated interpretation, missed call sites, or ordering/lifecycle bugs.
3. **Architectural discipline:** the full range improves or preserves crate ownership, dependency direction, adapter placement, typed boundaries, and host independence.
4. **Model coherence:** phases, identities, units, symbolic values, conversions, state transitions, errors, commands, and capabilities remain coherent across changed modules.
5. **Regression surface:** the range does not break surrounding callers, feature combinations, fakes, examples, integrations, or public contracts.
6. **API product quality:** the final front-door surface, names, docs, errors, defaults, examples, feature flags, and compatibility classification are intentional.
7. **Verification quality:** tests collectively cover behavior and integration; the chosen command/feature matrix is sufficient; generators and artifacts are current.
8. **Dependency and maintenance cost:** no avoidable coupling, dependency sink, cycle risk, unjustified dependency, or coordination burden was introduced.
9. **Safety and discipline:** repository-wide evidence and the complete range contain no Surgeist-owned unsafe, broad suppression, test weakening, generated hand-edit, or CI/policy bypass.
10. **Range integrity:** commits and final diff contain only intentional cycle work, and the implementation matches the reviewed planning packet or brief.

Even a one-task cycle receives both its task review and this distinct holistic review because the lenses and scopes differ.
