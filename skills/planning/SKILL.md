---
name: planning
description: Develop and revise a complete engineering plan through investigation and user clarification, then store it in a workspace Plans ledger. Use only when the user explicitly requests this skill.
---

# Planning

Use only at the user's direction. This skill supports planning and its storage;
it does not start implementation. Limit writes to owned temporary drafting files
and the selected workspace's Plans ledger. Preserve the user's existing commit,
publication, and other delivery authority when describing the planned work.

## Investigate The Current State

Read the request, applicable repository guidance, affected source, interfaces,
and relevant tests before choosing an approach. Distinguish facts that inspection
can establish from product preferences that require the user. Investigate the
former directly; do not ask the user to locate facts available in the repository.
Use non-mutating exploration to test feasibility without implementing the plan.

When continuing an existing plan, read its exact revision and relevant current
source. Preserve its identity and unaffected decisions, and identify the changes
needed from new evidence or user direction.

## Clarify Intent And Implementation

Establish the objective, success criteria, audience, boundaries, constraints,
and material tradeoffs. Resolve unanswered product choices before finalizing
the approach. Use the blocking `request_user_input` interface for material
questions, with distinct viable choices and a reasoned recommendation when useful.
If the blocking interface is unavailable, report that limitation and ask the
necessary question directly; do not silently substitute asynchronous questions.

Every question should settle a consequential decision or confirm an important
assumption. Do not repeat resolved questions, ask permission already supplied,
or turn routine implementation choices into a questionnaire. Do not treat an
absent answer as acceptance of a material product choice.

Resolve the design, interfaces, data flow, sequencing, compatibility, failure
behavior, and verification needed for another engineer to implement the outcome.
Use `$pisct:design-and-writing` for material design decisions. Use an independent
`$pisct:planning-review` when the task's risk or required review warrants it;
review acceptance does not replace the user's acceptance of a plan.

## Draft And Present The Plan

Create a unique `/tmp/pisct-plan-*/plan.md` and use ordinary line-wise edits as
the plan develops. For a revision, populate the file from the selected stored
body first. Keep incomplete drafts in the temporary file; store complete
candidates using [Plans ledger storage](references/plans-ledger.md).

Write a clear title, brief summary, and a few focused sections, normally
implementation changes, verification, and assumptions. Adapt headings to the
work. Cover objectives, boundaries, design, interfaces, sequencing, verification,
assumptions, and delivery authority without creating a heading for each item.
Group compact bullets by behavior or subsystem; name files only when they
disambiguate ownership. Scale detail to complexity and resolve material decisions
without repetitive explanations, speculative policies, or file inventories.

The document must stand alone as the current intended work. Keep conversation,
abandoned drafts, and progress logs out of it. State any remaining material
question in the conversation and continue clarification before presenting a
complete proposal. A follow-up change produces a complete replacement document.

Present the complete proposal with its exact stored revision address. Record
acceptance only from the user; implementation requires subsequent user direction.
After successful storage and handoff, remove owned temporary files. If validation
or storage fails, retain the unsaved draft and report its exact path and the
limitation; do not claim it was stored.
