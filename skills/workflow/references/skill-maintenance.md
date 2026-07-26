# Surgeist Agent Skill Maintenance

Use this protocol when changing the `surgeist-agent` plugin or any of its focused
skills. It validates decisions and workflow outcomes from canonical text rather
than preferred wording.

## 1. Classify The Change

Classify every proposed edit before making it:

- **Behavioral:** changes a trigger, decision, required action, gate, blocker,
  publication rule, or review outcome.
- **Structural:** adds, removes, splits, or reroutes a reference, script, asset, or
  metadata entry without intentionally changing behavior.
- **Editorial:** corrects wording or formatting with no changed decision.

Treat an edit as behavioral when uncertain. Every edit receives deterministic
validation. A skill policy or reference edit does not receive independent review.
Canonical planning artifacts, implementation/coding ranges, and completed
initiatives receive only their role-specific reviews at their owning gates.

## 2. Define Acceptance Before Editing

For a behavioral change, write a compact acceptance matrix with:

- the exact deficient or missing behavior;
- the observable decision or action expected after the change;
- the existing invariant that must not regress;
- the skill file that should own the rule;
- the evidence that distinguishes a pass from a plausible paraphrase.

Keep one canonical owner for each rule. The main `workflow` skill routes the
complete delivery workflow and states coordinator iron rules. Focused skills own
standalone investigation, coordination-plane operations, worker execution,
retrospective history import, read-only review, Rust modeling, repository-guide
authoring, Git commit messages, Clippy policy maintenance, post-initiative
whole-crate sprawl review, and initiative-boundary versioning. References
contain shared detailed procedures and rubrics. Do not duplicate a complete
procedure across them.

## 3. Baseline Evidence

Before a behavioral edit, identify the exact current clauses that produce the
deficient decision and preserve the real task evidence that exposed it. Trace one
direct case for each failure mode and enough adjacent decisions to identify the
rules that must not regress. Do not dispatch an evaluator or reviewer solely to
change the skill.

## 4. Minimal Edit

Change the smallest canonical files that can produce the required decisions.

- Put complete-workflow routing and coordinator invariants in
  `skills/workflow/SKILL.md`.
- Put role-local triggers and rules in the smallest focused skill that owns them.
- Put engineering policy in `references/invariants.md`.
- Put execution state transitions in `references/canonical-gate.md`.
- Put correctness reviewer decisions in `references/review-rubrics.md`; keep the
  mechanical-opportunity contract in `skills/sprawl-review/SKILL.md`.
- Put transfer schemas in `references/handoff-contracts.md`.
- Put lint classification, baseline evaluation, review-marker semantics, and
  catalog maintenance in `skills/clippy/` and route to it without loading it for
  ordinary source work.
- Add a focused skill or reference when a procedure would otherwise obscure
  routing or force unrelated roles to load it and the coordinator envelope already
  authorizes that artifact class.
- Do not create a script, asset, metadata file, repository policy file, mirror, or
  other artifact class unless the user-defined/discussed goal placed that class in
  the coordinator envelope.

Keep references one explicit relative path from their invoking `SKILL.md`. Do not
introduce a runtime dependency on Superpowers or another general development
workflow.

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

1. validate every skill's YAML frontmatter and require only `name` and
   `description` there;
2. confirm each skill name matches its directory and that descriptions are
   mutually scoped: the main skill triggers complete delivery and integration,
   while investigation, live coordination, history import, worker, correctness
   review, sprawl review, Clippy policy, modeling, repository-guide, Git-commit,
   and initiative-version tasks trigger their focused skills;
3. validate every `agents/openai.yaml` and require its default prompt to invoke
   that directory's fully qualified `$surgeist-agent:<skill>` name;
4. confirm every custom worker and reviewer profile invokes its focused skill,
   including the distinct `surgeist-sprawl-reviewer` parent and
   `surgeist-sprawl-sub-reviewer` leaf; require Terra/high for both, one-level
   parent-to-leaf delegation only, a read-only leaf, and the parent's
   report-path-only write boundary;
5. resolve every local path referenced by every `SKILL.md` and every first-hop
   reference;
6. validate existing bundled resources with already-installed, non-mutating tools;
7. scan all skills for unresolved placeholders, stale filenames, copied external
   workflow dependencies, contradictory authority claims, and duplicated
   procedures that force unnecessary prompt loading;
8. run the platform `skill-creator` `quick_validate.py` for every skill only when it and all of its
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
