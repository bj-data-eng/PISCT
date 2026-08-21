# Implementation Gate

The coordinator owns enforcement of the user-defined envelope, sequencing,
evidence, and Git integration. It may not expand that envelope and does not
implement code.

Every assignment in this gate is a new zero-history spawn with a unique task
identity, using the v1 or v2 spawn and cleanup branch in `SKILL.md`. This applies
to specification, sequence, and cycle-plan reviewers; workers; fixes; task
reviewers; re-reviews; adjudicators; holistic reviewers; and root-integration
reviewers. Never reactivate a completed identity with a follow-up task or reuse it
for another assignment. A message may steer only its current running assignment;
interrupt only active work that must stop.

The coordinator may expand or replace a worker or reviewer assignment when concrete
evidence shows more task-local inspection or work is necessary, but only inside the
immutable coordinator envelope. The revised assignment may add supporting
read-only repository scope, but it cannot introduce write authority in another
repository, a new deliverable or mutation class, a policy/tooling artifact, or a
publication target. The worker or reviewer never performs that expansion
autonomously.

For a defect task, the `surgeist-worker` receives the confirmed cause, owning boundary,
reproduction, hypothesis/probe evidence, and required regression behavior from
`debugging.md` and follows `testing.md` for regression RED/GREEN evidence. A failed
corrective implementation returns to the debugging diagnosis gate. After three
consecutive failed corrections for the same symptom, reopen ownership, model,
architecture, and specification assumptions before another correction.

For each cycle-plan task, or for the one-task brief:

1. Spawn one new `surgeist-worker` and give it only the scope envelope, task contract, repository path, relevant files, base SHA, constraints, commands, and stop condition. Tell the worker to preserve unrelated work and stay in the owning repository.
2. For behavior work, follow the test-first implementation loop in `testing.md`
   and record its focused RED-GREEN-REFACTOR evidence for the exact task range.
3. Pure documentation, generated-output refresh, or mechanical configuration work uses its authoritative check instead of an artificial test. A behavior-preserving refactor first establishes adequate characterization coverage.
4. The worker runs focused tests plus applicable format, Clippy, feature, snapshot, generator, API, semver, dependency, and MSRV checks. The worker reviews the diff, commits one logical task point, and reports its exact assignment span, command results, and status. The coordinator appends that span to the task's ordered range.
5. Spawn a new separate `surgeist-task-reviewer` with the task rubric and the exact ordered task range. Any `NOT CLEAN` result goes to another newly spawned `surgeist-worker` for a focused fix, new evidence, and another logical commit; append its assignment span, then use a newly spawned `surgeist-task-reviewer` to re-review the entire updated ordered task range.
6. The coordinator independently confirms status and reruns the task's acceptance commands before advancing.
7. Do not start a dependent task until the preceding task is `TASK_CLEAN`. Independent work may run concurrently only in disjoint repositories or agent-owned worktrees with explicit non-overlapping ownership.

“Applicable” is not discretionary: use the exact planning-packet or brief command set. At minimum, Rust source/test work runs owning-package tests, Clippy with warnings denied, and format check; feature work runs every supported affected combination; public API work runs configured API/semver checks; dependency work runs configured policy/MSRV checks; generated/snapshot work runs its authoritative refresh and check commands.

If implementation began without its required reviewed planning packet or immutable brief, stop and restart the cycle from its recorded base after creating the missing contract. If behavior code preceded RED evidence, do not fabricate retroactive TDD: in clean isolation, apply the test alone to the original base, demonstrate the expected RED, then let a newly spawned `surgeist-worker` implement from that state. Prior implementation may inform diagnosis but is not accepted as the reviewed task range. A missing post-implementation review uses a newly spawned `surgeist-task-reviewer` against the existing exact range.

After every task is clean:

1. For a persisted cycle plan, make its separate status-only `complete` commit. Set `cycle_head` to the current commit and inspect `cycle_base..cycle_head` plus the resulting source.
2. Run the repository's complete final command set and confirm a clean worktree. A source-changing formatter, generator, snapshot refresh, or fix returns the plan to `in_progress`; route the change through a newly spawned `surgeist-worker` and then a newly spawned `surgeist-task-reviewer`, restore `complete`, reset `cycle_head`, and repeat this step.
3. Spawn a distinct, clean-context `surgeist-holistic-reviewer` who did not coordinate, implement, task-review, adjudicate, or perform root-integration review in the cycle. A planning-only reviewer role remains eligible only as prior experience under a different identity; this assignment still uses a new `surgeist-holistic-reviewer` identity and receives only the current cycle plan, its exact referenced specification/sequence sections and reviewed revisions, the exact range, final command evidence, and task verdict artifacts—not worker or reviewer narrative summaries. Use the holistic rubric and exact cycle range. This gate remains distinct even for a one-task cycle.
4. Route a localized holistic finding to a newly spawned `surgeist-worker` under its existing task, append the fix span, and use a newly spawned `surgeist-task-reviewer` to re-review the complete updated ordered task range. For a finding spanning tasks, append a bounded integration-fix task only when the cycle has fewer than eight tasks. At eight tasks, revise and re-review the cycle plan with a newly spawned `surgeist-planning-reviewer` to reopen or expand the smallest affected existing task, then append the fix span and re-review that complete ordered task range; never create a ninth task or defer a correctness finding. Materially changed planning artifacts follow the transitive invalidation rules first. Then repeat final checks and `surgeist-holistic-reviewer` review over the updated complete range.
5. Once holistic review is `CLEAN`, rerun the complete final command set and confirm the exact reviewed head and clean worktree. Any source change invalidates the head and returns to step 2.

Every final command set includes an unsafe-absence gate over all Surgeist-owned Rust source, not only the diff. Build an explicit owned-file manifest from tracked `*.rs`, non-ignored untracked `*.rs`, and any authoritative generated-Rust roots named by local policy; exclude dependency/vendor and build-cache roots. At root, build this manifest separately for root and every pinned Surgeist submodule. Run compiler-enforced `forbid(unsafe_code)` checks where configured and scan each manifest with:

```sh
rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{' <owned-rust-files...>
```

Also run the owning Clippy matrix with `-F unsafe-code` in addition to warnings denied. Inspect and classify every textual match; comments or policy declarations are not executable unsafe. Record both commands and their outcomes. Any executable match blocks completion even when pre-existing.
