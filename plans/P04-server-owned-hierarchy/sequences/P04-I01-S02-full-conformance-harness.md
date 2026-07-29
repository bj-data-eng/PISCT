# P04/I01/S02 Full Conformance Harness

## 01. Objective

Complete the deterministic MCP conformance system from strict scenario
foundations through exhaustive lifecycle, recovery, concurrency, performance,
UI, and usability evidence.

## 02. Source

This sequence implements `P04/V01` sections 07 through 10 and `P04/I01/V01`
sections 06 through 11. `MCP-CONFORMANCE-HARNESS-PLAN.md` is external
implementation input; the P04 revisions named above own the adapted
requirements and finalized API vocabulary.

## 03. Ordered Cycles

1. `P04/I01/S02/C01` builds strict declarative foundations, captures,
   assertions, and mechanical coverage catalogs.
2. `P04/I01/S02/C02` adds the independent lifecycle oracle and the complete
   lifecycle, replanning, document, Git, verification, administration, and read
   matrices.
3. `P04/I01/S02/C03` proves workspace/revision/replay isolation, typed private
   interruption coverage, crash recovery, and two/three/seventeen-process
   behavior.
4. `P04/I01/S02/C04` consolidates tiers and parity, completes diagnostics and
   performance evidence, and closes UI and real-agent usability.

## 04. Dependencies

```text
P04/I01/S01/C01/T05
  -> P04/I01/S02/C01/T01
  -> P04/I01/S02/C01/T02
  -> P04/I01/S02/C01/T03
  -> P04/I01/S02/C02/T01
  -> P04/I01/S02/C02/T02
  -> P04/I01/S02/C02/T03
  -> P04/I01/S02/C03/T01
  -> P04/I01/S02/C03/T02
  -> P04/I01/S02/C03/T03
  -> P04/I01/S02/C04/T01
  -> P04/I01/S02/C04/T02
```

S02 begins only after the complete S01 cycle receives clean holistic review.
Within S02, each task implementation and immediate task review must be accepted
before its dependent. Each cycle receives clean holistic review before the next
cycle begins.

## 05. Existing Evidence

The existing imperative Rust harness already proves the production stdio
boundary, basic raw protocol, isolated runtime and Git fixtures, canonical
immediate-review flow, selected replanning and Git behavior, summary/JSON
sampling, three-process recovery, and one seventeen-process case. Preserve and
reuse that evidence.

The missing work is mechanical completeness: strict scenario data, generic
capture and assertion machinery, independent oracle and generated sequences,
operation and interruption catalogs, broad negative and state matrices,
complete public recovery workflows, shared-database workspace isolation,
concurrency variants, parity, UI interaction, and realistic agent use.

## 06. Exit

Every directive and initiative matrix item is linked mechanically to passing
fast, comprehensive, or stress evidence; no declared tool, transition, error,
mutation procedure, interruption point, public recovery workflow, or critical
invariant remains uncovered.
