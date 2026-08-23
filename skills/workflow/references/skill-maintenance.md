# PISCT Skill Maintenance

Use this protocol when changing the `pisct` plugin or any of its focused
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
validation. Behavioral or structural instruction-system changes also receive an
independent `pisct-instruction-reviewer` review. Editorial-only spelling or
formatting changes require deterministic validation without independent review.
Canonical planning artifacts, implementation/coding ranges, and completed
initiatives retain their separate role-specific reviews at their owning gates.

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
  role-specific read-only reviews, Rust modeling, repository-guide authoring, Git commit messages,
Clippy policy maintenance, post-initiative
whole-repository sprawl review, initiative-boundary versioning, and instruction
consistency. References contain shared detailed procedures and criteria. Do not
duplicate a complete procedure or result contract across them.

## 3. Baseline Evidence

Before a behavioral edit, identify the exact current clauses that produce the
deficient decision and preserve the real task evidence that exposed it. Trace one
direct case for each failure mode and enough adjacent decisions to identify the
rules that must not regress. The author does not self-accept the change;
behavioral and structural changes enter the independent instruction-review gate
after deterministic validation.

## 4. Minimal Edit

Change the smallest canonical files that can produce the required decisions.

- Put complete-workflow routing and coordinator invariants in
  `skills/workflow/SKILL.md`.
- Put role-local triggers and rules in the smallest focused skill that owns them.
- Put engineering policy in [`invariants.md`](invariants.md).
- Put each coordinator transition in its exact planning, implementation,
  publication, closure, or integration gate; never recombine phase procedures
  into one always-loaded reference.
- Put the shared correctness-review evidence and finding contract in
  [`review-protocol.md`](review-protocol.md). Put each review rubric directly in
  its exact role skill; keep the mechanical-opportunity contract in
  `skills/sprawl-review/SKILL.md`.
- Put transfer schemas in
  [`handoff-contracts.md`](handoff-contracts.md).
- Put lint classification, baseline evaluation, review-marker semantics, and
  catalog maintenance in `skills/clippy/` and route to it without loading it for
  ordinary source work.
- Add a focused skill or reference when a procedure would otherwise obscure
  routing or force unrelated roles to load it and the coordinator envelope already
  authorizes that artifact class.
- Do not create a script, asset, metadata file, repository policy file, mirror, or
  other artifact class unless the user-defined/discussed goal placed that class in
  the coordinator envelope.

Keep references one explicit relative path from their invoking `SKILL.md`.
Retain a reference only when it excludes material from a valid invocation, is
shared unchanged by multiple direct consumers, is an independently reusable
template/schema, or is a substantial multi-mode procedure whose source boundary
materially improves maintenance. A skill must not invoke another skill merely to
reach its reference. Do not introduce a runtime dependency on Superpowers or
another general development workflow.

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
   while investigation, live coordination, worker, correctness review, sprawl
   review, Clippy policy, modeling, repository-guide, Git-commit, and
   initiative-version tasks trigger their focused skills;
3. validate every `agents/openai.yaml` and require its default prompt to invoke
   that directory's fully qualified `$pisct:<skill>` name;
4. confirm every custom worker and reviewer profile invokes its focused skill,
   including the distinct `pisct-sprawl-reviewer` parent and
   `pisct-sprawl-sub-reviewer` leaf; require their checked-in review
   configuration, one-level parent-to-leaf delegation only, and behaviorally
   read-only parent, leaf, and instruction-reviewer roles despite
   command-capable reviewer sandboxes;
5. resolve every local path referenced by every `SKILL.md` and every direct
   reference; reject an unconditional one-consumer reference without one of the
   explicit template/schema or substantial multi-mode justifications above, and
   reject any skill hop whose only effect is loading another file;
6. validate existing bundled resources with already-installed, non-mutating tools;
7. scan all skills for unresolved placeholders, stale filenames, copied external
   workflow dependencies, contradictory authority claims, and duplicated
   procedures that force unnecessary prompt loading;
8. run the platform `skill-creator` `quick_validate.py` for every changed skill
   only when it and all dependencies are already installed. Never install a
   validator dependency; if a validator is unavailable, record that fact and
   complete the equivalent checks above.

## 7. Review Boundary

After deterministic validation, dispatch the mandatory
`pisct-instruction-reviewer` governed by
[`$pisct:instruction-review`](../../instruction-review/SKILL.md) for every
behavioral or structural instruction change. The reviewer is read-only,
source-critical, non-delegating, and never replaced by a generic or planning
reviewer. Any actionable finding blocks.

An editorial-only instruction change stops after deterministic validation. If the
same request changes a canonical planning artifact or implementation/coding range,
run its normal review in addition to instruction review; neither review substitutes
for the other.

## 8. Completion Evidence

Report the acceptance matrix, changed canonical files, baseline and forward trace
results, validator results, and any unresolved policy conflict. Do not claim
completion from file presence or keyword matching alone.
