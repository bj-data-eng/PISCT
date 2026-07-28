# P04/I03/S01/C01/T04 Tiering Parity And Diagnostics

## 01. Objective

Make conformance coverage fast enough for ordinary gates, complete enough for
release review, and precise enough to diagnose one failed scenario.

## 02. Work

- Keep the integration entry point small and test helpers private.
- Register exact fast, comprehensive, and stress test functions.
- Measure startup, duration, calls, bytes, and process count before setting
  budgets.
- Report scenario, step, request, response, stderr, captured values, last
  protocol message, seed where used, and exact rerun command.
- Compare existing Rust and Node coverage with the harness and remove duplicate
  clients only after explicit parity.
- Assert finalized annotations and stable structured error fields, including
  code, retryability, and applicable path or generation details, without binding
  tests to incidental prose.
- Document commands, expected cost, retention option, and platform-specific
  repository-task behavior.
- Record uncovered public variants directly in typed Rust tests; do not create
  a scenario language merely to satisfy a coverage counter.

## 03. Acceptance

1. Fast conformance runs under the ordinary all-targets gate.
2. Comprehensive and stress tests have stable exact ignored commands.
3. Every registered operation has discovery, help, schema, annotation, success
   where applicable, rejection, and stable structured-error evidence.
4. Existing tests remain for every behavior without demonstrated parity.
5. One failed scenario can be reproduced without reading harness source.
6. The harness introduces no new production surface or dependency.

## 04. Evidence

Run all three tiers, deliberate failure snapshots, cleanup checks, coverage
comparison, platform branches, full Rust and Node gates, and documentation
validation.
