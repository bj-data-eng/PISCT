# P03/I03/S01 Black Box Contract Verification

## 01. Purpose

Build the smallest complete Rust harness that proves the production MCP
contract without duplicating the production state machine.

## 02. Ordered Work

1. `T01` builds the raw stdio driver, process lifecycle, Git fixture, metadata
   factory, and exact contract baseline.
2. `T02` adds critical authoring, lifecycle, task-review, dependency, correction,
   and replanning scenarios.
3. `T03` adds bounded observability, topology, administration, shared-runtime,
   and lost-response recovery scenarios.
4. `T04` establishes tiers, parity, diagnostics, documentation, and retained
   test consolidation decisions.

## 03. Dependencies

```text
T01 -> T02
T01 -> T03
T02 + T03 -> T04
```

## 04. Review Boundary

Each task receives immediate review. The holistic cycle review verifies that
the harness is independent, deterministic, bounded, and capable of failing on
the known lifecycle regressions.

## 05. Completion

The sequence completes only when the fast suite is suitable for every ordinary
gate and the comprehensive and stress suites have exact bounded invocation
contracts.
