# P02/I01/S01 Coordination Plane Replacement

## 01. Purpose

This sequence replaces the P01 coordination model in one integrated
implementation cycle. The domain, database, MCP surface, Git adapter, renderer,
dashboard, and plugin guidance change together because retaining an intermediate
mixed authority would recreate the split-brain system P02 removes.

## 02. Bound Revision

The sequence implements `P02/V01` clauses 02 through 14 and `P02/I01/V01`
clauses 02 through 16, represented during bootstrap by
`P02-coordination-plane-directive.md` and
`initiatives/P02-I01-path-driven-coordination-plane.md`. This document is the
bootstrap representation of `P02/I01/S01/V01`.

After self-hosting import, the plane allocates and binds the canonical immutable
revision path and regenerated manifest.

## 03. Ordered Work

### 03.01. C01 Coordination Plane Replacement

`P02/I01/S01/C01` is the sequence's only bounded cycle. It implements the
complete replacement against cycle base
`3703a83b90e393a14a5853261ea69aea3dbb5efc`, in repository
`/Users/codex/Development/surgeist-agent`, and the exact source revisions named
in section 02. Its task order, acceptance, evidence, and review gate are owned
by `cycles/P02-I01-S01-C01-coordination-plane-replacement.md` and its task
documents.

## 04. Dependencies

```text
T01 -> T02 -> T03 -> T05
         |
         +----> T04

T04 + T05 -> T06 -> T07
```

T04 may begin after the published document and assignment model from T02 is
stable. T03 remains a pure renderer. T05 owns all generated-tree application
and durable Git reconciliation after T03 establishes candidate-tree output.
All other work is serialized at shared model and public-surface boundaries.

## 05. Commit Boundaries

Each task produces one or more logically complete commits with validated
Surgeist messages. No commit may expose a half-replaced public MCP surface or a
database schema that production startup can select without its matching model.

Temporary implementation branches and worktrees are not planning state.
Integration preserves unrelated user work and never rewrites published history.

## 06. Review Boundaries

Each task receives focused review against its task document when its result can
be inspected independently. The cycle receives one holistic review over the
complete replacement range.

Planning review targets this project directive, initiative specification,
sequence, cycle, and task set as one bootstrap snapshot. Any planning finding
is resolved before production implementation is accepted.

## 07. Verification Order

Run focused RED and GREEN evidence within each task. Final verification is
selected exclusively from the validated `.surgeist/checks.json` blob in the
accepted Git tree. Required checks run in stable check-ID order and every result
records the policy blob identity and canonical digest. No handwritten command
list in a planning document adds, removes, or overrides a final gate.

## 08. Completion

The sequence completes only when the new plane opens a fresh P02 database,
imports the reviewed bootstrap packet, regenerates byte-identical P02 planning
files, executes worker and reviewer prompts from path-only requests, derives a
real Git span without authored SHAs, and passes the complete cycle review.
