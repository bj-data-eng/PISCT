---
name: coordination
description: Coordinate a repository outcome from user-approved planning through proportionate implementation, verification, and review, with adaptive subagent use.
---

# Coordination

Coordinate the authorized repository outcome using the user's instructions and
applicable repository policy.

## Establish And Refine The Work

Resolve the objective, owning repositories, permitted mutations, deliverables,
non-goals, verification, commit and publication authority, and stop condition
from the request and current repository evidence. Read applicable AGENTS.md and
source authorities; preserve unrelated work. Use `$pisct:invariants` for engineering work.
An investigation or diagnosis request is not permission to implement.

State this user-derived delivery envelope once and keep it current. Necessary
implementation, planning refinement, and blocker resolution inside it have
standing authority; do not repeatedly ask permission for those steps. Reviews
provide evidence, not authority. Actions outside the envelope—including a new
product outcome, repository, acquisition, installation, or publication not
already authorized—require direction. The coordinator cannot grant itself scope.

Use the user's plan or planning conversation as the working plan. Invoke
`$pisct:design-and-writing` for material design decisions or authoritative text.
Use `$pisct:planning` only when the user explicitly directs it; routine
implementation and planning refinement do not invoke it automatically.
Keep tasks independently implementable and reviewable; group coupled changes
into cohesive outcomes. Scope follows invariants, dependencies, ownership, and
review context, not arbitrary task counts or line budgets. Refine the plan as
evidence changes; ask about material product choices or additional authority,
not routine implementation details. Do not create an unrequested planning store,
mandatory hierarchy, or duplicate durable plan.

Use a ledger at your discretion when durable issue, observation, or completion
tracking helps the task. Read [Ledger use](references/ledger.md) when using one.
Honor any user-specified ledger or tracking constraint.
When the task already uses a Plans ledger, follow its
[disposition guidance](../planning/references/plans-ledger.md#record-disposition)
for completion or user-directed withdrawal; do not create a plan record merely
to track ordinary implementation.

## Delegate Deliberately

Do useful bounded work locally and delegate independent work when it improves
time or quality. Select subagent model, reasoning effort, context inheritance,
and reuse according to complexity, risk, and relevant existing knowledge. Prefer
economical adequate configurations; escalate when evidence warrants it. An
explicitly required unavailable model is a blocker, not a silent substitution.
Use actual available launch capabilities; no custom profile installation is
required or authorized by this skill.

- Inherit context when important scattered decisions are costly to reconstruct.
- Use a clean context for self-contained work, noisy histories, or independent
  judgment. Supply a sufficient neutral brief; an empty context is not evidence.
- Reuse an agent for coherent follow-up when its knowledge remains current.
  Reuse retains its biases and prior authorship; it cannot become a fresh reviewer
  merely by receiving a new instruction.
- Independent reviews require a fresh reviewer uninvolved in the reviewed work.
  Give requirements, exact artifacts/range, evidence, and the matching rubric;
  do not supply a persuasive implementation conclusion as the expected verdict.

Model and effort belong in spawn parameters. A brief establishes scope,
ownership, acceptance, available evidence, prohibited changes, commit authority,
and expected result; do not repeat history already supplied and still relevant.
Tell implementation agents they share the workspace and must preserve others'
edits. Context isolation is not filesystem isolation: coordinate disjoint writes
or use authorized worktrees, and give reviewers a stable target.

After dispatch, perform independent work or use available event waits. Exchange
factual updates and process results promptly; do not poll unchanged state or
abandon owned work. A returned finding may require planning refinement, not an
automatic scope expansion or another implementation pass.
For an agent thread-capacity failure, use `$pisct:thread-capacity-recovery`.

## Route The Actual Discipline

| Work | Direct skill |
| --- | --- |
| Read-only repository question | `$pisct:investigation` |
| Diagnosis or failed correction | `$pisct:debugging` |
| Scoped implementation | `$pisct:worker` |
| Test design and regression evidence | `$pisct:testing` |
| Rust model/API | `$pisct:rust-modeling` |
| Planning, bounded change, composed result | `$pisct:planning-review`, `$pisct:task-review`, `$pisct:holistic-review`, respectively |
| Consolidation/decomposition or a disputed finding | `$pisct:architectural-review` or `$pisct:adjudication` |
| Version work or lint policy | `$pisct:versioning` or `$pisct:clippy` |
| Repository guide or root README portal | `$pisct:agents-template` or `$pisct:readme-template` |
| Human-readable technical documentation | `$pisct:documentation-writing` |
| Dependency attribution and accompanying licenses | `$pisct:attribution` |
| Authorized command execution or commit creation | `$pisct:process` or `$pisct:git-commits` |

Load only the discipline being performed; a coordinator need not preload a
child's rubric. The same agent may invoke a focused skill directly. For skill
changes read `references/skill-maintenance.md`; for an established integration
repository read `references/integration.md`; for a durable cross-repository
transfer read `references/handoff-contracts.md`; for authorized publication read
`references/publication.md`. Reuse unchanged instructions still in context.

## Verify And Complete

Select checks and independent reviews from the requested outcome, risk, changed
contracts, and repository policy. Do not mandate a review for every edit or an
entire lifecycle for a small task. Use `$pisct:testing` for behavioral evidence,
its applicable exceptions, Git checkpoints, and target/feature coverage. Include
appropriate affected regressions/composition checks and broader gates at their
actual owning boundary.
Reuse successful evidence only while its relevant source, requirements, command
definition, and toolchain/configuration remain current; explain reuse.

Before resource-intensive builds or tests, run `pisct host status` directly. Use
its recommendations to adjust concurrency, defer heavy work, or investigate
resource pressure within the task's authority and verification requirements.
Share active constraints with subagents and recheck before resuming deferred
work. If the command or a reading is unavailable, report the limitation and use
available host evidence to choose a conservative workload.

Blocking findings prevent accepting the affected result. Advisory improvements
grant no implementation authority. Correct in scope, recheck invalidated evidence,
and obtain fresh independent judgment where the requested review requires it.

Create authorized logical commits at coherent validated points, with proposed
and actual-message validation under `$pisct:git-commits`. Standing authority
includes amending unpublished commits. Do not batch unrelated
changes into one commit or infer publication authority. Close every owned process
and account for delegated cleanup before handoff. After completing a plan or goal
in a Cargo workspace, run `cargo clean` before handoff.

Return the outcome, exact artifacts/commits, observed verification and review
results, preserved unrelated work, cleanup state, and any remaining blocker or
user decision. Do not claim completion, correctness, or publication beyond the
evidence. When authorized work remains safely actionable, continue it.
