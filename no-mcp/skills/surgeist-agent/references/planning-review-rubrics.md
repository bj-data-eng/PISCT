# Planning Review Rubrics

## Specification Review Rubric

Inputs: repository, proposed specification path and normalized-content revision, user objective, baseline source evidence, repository invariants/modeling guidance, and relevant upstream/root constraints.

Return `CLEAN` only when all items pass:

1. **Finite desired state:** outcome, non-goals, initiative acceptance, design ownership, and affected repositories bound one coherent initiative.
2. **Evidence and boundary:** current-state claims are source-backed; crate ownership, dependency direction, adapter placement, host/backend separation, and explicit non-goals are correct.
3. **API and model closure:** public front doors, compatibility, semantic types/phases, invariants, conversions, states, commands/events, errors, and capabilities are resolved wherever applicable.
4. **Behavioral closure:** behavior, edge, invalid, failure, error, state-transition, feature, fake/real, dependency, and artifact cases are represented by complete applicable matrices rather than prose gaps.
5. **Implementation readiness:** concrete module/API/code outlines and named test outlines settle material coding decisions without prescribing trivial keystrokes.
6. **Product impacts:** docs/examples, MSRV, dependencies, generated artifacts, migration, root integration, and the absolute unsafe prohibition are addressed.
7. **Sequence readiness:** cycle-sized outcomes and durable dependency boundaries can be derived without redesign, while executable task detail remains absent.
8. **Document discipline:** content is decision-oriented, within the 3,000-line ceiling, one-hop reference rule, and durable split rules; it contains no task/commit choreography, copied gates, review templates, logs, contingency catalog, or broad roadmap.
9. **Stop condition:** a sequence author or one-cycle planner can proceed without inventing a product or architecture decision.

Review the specification as the initiative's design contract. Findings identify unresolved, contradictory, excessive, or unsupported decisions; they do not demand implementation.

## Implementation-Sequence Review Rubric

Inputs: repository, proposed sequence path and normalized-content revision, exact reviewed specification path/revision, user objective, and relevant repository/root handoff constraints.

Return `CLEAN` only when all items pass:

1. **Source integrity:** the sequence cites the exact clean specification revision and every cycle cites exact applicable specification sections.
2. **Complete decomposition:** ordered cycles cover the specified initiative once, with no gap, duplicate outcome, hidden implementation increment, or oversized cycle.
3. **Dependency correctness:** ordering follows real technical dependencies; independent work is not serialized without reason and dependent work is not scheduled prematurely.
4. **Ownership:** every cycle names one owning repository and preserves crate, root-integration, API-artifact, and adapter boundaries.
5. **Entry and exit evidence:** each stable cycle ID has a bounded outcome, prerequisites, entry state, observable exit evidence, and required handoff sufficient to decide readiness.
6. **Document discipline:** the sequence is at most 400 lines and contains no task steps, code/test outlines, exact commands, commit plan, review template, execution status, or detailed future-cycle plan.
7. **Stop condition:** the next ready cycle is unambiguous, and later cycles remain bounded order entries rather than pre-authored plans.

Review the sequence as an ordering contract. Findings change decomposition or dependency facts, not implementation detail.

## Cycle-Plan Review Rubric

Inputs: repository, proposed cycle-plan path and normalized-content revision, baseline source at `cycle_base` (not implementation results), exact reviewed specification sections/revision, exact reviewed sequence entry/revision when required, user objective, and upstream/root constraints.

Return `CLEAN` only when all items pass:

1. **Source integrity:** the header identifies the exact reviewed specification sections, required sequence entry, owning repository, current cycle ID, and cycle base; the plan neither contradicts nor silently expands them.
2. **Finite outcome:** success and non-goals bound exactly the next ready implementation cycle.
3. **Sufficient context:** evidence, assumptions, constraints, ownership, and resolved decisions are only those needed for this cycle.
4. **Executable tasks:** at most eight ordered tasks give each worker a bounded outcome, RED evidence, acceptance, commands, dependency, and intended commit without prescribing obvious keystrokes.
5. **Impacts:** API, dependency/feature, artifact, docs, MSRV, root, and unsafe effects are classified compactly and correctly.
6. **Completion:** cycle acceptance, final commands, handoff, and genuine blockers are observable; canonical review/landing contracts are referenced rather than copied.
7. **Document discipline:** the plan is at most 400 lines, contains no detailed design rationale or future-cycle tasks, and obeys the one-hop reference rule.
8. **Stop condition:** a competent worker can begin without inventing product/architecture decisions, and no subjective-perfection task remains.

Review the cycle plan as the current executable contract. Findings identify missing or excessive content; they do not rewrite the plan or demand implementation.
