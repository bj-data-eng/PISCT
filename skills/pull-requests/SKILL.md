---
name: pull-requests
description: Open, update, and land a pull request by one convention - branch naming, readiness before opening, the title as the merge-commit subject, rebasing to update, landing by merge commit with auto-merge, and readback and recovery after landing. Use when creating a branch for a change, opening or changing a pull request, or confirming that one landed.
---

# Pull Requests

Changes land on the default branch, `main` below, through pull requests. A pull
request publishes one cohesive outcome for integration into `main`. It is not a
progress record, review record, or decision home. Opening, updating, and merging
one require publication authority for that branch and target. Opening a pull
request under this convention means landing it: publication authority for the
branch and target covers pushing the branch, creating the pull request, and
enabling auto-merge. Follow
[authorized landing and publication](../coordination/references/publication.md)
for candidate verification and readback; `pisct:testing` and `pisct:git-commits`
own the commits inside it. Pull requests leave PISCT's commit, publication, and
review requirements unchanged. A repository's guide may record a different branch
pattern, merge method, or required checks; otherwise use the convention below.

Unless the assignment names a branch, branch from current `origin/main` as
`branch/<topic>`, where the topic is a short kebab-case name for the outcome. A
pull request may carry several logical commits that share one outcome and
verification; do not batch unrelated outcomes. By default one pull request
completes one issue. Several issues share one only when they are small and
change the same code for the same reason. With authority to push the branch,
push it when it is created and after each commit until auto-merge is enabled on
its pull request, so the work in progress is visible and kept.

Create a pull request only when it is ready to be merged: its outcome is
complete, implemented, independently reviewed with the findings fixed on the
branch, and verified against current `origin/main`. Complete implementation,
required independent reviews, and local verification before creation. Keep
implementation testing and independent engineering reviews local; the host's
required checks supplement that evidence. Only checks that require an existing
pull request may remain pending. This rule also applies to draft pull requests.
With auto-merge enabled, assume the pull request can merge as soon as required
platform checks pass; do not rely on time after creation to finish work, fix
findings, or decide whether it should land. Do not open one per commit or step.
If an issue is too large for one reviewable pull request, split it into parts
that are each a complete, independently verified outcome. Earlier parts use
`Refs #N`, the last part uses `Closes #N`, and the split is recorded on the
issue.

The title supplies the merge-commit subject by default, with GitHub appending
the pull request number. Validate the title against the repository's
commit-message requirements before creating the pull request, as the subject it
will become: the title followed by ` (#999)`. A title of 65 characters or fewer
keeps that subject within the 72-character limit; `main` is never rewritten, so
a subject that is too long cannot be corrected after landing. The body states
the change, public impact, and verification evidence. Keep decisions and
judgment calls on the owning issue; the body may link them. Write the title,
body, and commit messages under
[public text](../coordination/references/public-text.md).

A closing keyword in the body or a `Closes:` commit trailer closes its issue
when the change reaches `main`. Use one only where closure authority covers that
issue and its required review is satisfied, with the review record applied by
the coordinator under `pisct:tracking` before creating the pull request. Give each such issue its own
`Closes #N` line in the body, because GitHub links only the first issue of a
list. Use `Refs #N` for every other issue the pull request concerns.

`main` is published history: never rebase, amend, or force-push it. Until a
branch lands, its history may be rewritten, including after it is pushed, when
that makes the landed history truthful, for example to split a commit whose
message misdescribes it. This takes precedence over the general rule against rewriting published history
in `pisct:git-commits` and the publication reference, for branches only.
Bring a branch up to date by rebasing it onto `origin/main` and force-pushing
it; never merge `origin/main` into a branch. Each landing then forms one merge
bubble on the current tip of `main`, with no crossing lines. After a rebase,
re-run the verification the rebase invalidates.

Land by merge commit only; never squash or rebase-merge. Read the target
branch's rules and the host's merge settings before creating the pull request.
Creating a ready pull request starts the required checks. Enable auto-merge for
that pull request with the merge-commit method only after confirming its current
branch head is ready to land, with all required local verification and
independent reviews complete. Repository-level availability alone does not
enable auto-merge for each pull request. Once required checks pass, GitHub
merges using the pull request title and deletes the remote head branch. No
custom merge commit or manual merge command is required. Monitor the checks and
automatic landing through completion. Disable auto-merge before changing the
branch head or when a failure invalidates readiness. Correct the branch, repeat
affected local verification and independent reviews, and enable auto-merge again
only when the new head is ready to land. If `main` moves first and the branch
becomes out of date, rebase it onto current `origin/main`, re-run invalidated
verification, and update the pull request.

After the merge, read back `main`: its first parent is the previous `main`, its
second parent is the verified branch head, its tree equals the branch tree, and
its subject uses the pull request title with the pull request number suffix.
Also read back that GitHub records the pull request as merged
(`gh api repos/<owner>/<repo>/pulls/N -q .merged` is `true`). If `main` holds
the merge but the pull request is not recorded as merged, never push to its
branch: pushing closes it unmerged for good. Revert the merge through a pull
request whose body ends with a `Reverts: <full sha>` trailer, since GitHub
builds the merge message from the title and the body, then land the original
commits again, cherry-picked onto the reverted `main`, in a new pull request
whose tree matches the reviewed head. Confirm the remote head branch was
deleted; it stays restorable from the pull request. Remove local branches,
worktrees, and build caches only with cleanup authority, following
[working material and caches](../coordination/references/working-material.md).
