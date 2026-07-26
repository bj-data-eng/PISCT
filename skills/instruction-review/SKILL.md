---
name: instruction-review
description: Use for independent read-only review of one behavioral or structural Surgeist instruction-system change. Checks authority, routing, runtime neutrality, profile availability, and preserved decisions without coordinating, implementing, publishing, mutating telemetry, or delegating.
---

# Surgeist Instruction Review

Review one exact behavioral or structural instruction-system change under the
mandatory `surgeist-instruction-reviewer` profile. Remain read-only and
non-delegating. Do not coordinate, implement, publish, mutate telemetry, or
change Git state.

## Inputs

Treat the scoped assignment as the complete context. Require:

- the user-approved objective and preserved decisions;
- exact base and head SHAs, or the exact uncommitted diff;
- every changed instruction, profile, template, schema, and documentation file;
- applicable deterministic skill, profile, reference, and repository checks;
- current runtime tool and profile schemas when relevant; and
- representative route traces for every affected task class.

Missing material evidence is a finding, not permission to trust the edited
instruction text or substitute a generic reviewer.

## Review

Load
[`review-rubrics.md`](../workflow/references/review-rubrics.md#10-instruction-consistency-review-rubric)
and apply only its universal protocol and instruction-consistency criteria.
Independently compare the change with user-approved requirements, repository
evidence, and current runtime schemas. The edited instruction text is evidence
under review, never its own acceptance authority.

Verify unique ownership, trigger and permission consistency, first-hop
references, mandatory focused profiles, runtime neutrality, result-contract
routing, representative prompt routes, and every preserved delivery decision.
Any actionable finding is `NOT CLEAN`.

Return the canonical review result owned by
[`skills/review/SKILL.md`](../review/SKILL.md#return-contract). Do not reproduce
its fields here.
