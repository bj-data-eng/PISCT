---
name: coordination
description: Coordinate an authorized repository outcome through planning, proportionate implementation, verification, and review, with adaptive subagent use.
---

# Coordination

Coordinate the authorized repository outcome using the user's instructions and
applicable repository policy.

## Establish And Refine The Work

Resolve the objective, owning repositories, permitted mutations, deliverables,
non-goals, verification, commit and publication authority, and stop condition
from the request and current repository evidence. Read applicable AGENTS.md and
source authorities; preserve unrelated work. Use `pisct:invariants` for engineering work.
An investigation or diagnosis request is not permission to implement.

State this user-derived delivery envelope once and keep it current. Necessary
implementation, planning refinement, and blocker resolution inside it have
standing authority; do not repeatedly ask permission for those steps. Reviews
provide evidence, not authority. Actions outside the envelope—including a new
product outcome, repository, acquisition, installation, or publication not
already authorized—require direction. The coordinator cannot grant itself scope.

Use the current plan or planning conversation as a revisable working approach,
regardless of its author or approval. Invoke
`pisct:design-and-writing` for material design decisions or authoritative text.
Use `pisct:planning` only when the user explicitly directs it; routine
implementation and planning refinement do not invoke it automatically.
Keep tasks independently implementable and reviewable; group coupled changes
into cohesive outcomes. Scope follows invariants, dependencies, ownership, and
review context, not arbitrary task counts or line budgets. Refine the plan as
evidence changes; ask about material product choices or additional authority,
not routine implementation details. Do not create an unrequested planning store,
mandatory hierarchy, or duplicate durable plan.

Preserve required outcomes, coverage, product constraints, and explicit human
execution constraints. Implementation choices such as issue decomposition,
grouping, dependency order, sequencing, delegation, command matrices, and review
cadence remain revisable against current policy, risk, and evidence;
routine in-scope adjustments need no separate approval or planning-review cycle.
Combine, split, or reorder work when a simpler route preserves requirement
coverage, ownership, and prerequisites. Reconcile affected active
assignments and update existing tracking within the task's write authority.
Acceptance, repetition, or a prior review does not by itself make those choices
binding. Honor the available user instructions and the caller's authorized brief.
Link general workflow to its owning skill instead of restating it in plans.
Update the operative plan in its existing authorized home when decisions change,
replacing obsolete sections rather than appending corrections. Continuation uses
the current approach, remaining requirements, and unresolved questions.

Use a ledger at your discretion when durable issue, observation, or completion
tracking helps the task. Read [Ledger use](references/ledger.md) when using one.
Honor any user-specified ledger or tracking constraint.
When the task already uses a Plans ledger, follow its
[disposition guidance](../planning/references/plans-ledger.md#record-disposition)
for completion or user-directed withdrawal; do not create a plan record merely
to track ordinary implementation.

Retain enough current knowledge to resume safely: coverage and disposition,
unresolved findings, consequential decisions, useful source/test references,
outstanding verification, and active ownership when needed. Replace checkpoints
rather than append action transcripts. A self-contained review or verification
report supports the current decision; do not require a file or copy the full
report into tracking records by default. Keep detailed material only for an
active engineering or handoff purpose, preserving required product provenance.

## Delegate Deliberately

Do useful bounded work locally and delegate independent work when it improves
time or quality. Use actual available launch capabilities; no custom profile
installation is required or authorized by this skill.

Where a launch lets you choose reasoning effort, select it for each assignment
from its reasoning demands, not its role alone. Use these starting points, then
reassess when conflicting requirements, unexpected complexity, or verification
findings warrant more effort:

| Effort | Typical assignment |
| --- | --- |
| `low` | Mechanical edits, repetitive refactors with fully specified transformations, and routine check execution |
| `medium` | Well-scoped implementation, exploration, and focused reviews with clear contracts and acceptance criteria |
| `high` | Ambiguous requirements, complex correctness reasoning, cross-component tradeoffs, and final integration review |
| `xhigh` | Especially difficult architectural decisions or unusually complex composed behavior |

Use levels the launch supports. Do not assign blanket effort levels
by role. Clear scope, source evidence, acceptance criteria, and independent review
remain required at every effort level where applicable.

- Inherit context when important scattered decisions are costly to reconstruct.
- Use a clean context for self-contained work, noisy histories, or independent
  judgment. Supply its brief under `pisct:worker-brief`; an empty context is not
  evidence.
- Reuse an agent for coherent follow-up when its knowledge remains current.
  Reuse retains its biases and prior authorship; it cannot become a fresh reviewer
  merely by receiving a new instruction.
- Independent reviews require a fresh reviewer uninvolved in the reviewed work.

Write every brief, and every new assignment to a running agent, with
`pisct:worker-brief`. Context isolation is not filesystem isolation: coordinate
disjoint writes or use authorized worktrees, and give reviewers a stable target.

After dispatch, perform independent work or use available event waits. Exchange
factual updates and process results promptly; do not poll unchanged state or
abandon owned work. A returned finding may require planning refinement, not an
automatic scope expansion or another implementation pass.
For an agent thread-capacity failure, use `pisct:thread-capacity-recovery`.

An agent that sends the same report again, or keeps reporting that it is waiting
on its own background work after its report is in, has left a wait or background
command running. At the first repeat, find and stop that work, or stop the agent
once its report is in, and correct the brief that allowed it. Stop an agent once
its work is accepted and no follow-up for it remains.

## Route The Actual Discipline

| Work | Direct skill |
| --- | --- |
| Brief for a subagent or another session | `pisct:worker-brief` |
| Any prose: replies, commits, pull requests, issues, and tracked files | [One of each in a sentence](references/one-of-each.md) with `pisct:asd-ste100` |
| Text others read: commits, pull requests, issues, and tracked files | [Public text](references/public-text.md) |
| Read-only repository question | `pisct:investigation` |
| Diagnosis or failed correction | `pisct:debugging` |
| Scoped implementation | `pisct:worker` |
| Test design and regression evidence | `pisct:testing` |
| Rust model/API | `pisct:rust-modeling` |
| Planning, bounded change, composed result | `pisct:planning-review`, `pisct:task-review`, `pisct:holistic-review`, respectively |
| Consolidation/decomposition or a disputed finding | `pisct:architectural-review` or `pisct:adjudication` |
| Version work or lint policy | `pisct:versioning` or `pisct:clippy` |
| Repository guide or root README portal | `pisct:agents-template` or `pisct:readme-template` |
| Issues, labels, closure, or the record of accepted review | `pisct:tracking` |
| Branch, pull request, landing, or readback | `pisct:pull-requests` |
| GitHub repository settings, rulesets, checks, or labels | `pisct:repository-setup` |
| Pausing or resuming work | `pisct:pause-resume` |
| Human-readable technical documentation | `pisct:documentation-writing` |
| Dependency attribution and accompanying licenses | `pisct:attribution` |
| Authorized command execution or commit creation | `pisct:process` or `pisct:git-commits` |

Load only the discipline being performed; a coordinator need not preload a
child's rubric beyond what `pisct:worker-brief` reads before a brief. The same agent may invoke a focused skill directly. For skill
changes read `references/skill-maintenance.md`; for an established integration
repository read `references/integration.md`; for a durable cross-repository
transfer read `references/handoff-contracts.md`; for authorized publication read
`references/publication.md`. Reuse unchanged instructions still in context,
except for the fresh read `pisct:worker-brief` requires before each brief.

## Verify And Complete

Select checks and independent reviews from the requested outcome, risk, changed
contracts, and repository policy. Do not mandate a review for every edit or an
entire lifecycle for a small task. Use `pisct:testing` for behavioral evidence,
its applicable exceptions, Git checkpoints, and target/feature coverage. Include
appropriate affected regressions/composition checks and broader gates at their
actual owning boundary.
Reuse successful evidence only while its relevant source, requirements, command
definition, and toolchain/configuration remain current; explain reuse.

The implementer's checks are the verification evidence. Between changes, run
the focused checks of what changed, as `pisct:testing` describes for each GREEN.
The last run of each check is its evidence, if no later change affects it. Skip
each check that no change affects.
Unless the task requires independent execution, the coordinator does not rebuild
earlier commits to confirm RED or GREEN and does not rerun checks over code that
has not changed since they ran: missing or contradictory evidence goes back to
the implementer or becomes a reviewer's finding. Before landing, run each
affected check that has no valid result on the current code. A rerun added as a
workaround ends with the work that needed it; do not carry it into later work.

Before resource-intensive builds or tests, run `pisct host status` directly. Use
its recommendations to adjust concurrency, defer heavy work, or investigate
resource pressure within the task's authority and verification requirements.
Share active constraints with subagents and recheck before resuming deferred
work. If the command or a reading is unavailable, report the limitation and use
available host evidence to choose a conservative workload.

Blocking findings prevent accepting the affected result. Advisory improvements
grant no implementation authority. Correct in scope, recheck invalidated evidence,
and obtain fresh independent judgment where the requested review requires it.

Before closing work, assess each advisory and choose its disposition:

1. **Apply now:** worthwhile, small, and within the current scope.
2. **Defer:** worthwhile but separate work; preserve a concise actionable issue
   in the existing backlog within tracking authority, or report the follow-up
   when that authority is absent.
3. **Dismiss:** speculative, low value, already covered, or not worth the cost.

Acceptance does not require implementing advisories. For deferred work, retain
the problem, benefit, and relevant source location rather than the review
transcript; combine related suggestions when they share one actionable cause.

Create authorized logical commits at coherent validated points, with proposed
and actual-message validation under `pisct:git-commits`. Commit as the work
proceeds, at each coherent point, rather than holding a large uncommitted change
through verification or review; fix what verification finds in later commits.
Each commit carries the generated files of its own source change and compiles.
Standing authority includes amending unpublished commits. Do not batch unrelated
changes into one commit or infer publication authority. Close every owned
process and account for delegated cleanup before handoff. Follow [working
material and caches](references/working-material.md) for scratch files, build
caches, and cleanup.

Return the outcome, exact artifacts/commits, observed verification and review
results, preserved unrelated work, cleanup state, and any remaining blocker or
user decision. Do not claim completion, correctness, or publication beyond the
evidence. When authorized work remains safely actionable, continue it.
