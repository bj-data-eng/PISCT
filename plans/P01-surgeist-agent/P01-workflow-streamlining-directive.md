# P01 Workflow Streamlining Directive

## 1 Authority And Purpose

This project directive records the user-authorized requirement to simplify the
`surgeist-agent` instruction system from repository discovery through planning,
execution, review, delivery, and release.

The change must preserve the useful product boundaries already established by
the project while removing contradictory contracts, duplicated policy,
runtime-specific prompt instructions, unnecessary lifecycle ceremony, and
documentation that is loaded outside the decision where it is needed.

This directive defines the required outcome and work boundaries. A later
initiative specification may settle implementation details, but it must not
weaken the simplification goals or reproduce the current instruction volume in
a new structure.

## 2 Current Problems To Resolve

The present system is not a single fluent workflow. It is a large transitive
prompt graph with overlapping authorities. The implementation must resolve all
of these demonstrated problems:

1. `skills/review/SKILL.md` and
   `skills/workflow/references/review-rubrics.md` define incompatible
   machine-readable verdict shapes.
2. `skills/worker/SKILL.md` and
   `skills/workflow/references/handoff-contracts.md` define incompatible worker
   result shapes even though the focused worker contract says to return only
   its local schema.
3. Workflow and sprawl instructions prescribe orchestration fields, agent
   lifecycle operations, model choices, profile availability, and fixed wait
   behavior that are not stable capabilities of the host runtime.
4. Plans are described as semantic authority and the coordination projection as
   execution-state authority, while cycle-plan status is also mutated and
   committed in Git throughout execution.
5. The coordinator envelope is described as explicit and immutable, while
   implementation is also treated as implied authority to commit, land, and
   publish directly to remote `main`.
6. Safety, acquisition, ownership, coordinator-only mutation, fresh-agent, Git,
   review, and publication rules are repeated across many skills and
   references despite the stated single-owner policy.
7. Small and medium changes can trigger initiative-scale planning, several
   independent agents, task and holistic review, publication, whole-crate
   sprawl review, and versioning regardless of actual risk.
8. Skill-policy changes are validated by the instruction system they modify and
   receive no independent consistency review, allowing conflicts and stale
   runtime assumptions to survive.
9. `README.md` mixes quick-start material with storage internals, migration
   history, wire formats, launcher behavior, and the complete MCP catalog.
10. `AGENTS.md` repeats workflow authority and boundary prose instead of acting
    as a compact repository-fact discovery entry point.

## 3 Required System Shape

The streamlined system must have one directional flow:

```text
repository facts
-> shared invariant policy
-> risk-proportional planning
-> execution and verification
-> proportional independent review
-> explicitly authorized delivery
-> optional release closure
```

Each fact, state, schema, and transition must have one canonical owner. Other
documents may route to that owner but must not restate a competing version.

The system must distinguish:

- product and repository facts, owned by committed repository sources;
- stable engineering invariants, owned by one small shared policy;
- execution state, owned by the coordination projection when coordination is
  in use;
- Git objects and topology, owned by Git;
- delivery authority, derived from the user's request and repository policy;
  and
- release activities, which are separate from ordinary implementation
  completion.

## 4 Required Changes

### 4.1 Consolidate Contracts

Create one canonical output contract for each machine-consumed result:

- worker result;
- review verdict and findings;
- sprawl result, if retained;
- blocker;
- candidate delivery; and
- promotion result.

Remove every duplicate schema from non-owning documents. Validate the canonical
schemas deterministically so incompatible examples cannot be committed.

### 4.2 Remove Runtime API Details From Policy

Remove hard-coded orchestration request fields, model and reasoning selections,
fixed wait durations, agent cleanup operations, and assumed custom-profile
availability from normative skills.

Agent profiles may declare their own model configuration. Workflow policy may
require properties such as independent review or clean context, but the active
coordinator must satisfy those properties through capabilities actually
exposed by the current runtime. Missing optional optimization capabilities must
not block otherwise valid work.

Required role availability and tool contracts must be checked through
deterministic plugin/runtime validation rather than prose examples that can
become stale.

### 4.3 Establish One Execution-State Authority

Remove mutable execution status and status-only commits from canonical planning
documents. A reviewed plan remains a semantic contract until its content
changes. When the coordination plane is used, it alone records pending,
checked-out, blocked, completed, reviewed, published, and closed execution
state.

A semantic plan change continues to invalidate only the decisions and evidence
that depended on the changed content. Administrative state changes must not
create new semantic revisions or Git churn.

### 4.4 Separate Implementation From Publication

Replace implied publication with explicit delivery modes:

1. **Inspect:** read-only investigation or review.
2. **Implement:** modify and verify the authorized local scope; create commits
   only when the request or active delivery contract authorizes them.
3. **Publish:** land, push, promote, or otherwise mutate a remote only when the
   user request or an already-established repository delivery contract clearly
   authorizes that boundary.

The workflow must not infer remote-`main` publication merely from a request to
implement, fix, test, or refactor. Publication procedure must respect the
repository's configured branch and review policy rather than impose one
universal direct-main strategy.

### 4.5 Introduce Risk-Proportional Planning

Replace the current near-binary brief-or-full-pipeline decision with three
planning tiers:

- **Small:** one compact task brief for bounded, low-risk work in one
  repository.
- **Medium:** one reviewed cycle plan for multiple tasks or a meaningful
  integration surface that does not require initiative-wide architecture.
- **Large:** specification, sequence when genuinely needed, and current cycle
  plan for public architecture, migration, multi-cycle, or cross-repository
  work.

Task count alone must not force a large specification. Planning depth is
selected from public-contract risk, architectural reach, migration or
persistence risk, repository count, reversibility, and coordination needs.

Planning documents must contain decisions and acceptance criteria, not copied
workflow gates, execution logs, review templates, or arbitrary target lengths.

### 4.6 Simplify Review And Correction

Use one independent candidate review by default.

- Per-task reviews are required when separately implemented task ranges need
  independent acceptance before composition.
- A distinct holistic review is required only when multiple task results,
  modules, repositories, or integration surfaces create a real composition
  risk.
- Root integration needs one complete integration review; it must not
  automatically duplicate another review with the same effective scope.
- Re-review only the gates invalidated by a semantic change.
- A patch-equivalent rebase requires topology and range-diff verification, not
  automatic repetition of every planning and correctness review.
- A worker may correct its own bounded implementation when doing so preserves
  accountability and context. A fresh worker is required for failed ownership,
  abandoned state, or an independence need, not for every review finding.
- Reviewer independence means independence from authorship and coordination;
  it does not require discarding a valid reviewer identity after every
  iteration.

Any actionable correctness finding still blocks clean completion until it is
resolved or authoritatively determined to be out of scope.

### 4.7 Move Sprawl And Versioning To Release Boundaries

Do not require a whole-crate sprawl review and version bump after every ordinary
initiative.

Sprawl review is required only at an explicit release, milestone, accumulated
maintenance threshold, or user-requested architecture review. Versioning is
required only when producing a versioned release candidate or when the user
explicitly requests a version transition.

Documentation-only or internal project completion must not automatically
advance a package version. Mechanical opportunities remain planning input and
do not create implementation authority.

### 4.8 Reduce Prompt Duplication

Create one compact shared invariant document covering only stable rules such as:

- repository ownership;
- preservation of unrelated work;
- the prohibition on executable `unsafe`;
- external-software acquisition authority;
- evidence-backed completion; and
- dependency and public-boundary discipline.

Focused skills must state only their trigger, local authority, minimal
procedure, output contract, and stop condition. They link to shared policy
instead of paraphrasing it.

Detailed Rust modeling, Clippy maintenance, storage migration, protocol, and
release guidance remains opt-in and must not load for an unrelated task.

### 4.9 Restructure Repository Documentation

Reduce `AGENTS.md` to a compact repository discovery guide containing:

- the plugin selector;
- repository identity and ownership;
- authoritative source pointers;
- the local command inventory; and
- the nearest excluded responsibilities.

Reduce `README.md` to product purpose, quick start, high-level work model,
storage location, build/run instructions, and common verification.

Move durable detail into non-automatically-loaded documentation:

- coordination and lifecycle model;
- MCP protocol and compact output formats;
- storage schema and migration history;
- dashboard and launcher behavior; and
- complete tool reference.

Exact request and response fields should be owned by source and generated tool
schemas wherever possible rather than manually mirrored in prose.

### 4.10 Add Independent Instruction Validation

Changes to skills, profiles, workflow references, schemas, or `AGENTS.md`
templates require an independent consistency check that does not treat the
modified instruction text as its own authority.

Validation must cover:

- unique ownership of rules and result schemas;
- valid reference paths and acyclic loading;
- current runtime/tool field compatibility;
- availability or graceful degradation of optional profiles;
- absence of contradictory triggers, permissions, states, and output formats;
- prompt-load size for representative small, medium, large, review, and
  release tasks; and
- proof that focused tasks do not transitively load unrelated procedures.

## 5 Migration Requirements

The simplification must preserve existing coordination data and product
behavior unless a separately reviewed implementation explicitly changes them.
Instruction cleanup alone does not authorize a database schema change, MCP
behavior change, event rewrite, hierarchy rewrite, or deletion of historical
planning artifacts.

Existing plans and review reports remain historical evidence. New workflow
rules apply prospectively. When an active cycle depends on a removed
administrative plan status, reconcile its semantic plan revision with the
current projection once and retain a short migration record; do not manufacture
replacement status commits.

Plugin installation metadata, custom profiles, focused skills, and documented
tool names must remain mutually discoverable throughout the transition.

## 6 Implementation Order

Perform the work in this dependency order:

1. inventory every rule, schema, trigger, reference edge, and runtime-specific
   assumption and assign one intended owner;
2. define the target authority map, delivery modes, planning tiers, review
   matrix, and canonical result schemas;
3. correct executable contradictions in review, worker, and orchestration
   contracts;
4. remove duplicate policy and split execution state from planning content;
5. simplify planning, review, correction, publication, sprawl, and versioning
   gates;
6. reduce focused skills and eliminate unrelated transitive loading;
7. restructure `AGENTS.md`, `README.md`, and detailed documentation;
8. add independent contract, reference-graph, runtime-compatibility, and
   prompt-budget validation; and
9. run representative end-to-end scenarios through every planning and delivery
   tier before replacing the installed plugin version.

Each step must leave the repository internally consistent. Do not create a
second temporary workflow that remains authoritative beside the old one.

## 7 Boundaries

- Do not weaken correctness, repository ownership, preservation of unrelated
  work, the executable-unsafe prohibition, or evidence requirements.
- Do not remove the coordination server, event ledger, rebuildable projection,
  dashboard, commit-message validator, or history-import capability.
- Do not change product-domain Rust behavior merely to simplify instruction
  text.
- Do not replace the current system with another monolithic skill or another
  deeply chained reference graph.
- Do not encode current model names, reasoning levels, or orchestration JSON
  fields as durable product policy.
- Do not require publication, release, sprawl review, or versioning when the
  authorized task stops at local implementation.
- Do not preserve duplicate prose solely for standalone readability; use a
  concise link to the canonical owner.

## 8 Acceptance And Stop Condition

The directive is satisfied only when:

1. every normative rule and machine-consumed result has one canonical owner;
2. worker and reviewer outputs have one validated schema each;
3. no normative instruction invokes nonexistent orchestration fields or
   lifecycle operations;
4. repository planning contains semantic intent while execution state has one
   current authority;
5. inspect, implement, publish, and release boundaries are unambiguous;
6. representative small, medium, and large tasks select proportionate planning
   and review gates;
7. a one-task change does not automatically require both task and holistic
   review, remote publication, whole-crate sprawl review, or versioning;
8. semantic changes invalidate only dependent evidence, while administrative
   or patch-equivalent transitions do not restart unrelated gates;
9. focused task prompt loading excludes unrelated storage, protocol, Clippy,
   modeling, sprawl, versioning, and root-integration procedures;
10. `AGENTS.md` and `README.md` serve their narrow discovery and onboarding
    purposes;
11. independent validation finds no conflicting triggers, permissions, states,
    schemas, or runtime assumptions; and
12. end-to-end scenario tests demonstrate a fluent path from repository
    discovery to the explicitly authorized completion boundary.

Completion requires measured reduction in automatically loaded instruction
surface and demonstrated reduction in workflow transitions for small and
medium tasks. File movement or lower line count alone is not sufficient if the
same complexity remains transitively mandatory.
