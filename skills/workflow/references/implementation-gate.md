# PISCT Implementation And Review Gate

Load this reference from implementation intake through accepted task and
containing-boundary review, including corrections and adjudication.

Every implementation, focused correction, or authorized diagnostic change uses
a fresh `pisct-worker` governed by `$pisct:worker`. The coordinator checks out
the exact ready offer and gives the role only `{workspace, attempt}`.

1. The worker calls `inspect.read` for its exact attempt, verifies the frozen
   evidence and declared Git scope against the current repository, and reads
   necessary task-local guidance and exact selected documents. It follows the
   returned disposition; a stale assignment never becomes writable merely
   because a newer epoch is visible.
2. Behavior work proves focused task RED/GREEN for the missing behavior through
   a real front door, then runs the task's deterministic checks. Documentation,
   mechanical configuration, and generated output use their authoritative
   deterministic checks. Use `$pisct:testing` or read `debugging.md` directly when
   applicable.
3. The worker runs authorized commands through `$pisct:process` with
   already-present tooling in offline, locked, frozen, or no-fetch mode. Fix
   required Clippy diagnostics and inspect applicable Advisory output and review
   markers. No role changes lint policy merely to pass.
4. The worker inspects the complete diff and status, creates logical commits
   using `$pisct:git-commits`, validates authored messages before creation and
   after actual Git readback, and closes its owned processes. It never pushes.
5. The worker submits its own typed implementation outcome and supported
   verification evidence with `action.submit_role`, or uses
   `action.return_role` if it cannot complete under its disposition. The host
   derives private Git span evidence through passive observation; the worker
   never authors post-operation source authority. External checks remain the
   worker's responsibility.
6. The coordinator inspects the recorded outcome and current readiness. A fresh
   `pisct-task-reviewer` receives its own qualified attempt, reads it with
   `inspect.read`, and applies `$pisct:task-review` to the complete assigned
   implementation span and resulting source. It submits or returns for itself.
7. A blocking finding returns through the coordinator's typed
   `plan.resolve_finding` decision to the smallest complete authorized
   correction. A fresh task reviewer then reviews the full updated affected
   implementation span, not only the correction.

Review every task promptly. A dependent task proceeds only when its declared
prerequisites are satisfied. An accepted task review does not close the cycle.
Advisory findings may accompany acceptance and do not authorize additional
implementation. Role submissions use the typed verdict and severity contract;
a prose `CLEAN` label never replaces it.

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

For `cycle_verification`, the coordinator runs affected component unit checks
and necessary focused integration checks externally. For
`initiative_verification`, run the complete configured repository gate.
Use `$pisct:process`, retain the command results, and answer the exact
`action.answer_attestation` prompt with `yes` only after the required gate
succeeds. The host records an attestation and checks its declared passive source
policy; it does not execute or independently verify these checks.

For each cycle, initiative, or project review, dispatch a fresh
`pisct-holistic-reviewer` with its exact `{workspace, attempt}`. The reviewer
reads the frozen assignment, necessary exact documents and originating attempts,
and verifies supplied source evidence. It applies `$pisct:holistic-review`,
checks evidence coverage and freshness, performs any necessary authorized checks,
and submits or returns for itself. Reviewers do not delegate.

Gate breadth follows the boundary: focused task RED/GREEN and deterministic
checks; affected cycle unit and necessary integration checks; full initiative
repository gate; applicable project-finalization SemVer, lockfile, manifest,
generated-artifact, Git, and publication checks. Do not replace these tiers with
an invented path-impact graph or automatically repeat the full gate at every
task or finalization step.

Reuse external evidence only after establishing that its relevant source,
selected planning, command definition, and toolchain/environment still match.
Record what was run and why reused evidence remains applicable. This is an
agent-owned freshness decision; the plane does not enforce check-policy or
toolchain digests. A passive Git observation alone is not successful testing.

## Findings, Integration, And Corrections

Planning, task, and holistic reviews use `accepted`, `changes_requested`, or
`blocked`. Blocking findings keep the affected gate open; advisory findings
remain advisory. Preserve immutable findings and their exact evidence. The
coordinator binds blocking findings to permitted retry, confirmed replacement,
or remediation paths before the transition can advance.

For a required correction:

1. select the smallest owning task or author a bounded new task when no existing
   task owns the complete correction;
2. obtain the required planning confirmation and fresh worker assignment;
3. repeat invalidated task reviews over their full affected spans; and
4. repeat invalidated containing reviews over the updated composed evidence.

Integration ownership, dependency-promotion provenance, and instruction-system
behavior are reviewed through these ordinary task and holistic boundaries.
They do not introduce another implementation or reviewer role.

A disputed finding goes to one fresh `pisct-adjudicator` under
`$pisct:adjudication`. Its exact attempt freezes the original finding, evidence,
and criterion. It submits `uphold` or `dismiss` for that finding only; it never
implements a fix or replaces required re-review. Process cleanup failures are
handoff blockers and do not alter established correctness results.
