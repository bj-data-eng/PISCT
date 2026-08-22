# Canonical PISCT Review Rubrics

## Contents

1. Universal review protocol
2. Verdict and finding format
3. Specification-document review rubric
4. Sequence-document review rubric
5. Cycle-document review rubric
6. Task implementation review rubric
7. Holistic implementation-boundary review rubric
8. Integration-root and dependency-pin rubric
9. Finding resolution and adjudication
10. Instruction consistency review rubric

## 1. Universal Review Protocol

Every review is read-only and rubric-driven.

Dispatch correctness review for immutable planning snapshots and
implementation/coding ranges governed by `canonical-gate.md`. Behavioral or
structural instruction-system changes receive the distinct independent review in
section `10`; editorial-only instruction changes use deterministic validation.

- Give reviewers only the canonical review-action path. `reviewer_prompt` supplies
  the frozen role, action, repository basis, immutable planning revisions and
  sections, derived Git evidence, checks, stop condition, and return contract.
- A review-action path contains only P/I/S/C/T components. A `Vxx` suffix is a
  document revision address for `document_read`, never an assignment path.
  Finding locations and revision evidence do not override the explicitly
  labeled assignment path.
- The immutable snapshot and frozen prompt own selected revisions, applicable
  sections, repository/worktree identity, Git basis, checks, and return guards.
  PISCT documents own semantic planning decisions and must not duplicate these
  dynamic assignment facts. Missing or contradictory envelope evidence blocks;
  its deliberate absence from document prose does not.
- Verify that every changed or proposed artifact belongs to the immutable coordinator envelope. A useful enforcement mechanism, mirror, script, policy edit, or cleanup is still out of scope when the user-defined/discussed goal did not authorize that artifact class.
- Give every review assignment a fresh clean-context identity. A completed
  reviewer receives no follow-up and performs no later review; re-review and
  adjudication each use another fresh identity.
- Give reviewers only task-local artifacts. They inspect source, diffs, commits, tests, and generated output rather than trusting worker summaries or prior verdicts.
- For an implementation review, verify the frozen plane-derived Git span for the
  exact task, cycle, or integration-root scope. Resolve every commit in Git and
  require ancestry, parents, changed paths, trees, and scope to match the
  envelope. Missing, unresolved, extra, or differently scoped evidence is not
  clean. Projection order never replaces Git topology.
- A specification reviewer is separate from the specification author/coordinator.
- A sequence reviewer is separate from the sequence author/coordinator and
  receives the exact specification revision selected by the frozen prompt.
- A cycle reviewer is separate from the cycle author/coordinator and receives the
  exact relevant specification sections and selected sequence revision.
- A task reviewer is a separate agent from its implementation worker and coordinator.
- An integration-root reviewer is a new identity separate from the coordinator,
  every task reviewer, implementation workers, and holistic reviewer, and
  receives the complete integration range and rubric.
- A holistic reviewer is a clean-context agent that did not coordinate,
  implement, task-review, adjudicate, or perform integration-root review in that
  cycle. A planning-only reviewer remains eligible under a new identity when the
  frozen prompt supplies only the selected cycle/specification/sequence revisions,
  derived Git evidence, checks, and canonical verdict artifacts.
- Reviewers inspect the exact range first, then affected direct callers/providers/public surfaces. They expand farther only from concrete evidence of a violated rubric item and name that trigger. Unrelated pre-existing defects never become findings against the cycle.
- Any material inability to inspect required scope produces `NOT CLEAN`.
- Any external software acquisition without explicit user permission meets the P0
  workflow criteria. Evidence produced by that software is invalid until the
  exact agent-created installation is safely removed and the gate is rerun with
  authorized or already-present tooling.
- Every actionable finding blocks. Severity prioritizes remediation; it never
  grants permission to defer.
- Omit non-actionable commentary from the result by default. When a non-blocking
  fact materially changes the next coordinator action, retain at most three
  one-line observations; observations never change the verdict.

An issue is **actionable** when evidence shows the reviewed scope introduced, retains, or fails to satisfy a concrete requirement, correctness property, boundary, test obligation, or quality invariant and a reasonable in-scope remediation exists.

An **observation** is optional future work, a preference with no violated contract, or an unrelated pre-existing condition. Do not disguise a required fix as an observation or inflate a preference into a finding.

Admit a finding only when it has a tight location, concrete evidence, a violated contract, material impact, and the smallest in-scope remediation. Consolidate findings with one cause. Never cap valid actionable findings. Stop review discovery when every rubric item has an evidence-backed decision; another pass requires new evidence, an invalidated gate, or an unresolved finding.

## 2. Result And Severity Criteria

The frozen prompt envelope owns the exact review return contract. This rubric
defines acceptance criteria and severity meaning, not a second result format.

- **P0 criteria:** likely corruption, security or safety violation, unusable core
  behavior, forbidden unsafe, or a fundamental ownership boundary break.
- **P1 criteria:** material correctness gap, incomplete requirement, API or model
  flaw, integration break, or missing proof for significant behavior.
- **P2 criteria:** localized but real quality, maintainability, documentation,
  diagnostic, or test defect within scope.
- **P3 criteria:** narrow actionable inconsistency with low immediate impact that
  still violates an explicit in-scope contract.

Any actionable finding at any level makes the result not clean. A malformed or
mixed result follows the fail-closed rule in the owning review skill.

For an explicitly user-authorized red-pointer cycle, reviewers still return
`NOT CLEAN` for the named failing integration evidence. The coordinator may map
only that exact finding to `COMPLETE_WITH_INTENTIONAL_RED_PIN` after all
non-waivable gates pass; the review itself never becomes `CLEAN`.

## 3. Specification-Document Review Rubric

Inputs: the frozen review path, proposed immutable specification revision,
stable relevant sections, user objective, baseline source evidence, repository
invariants/modeling guidance, and relevant cross-repository constraints derived
from current committed evidence.

Return `CLEAN` only when all items pass:

1. **Finite desired state:** outcome, non-goals, initiative acceptance, design ownership, and affected repositories bound one coherent initiative.
2. **Evidence and boundary:** current-state claims are source-backed; repository
   and component ownership, dependency direction, adapter placement,
   host/backend separation, and explicit non-goals are correct.
3. **API and model closure:** public front doors, compatibility, semantic types/phases, invariants, conversions, states, commands/events, errors, and capabilities are resolved wherever applicable.
4. **Behavioral closure:** behavior, edge, invalid, failure, error, state-transition, feature, fake/real, dependency, and artifact cases are represented by complete applicable matrices rather than prose gaps.
5. **Implementation readiness:** concrete module/API/code outlines and named test outlines settle material coding decisions without prescribing trivial keystrokes.
6. **Product impacts:** docs/examples, language or toolchain compatibility,
   dependencies, generated artifacts, migration, cross-repository integration,
   and applicable safety prohibitions are addressed.
7. **Sequence readiness:** cycle-sized outcomes and durable dependency boundaries can be derived without redesign, while executable task detail remains absent.
8. **Document discipline:** content is decision-oriented, within the 3,000-line ceiling, one-hop reference rule, and durable split rules; it contains no task/commit choreography, copied gates, review templates, logs, contingency catalog, or broad roadmap.
9. **Stop condition:** a sequence author or one-cycle planner can proceed without inventing a product or architecture decision.

Review the specification as the initiative's design contract. Findings identify unresolved, contradictory, excessive, or unsupported decisions; they do not demand implementation.

## 4. Sequence-Document Review Rubric

Inputs: the frozen review path, proposed immutable sequence revision, selected
specification revision and relevant sections, user objective, and current
cross-repository handoff constraints.

Return `CLEAN` only when all items pass:

1. **Source integrity:** the sequence cites the exact clean specification revision and every cycle cites exact applicable specification clauses.
2. **Complete decomposition:** ordered cycles cover the specified initiative once, with no gap, duplicate outcome, hidden implementation increment, or oversized cycle.
3. **Dependency correctness:** ordering follows real technical dependencies; independent work is not serialized without reason and dependent work is not scheduled prematurely.
4. **Ownership:** every cycle names one owning repository and preserves current
   component, integration, generated-artifact, and adapter boundaries.
5. **Entry and exit evidence:** each stable cycle ID has a bounded outcome, prerequisites, entry state, observable exit evidence, and required handoff sufficient to decide readiness.
6. **Document discipline:** the sequence is at most 400 lines and contains no task steps, code/test outlines, exact commands, commit plan, review template, execution status, or detailed future-cycle plan.
7. **Stop condition:** the next ready cycle is unambiguous, and later cycles remain bounded order entries rather than pre-authored plans.

Review the sequence as an ordering contract. Findings change decomposition or dependency facts, not implementation detail.

## 5. Cycle-Document Review Rubric

Inputs: the frozen review path, proposed immutable cycle revision, baseline Git
basis, exact relevant specification sections/revision, selected sequence
revision, user objective, and current cross-repository constraints.

Return `CLEAN` only when all items pass:

1. **Source integrity:** the frozen envelope identifies the exact relevant
   specification sections, sequence entry, owning repository, canonical cycle,
   and Git basis; the cycle document neither contradicts nor expands them and
   does not copy those assignment-owned facts.
2. **Finite outcome:** success and non-goals bound exactly the next ready implementation cycle.
3. **Sufficient context:** evidence, assumptions, constraints, ownership, and resolved decisions are only those needed for this cycle.
4. **Executable tasks:** at most eight ordered tasks give each worker a bounded outcome, RED evidence, acceptance, commands, dependency, and intended commit without prescribing obvious keystrokes.
5. **Impacts:** API, dependency/feature, artifact, docs, toolchain,
   cross-repository, and applicable safety effects are classified compactly and
   correctly.
6. **Completion:** cycle acceptance, final commands, handoff, and genuine blockers are observable; canonical review/landing contracts are referenced rather than copied.
7. **Document discipline:** the document is bounded, contains no detailed design
   rationale or future-cycle tasks, and obeys the one-hop reference rule.
8. **Stop condition:** a competent worker can begin without inventing product/architecture decisions, and no subjective-perfection task remains.

Review the cycle revision as the current executable contract. Findings identify
missing or excessive content; they do not rewrite it or demand implementation.

## 6. Task Implementation Review Rubric

Inputs: the frozen task-review prompt containing the exact task revision,
acceptance, worker evidence, complete plane-derived task Git span, resulting
source, selected cycle/specification/sequence revisions and relevant sections,
and repository invariants.

Scope the verdict to that complete derived span and its resulting source.
Intervening commits outside the attributed task scope are context, not reviewed
scope. Return `CLEAN` only when all items pass:

1. **Contract completeness:** every task acceptance criterion is implemented, with no placeholder or silent scope reduction.
2. **Correctness:** the resulting behavior handles normal, edge, invalid, and failure paths relevant to the task.
3. **Test-first proof:** behavior work has a focused test named for its triggering condition and observable outcome that failed for the expected reason before implementation and now passes. It exercises real front-door behavior by default, asserts behavior rather than implementation trivia or substitute call counts, and introduces no production-visible surface solely for testing. For a behavior-preserving refactor, characterization assertions cover every observable behavior the changed structure could alter.
4. **Model integrity:** types encode the intended semantics and phases, invalid states are constrained, and conversions/errors are owned and explicit.
5. **Boundary integrity:** repository ownership, component role, dependency
   direction, adapter placement, and host/backend separation are preserved.
6. **Public surface:** reexports, errors, traits, docs, examples, defaults, feature behavior, compatibility classification, and API checks are correct where affected.
7. **Operational quality:** diagnostics, cancellation/lifecycle/state behavior, fake/real parity, and capability handling are correct where relevant. Test doubles preserve every relevant side effect and semantic; asynchronous evidence waits on fresh observable conditions with bounded diagnostic deadlines rather than arbitrary sleeps.
8. **Dependencies and artifacts:** new dependencies are justified; feature commands are valid; generated/snapshot/fixture deltas come from their owner and are explained.
9. **Safety and lint discipline:** applicable repository safety invariants hold;
   for scoped Rust, no PISCT-owned unsafe or unsafe-enabling attribute exists;
   when Clippy policy is configured, its Required command is clean and every new
   Advisory occurrence and affected review marker has been inspected. No policy
   change, stale marker, unsupported marker, or suppression hides a defect.
10. **Change hygiene:** the diff is minimal, intentional, formatted, free of unrelated rewrites/residue, and represented by logical commits.
11. **Verification:** reported focused and configured checks match the task and their evidence is credible. A reviewer may rerun targeted commands.

Do not approve merely because tests are green. Tests are one evidence source, not the full rubric.

## 7. Holistic Implementation-Boundary Review Rubric

Inputs: the frozen cycle, initiative, or project review prompt containing selected
planning revisions and relevant sections, the complete plane-derived boundary
span, accepted child-review evidence, final check evidence, and applicable
invariants.

This is the implementation gate for one containing boundary. It is holistic
because it reviews the complete composed result rather than revisiting individual
worker or child-review steps. It remains strictly scoped to the supplied Git
evidence and effects caused by that boundary—not to the repository backlog.

The reviewer may inspect any surrounding source, dependency, call path, or test needed to understand the range. Unrelated pre-existing defects go under observations or an owning-repo handoff.

Return `CLEAN` only when all items pass:

1. **Whole boundary objective:** the selected cycle, initiative, or project
   outcome, every applicable acceptance criterion, and its planning contract are
   satisfied without claiming later work.
2. **Composition:** task results fit together with no gaps, contradictions, duplicated interpretation, missed call sites, or ordering/lifecycle bugs.
3. **Architectural discipline:** the full range improves or preserves repository
   and component ownership, dependency direction, adapter placement, typed
   boundaries, and host independence.
4. **Model coherence:** phases, identities, units, symbolic values, conversions, state transitions, errors, commands, and capabilities remain coherent across changed modules.
5. **Regression surface:** the range does not break surrounding callers, feature combinations, fakes, examples, integrations, or public contracts.
6. **API product quality:** the final front-door surface, names, docs, errors, defaults, examples, feature flags, and compatibility classification are intentional.
7. **Verification quality:** tests collectively cover behavior and integration; the chosen command/feature matrix is sufficient; generators and artifacts are current.
8. **Dependency and maintenance cost:** no avoidable coupling, dependency sink, cycle risk, unjustified dependency, or coordination burden was introduced.
9. **Safety and discipline:** repository-wide evidence and the complete range
   contain no applicable safety violation, test weakening, generated hand-edit,
   or CI/policy bypass. For scoped Rust, no PISCT-owned unsafe exists; when
   Clippy policy is configured, its Required command is clean and every
   applicable Advisory diagnostic and affected marker has been inspected.
10. **Range integrity:** commits and final diff contain only intentional boundary
    work, and the implementation matches the selected immutable planning
    revisions.

Even a one-task cycle receives both its task review and distinct cycle review
because the lenses and scopes differ. Initiative and project reviews occur only
after every required child review below that boundary is accepted. Sequence
candidate review remains planning review and never duplicates this rubric.

## 8. Integration-Root And Dependency-Pin Rubric

This rubric applies only when current committed evidence establishes a separate
integration repository. Inputs: the frozen integration-review prompt containing
selected planning revisions and relevant sections, source-repository candidate
evidence, old/new dependency-pin identities when applicable, the complete
plane-derived integration span, generated-output deltas, public composition
changes, and integration check evidence.

Return `CLEAN` only when all items pass:

1. **Candidate provenance:** every exact source candidate is committed, freshly
   fetched from its authoritative configured remote, reachable from that remote's
   publication branch, and backed by clean required reviews and focused checks.
   Local object presence is not proof.
2. **Intentional pin:** each dependency pointer selects the reported immutable
   candidate—not merely the newest source commit—and the repository's configured
   dependency-diff evidence matches the handoff. Any rewind or sidegrade is
   explicitly authorized.
3. **Compatibility:** candidates compose with current integration behavior;
   dependency and feature constraints remain valid.
4. **Adapter ownership:** conversions remain in the repository or component
   assigned by current architecture; public front doors are used without
   private-path reach-through or duplicated interpretation.
5. **Integration surface:** public composition, adapters, errors, docs, examples,
   defaults, features, and compatibility classification are complete where they
   apply.
6. **Generated artifacts:** source remains authoritative; configured generators
   produced deltas only after owning source was visible; no artifact was
   hand-edited.
7. **Integration evidence:** every configured workspace, test, lint, format,
   API, generated-output, and integration command passed. For an explicitly
   requested red pin, only the named failing integration evidence may remain;
   safety, provenance, ownership, review, and publication gates cannot be waived.
8. **Safety and dependency policy:** no unsafe, forbidden dependency direction, unreviewed feature expansion, or policy bypass is introduced.
9. **Range hygiene:** integration changes contain only intended pointers,
   artifacts, planning/docs, and reviewed integration implementation.
10. **Publication readiness:** the integration range is committed and eligible
   for automated landing, push, readback, and candidate cleanup.

This rubric reviews integration-root correctness. A different new clean-context
holistic reviewer then reviews the full owning cycle range before publication.

## 9. Finding Resolution And Adjudication

1. Preserve each finding verbatim and keep its gate open.
2. A newly spawned worker in the owning repository makes the smallest complete correction, adds or updates evidence, and commits it.
3. A newly spawned reviewer re-reviews the entire affected ordered task range, not only the newest span.
4. If a coordinator believes a finding is false, irrelevant, or pre-existing, send the evidence and original finding to a newly spawned read-only `pisct-adjudicator` using the same rubric. The coordinator may not silently waive it.
5. A confirmed finding is fixed. A disproven or out-of-scope finding becomes a documented observation. A genuine requirement conflict becomes a blocker for the user.
6. Any fix after a boundary review requires fresh review of the updated affected
   task and every invalidated containing boundary.
7. Any rebase, merge-resolution edit, generator delta, formatter change, or check-driven source change invalidates the affected prior evidence and triggers the required re-review.

## 10. Instruction Consistency Review Rubric

Inputs come from the frozen reviewer prompt: user-approved objective and
preserved decisions; exact accepted Git basis and derived span; every changed
instruction, profile, template, schema, and documentation file; applicable
deterministic check output; current runtime tool/profile schemas; and
representative route traces for affected task classes.

Use the mandatory `pisct-instruction-reviewer` profile governed by
`$pisct:instruction-review`. Return clean only when all items pass:

1. **Independent authority:** the review compares the change with user-approved
   requirements, repository evidence, and current runtime schemas. Edited prose
   is evidence under review, not its own acceptance authority.
2. **Unique ownership:** each structured result, execution-state fact, profile
   configuration fact, and durable documentation topic has one canonical owner;
   consumers route to it without a competing complete contract.
3. **Trigger and permission consistency:** skill descriptions, profile
   instructions, write boundaries, non-delegation, review triggers, and blockers
   agree without silently widening any role.
4. **Reference integrity:** every changed first-hop path resolves, and every
   representative worker, review, sprawl, coordination, handoff, commit, release,
   and publication route reaches its focused owner.
5. **Profile availability:** every required named profile parses, invokes exactly
   its focused skill, has the required role boundary, and has no generic fallback.
6. **Runtime neutrality:** normative Markdown states role, freshness, evidence,
   authority, completion, cancellation, and blocking properties without
   prescribing internal record keys, fixed waits, model identifiers,
   or configuration values owned by profiles.
7. **Result consistency:** worker and correctness-review consumers reach the
   result contracts owned by their focused skills; sprawl, commit, and handoff
   owners remain unique and unchanged unless explicitly in scope.
8. **Plane authority:** Turso documents and immutable revisions own semantic
   decisions; generated plans are deterministic projection; current execution
   state belongs to rebuildable plane views; Git owns source topology.
   Administrative transitions create no planning edit or dedicated commit.
9. **Preserved delivery:** hierarchy and sequence rules, mandatory coordination,
   fresh task and containing boundary reviews, required named profiles, worker
   boundaries, sprawl review, publication/readback, source-led initiative
   versioning, and applicable safety prohibitions remain effective.
10. **Validation evidence:** applicable skill, profile, reference, plan, and
    repository checks pass at the reviewed source state.

Any missing material input, unavailable required profile, unresolved route, or
actionable inconsistency is a finding. Editorial-only spelling or formatting
changes require deterministic validation but do not enter this rubric.
