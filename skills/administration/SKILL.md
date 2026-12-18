---
name: administration
description: Administer a repository's issue tracker, labels, pull requests, local working material, and pause/resume handoffs during authorized work. Use when creating or updating issues, relationships, labels, or pull requests, organizing or retiring scratch material, or pausing and resuming work. Repository conventions come from its guide; engineering and review methods stay with their focused skills.
---

# Repository Administration

Administer the records around authorized work: the issue tracker, its labels and
relationships, pull requests, local working material, and pause/resume handoffs.
Use the focused PISCT skills for engineering and review.

This skill supplies discipline, not conventions. Read the repository's guide for
its tracker, label names and dimensions, required checks, scratch location, and
any landing convention that differs from the one under Pull Requests. When
an action depends on a convention the guide does not record, establish it from
the user's direction and the repository's observable practice, such as existing
labels, branch rules, and recent landed history.

## Issues As The Progress Record

Where the repository tracks work in an issue tracker, its issues, labels, state,
and native relationships are the progress record for completed and actionable
future work. The coordinator owns issue and label updates within the user's
authority. Do not build a parallel progress record in local files or
comments.

An issue states the outcome, acceptance criteria, ownership boundaries, and
relevant sources. State engineering decisions and requirements directly in issue
bodies and comments; do not attribute them to the user or narrate the
conversation that established them. Own a shared capability once and link
dependent work to that owner. Parent-child relationships describe scope;
blocking dependencies describe execution order. Keep both acyclic. Completing a
leaf does not certify its parent.

Decomposition and relationships describe the current working organization, and
`pisct:coordination` owns when to combine, split, move, or reorder work. After
such a change, update the affected issues and relationships and remove obsolete
blocking edges. Reuse review results only for the requirements and source they
actually cover: regrouping alone requires no new review, while uncovered work
still needs its applicable evidence.

Read the relevant issue, its parent, and its actual prerequisites before
expanding the search. Include closed issues when reconstructing progress; an
empty filtered result does not establish absence. Reference material supports
acceptance criteria without becoming another issue.

An issue body states the current plan. When the plan changes, rewrite the body
to the new state and fold in what still holds from its comments; do not post
comments that announce a decision, a postponement, or a superseded plan.
Describe only what the product has: a requirement does not explain or compare
something the product leaves out. Keep requirement coverage and consequential
decisions with their owning issue or tracked source.

## Labels And State

Labels are authoritative for the dimensions the repository's guide assigns to
them. Read current labels before creating or changing any. Preserve unrelated
labels, and resolve conflicting assignments from the issue's actual scope rather
than guessing. Apply at most one label of a mutually exclusive dimension, and
replace the old one when an authorized decision changes it. Assign only an
established value; leave an unknown one unset. Label what is actually in scope,
not everything an issue mentions, and preserve legitimate historical labels on
closed issues.

Close completed work as completed once its authorized scope and required reviews
are satisfied. Close explicitly excluded work as not planned. Closure alone
asserts neither implementation nor accepted review.

Name the repository explicitly in every tracker write, and read identifiers
rather than guessing them. Trust a successful issue or label update without
routine readback; inspect state when an update fails, its outcome is uncertain,
or work resumes. Retain an uncertain write's input until its outcome is
reconciled. Workflow settings remain user-owned; changing them requires explicit authorization.

## Pull Requests

Changes land on the default branch, `main` below, through pull requests. A pull
request publishes one cohesive outcome for integration into `main`. It is not a
progress record, review record, or decision home. Opening, updating, and merging
one each require publication authority for that branch and target. Follow
[authorized landing and publication](../coordination/references/publication.md)
for candidate verification and readback; `pisct:testing` and `pisct:git-commits`
own the commits inside it. A repository's guide may record a different branch
pattern, merge method, or required checks; otherwise use the convention below.

Unless the assignment names a branch, branch from current `origin/main` as
`branch/<topic>`, where the topic is a short kebab-case name for the outcome. A
pull request may carry several logical commits that share one outcome and
verification; do not batch unrelated outcomes. By default one pull request
completes one issue. Several issues share one only when they are small and
change the same code for the same reason.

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
judgment calls on the owning issue; the body may link them.

A closing keyword in the body or a `Closes:` commit trailer closes its issue
when the change reaches `main`. Use one only where closure authority covers that
issue and its required review is satisfied, with the review record applied by
the coordinator before creating the pull request. Give each such issue its own
`Closes #N` line in the body, because GitHub links only the first issue of a
list. Use `Refs #N` for every other issue the pull request concerns.

`main` is published history: never rebase, amend, or force-push it. Until a
branch lands, its history may be rewritten, including after it is pushed, when
that makes the landed history truthful, for example to split a commit whose
message misdescribes it. This takes precedence over the general rule in
`pisct:git-commits` against rewriting published history, for branches only.
Bring a branch up to date by rebasing it onto `origin/main` and force-pushing
it; never merge `origin/main` into a branch. Each landing then forms one merge
bubble on the current tip of `main`, with no crossing lines. After a rebase,
re-run the verification the rebase invalidates. Tracked files cite no branch
commit SHAs, because a rebase replaces them; describe a measurement by its
method and inputs, or cite a commit already on `main`.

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
worktrees, and build caches only with cleanup authority.

## Review Records And Working Material

Review approval is separate from issue closure. Where the repository records
accepted review on the tracker, the coordinator alone maintains that record and
reviewers remain read-only against the tracker. An `accepted` verdict supports
the record for its reviewed scope, including when advisory findings remain.
Apply it only when every required review is satisfied, and retain it at
completion. Remove it when a blocking finding or a material scope or
implementation change invalidates that acceptance; unrelated changes do not.
Its absence conveys no accepted review. Review applies to the issue's scope
whether its outcome is resolved or not planned.

Keep detailed verdicts and supporting evidence local while they serve an active
review, diagnosis, or handoff; the tracker needs no linked review record or
report file unless the guide requires one. Routine corrections can remain local
until resolved. Preserve unresolved findings and limitations with enough context
for the next action. Do not rewrite a historical verdict to describe current
state.

A local plan is useful when an issue needs design detail and is not a
prerequisite for every issue. Use one plan home and link it when needed. Accepted
product decisions stay discoverable in the owning issue or tracked source, not
solely in a disposable draft. Do not create a separate plan or status lifecycle.

Keep owned drafts, captured output, and tracker inputs in the repository's
ignored scratch location, grouped by topic or issue. Separate current authoring
inputs from historical review evidence, reference captures, and build output.
Honor a tool's required temporary location without making a second copy. Stream
routine successful output. Retain logs, reports, and exact inputs only while a
concrete consumer needs them.

Build output is reconstructible cache, not review evidence. Prefer the existing
reusable build cache when the verification context permits; use a separate one
for a concrete isolation or tool requirement and name it in the current handoff.
A cache outside a worktree survives removing that worktree, so account for it
explicitly. At verification completion and at pause points, review which owned
caches still have a concrete upcoming consumer. Within cleanup authority, remove
the unused ones promptly and keep the useful ones regardless of size. Never
delete an active cache or one another owner holds.

After publication or a settled operation, retire consumed owned scratch inputs,
duplicate source copies, and intermediate captures within cleanup authority.
Before relying on Git recovery, establish the source commit or blob and account
for local differences. Keep final scoped review evidence needed for later
composition, unresolved findings, and unfinished drafts.

When reorganizing retained evidence, preserve immutable bytes and verify moved or
losslessly compressed content. Update active links and consumers, and record a
small old-to-new path mapping when historical records must keep their original
paths. Do not introduce a second progress registry or routine per-file manifests
to organize storage. Remove only owned consumed files: shared monitoring,
reporting, configuration, and reference material may have other consumers. Never
sweep shared files by age, prefix, or extension, or purge history as incidental
cleanup.

## Pause And Resume

An execution pause and its resume instructions are local session state, separate
from the product progress record. Keep them only in a local handoff in the
ignored scratch location. Never publish a pause notice or paused-work status to
issues, comments, labels, or other tracker records, and do not change issue state
to represent an execution pause.

On pause, stop or account for owned workers and processes through
`pisct:process`. Keep one current handoff at a stable entry point, replacing
superseded checkpoint wording rather than appending a transcript. Leave enough to
continue: the relevant issue, the blocker or next action, outstanding checks,
consequential decisions, active ownership, and needed working material. Move a
completed narrative into clearly historical material only while a concrete
consumer needs it; otherwise retire it within cleanup authority. Preserve
unfinished edits and inputs. Administration does not authorize stashing,
discarding, or resuming code.

On authorized resume, inspect Git, the owning issue and its relevant
relationships, local working material, and active ownership. Reconcile changed
source before reusing evidence, and restore only what the next action needs. At
completion, record the scoped outcome and any applicable review record, remove
owned consumed temporary material, and report the result and remaining work
briefly. Publication and unrelated cleanup retain their own authority.
