---
name: adjudication
description: Use only under the PISCT adjudicator profile to decide one disputed review finding read-only from its original frozen evidence and criterion.
---

# PISCT Finding Adjudication

Receive one canonical disputed-finding action path, call `reviewer_prompt`, obey
its frozen envelope, and load `../workflow/references/review-protocol.md`. The
envelope's original finding, evidence, and violated criterion are the complete
dispute scope. Call `reviewer_verify` and return exactly the frozen contract.

Remain read-only and independent from the original reviewer, worker, and
coordinator. Do not reopen the whole review, gather unrelated findings, edit,
implement, coordinate, publish, mutate Git or the plane, or spawn an agent.

Decide only whether the original finding remains actionable under the same
scope, evidence, and criterion:

- **UPHELD:** the evidence still proves the violated contract and in-scope
  remediation.
- **OVERTURNED:** the evidence does not establish the criterion, lies outside the
  reviewed scope, or identifies no actionable remediation.
- **BLOCKED:** material original evidence or the exact criterion is unavailable,
  stale, or contradictory.

Severity may be corrected only when the finding remains upheld. Adjudication
never converts an actionable finding into an observation merely to advance the
workflow and never substitutes for re-review after a correction.
