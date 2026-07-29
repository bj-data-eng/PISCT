# P04/I01/S02/C01/T02 Declarative Scenario Engine

## 01. Outcome

Implement a strict checked-in JSON scenario language with closed control steps,
generic captures, references, assertions, normalization, and reproducible
diagnostics.

## 02. Dependency

Accepted `P04/I01/S02/C01/T01`, including its immediate task review.

## 03. RED Evidence

Add parser/meta-tests for unknown fields, duplicate IDs, undeclared clients or
repositories, dangling captures, invalid JSON pointers, unsupported controls,
missing expectations, missing coverage, destructive steps without declared
effects, and nondeterministic discovery.

## 04. Work

Own new test-only scenario, assertion, reference, report, and case modules under
`tests/conformance/`, their checked-in JSON files, and the small integration
entry wiring. Use `serde` and `serde_json` already present.

Support declared repositories and clients; MCP calls; closed Git, restart,
leader-kill, parallel, barrier, and readback controls; JSON-pointer captures;
whole-value references; exact/presence/absence/array/string/error/state/cursor/
Git/restart assertions; documented volatile normalization; deterministic file
ordering; and bounded traces.

## 05. Acceptance

1. All invalid scenario structure fails before server startup.
2. Scenario data cannot execute shell, SQL, HTTP, arbitrary filesystem actions,
   arbitrary command, or sleep.
3. Generation, context digest, cursor, revision, path, and Git IDs flow through
   typed captures without manual UUID transport.
4. Summary and JSON results can be compared semantically.
5. Rejected mutations assert unchanged state and cursor.
6. Failure output names scenario source, seed, step, client, repository,
   normalized request, expectation, observation, stderr, and exact rerun filter.
7. Existing imperative cases remain until scenario parity is proven.

## 06. Evidence

Run parser, reference, assertion, normalization, diagnostics, and representative
production-boundary scenario tests, then fast conformance and accepted Rust
gates.

## 07. Commit

Commit only the declarative scenario engine, initial cases, and its tests.
