# P04/I01/S02/C03/T03 Crash Lost Response And Process Concurrency

## 01. Outcome

Prove every documented public recovery workflow and bounded two-, three-, and
seventeen-process shared-runtime behavior through the production MCP boundary.

## 02. Dependency

Accepted `P04/I01/S02/C03/T02`, including its immediate task review.

## 03. RED Evidence

Add missing pre-observation and committed-but-unacknowledged cases for create/
start, checkout, edit, verify, submit, import, generate, purge, and publication;
two-process election; leader-death follower exit; repeated generation recovery;
three independent writers; conflicting cursors; independent workspaces; slow
read coexistence; session limits; and cleanup.

## 04. Work

Own runtime/crash/concurrency scenario files, response-withholding driver
support, process/barrier fixtures, runtime metrics, coverage links, and parity
migration from `tests/shared-runtime.test.mjs` only after equivalent Rust
evidence passes.

For committed-but-unacknowledged cases, continuously drain stdout, withhold one
matched response from the initiating logical client, use a second client to
observe the committed effect, then terminate the leader before delivery.
Pre-observation cases accept either absent or complete effect and recover
through the documented public operation.

## 05. Acceptance

1. Every named public recovery workflow converges on exactly one semantic
   effect in both interruption modes and after a second restart.
2. Two clients elect one leader and observe each other's writes.
3. Three ordinary callers perform independent eligible work without leakage.
4. Seventeen plugin processes expose one service generation and one dashboard
   owner.
5. Leader death terminates followers; replacement generation reopens the same
   database without duplication.
6. Simultaneous exact retries converge; conflicting cursor writes serialize to
   one success and typed stale rejection.
7. Independent workspace writes and unrelated reads proceed correctly.
8. Session/frame limits have documented bounded outcomes and preserve admitted
   sessions.
9. No child, listener, runtime file, retained response, or temporary fixture
   leaks.

## 06. Evidence

Run focused crash/recovery cases, two/three-process comprehensive cases,
seventeen-process and repeated-leader stress filters, coverage meta-tests,
cleanup assertions, shared-runtime Node parity where retained, and accepted Rust
gates.

## 07. Commit

Commit only crash, lost-response, process/concurrency harness support, scenarios,
parity migrations, and evidence.
