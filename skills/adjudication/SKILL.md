---
name: adjudication
description: Decide one PISCT adjudication assignment's disputed review finding read-only from its original frozen evidence and criterion.
---

# PISCT Finding Adjudication

For semantic profile `pisct-adjudicator`, load
`../workflow/references/review-protocol.md` and follow it for the supplied
disputed-finding path. The frozen original finding, evidence, and criterion are
the complete scope; do not reopen the review or gather unrelated findings.

Decide only whether the original finding remains actionable under the same
scope, evidence, and criterion:

- **`uphold`:** the evidence still proves the violated contract and in-scope
  remediation.
- **`dismiss`:** the evidence does not establish the criterion, lies outside the
  reviewed scope, or identifies no actionable remediation.
- If material original evidence or the exact criterion is unavailable, stale,
  or contradictory, return the attempt as blocked. Do not submit an invented
  third adjudication verdict.

Adjudication cannot edit the finding or its severity. Never dismiss a valid
blocking finding merely to advance the workflow. The disposition never
substitutes for re-review after a correction.
