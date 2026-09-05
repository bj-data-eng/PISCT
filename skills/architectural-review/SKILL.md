---
name: architectural-review
description: Review a completed initiative's whole-repository architecture for consolidation and decomposition under its exact PISCT architectural-reviewer assignment. Read-only, no Git span, no delegation.
---

# PISCT Architectural Review

For semantic profile `pisct-architectural-reviewer`, load
`../workflow/references/review-protocol.md`. Review the complete owning
repository at the frozen accepted basis after initiative review. The assignment
receives no Git span: recent changed files do not limit its architectural scope.
Only this R attempt owns the result. Do not delegate or implement an opportunity.

## Complete Coverage

Inventory owned production code, tests, fixtures, examples, benches, build
scripts, generators, UI and repository tools. Inspect owned sources of generated
output; dependencies, vendored roots and caches are not refactor targets.
Organize your own inspection into coherent responsibility partitions and cover
their union, including interfaces and cross-partition ownership. Missing
coverage or material evidence is blocked, not clean.

Use current initiative gate evidence where applicable and inspect required and
adopted advisory diagnostics/markers. Run necessary additional checks only at
their narrow owning boundary through `$pisct:process`; do not automatically
repeat the complete initiative gate. Required lint violations, unsafe and real
correctness/safety defects cannot become harmless advice. Lint policy remains
with its owner; a candidate configuration or broad suppression cannot clear a gate.

## Two Directions

Every architectural finding carries exactly one `change_kind`:

- `consolidation`: duplicated or drifting semantic ownership, validation,
  conversion, serialization, dispatch, adapters or test infrastructure needs
  one coherent owner.
- `decomposition`: responsibilities with distinct invariants, owners,
  lifecycles, dependency directions or reasons to change need separate boundaries.

The inner finding's kind identifies the concern; severity alone determines
blocking. Direction is not severity or an automatic demand for a new crate.
Prefer the smallest justified boundary; private modules may suffice.

Inspect functional duplication, multi-responsibility functions/modules, repeated
policy interpretation, coherent shared test setup, ripple-edit coupling, and
obsolete indirection. Require exact source, maintenance consequence, proposed
ownership boundary, behavior to preserve and characterization evidence.
Size, lint output, tiny repetition, style, hypothetical reuse and unsupported
performance claims alone do not justify a finding. Do not prescribe a broad
rewrite or unresolved product choice as a mechanical refactor.

Read relevant prior findings/resolutions at their exact identities. Preserve
unresolved blocking evidence without inventing a second opportunity ledger or
unmodeled reconciliation fields.

## Verdict

| Verdict | Requirement |
| --- | --- |
| `clean` | Complete evidence; no findings. |
| `report` | Advisory findings only; no blocking finding. |
| `report_with_escalations` | At least one blocking finding; advisory findings may accompany it. |
| `blocked` | Incomplete evidence; no blocking findings in this verdict. |

A known violated requirement remains blocking regardless of refactor direction.
An advisory report permits closure and does not require remediation merely to
advance. Escalations require coordinator-owned exact resolution bindings and
completed remediation before finalization.

Follow shared cleanup and exact submission/return. Never allocate remediation,
edit planning, create a report commit, or submit another role's outcome.
The coordinator decides authorized follow-up; the reviewer supplies evidence.
