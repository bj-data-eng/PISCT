# PISCT Skill Maintenance

Use this protocol for authorized changes to the `pisct` plugin or focused
skills. Validate observable decisions and caller behavior. Use available
platform `skill-creator` guidance for authoring and metadata.

## Classify And Bound

| Class | Meaning | Required evidence |
| --- | --- | --- |
| Behavioral | Changes a trigger, decision, action, gate, blocker, publication rule, or verdict. | Applicable structural validation, independent forward-testing, and ordinary task/holistic review. |
| Structural | Adds, removes, splits, or reroutes a skill resource without intended behavior change. | Applicable structural validation, independent forward-testing of affected routes, and ordinary task/holistic review. |
| Editorial | Changes wording or formatting without changing a decision. | Applicable structural validation and proportionate ordinary review. |

Treat uncertainty as behavioral. Use ordinary worker, task-reviewer, and
holistic-reviewer boundaries, with no separate instruction-review role.
Independent behavioral testing does not replace the assigned review verdict.

Before editing, identify acceptance evidence for each deficient behavior:

| Field | Required content |
| --- | --- |
| Defect | Clause or route causing the wrong decision. |
| Expected result | Observable action or verdict after correction. |
| Preserved invariant | Adjacent decision that must not regress. |
| Canonical owner | Smallest skill or reference that owns the rule. |
| Evidence | Trace or check distinguishing correct behavior from paraphrase. |

Establish the baseline with direct and relevant adjacent cases. Keep acceptance
detail proportional; authors cannot self-accept behavioral or structural review.

## Canonical Ownership

- `../SKILL.md` owns complete-workflow routing and coordinator behavior.
- `../../coordination/SKILL.md` owns use of the current standalone six-tool host
  and the central role-to-skill, model and effort launch policy.
- Each focused skill owns its standalone trigger, role boundary, and rubric.
- `$pisct:rust-modeling` owns self-contained Rust modeling discipline; callers
  retain execution and lifecycle authority.
- `$pisct:testing` owns independent test oracles, focused RED/GREEN and
  deterministic evidence, without requiring a PISCT assignment.
- `$pisct:debugging` owns causal diagnosis and failed-correction escalation;
  it never turns a diagnosis request into mutation authority.
- `$pisct:invariants` owns shared engineering policy; each phase-gate reference
  owns its coordinator transition.
- `$pisct:design-and-writing` owns material design resolution and authoritative
  normative, operational, and reference writing without changing caller-owned
  artifact authority or review cadence.
- `review-protocol.md` owns shared review evidence, findings, and result
  mechanics. Role rubrics remain in their role skills.
- `handoff-contracts.md` owns cross-repository transfer evidence;
  `../../clippy/SKILL.md` owns lint policy. Other substantial procedures stay with
  their narrowest consumers.
- `../../readme-template/SKILL.md` owns the root README portal and four companion
  document roles; `../../agents-template/SKILL.md` separately owns `AGENTS.md` guides.

Keep references directly discoverable. Add or reorganize resources only within
authorized scope to improve a real invocation or an evidenced loading problem;
behavioral alignment need not compress a functioning structure. Avoid duplicated
rules and dependencies on another general development workflow.

Never add a script, asset, metadata file, policy, mirror, or enforcement artifact
unless the coordinator envelope authorizes that artifact class. Repository
source edits are distinct from installation; bundled skill files do not prove
that the current host exposes the required skills, models or tools.

## Edit And Trace

Change the canonical owners needed by the acceptance evidence, then:

1. trace the baseline cases through revised clauses;
2. inspect directly affected callers for superseded tools, roles, fields, and
   conflicting authority;
3. inspect adjacent safety, ownership, planning, recovery, and verdict decisions;
4. on failure, correct the canonical owner and repeat the affected trace without
   weakening its acceptance predicate.

Ground capability claims in the current standalone host contract. Reject removed
tool aliases, promised plane-enforced command/toolchain freshness, and file
existence as proof of callable capability.

## Structural Validation

Perform applicable checks with already-installed tooling:

1. Each `SKILL.md` has valid required `name` and `description` frontmatter;
   its name matches its directory and its description discriminates its trigger.
   Preserve supported optional metadata when applicable.
2. Each `agents/openai.yaml` invokes the directory's fully qualified
   `$pisct:<skill>` name. The central launch policy maps each of the six semantic
   roles to its exact focused skill; that skill validates the frozen role.
   Assigned roles do not delegate.
3. Every referenced local path resolves. Callers load the needed role or phase
   procedure without stale routes, forwarding-only detours, or duplicated rules.
4. Scan for unfinished placeholders, stale names, copied workflow dependencies,
   contradictory authority, and unnecessary loading. Such checks detect
   structural faults; keyword matching alone never proves behavior.
5. Run installed `skill-creator` `quick_validate.py` for each changed skill
   when authorized and available. Do not install dependencies to make it run;
   report an unavailable check and perform the supported equivalent inspection.

## Independent Forward-Testing And Review

Independently forward-test behavioral or structural changes using realistic
affected requests and adjacent invariants. Give the evaluator the revised skill
and only necessary raw artifacts, without the intended answer, author's fix, or
prior conclusions. Keep side effects inside the authorized test boundary and
generated artifacts in an isolated temporary workspace; never rehearse on a
live production assignment.

The coordinator arranges this evidence separately from assigned production
roles. Reviewers do not spawn subreviewers. An evaluation is not an assigned
production verdict. Missing required skills, tools, models or effort remain
dispatch blockers; evaluations do not authorize substitutions or installation.

Inspect the resulting decisions and artifacts; correct only defects supported
by the evaluation.
Use ordinary task and containing holistic review. Typed blocking findings
prevent the affected transition; advisory findings may accompany acceptance and
grant no write authority.

Report changed canonical files, acceptance evidence, baseline and independent
forward traces, validator outcomes, and unresolved conflicts or blockers. Keep
structural validation distinct from behavioral confidence and live host
capability.
