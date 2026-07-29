# P03/I03/S01/C01 Lean Conformance Harness

## 01. Outcome

Deliver a production-boundary MCP conformance suite whose maintenance cost is
proportional to the public contract it protects.

## 02. Scope

The cycle owns a test-only raw MCP client, process and repository fixtures,
typed Rust cases, expected inventory, critical workflow assertions,
lost-response and shared-runtime cases, test tiers, diagnostics, and
documentation.

## 03. Tasks

1. `P03/I03/S01/C01/T01` builds the driver and fixtures.
2. `P03/I03/S01/C01/T02` proves lifecycle and replanning.
3. `P03/I03/S01/C01/T03` proves topology and recovery.
4. `P03/I03/S01/C01/T04` consolidates tiers and evidence.

## 04. Integration Invariants

1. Black-box cases use raw JSON-RPC and public MCP reads only.
2. Fixture Git operations are bounded argument arrays, never shell strings.
3. Each scenario owns its database, repositories, processes, and cleanup.
4. Dynamic identities are captured and compared, never guessed.
5. Existing tests remain until replacement parity is explicit.
6. Harness structure does not force production-only test architecture.

## 05. Evidence

Use deliberate bad inventory, malformed protocol, known lifecycle regressions,
stale envelopes, selective replanning, multi-project topology, derived Git
spans, lost responses, leader replacement, and leak detection.

## 06. Final Gate

Fast, comprehensive, and stress conformance commands, required Rust checks,
Node tests retained for unmatched behavior, Git diff checks, and the absolute
unsafe scan must be clean before holistic review.
