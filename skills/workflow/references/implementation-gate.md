# PISCT Implementation And Review Gate

Load this reference from implementation intake through accepted task and
containing-boundary review, including corrections and adjudication.

Every implementation, focused correction, or authorized diagnostic change uses
a fresh `pisct-worker` governed by `$pisct:worker`. Apply the already-loaded
workflow and coordination rules for role handoff, disposition, submission, and
recovery.

1. The worker verifies frozen evidence and declared Git scope against the
   current repository, then reads necessary task-local guidance and exact
   selected documents.
2. Behavior work proves focused task RED/GREEN for the missing behavior through
   a real front door, then runs the task's deterministic checks. Documentation,
   mechanical configuration, and generated output use their authoritative
   deterministic checks. Use `$pisct:testing` or `$pisct:debugging` directly when
   applicable.
3. The worker runs authorized commands through `$pisct:process` with
   already-present tooling in offline, locked, frozen, or no-fetch mode. Fix
   required Clippy diagnostics and inspect applicable Advisory output and review
   markers. No role changes lint policy merely to pass.
4. The worker inspects the complete diff and status, creates logical commits
   using `$pisct:git-commits`, validates authored messages before creation and
   after actual Git readback, and closes its owned processes. It never pushes.
5. The coordinator inspects the recorded outcome and current readiness, then
   dispatches a fresh `pisct-task-reviewer` under `$pisct:task-review` for the
   complete assigned implementation span and resulting source. Handle blocking
   findings through the correction procedure below.

The host derives private Git span evidence passively; workers supply external
verification evidence, never post-operation source authority.

Review every task promptly and satisfy declared prerequisites before starting
dependent tasks. An accepted task review does not close the cycle.

## Boundary Verification And Review

The declared main path is:

```text
planning review and candidate confirmation
  -> task implementation -> task review
  -> cycle verification -> cycle review -> publication -> cleanup
  -> initiative verification -> initiative review -> architectural review
  -> project finalization -> project review -> plan generation -> publication
```

A sequence receives planning review but is not an implementation-review level.
Follow returned readiness for exact dependency and resolution behavior instead
of inferring transitions from this outline.

Gate breadth follows the boundary:

| Boundary | Required verification |
| --- | --- |
| Task | Focused RED/GREEN and deterministic checks. |
| Cycle | Affected component unit and necessary focused integration checks. |
| Initiative | Complete configured repository gate. |
| Project finalization | Applicable SemVer, lockfile, manifest, generated-artifact, Git, and publication checks. |

For `cycle_verification` and `initiative_verification`, the coordinator runs the
required gate externally through `$pisct:process`, retains command results, and
attests success under coordination's external-work rules. Do not replace these
tiers with an invented path-impact graph or automatically repeat the full gate
at every task or finalization step.

For each cycle, initiative, or project review, dispatch a fresh
`pisct-holistic-reviewer` under `$pisct:holistic-review`. It verifies frozen
source evidence, coverage and freshness, and performs necessary authorized
checks. Apply workflow's external-evidence reuse rule and record what ran and
why reused evidence remains applicable. Passive Git observation is not
successful testing.

## Findings, Integration, And Corrections

Preserve immutable findings and their exact evidence. Blocking findings keep
the affected gate open; advisory findings may accompany acceptance and grant no
implementation authority. The coordinator binds blocking findings through
`plan.resolve_finding` to permitted retry, confirmed replacement, or remediation
paths before advancing.

For a required correction:

1. select the smallest owning task or author a bounded new task when no existing
   task owns the complete correction;
2. obtain the required planning confirmation and fresh worker assignment;
3. repeat invalidated task reviews with fresh reviewers over the full updated
   affected spans, not only the correction; and
4. repeat invalidated containing reviews with fresh reviewers over the updated
   composed evidence.

Integration ownership, dependency-promotion provenance, and instruction-system
behavior are reviewed through these ordinary task and holistic boundaries.
They do not introduce another implementation or reviewer role.

A disputed finding goes to one fresh `pisct-adjudicator` under
`$pisct:adjudication`. Its exact attempt freezes the original finding, evidence,
and criterion. It submits `uphold` or `dismiss` for that finding only; it never
implements a fix or replaces required re-review. Process cleanup failures are
handoff blockers and do not alter established correctness results.
