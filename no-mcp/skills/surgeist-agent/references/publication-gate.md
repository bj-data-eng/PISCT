# Publication Gate

Standard Surgeist completion publishes the reviewed cycle to `main` on the recorded authority remote. Do not offer a PR/merge/keep-branch menu and do not wait for a routine user choice.

1. Fetch and query `main` on the authority remote immediately before landing. Record that full SHA as `expected_remote_sha` and refresh the authority tracking ref.
2. If it moved from the cycle base, preserve the old base/head and every ordered task range. Create a cycle-owned safety ref `refs/surgeist/<resource-id>/pre-rebase` at the old head and add it to the resource ledger. Require a clean linear candidate range, then rebase the current candidate in place—on `main` when the cycle ran there, otherwise on its agent-owned branch—using no autostash, no automatic update of other refs, and no automatic rerere staging. Never rewrite remote refs or remote history.
3. After every rebase, prove no commit was dropped, reordered, squashed, or transformed by mapping the old and new ordered commits with stable patch IDs and inspecting `git range-diff`. Remap every span in every ordered task range to full new SHAs and repeat every task review with a new `surgeist-task-reviewer` against those exact ordered ranges, even when patches are equivalent. Update and commit the cycle plan's cycle-base metadata, then re-run cycle-plan review with a new `surgeist-planning-reviewer` against the new base; re-review the specification or sequence with another new `surgeist-planning-reviewer` only when the rebase invalidates evidence or assumptions they own. For a one-task brief, the coordinator revalidates the hashed brief and command inventory against that base. Repeat final checks and holistic review with a new `surgeist-holistic-reviewer` over the new exact cycle range.
4. Any patch mismatch, conflict resolution, or semantic adjustment is implementation: assign it to a new `surgeist-worker`, obtain focused evidence, repeat affected task reviews with new `surgeist-task-reviewer` identities, run full checks, and repeat holistic review with a new `surgeist-holistic-reviewer`. Stop only when resolution needs an unprovided product or architecture decision.
5. If the candidate is on an isolation branch, use the recorded canonical clean worktree to land it. When canonical `main` still fast-forwards, advance it to the authority tracking ref and then the candidate. When an earlier attempt left canonical `main` diverged, require that worktree to be clean and its old head preserved by the recorded safety ref; detach at that recorded head, move `refs/heads/main` to the authority tracking SHA with `git update-ref refs/heads/main <authority-main-sha> <expected-old-main-sha>`, switch back to `main`, then fast-forward to the reviewed candidate. If any expected ref or ownership check fails, stop as unowned state. If the cycle ran directly on `main`, the rebased/verified `main` is already landed. Never reset a dirty worktree, update a checked-out branch behind another worktree, or create an ordinary landing merge commit.
6. Rerun the complete final command set on local `main`. Confirm the exact candidate SHA, intended range, clean status, and absence of unrelated commits.
7. Immediately before push, query remote `main` again. If it changed, fetch that exact tip. If the new tip contains the candidate, publication succeeded concurrently; proceed to readback. If it is a normal descendant of `expected_remote_sha` but lacks the candidate, repeat reconciliation from step 2. If it is a rewind or sidegrade, return a remote-history blocker rather than restoring removed history. Allow at most three complete race-reconciliation attempts, then return a remote-contention blocker.
8. Push the immutable SHA, never the mutable local branch name. First require the just-observed `expected_remote_sha` to be an ancestor of the candidate, then use an explicit lease as a compare-and-swap guard:

   ```sh
   git push --porcelain --force-with-lease=refs/heads/main:<expected_remote_sha> <authority-remote> <candidate_sha>:refs/heads/main
   ```

   This option is permitted only as a lease on a separately proven fast-forward; it never authorizes a non-fast-forward update. A lease or non-fast-forward rejection restarts reconciliation. No remote history rewrite is allowed.
9. Read back the remote with a fresh fetch and remote query. If all three main refs equal the candidate, publication is verified. If remote `main` is a later descendant of the candidate, fast-forward the clean local `main` to that observed descendant and repeat readback; keep the reviewed candidate SHA unchanged. If the candidate is not an ancestor, return a remote-history blocker. Bound readback stabilization to three attempts.
10. Require a clean canonical `main` worktree and record both candidate SHA and observed remote-main SHA.
11. Clean up only entries in this cycle's resource ledger whose ownership has not been transferred and whose current type/path/branch/ref/contents still match the ledger. Require worktrees to be clean and the candidate to be reachable from observed remote `main`. Use normal `git worktree remove`, `git branch -d`, and compare-and-delete `git update-ref -d <temporary-ref> <expected-old-sha>`; never use forced worktree/branch removal. Preserve and report any mismatch as an unowned-state cleanup blocker. Root may defer a provenance ref still needed by its post-publication reachability check, but must compare-and-delete it before the promotion report.

A pushed feature branch, open PR, unmerged worktree, local-only `main`, or unverified push is incomplete.

## Completion Evidence

Every implementation completion report must include:

- owning repository and objective;
- exact specification path, reviewed revision, and section IDs; implementation-sequence path, reviewed revision, and cycle entry when present; and current cycle-plan path and reviewed revision; or the full normalized one-task brief plus identifier and SHA-256 digest;
- final cycle base and head SHA;
- logical commits and ordered task ranges;
- RED and GREEN evidence for behavior changes;
- exact commands and pass/fail results;
- task-review and holistic-review verdicts;
- public API, feature, dependency, generated-artifact, and documentation effects;
- confirmation of no Surgeist-owned `unsafe`;
- clean status;
- immutable candidate SHA, push result, observed remote-main SHA, proof that local `main`, its authority tracking ref, and observed remote `main` agree, and proof that the candidate equals or is an ancestor of it;
- cleanup result for agent-owned isolation;
- candidate or promotion handoff when another coordinator acts next.

Do not substitute summaries such as “tests pass” or “review approved” for exact evidence.
