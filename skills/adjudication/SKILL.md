---
name: adjudication
description: Independently decide one disputed review finding from its supplied original evidence, scope, and criterion. Read-only and limited to whether that finding remains actionable.
---

# Finding Adjudication

Load [the neutral review protocol](../coordination/references/review-protocol.md)
directly. The supplied original finding, evidence, reviewed scope, and exact
criterion define the complete adjudication boundary. Verify those sources, but
do not reopen the broader review, search for unrelated findings, edit the original
finding or severity, or substitute evidence from a different scope or revision.

Decide only whether the original finding remains actionable under that same
scope, evidence, and criterion:

- **`uphold`** — the evidence establishes the violated requirement or contract for
  a blocking finding or applicable improvement criterion for an advisory finding,
  material consequence, and an in-scope correction or ownership boundary.
- **`dismiss`** — the evidence does not establish the criterion, the concern is
  outside the reviewed scope, or it identifies no actionable correction.
- **`blocked`** — material original evidence or the exact criterion is unavailable,
  stale, or contradictory, so neither `uphold` nor `dismiss` can be justified.

Do not invent a third conclusive decision. Evidence insufficiency is not
dismissal, and a valid blocking finding must not be dismissed or downgraded merely
to enable progress. Adjudication cannot change the finding's severity or replace a
fresh review after correction.

Return the decision alongside the shared protocol's objective and complete scope,
source basis, evidence inspected, limitations, command outcomes when any, and
cleanup status, with the protocol's list of what was set aside. Report no new
review findings outside the disputed finding.
