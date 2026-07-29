# P04/I01/S01/C01/T05 Public Create Conformance

## 01. Outcome

Prove the complete server-owned creation cutover through the production stdio
MCP boundary before the general harness is expanded.

## 02. Dependency

Accepted `P04/I01/S01/C01/T04`, including its immediate task review and required
instruction review.

## 03. RED Evidence

Extend the independent inventory and imperative conformance cases so old
creation schemas, missing result fields, retry duplication, early candidate
eligibility, workspace leakage, revision collision, replay-parent mismatch,
import leakage, or non-convergent process behavior fail.

## 04. Work

Own `tests/conformance/**`, `tests/mcp_conformance.rs`, and
`docs/conformance.md` only. Update the independent tool inventory for
`coordinator_create` and removal of ordinary create variants. Add focused
production-boundary scenarios for every creation kind, exact retry, changed
intent, rollback, lifecycle gating, canonical actor/target resolution,
same-database workspace isolation, restart/replay, import, compact/JSON, and
seventeen-process convergence.

Do not refactor production APIs or claim the full recovered harness complete in
this task.

## 05. Acceptance

1. Discovery contains exactly one ordinary creation operation.
2. All five hierarchy kinds allocate through parent context and return paths.
3. Exact and concurrent retries converge on one semantic effect.
4. Rejected creation leaves public state and cursor unchanged.
5. Candidate work is unavailable before accepted planning review.
6. Two workspaces in one shared database isolate equal paths and revisions.
7. Restart readback and replay preserve exact parent identity.
8. Import remains the sole explicit-path surface.
9. Fast focused cases and bounded seventeen-process stress leave no residue.

## 06. Evidence

Run the focused conformance cases, ordinary fast Rust gate, relevant
comprehensive and stress filters, then accepted-tree formatting, Rust tests,
Required Clippy, release MCP build, and runtime cleanup assertions.

## 07. Commit

Commit only public create-contract conformance and its documentation.
