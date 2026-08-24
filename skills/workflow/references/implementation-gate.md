# PISCT Implementation And Review Gate

Load this reference only from implementation intake through accepted task and
containing-boundary review, including corrections and adjudication.

Every implementation, focused correction, or authorized diagnostic change uses
a fresh `pisct-worker` governed by `$pisct:worker`.

1. The worker calls `worker_prompt`, verifies the frozen Git basis and exact
   write scope, and reads only task-local repository guidance.
2. Behavior work proves exact task RED/GREEN for the missing behavior through a
   real front door, then runs the task's deterministic checks. Documentation,
   mechanical configuration, and generated output use their authoritative
   deterministic check.
3. The worker runs every envelope check with already-present tooling in offline,
   locked, frozen, or no-fetch mode. Required Clippy diagnostics are fixed and
   applicable Advisory output and review markers are inspected. No role changes
   lint policy merely to pass.
4. The worker calls `worker_verify`, inspects the complete diff and status,
   loads `../../git-commits/references/commit-convention.md` directly, validates
   one logical commit with `commit_validate` before creation and after Git
   readback, and returns the frozen result. It never pushes or writes the plane.
5. The coordinator verifies the returned context and calls
   `coordinator_verify` where persisted gate evidence is required.
   `coordinator_submit` reopens the reserved worktree, validates ancestry and
   exact write scope, and derives changed paths, commits, parents, trees, and
   attribution. Agents never supply those facts.
6. A fresh `pisct-task-reviewer` receives only the canonical task-review path,
   calls `reviewer_prompt`, verifies the plane-derived task span in Git, applies
   `$pisct:task-review`, calls `reviewer_verify`, and returns its frozen contract.
7. Any actionable finding returns to a fresh worker for the smallest complete
   correction. A fresh task reviewer then reviews the complete updated derived
   span, not only the correction.

Task acceptance is a coordinator transition after clean review and required
evidence. It does not close the cycle. A dependent task remains ineligible until
that task-review transition is accepted.

## Boundary Review And Correction

Each implementation level closes only after all reviews immediately below it
are accepted:

```text
task implementation -> task review
all task reviews in a cycle -> cycle review
all cycle reviews in an initiative -> initiative review
all initiative closures in a project -> project review
project review -> generation -> publication
```

A sequence receives planning review of its frozen graph but is never another
implementation-review level.

For each cycle, initiative, or project boundary, dispatch a fresh
`pisct-holistic-reviewer` with only the canonical path. It calls
`reviewer_prompt`, verifies the supplied Git evidence, applies
`$pisct:holistic-review`, reruns required checks, calls `reviewer_verify`, and
returns the frozen contract.

Any actionable finding is not clean:

1. preserve the finding and keep the gate open;
2. select the smallest owning task for a fresh correction, or create bounded
   coordinator-owned integration work when no task owns it;
3. repeat every invalidated task review; and
4. repeat every invalidated containing boundary review with a fresh holistic
reviewer over the updated complete evidence.

Gate breadth follows the boundary exactly: a cycle runs affected component unit
checks and necessary focused integration; an initiative runs the complete
configured repository gate; project finalization runs only the applicable
SemVer, lockfile, manifest, generated-artifact, Git, and publication checks.
Evidence reuse requires the exact tree, planning snapshot, check-policy digest,
and toolchain basis. No path-impact graph replaces these explicit tiers.

A disputed finding goes to a fresh `pisct-adjudicator` at its canonical path. It
applies `$pisct:adjudication` to only the original finding, evidence, and
criterion; it never implements or replaces complete re-review.
