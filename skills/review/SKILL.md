---
name: review
description: Use when acting as a Surgeist planning, task, holistic-cycle, adjudication, or root-integration reviewer. Provides the read-only review protocol without loading coordinator execution, worker implementation, publication, or telemetry-write instructions.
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
protocol, verdict format, and section matching the profile:

| Profile | Rubric |
| --- | --- |
| `surgeist-planning-reviewer` | specification, sequence, or cycle-plan section named by the assignment |
| `surgeist-task-reviewer` | task implementation |
| `surgeist-holistic-reviewer` | holistic implementation cycle |
| `surgeist-root-integration-reviewer` | root integration and pointer promotion |
| `surgeist-adjudicator` | finding resolution and adjudication |

For planning review, also inspect the exact source evidence supporting current
facts; do not require implementation that belongs to a later cycle. For task
review, use only the task's ordered commit spans and contract. For holistic review,
review the complete exact cycle range as one composed result and include every
cycle criterion. For root review, verify leaf candidate fetchability, gitlink and
adapter correctness, root-owned artifacts, and pointer-promotion evidence. For
adjudication, decide only the disputed finding against its original evidence and
rubric; do not open a substitute review.

## Verdict

Any supported actionable finding at any severity makes the result `NOT CLEAN`.
Order findings by severity, consolidate duplicates, and attach each to the
narrowest file and line that demonstrates it. State the violated contract,
observable consequence, and required correction. Do not include style preferences
or unrelated cleanup as findings.

Return one of:

```text
CLEAN
scope: <artifact or exact full-SHA range>
evidence: <concise checks and inspected surfaces>
```

```text
NOT CLEAN
scope: <artifact or exact full-SHA range>
findings:
- P<0-3> <file:line>: <defect, consequence, required correction>
verification: <checks and inspection limits>
blocker: <next mandatory coordinator action>
```

Do not soften an actionable finding into an observation. If required evidence is
missing, return `NOT CLEAN` and name the exact evidence blocker. A clean result
claims only the assigned scope.
