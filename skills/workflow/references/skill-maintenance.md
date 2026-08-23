# PISCT Skill Maintenance

Use this protocol for changes to the `pisct` plugin or focused skills. Validate
observable decisions, not preferred phrasing.

## Classify And Bound

| Class | Meaning | Required gate |
| --- | --- | --- |
| Behavioral | Changes a trigger, decision, action, gate, blocker, publication rule, or verdict. | Deterministic validation and instruction review. |
| Structural | Adds, removes, splits, or reroutes a skill resource without intended behavior change. | Deterministic validation and instruction review. |
| Editorial | Changes wording or formatting without changing a decision. | Deterministic validation only. |

Treat uncertainty as behavioral. Other planning, implementation, and closure
artifacts keep their own reviews; instruction review never replaces them.

Before editing, record an acceptance row for each deficient behavior:

| Field | Required content |
| --- | --- |
| Defect | Clause or route causing the wrong decision. |
| Expected result | Observable action or verdict after correction. |
| Preserved invariant | Adjacent decision that must not regress. |
| Canonical owner | Smallest skill or reference that owns the rule. |
| Evidence | Trace or check distinguishing a pass from paraphrase. |

Trace the current direct case and enough adjacent cases to establish the
baseline. The author never self-accepts a behavioral or structural change.

## Canonical Ownership

- `workflow/SKILL.md` owns complete-workflow routing and coordinator invariants.
- A focused skill owns its standalone trigger, role boundary, and exact rubric.
- `invariants.md` owns shared engineering policy; each phase-gate reference owns
  one coordinator transition.
- `review-protocol.md` owns common review evidence, findings, verification, and
  result mechanics. Role rubrics stay in their role skills.
- `handoff-contracts.md` owns transfer schemas; `skills/clippy/` owns lint policy;
  other substantial procedures stay with their narrowest direct consumers.
- `skills/readme-template/` owns the root README portal and four companion
  document roles; `skills/agents-template/` separately owns `AGENTS.md` guides.

Add a skill or reference only when authorized and when it prevents unrelated
loading, provides a reusable template/schema, or holds a substantial multi-mode
procedure. References remain one explicit path from their invoking skill. Reject
forwarding-only skill hops, unconditional single-consumer references without one
of those reasons, duplicated procedures, and dependencies on another general
development workflow.

Never add a script, asset, metadata file, policy, mirror, or enforcement artifact
unless the coordinator envelope authorizes that artifact class.

## Edit And Trace

Change the smallest canonical files that satisfy the acceptance rows. Afterward:

1. trace every baseline case through the revised clauses;
2. search directly affected skills and references for the superseded rule;
3. inspect adjacent authority, routing, and safety decisions;
4. on failure, correct the canonical owner and rerun every affected trace without
   weakening the acceptance predicate.

## Deterministic Validation

Require all applicable checks:

1. Every `SKILL.md` has only `name` and `description` frontmatter; its name
   matches its directory and its description discriminates its focused trigger.
2. Every `agents/openai.yaml` invokes the directory's fully qualified
   `$pisct:<skill>` name. Every custom profile invokes its exact focused skill;
   parent/leaf delegation and read-only reviewer boundaries remain intact.
3. Every referenced local path resolves directly. No route loads unrelated role
   procedure, forwarding-only skill, unjustified unconditional single-consumer
   reference, or duplicated procedure.
4. Bundled resources validate with already-installed tools. Scan for unfinished
   placeholders, stale paths, copied workflow dependencies, conflicting authority,
   and unnecessary prompt loading.
5. Run platform `skill-creator` `quick_validate.py` for each changed skill when
   already installed. Never install validator dependencies; record unavailable
   checks and perform their equivalent inspection.

## Review And Completion

After deterministic validation, every behavioral or structural change goes to a
fresh, read-only, non-delegating `pisct-instruction-reviewer` governed by
`$pisct:instruction-review`; any actionable finding blocks. Editorial-only work
stops after deterministic validation.

Report the acceptance matrix, changed canonical files, baseline and forward
traces, validator results, and unresolved policy conflicts. File presence or
keyword matching alone never proves completion.
