---
name: tracking
description: Keep a repository's issue tracker as its progress record during authorized work. Use when creating or revising the repository's own issues, relationships, labels, closure, or record of accepted review, or when reconstructing progress from them. Filing an issue in another project's tracker follows that repository's own workflow.
---

# Tracking

Keep the repository's issue tracker current during authorized work: its issues,
labels, state, relationships, and record of accepted review. Use the focused
PISCT skills for engineering and review, `pisct:pull-requests` for landing a
change, and `pisct:pause-resume` for handoffs.

Read the repository's guide for its tracker and its label names and dimensions.
When an action depends on a convention the guide does not record, establish it
from the user's direction and the repository's observable practice, such as
existing labels and closed issues.

## Issues As The Progress Record

Where the repository tracks work in an issue tracker, its issues, labels, state,
and native relationships are the progress record for completed and actionable
future work. The coordinator owns issue and label updates within the user's
authority. Do not build a parallel progress record in local files or
comments.

An issue states the outcome, acceptance criteria, ownership boundaries, and
relevant sources. Use the sections of the
[issue template](references/issue-template.md). Write issue text under
[public text](../coordination/references/public-text.md). State engineering
decisions and requirements directly in issue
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

## Review Records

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
