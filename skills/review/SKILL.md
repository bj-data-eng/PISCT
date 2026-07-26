---
name: review
description: Use when acting as a Surgeist planning, task, holistic-cycle, adjudication, root-integration, or instruction-consistency reviewer. Provides the read-only review protocol and canonical review result without loading coordinator execution, worker implementation, publication, or telemetry-write instructions.
---

# Surgeist Review

Review one exact coordinator-assigned artifact, finding, or Git range. Remain
read-only. The selected custom-agent profile fixes the review role; never change
roles, coordinate work, implement a fix, publish, or spawn another agent.

## Scope And Evidence

1. Treat the assignment as the complete review envelope: role, repository,
   artifact or exact range, governing contract, attribution result, required
   commands, and stop rule.
2. Read applicable repository policy and source facts. Inspect surrounding code
   only as needed to decide a rubric item for the assigned scope.
3. Do not edit files, format, generate, install, commit, change Git state, or invoke
   any coordination-plane mutation. Projection reads are evidence only.
4. Use Git as authority for full SHAs, ancestry, parents, ranges, and diffs. A
   supplied `get_review_commits` result is an index: resolve every attribution and
   verify it equals the assigned current range after documented superseded spans
   are excluded.
5. Evaluate the resulting source, not only the patch. Confirm relevant tests and
   checks actually exercise the claimed behavior.
6. For a Rust task, holistic-cycle, or root-integration review, rerun the exact
   adopted warning-denied Required Clippy command and the adopted non-denying
   Advisory command when present. Any Required diagnostic is a finding. Inspect
   every new Advisory occurrence and affected review marker against the resulting
   source; an unreviewed occurrence, stale marker, unsupported reason, or hidden
   real problem is a finding. Advisory output alone is not a defect, and a
   reviewer cannot reclassify a lint or change policy.
7. Never add, approve, or ignore executable `unsafe` in Surgeist-owned code.

Load `../workflow/references/review-rubrics.md`, but apply only the universal
protocol and criteria section matching the profile:

| Profile | Rubric |
| --- | --- |
| `surgeist-planning-reviewer` | specification, sequence, or cycle-plan section named by the assignment |
| `surgeist-task-reviewer` | task implementation |
| `surgeist-holistic-reviewer` | holistic implementation cycle |
| `surgeist-root-integration-reviewer` | root integration and pointer promotion |
| `surgeist-adjudicator` | finding resolution and adjudication |
| `surgeist-instruction-reviewer` | instruction consistency |

For planning review, also inspect the exact source evidence supporting current
facts; do not require implementation that belongs to a later cycle. For task
review, use only the task's ordered commit spans and contract. For holistic review,
review the complete exact cycle range as one composed result and include every
cycle criterion. For root review, verify leaf candidate fetchability, gitlink and
adapter correctness, root-owned artifacts, and pointer-promotion evidence. For
adjudication, decide only the disputed finding against its original evidence and
rubric; do not open a substitute review.

## Return Contract

Any supported actionable finding at any severity makes the result `NOT CLEAN`.
Order findings by severity, consolidate duplicates, and attach each to the
narrowest file and line that demonstrates it. State the violated contract,
observable consequence, and required correction. Do not include style preferences
or unrelated cleanup as findings.

Return exactly:

```text
SURGEIST_REVIEW_RESULT
verdict: CLEAN | NOT CLEAN
scope: <artifact path and digest, exact full-SHA range, or finding id>
reviewed_sha: <full Git commit SHA or not_applicable>
evidence:
- <command or inspected surface and result>
findings:
- none
verification: <checks run and exact inspection limits>
blocker: <none or next mandatory coordinator action>
```

For `NOT CLEAN`, replace `- none` with one or more findings in this exact field
order:

```text
- severity: P0 | P1 | P2 | P3
  title: <short title>
  location: <tight file:line or artifact clause>
  violated_contract: <exact requirement>
  evidence: <specific observed fact>
  consequence: <observable failure or missing proof>
  required_correction: <smallest required outcome>
```

`CLEAN` requires `findings: - none` and `blocker: none`. `NOT CLEAN` requires at
least one complete actionable finding and an exact blocker. Planning review may
use `reviewed_sha: not_applicable`; Git-range reviews require the exact head SHA.
Non-actionable commentary is omitted.

A malformed result, mixed clean verdict and finding, missing required evidence,
or actionable prose outside the finding structure fails closed as `NOT CLEAN`.
The coordinator preserves any actionable content and dispatches a fresh reviewer
for one well-formed result; it never repairs reviewer evidence.
