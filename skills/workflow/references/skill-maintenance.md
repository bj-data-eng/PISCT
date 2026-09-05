# PISCT Skill Maintenance

Use this protocol for authorized changes to the `pisct` plugin or focused
skills. Validate observable decisions and actual caller behavior, not preferred
phrasing. When available, use the platform `skill-creator` guidance for skill
authoring and metadata.

## Classify And Bound

| Class | Meaning | Required evidence |
| --- | --- | --- |
| Behavioral | Changes a trigger, decision, action, gate, blocker, publication rule, or verdict. | Applicable structural validation, independent forward-testing, and ordinary task/holistic review. |
| Structural | Adds, removes, splits, or reroutes a skill resource without intended behavior change. | Applicable structural validation, independent forward-testing of affected routes, and ordinary task/holistic review. |
| Editorial | Changes wording or formatting without changing a decision. | Applicable structural validation and proportionate ordinary review. |

Treat uncertainty as behavioral. Instruction changes use the normal assigned
worker, task-reviewer, and holistic-reviewer boundaries; there is no separate
instruction-review role. Independent behavioral testing supplies evidence and
does not replace the assigned review verdict.

Before editing, identify acceptance evidence for each deficient behavior:

| Field | Required content |
| --- | --- |
| Defect | Clause or route causing the wrong decision. |
| Expected result | Observable action or verdict after correction. |
| Preserved invariant | Adjacent decision that must not regress. |
| Canonical owner | Smallest skill or reference that owns the rule. |
| Evidence | Trace or check distinguishing correct behavior from paraphrase. |

Trace the direct case and relevant adjacent cases to establish the baseline.
Keep acceptance detail proportional to the change; an author does not
self-accept a behavioral or structural review.

## Canonical Ownership

- `../SKILL.md` owns complete-workflow routing and coordinator behavior.
- `../../coordination/SKILL.md` owns use of the current standalone six-tool host.
- Each focused skill owns its standalone trigger, role boundary, and rubric.
- `$pisct:rust-modeling` owns self-contained Rust modeling discipline; callers
  retain execution and lifecycle authority.
- `$pisct:testing` owns independent test oracles, focused RED/GREEN and
  deterministic evidence, without requiring a PISCT assignment.
- `$pisct:debugging` owns causal diagnosis and failed-correction escalation;
  it never turns a diagnosis request into mutation authority.
- `invariants.md` owns shared engineering policy; each phase-gate reference
  owns its coordinator transition.
- `review-protocol.md` owns shared review evidence, findings, and result
  mechanics. Role rubrics remain in their role skills.
- `handoff-contracts.md` owns cross-repository transfer evidence;
  `../../clippy/SKILL.md` owns lint policy. Other substantial procedures stay with
  their narrowest consumers.
- `../../readme-template/SKILL.md` owns the root README portal and four companion
  document roles; `../../agents-template/SKILL.md` separately owns `AGENTS.md` guides.

Keep references directly discoverable by their callers. Add or reorganize skills
and resources only within authorized scope when that improves a real invocation
or removes an evidenced loading problem. A behavioral-alignment pass need not
also flatten or compress a functioning reference structure. Avoid duplicated
rules or a dependency on another general development workflow.

Never add a script, asset, metadata file, policy, mirror, or enforcement artifact
unless the coordinator envelope authorizes that artifact class. Repository
source edits are distinct from installation; validating shipped profile TOML
does not prove that the current host exposes the profile.

## Edit And Trace

Change the canonical files needed by the acceptance evidence. Afterward:

1. trace the baseline cases through revised clauses;
2. inspect directly affected callers for superseded tools, roles, fields, and
   conflicting authority;
3. inspect adjacent safety, ownership, planning, recovery, and verdict decisions;
4. on failure, correct the canonical owner and repeat the affected trace without
   weakening its acceptance predicate.

Use the current standalone host contract as evidence for capability claims.
Do not retain compatibility aliases to removed tools, promise plane-enforced
command or toolchain freshness, or make file existence stand in for callable
capability.

## Structural Validation

Perform applicable checks with already-installed tooling:

1. Each `SKILL.md` has valid required `name` and `description` frontmatter;
   its name matches its directory and its description discriminates its trigger.
   Preserve supported optional metadata when applicable.
2. Each `agents/openai.yaml` invokes the directory's fully qualified
   `$pisct:<skill>` name. Each profile invokes its exact focused skill and
   preserves the six-profile authority boundary. Assigned roles do not delegate.
3. Every referenced local path resolves. Callers load the needed role or phase
   procedure without stale routes, forwarding-only detours, or duplicated rules.
4. Scan for unfinished placeholders, stale names, copied workflow dependencies,
   contradictory authority, and unnecessary loading. Such checks detect
   structural faults; keyword matching alone never proves behavior.
5. Run installed `skill-creator` `quick_validate.py` for each changed skill
   when authorized and available. Do not install dependencies to make it run;
   report an unavailable check and perform the supported equivalent inspection.

## Independent Forward-Testing And Review

For behavioral or structural changes, arrange independent forward-testing of
realistic affected requests and adjacent invariants. The evaluator receives the
revised skill and only the raw artifacts necessary for the scenario, without
the intended answer, author's fix, or prior conclusions. Keep side effects
inside the authorized test boundary; use an isolated temporary workspace for
generated artifacts and never a live production assignment as a rehearsal.

The coordinator arranges this evidence separately from assigned production
roles. Reviewers do not spawn subreviewers. An unavailable exact production
profile is still a dispatch blocker and cannot be bypassed by calling a generic
evaluation agent the required reviewer.

Review the actual decisions and resulting artifacts, then correct only defects
supported by the evaluation. Submit the implementation through ordinary task
review and the containing holistic review. Typed blocking findings prevent the
affected transition; advisory findings may accompany acceptance and grant no
new write authority.

Report changed canonical files, acceptance evidence, baseline and independent
forward traces, validator outcomes, and unresolved conflicts or blockers. Keep
structural validation distinct from behavioral confidence and live host
capability.
