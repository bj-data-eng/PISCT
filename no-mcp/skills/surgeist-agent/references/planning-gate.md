# Planning Gate

Use the planning pipeline `specification -> implementation sequence when required -> current cycle plan`. Persist that pipeline before code when any condition is true:

- more than one independently reviewable implementation task;
- a public API, public error, feature, or type-modeling change;
- behavior spanning modules or repositories;
- dependency, generated-artifact, snapshot, fixture, or migration work;
- root facade, adapter, API-artifact, or submodule-pointer integration;
- the user requests a plan.

Before writing the specification, resolve every material open design decision with
the bounded procedure in `design-and-writing.md`. Select from evidence and
invariants automatically. Ask the user only when tied alternatives create
materially different product behavior or public commitments and no available
evidence supplies the missing authority. Record resolved decisions in the
specification; do not persist a separate brainstorm artifact.

A task qualifies for the one-task brief exception only when every statement is true:

- it fixes one already-understood behavior defect;
- it is confined to one owning crate and one coherent module/test surface;
- it changes no public API/type model, dependency, feature, generated artifact, migration, facade, adapter, or submodule pointer;
- it requires no unresolved product or architecture choice;
- one worker and one logical implementation commit can complete it.

When the exception applies, the brief must name the defect, expected behavior, owning files/module, regression test, constraints, acceptance criteria, and exact command set derived from the same local `AGENTS.md`, README/task runner, CI, Cargo feature, generator, API/semver, dependency, and MSRV inventory required for a planning packet. Normalize it as UTF-8 with LF line endings, no trailing line whitespace, and exactly one final newline; give the full text a stable ID and SHA-256 digest. Record both and supply identical text/digest to worker and reviewer. Preserve the full normalized brief in the completion record. A one-task brief receives no specification, sequence, or cycle-plan review, but the task reviewer verifies the contract and digest.

Otherwise persist the planning pipeline.

Normalize every planning artifact the same way. Compute its reviewed revision exactly as defined in `cycle-foundation.md` and record that revision with the review verdict. Planning reviews are task-local evidence; do not persist review transcripts or handoff chatter as planning documents.

## Specification

Write the specification first at `<design-owning-repo>/plans/specs/<initiative>.md`. A single-crate initiative is designed in that crate repo. A cross-crate initiative is designed in the root coordination repo; do not copy an authoritative spec into leaf repos.

The specification settles the initiative before executable planning. It contains only the material sections applicable to the work:

- outcome, non-goals, ownership, current evidence, constraints, and architectural boundaries;
- public front-door API, compatibility classification, semantic types and phases, invariants, conversions, state transitions, commands/events, errors, and capability contracts;
- behavior, error, state-transition, fake/real, feature, dependency, and artifact matrices where relevant;
- concrete module/API/code outlines and named test outlines detailed enough that workers need not redesign while coding;
- docs/examples, MSRV, dependency, generated-artifact, root-integration, and migration implications;
- stable section identifiers and finite initiative acceptance criteria.

The specification owns decisions, not execution. Exclude task ordering, commit choreography, copied workflow gates, review templates, execution logs, contingency catalogs, and broad future roadmaps. There is no minimum length. About 1,000–1,200 physical lines is normal for a genuinely detailed initiative; 3,000 physical lines is a hard ceiling, never a target. If a coherent spec cannot fit, split it automatically into a short initiative index and bounded specs along a durable ownership, phase, or API boundary. Never split merely to evade the ceiling, and never create a reference chain deeper than index to spec section.

Obtain a separate clean specification review from a newly spawned `surgeist-planning-reviewer` before writing the implementation sequence or cycle plan.

## Implementation Sequence

After the specification is clean, write `<design-owning-repo>/plans/sequences/<initiative>.md` when the initiative requires more than one cycle or crosses repository boundaries. Only a one-cycle, single-repository initiative skips this artifact and proceeds directly from specification to cycle plan.

For each ordered cycle, record a stable cycle ID, owning repository, bounded outcome, exact specification sections, prerequisites, entry state, exit evidence, and cross-repository or root handoff. The sequence expresses dependency order only. It contains no task steps, code outline, test outline, exact commands, commit plan, review template, execution status, or detailed future-cycle plan.

An implementation sequence is at most 400 physical lines. If the ordered initiative cannot fit, split the initiative at a durable phase boundary and give each phase its own specification and sequence instead of expanding the document. Obtain a separate clean sequence review from a newly spawned `surgeist-planning-reviewer` before writing the first cycle plan.

## Current Cycle Plan

Write only the next ready cycle at `<cycle-owning-repo>/plans/cycles/<initiative>-<cycle-id>-<outcome>.md`. Use the cycle ID from the sequence; for a one-cycle initiative use `C01`. A cycle plan is a finite executable bridge from the reviewed desired state to code and has exactly this shape:

1. **Header:** title, cycle ID, owning repository, status (`draft`, `reviewed`, `in_progress`, `complete`, or `superseded`), cycle base, exact reviewed specification path/revision and section IDs, exact reviewed sequence path/revision and entry when present, and bounded outcome.
2. **Boundary:** explicit non-goals plus only the current-state evidence, assumptions, constraints, ownership, and resolved decisions needed for this cycle.
3. **Impacts:** one compact record covering public API classification, dependencies/features, generated artifacts, docs/examples, MSRV, root follow-up, and confirmation that owned code remains free of `unsafe`; write `none` or `unchanged` rather than adding empty sections.
4. **Tasks:** a small ordered sequence. Each task records files/area, intended behavior/outcome, RED evidence, acceptance criteria, exact commands, dependencies, and intended commit.
5. **Completion:** observable cycle acceptance, exact final command list, required handoff, and any genuine unresolved blocker.

One cycle contains at most eight tasks and its plan at most 400 physical lines. The cycle plan contains no detailed design rationale and no later-cycle task detail; future work remains one bounded entry in the reviewed sequence. Reference exact specification and sequence sections instead of copying them. Task names state bounded outcomes; verbs such as “improve,” “refactor,” or “handle edge cases” require an explicit object and observable limit.

Planning stops when a competent worker can start without inventing a product or architecture decision and completion is objectively observable. Give each worker and reviewer the current cycle plan plus only the exact referenced specification sections and sequence entry needed for that assignment. Do not hand them an entire large spec by default. Planning references are one hop: a cycle plan may point to exact spec/sequence sections, but those sections may not delegate required decisions to another planning document.

Obtain a separate clean cycle-plan review from a newly spawned `surgeist-planning-reviewer` before implementation. Write a later cycle plan only after the preceding cycle is landed, published, remotely verified, and handed off; then record the new cycle base and confirm the reviewed specification and sequence remain valid. Never pre-author later detailed cycle plans.

Any non-status-only change to a reviewed planning artifact creates a new semantic revision and requires a fresh `surgeist-planning-reviewer` review of that artifact. Downstream reviews are invalidated only by material changes: specification changes to objective, boundary, ownership, API/model, behavior/error/test contract, or cycle decomposition invalidate the affected sequence and cycle-plan reviews; sequence changes to order, ownership, dependency, entry/exit evidence, or handoff invalidate affected cycle-plan reviews; cycle-plan changes to scope, task acceptance/order, dependency/feature/artifact handling, command set, landing, or handoff invalidate its review. If a material change alters the contract of an implemented or reviewed task, stop, return the cycle plan to `in_progress`, use a fresh `surgeist-worker` to reconcile it, append the fix span to that task's ordered range, rerun its acceptance evidence, and obtain a fresh `surgeist-task-reviewer` review of the complete ordered task range; invalidate and repeat the `surgeist-holistic-reviewer` review for any affected cycle. Invalidation is transitive through every gate that consumed the superseded revision.

Cycle-plan status transitions are administrative but auditable: `draft` before cycle-plan review, `reviewed` after its clean verdict, `in_progress` before the first implementation task, and `complete` in a separate coordinator-owned status-only planning commit after all task acceptance criteria and task reviews are clean but before final checks and holistic review. If holistic review or a final check fails, make a status-only `in_progress` commit before corrective implementation; after the fix is task-clean, make a new status-only `complete` commit before repeating final checks and holistic review. These administrative commits are part of the cycle range but not a task range and do not change the reviewed semantic revision. Publication is recorded in the handoff, so no post-publication status commit exists.

Legacy plans are inert evidence, not active planning packets. Never select, adopt, or reinterpret one implicitly. When the user explicitly asks to continue an old plan, adapt its still-valid material into new artifacts under `plans/specs/`, `plans/sequences/`, and `plans/cycles/`, then run the normal reviews before implementation. Leave the original untouched unless the user explicitly requests moving or rewriting it.
