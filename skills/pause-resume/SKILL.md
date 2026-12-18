---
name: pause-resume
description: Pause authorized work so it can be continued later, or resume it. Use when the user stops for now, hands the work off, or asks to pick it back up - writes one current local handoff, accounts for owned processes, and reconciles state on return.
---

# Pause And Resume

An execution pause and its resume instructions are local session state, separate
from the product progress record. Keep them only in a local handoff in the
repository's ignored scratch location, which its guide names. Never publish a pause notice or paused-work status to
issues, comments, labels, or other tracker records, and do not change issue state
to represent an execution pause.

On pause, stop or account for owned workers and processes through
`pisct:process`, and review owned caches under
[working material and caches](../coordination/references/working-material.md). Keep one current handoff at a stable entry point, replacing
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
