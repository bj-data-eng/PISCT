---
name: architectural-review
description: Independently review a complete owning repository for justified consolidation and decomposition opportunities at a caller-supplied source basis. Read-only and suitable for ordinary briefs without a change span or project hierarchy.
---

# Architectural Review

Load [the neutral review protocol](../coordination/references/review-protocol.md)
directly. Review the complete owning repository identified by the caller at the
supplied source basis. Recent changed files or a Git span do not limit its
whole-repository architectural scope. Do not delegate the judgment or implement
an opportunity.

## Complete Coverage

Inventory owned production code, tests, fixtures, examples, benches, build
scripts, generators, UI, and repository tools within scope. Inspect owned sources
of generated output; dependencies, vendored roots, and caches are not refactor
targets. Organize inspection into coherent responsibility partitions and cover
their union, including interfaces and cross-partition ownership. Missing material
coverage is an evidence limitation, not a clean result.

Use bounded read-only helpers when needed to cover a large scope. Give each an
exact source basis, responsibility partition, questions, and evidence-return
boundary. Helpers inspect evidence only: no implementation, planning-state
mutation or delegated verdict authority.
The assigned reviewer owns coverage accounting across all partitions and their
interfaces, verifies critical source evidence itself, reconciles disagreements,
deduplicates findings, and issues the sole verdict. Helper summaries and file
inventories do not establish coverage; materially incomplete inspection cannot
produce `clean`. Close helper-owned processes before returning.

Reuse current broad-gate evidence when it matches the reviewed basis. Inspect
required and adopted advisory diagnostics and review markers. Run necessary
additional checks only at their narrow owning boundary through `$pisct:process`;
do not automatically repeat the complete gate. Required lint violations, unsafe,
and real correctness or safety defects cannot become harmless advice. Lint policy
remains with its owner; a candidate configuration or broad suppression cannot
clear a finding.

## Two Directions

Every architectural finding carries exactly one `change_kind`:

- `consolidation`: duplicated or drifting semantic ownership, validation,
  conversion, serialization, dispatch, adapters, or test infrastructure needs
  one coherent owner.
- `decomposition`: responsibilities with distinct invariants, owners, lifecycles,
  dependency directions, or reasons to change need separate boundaries.

The finding's concern and `change_kind` are distinct from severity. Direction is
not severity and never automatically demands a new crate or package. Prefer the
smallest justified boundary; private modules may suffice.

Assess physical module boundaries independently of runtime phases and crate
ownership; distinct invariants or reasons to change can justify advisory
separation without an existing defect. Before recommending or dismissing a
candidate, examine helper dependencies, privacy, public paths, and extraction
costs. Unfinished boundary analysis is a stated limitation, not evidence against
decomposition.

Inspect functional duplication, multi-responsibility functions and modules,
repeated policy interpretation, coherent shared test setup, ripple-edit coupling,
and obsolete indirection. Look for unused configuration or extension points,
single-caller layers, wrappers that only delegate, and functionality already
provided by the standard library, platform, or an existing repository owner.
These are candidates, not findings by themselves: inspect actual callers,
including dynamic references, and the invariants, lifecycle, compatibility, and
test seams a boundary protects. Verify semantic equivalence before recommending
a replacement; name its concrete API or owner.

Each finding must include the shared protocol's evidence plus the maintenance
consequence, proposed ownership boundary, behavior to preserve, and needed
characterization evidence. Within each severity, rank opportunities by expected
maintenance benefit and correction cost. Size, lint output, tiny repetition,
style, hypothetical reuse, and unsupported performance claims alone do not
justify a finding; removed lines or dependencies are not the success criterion.
Do not prescribe a broad rewrite or unresolved product choice as a mechanical
refactor.

Read relevant prior findings and resolutions at their exact identities when the
caller supplies them. Preserve unresolved blocking evidence without inventing a
second opportunity ledger or reconciliation mechanism.

## Verdict

| Verdict | Requirement |
| --- | --- |
| `clean` | Complete evidence; no findings. |
| `report` | Advisory findings only; no blocking finding. |
| `report_with_escalations` | At least one blocking finding; advisory findings may accompany it. |
| `blocked` | Incomplete evidence; no blocking findings in this verdict. |

A known violated requirement remains blocking regardless of refactor direction.
An advisory report permits approval and does not require remediation merely to
advance. Escalations require the owning caller to select and authorize exact
follow-up; the review does not allocate or implement work.

Never edit planning, source, reports, or Git state, and do not create a report
commit. Return the self-contained report required by the shared protocol using
the verdict vocabulary above.
