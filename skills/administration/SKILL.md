---
name: administration
description: Administer a repository's issue tracker, labels, pull requests, local working material, and pause/resume handoffs during authorized work. Use when creating or updating issues, relationships, labels, or pull requests, organizing or retiring scratch material, or pausing and resuming work. Repository conventions come from its guide; engineering and review methods stay with their focused skills.
---

# Repository Administration

Administer the records around authorized work: the issue tracker, its labels and
relationships, pull requests, local working material, and pause/resume handoffs.
The caller owns authority to write to the tracker, to open, update, or merge a
pull request, and to delete material; this skill grants none of it. Use the
focused PISCT skills for engineering and review.

This skill supplies discipline, not conventions. Read the repository's guide for
its tracker, label names and dimensions, branch naming, merge and update method,
required checks, readiness rule, scratch location, and recovery procedures. When
an action depends on a convention the guide does not record, establish it from
the user's direction and the repository's observable practice, such as existing
labels, branch rules, and recent landed history. Do not import another
repository's convention. Ask when the alternatives differ materially, and report
a missing convention rather than recording one without write authority.

## Issues As The Progress Record

Where the repository tracks work in an issue tracker, its issues, labels, state,
and native relationships are the progress record for completed and actionable
future work. The coordinator owns issue and label updates within the user's
authority. Do not build a parallel progress record in a ledger, local files, or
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
closed issues. Create a label or a label category only where the guide or the
user authorizes it; a new label does not authorize the work it names.

Close completed work as completed once its authorized scope and required reviews
are satisfied. Close explicitly excluded work as not planned. Closure alone
asserts neither implementation nor accepted review.

Name the repository explicitly in every tracker write, and read identifiers
rather than guessing them. Trust a successful issue or label update without
routine readback; inspect state when an update fails, its outcome is uncertain,
or work resumes. Retain an uncertain write's input until its outcome is
reconciled. Tracker workflow settings, branch rules, and automation remain
user-owned; changing them requires explicit authorization.

## Pull Requests

A pull request publishes one cohesive outcome for integration. It is not a
progress record, review record, or decision home. Opening, updating, and merging
one each require publication authority for that branch and target. Follow
[authorized landing and publication](../coordination/references/publication.md)
for candidate verification and readback; `pisct:testing` and `pisct:git-commits`
own the commits inside it.

By default one pull request completes one issue. It may carry several logical
commits that share one outcome and verification. Do not open one per commit or
step, and do not batch unrelated outcomes. Split an issue too large for one
reviewable pull request into parts that are each a complete, independently
verified outcome, and record the split on the issue; earlier parts reference the
issue and only the last closes it.

Follow the repository's readiness rule. When the guide records none, read the
target branch's rules and the host's merge settings before creating the pull
request, and report what could not be established; do not assume that an
unrecorded rule means none applies. Where a pull request can land without a
further decision, through auto-merge, a merge queue, or the guide's rule,
creating it is the landing decision, drafts included. Complete the
implementation, required independent reviews, and local verification against the
current target first. Only checks that need an existing pull request may remain
pending. Do not rely on time after creation to finish work, fix findings, or
decide whether it should land.

When the host builds the landed commit subject from the pull request title,
validate the title before creation as the subject it will become, including any
suffix the host appends, against the repository's commit-message rules. A subject
landed on a protected branch cannot be corrected. The body states the change,
public impact, and verification evidence. Keep decisions and judgment calls on
the owning issue; the body may link them.

A closing keyword closes its issue when the change reaches the default branch.
Use one only where closure authority covers that issue and its required review
is satisfied and recorded. Give each closed issue its own closing line, because
GitHub links only the first issue of a list, and use a non-closing reference for
every other issue the pull request concerns.

Bring a branch up to date by the repository's method and re-run the verification
that update invalidates. Before changing the head of a pull request set to land
automatically, or when a failure invalidates its readiness, disable that
automation. Correct the branch, repeat the affected verification and independent
reviews, and enable it again only when the new head is ready to land.

Monitor required checks and the landing through completion. Read back that the
target holds exactly the verified head, with the tree, parents, and subject the
repository's merge method produces, and that the host records the pull request
as merged. If the target holds the change but the host does not record the pull
request as merged, do not push to its branch: on GitHub that closes it unmerged
for good. Follow the repository's recovery procedure, or report the state when
none is recorded. Confirm the head-branch disposition the repository expects.
Remove local branches, worktrees, and build caches only with cleanup authority.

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
