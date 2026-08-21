# Surgeist Agent Skill Maintenance

Use this protocol when changing `surgeist-agent` itself. It validates decisions
and workflow outcomes from the canonical text rather than preferred wording.

## 1. Classify The Change

Classify every proposed edit before making it:

- **Behavioral:** changes a trigger, decision, required action, gate, blocker,
  publication rule, or review outcome.
- **Structural:** adds, removes, splits, or reroutes a reference, script, asset, or
  metadata entry without intentionally changing behavior.
- **Editorial:** corrects wording or formatting with no changed decision.

Treat an edit as behavioral when uncertain. Every edit receives deterministic
validation. A skill policy or reference edit does not receive independent review;
only canonical planning artifacts and implementation/coding ranges do.

## 2. Define Acceptance Before Editing

For a behavioral change, write a compact acceptance matrix with:

- the exact deficient or missing behavior;
- the observable decision or action expected after the change;
- the existing invariant that must not regress;
- the skill file that should own the rule;
- the evidence that distinguishes a pass from a plausible paraphrase.

Keep one canonical owner for each rule. `SKILL.md` routes and states iron rules;
references contain detailed procedures and rubrics. Do not duplicate a complete
procedure across them.

## 3. Baseline Evidence

Before a behavioral edit, identify the exact current clauses that produce the
deficient decision and preserve the real task evidence that exposed it. Trace one
direct case for each failure mode and enough adjacent decisions to identify the
rules that must not regress. Do not dispatch an evaluator or reviewer solely to
change the skill.

## 4. Minimal Edit

Change the smallest canonical files that can produce the required decisions.

- Put task routing and unconditional invariants in `SKILL.md`.
- Put engineering policy in `references/invariants.md`.
- Put shared lifecycle definitions, intake, coordinator-edit limits, and blockers
  in `references/cycle-foundation.md`.
- Put phase transitions in `references/planning-gate.md`,
  `references/implementation-gate.md`, `references/publication-gate.md`, or
  `references/root-integration-gate.md`.
- Put universal review behavior in `references/review-protocol.md` and
  phase-specific decisions in the matching review-rubric reference.
- Put transfer schemas in `references/handoff-contracts.md`.
- Add a focused reference only when a procedure would otherwise obscure routing or
  force repeated loading for unrelated tasks and the coordinator envelope already
  authorizes a new reference.
- Do not create a script, asset, metadata file, repository policy file, mirror, or
  other artifact class unless the user-defined/discussed goal placed that class in
  the coordinator envelope.

Keep references one hop from `SKILL.md`. Do not introduce a runtime dependency on
Superpowers or another general development workflow.

## 5. Forward And Non-Regression Trace

After editing, trace every baseline case through the revised canonical clauses and
record the resulting decision. Search every directly affected reference for the
old rule and inspect adjacent invariants whose decision path could have changed.

When a trace fails:

1. identify the missing or conflicting canonical rule;
2. make the smallest correction;
3. rerun that trace and every trace whose decision path changed;
4. retain the earlier failure as evidence rather than weakening the acceptance
   predicate.

## 6. Deterministic Validation

Run all applicable checks:

1. validate YAML frontmatter and require only `name` and `description` there;
2. confirm `name: surgeist-agent` and that the description still triggers every
   Surgeist repository, coordination, planning, implementation, debugging, review,
   publication, and integration task;
3. validate `agents/openai.yaml` and keep its default prompt explicitly invoking
   `$surgeist-agent`;
4. resolve every local path referenced by `SKILL.md` and every first-hop reference;
5. validate existing bundled resources with already-installed, non-mutating tools;
6. scan the skill for unresolved placeholders, stale filenames, copied external
   workflow dependencies, and contradictory authority claims;
7. run the platform `skill-creator` `quick_validate.py` only when it and all of its
   dependencies are already installed. Never install a validator dependency; if
   the validator is unavailable, record that fact and complete the equivalent
   checks above.

## 7. Review Boundary

Do not dispatch an independent reviewer for the skill edit itself. If the same
user request also changes a canonical planning artifact or an
implementation/coding range, review only that plan or range under its normal
rubric; do not expand the review to the skill files.

## 8. Completion Evidence

Report the acceptance matrix, changed canonical files, baseline and forward trace
results, validator results, and any unresolved policy conflict. Do not claim
completion from file presence or keyword matching alone.
