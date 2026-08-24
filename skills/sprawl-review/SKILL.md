---
name: sprawl-review
description: Use for the initiative-closure whole-repository review that finds evidence-backed mechanical refactor opportunities after the final cycle is published. The parent reviewer may delegate bounded read-only evidence partitions, reconciles one verdict, and never implements, coordinates, publishes, or writes the plane.
---

# PISCT Sprawl Review

Review one completed initiative's entire owning repository after the initiative
review is accepted and the plane selects its sprawl-review action. The review
never derives scope from a Git span: the complete owning repository at the
frozen accepted basis is its scope. This is mechanical opportunity review, not
correctness review or permission to implement.

## Roles

- `pisct-sprawl-reviewer` is the parent and sole verdict owner.
- `pisct-sprawl-sub-reviewer` is a read-only evidence gatherer for one bounded
  parent-defined partition.
- The parent is the only delegation exception in the PISCT role system and may
  spawn only fresh sprawl sub-reviewers. Leaves never delegate.

Both roles remain behaviorally read-only despite command-capable sandboxes. They
do not edit source or reports, create commits, mutate Git or the plane, publish,
or implement an opportunity.

## Start

1. Receive only the canonical initiative action path.
2. Call `reviewer_prompt` with that path and obey its frozen snapshot, accepted
   initiative Git evidence, repository basis, checks, constraints, and return
   contract.
3. Read repository policy, the complete owning repository, and the accepted final
   source. Apply these settled lint meanings directly: Required diagnostics are
   invariant violations; Advisory diagnostics require inspection and either a
   correction or one narrowly reasoned `#[expect]` review marker; Disabled lints
   do not run in their named scope; Pending classification blocks adoption.
4. Call `reviewer_verify` with the exact path, generation, and context digest for
   bounded evidence.

## Complete Coverage

Inventory every tracked PISCT-owned behavior-bearing surface: production
code, tests, fixtures, examples, benches, build scripts, generators, local UI,
and repository tools. Generated output, dependencies, vendored roots, and build
caches are not refactor targets; inspect their owned source instead.

The parent chooses the smallest coherent partitions. Each partition names primary
files or responsibilities, allowed surrounding context, exact structural
questions, exclusions, and required evidence. Their union covers the complete
inventory. Overlap is allowed only for an explicit boundary or duplicate check.

Dispatch leaves in bounded waves only when they materially improve coverage.
Every leaf receives a fresh context containing only the canonical path and
parent-defined partition. The leaf calls `reviewer_prompt`, restricts inspection
to that partition, runs only read-only commands, calls `reviewer_verify`, and
returns the envelope contract. The parent verifies evidence in source,
reconciles duplicates and contradictions, and fills every coverage gap itself or
with another fresh leaf.

## Evidence

Run the accepted warning-denied Required Clippy check. Any diagnostic is a
correctness escalation. Run the adopted non-denying Advisory check when present
and inspect every diagnostic and affected review marker. A review marker is one
narrowly scoped Rust `#[expect(clippy::lint_name, reason = "...")]`; `allow` is
not a policy substitute. Lint output, physical size, or a marker alone is never
an opportunity.

An unsafe construct, failed Required check, stale or unsupported marker, source
suppression used as policy, or correctness, safety, persistence, concurrency,
security, or public-contract defect is an escalation. Incomplete inventory or
required evidence is blocked.

Inspect these mechanical categories:

1. functional duplication that can drift;
2. multi-responsibility function boundaries;
3. independently changing module responsibilities;
4. repeated validation, conversion, error, transition, query, serialization, or
   dispatch plumbing;
5. repeated test setup, fixtures, or assertions with one coherent helper
   boundary;
6. coupling hotspots evidenced by ripple edits or cross-module knowledge; and
7. obsolete indirection, scaffolding, or unsupported structure.

Retain an opportunity only when exact current source proves a
behavior-preserving boundary and maintenance risk. Exclude style, line count,
tiny repetition, hypothetical reuse, broad rewrites, generated repetition,
unsupported performance claims, and unresolved product choices.

For each opportunity record category, impact, confidence, exact locations,
evidence, maintenance risk, mechanical boundary, behavior to preserve,
characterization evidence, estimated scope, and potential grouping. Reconcile
every opportunity from the frozen prior evidence as `resolved`, `carried`,
`changed`, or `superseded`, with current source proof.

## Verdict

- `CLEAN`: complete coverage; no opportunity, escalation, limitation, or prior
  evidence requiring reconciliation.
- `REPORT`: complete coverage; opportunities, reconciled prior evidence, or an
  explicitly non-material limitation must be retained.
- `REPORT_WITH_ESCALATIONS`: complete coverage and at least one correctness
  escalation.
- `BLOCKED`: coverage or required evidence is incomplete.

Return exactly the frozen prompt's parent or leaf contract. The parent sorts
opportunities by impact, category order, and source location and produces one
reconciled result. The coordinator submits it to the plane. `REPORT` is durable
plane evidence and creates no reviewer-authored planning file or report commit.
`REPORT_WITH_ESCALATIONS` requires a corrective planned cycle; `BLOCKED`
requires restored reviewability. Opportunities confer no implementation
authority. Every reported opportunity requires explicit remediation planning or
an evidence-backed retained decision before project finalization.
