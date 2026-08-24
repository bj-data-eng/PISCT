# MCP Conformance Harness

The executable `concise-document-evidence-transport` scenario speaks raw MCP
stdio. It copies search locators and complete `--next` JSON, reconstructs exact
byte-counted UTF-8 bodies including delimiter-looking text, and proves mutable
guards stale while immutable revisions remain stable. It covers empty,
not-found, invalid, too-broad, and too-large partitions; direct/follower Node
clients additionally check line-safe text, closed schemas, annotations, the exact
28-tool inventory, concise validation, and semantic help without a structured mirror.
Generation preview remains side-effect-free concise text and apply stays
an exact-basis structured mutation. Status concerns and prompts use their
specified concise-only forms; recovery and verification remain structured-only.

The conformance harness starts the production `pisct-mcp serve`
binary, speaks JSON-RPC over stdio, supplies real caller metadata, and observes
coordination state only through public MCP responses. It creates isolated local
Turso storage, Git repositories, and child processes for each case. Harness
code lives in [`tests/conformance/`](../tests/conformance/), and
[`tests/mcp_conformance.rs`](../tests/mcp_conformance.rs) owns the three test
entry points.

The running router and public behavior are authority. Scenario source and the
runner determine current membership; this guide does not duplicate a scenario
registry, case total, digest, or planning ledger.

The fresh-only catalog is `pisct:coordination:v10`, with compiled schema digest
`sha256:79842b1989042b5137c1512f40b0398c6f14856c9216a51126306ea42058bad6`.
Its `workflow_contract_digest` is
`sha256:4ea7509734f026ff6b52925d20501a4f782dcc2f9f2a6436cbdaa76f10891fdc`,
derived from the validated compiled definition in
[`../src/coordination/workflow.rs`](../src/coordination/workflow.rs).
The final MCP `2026-07-28` / RMCP `=3.1.2` contract has exactly one concise or
structured representation per operation across the exact 28-tool inventory.

Every harness request is self-describing MCP `2026-07-28`: it constructs fresh
standard protocol and capability metadata, then adds one fresh worktree map only
for a stateful tool. The clients call `server/discover` and never initialize a
session. The raw stateless transport case asserts the exact discovery result,
closed discovery params, private zero-TTL hints, absent prompts, unavailable
legacy methods, error-code/ID/version-data partition, complete `resultType`
envelopes, optional non-authoritative client information, and descriptor/help/
resource parity against the production binary.

## Runner Tiers

Fast conformance is part of the ordinary all-targets gate. It executes the
registered fast cases and fast imperative behavior, including compiled
stateless discovery/help parity, the exact 28-tool inventory, closed reopen and issue
schemas, and structured planning-review, direct PISCT reuse, and
first-class issue transport:

```sh
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

Comprehensive conformance includes the fast contract plus registered
comprehensive behavior and the current imperative model overlays:

```sh
checks/conformance-comprehensive
```

Stress conformance runs the registered process-contention behavior:

```sh
checks/conformance-stress
```

The two `checks/` wrappers are the maintained locked, offline entry points for
the ignored tiers. Their Cargo equivalents remain declared in the executable
wrapper files rather than copied here.

## Exact Filtering

Set `PISCT_CONFORMANCE_SCENARIO` to one registered stable scenario ID. The
selected runner validates membership, prints `PISCT_CONFORMANCE_FILTER` with
the exact reproduction command, and executes only that case after its runner
foundation succeeds. For the stateless protocol transport case:

```sh
PISCT_CONFORMANCE_SCENARIO=stateless-protocol-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

The final issue-log transport case can be selected independently:

```sh
PISCT_CONFORMANCE_SCENARIO=atomic-issue-log-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

The selectable central-loop case is:

```sh
PISCT_CONFORMANCE_SCENARIO=selectable-multilevel-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

The final standalone acceptance case covers every compiled operation once,
removed presentation-selector rejection, reviewed sequence/JIT cycle flow,
multilevel review, direct reopen, restart/rebuild/purge, and terminal process
cleanup:

```sh
PISCT_CONFORMANCE_SCENARIO=final-standalone-contract cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

An unknown ID or a scenario assigned to another tier fails before a fixture or
server starts. Generated-case controls, when applicable to a selected generated
scenario, are validated by the generated runner and printed in its failure
reproduction. The runner source owns those bounds.

## Public Transport Contract

The harness uses `server/discover`, `tools/list`, `tools/call`, resource discovery, and
`tool_help` through the real stdio client. It checks fully inlined closed
schemas, annotations, compact help, JSON help equality, structured success, and
structured `ToolFailure` errors. Every successful response is checked for the
modern complete result envelope, while list and resource reads also prove the
private zero-TTL cache contract. Product-semantic cases build hierarchy,
documents, revisions, planning snapshots, assignments, reports, and readback
through public operations rather than direct Turso access or private service
calls.

Selectable multilevel review transport proves independent read-only inspection
and guarded checkout, frozen prompt replay across restart, verification, atomic
accepted review and exact retry, concern-based bounded status, and process-zero
cleanup. Structured planning-review transport separately proves normalized
authored findings, exact retry, changed retry rejection, concise cursor-pinned
review records, compact counts, and no-effect public readback. The harness does not derive
acceptance from test names, source parsing, planning identifiers, or a prose
checklist.

Atomic issue-log transport uses real stateless leader and follower stdio clients
to prove a 388-row `issue_create` batch, byte-equivalent retry after progress,
whole-batch rollback, literal `%`/`_` `issue_search`, copyable continuation,
expanded `issue_read`, multi-action `issue_update`, stale guards, 1 MiB request
and result bounds, foreign-workspace isolation, leader replacement, and unchanged
lifecycle state. Compiled direct catalog tests prove the exact fresh-only v10
schema/workflow identity and digests and reject every pre-v10 family without
mutation. Direct/raw and
Node clients prove the four final closed
issue schemas, annotations, semantic and CLI help, canonical one-representation
results, and exact 28-name no-alias inventory. Dashboard fixtures remain bounded
read-only consumers of current summaries. Focused direct issue-model tests also
cover completed and archived P/I/S/C/T attachments, cursor-pinned paging, and no
lifecycle, assignment, planning-review, or finding effect. The running router
and observed responses, not issue prose, remain the contract authority.

The `direct-pisct-reopen-transport` scenario proves direct P/I/S/C/T matrices,
byte-equivalent retry across restart, changed occupied-intent rejection, sibling
preservation, sequence materialization constraints, fresh selective reclosure through
authorized-publication,
purge isolation, and zero live processes over the shipped stdio binary. Its
closed request/result schemas and error partition agree with compiled direct,
runtime, follower, and Node evidence while the inventory remains exactly 28.
Across the exact compiled 28-tool no-alias surface, `issue_create` and
`issue_update` own atomic issue mutation, `issue_search` and `issue_read` own
current search and expanded cursor-pinned readback, and
`coordinator_reopen` owns direct hierarchy reuse. Compiled schemas,
annotations, compact/JSON help, CLI help, and real stdio must agree.

## Diagnostics And Cleanup

Failures print the scenario ID, bounded step trace, bounded request and response
content, captured values, last protocol message, bounded server stderr, process
metrics, and an exact rerun command. Transport deadlines and diagnostic output
are bounded by harness source.

To retain only a failing fixture for inspection, set the exact opt-in value:

```sh
PISCT_CONFORMANCE_RETAIN_FAILURES=1 cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

The harness prints `PISCT_CONFORMANCE_RETAINED` with the literal retained
path. Successful cases always stop or reap every owned server and remove their
fixture roots, even when retention is enabled. A pending reaper makes cleanup
fail closed; the harness never deletes a fixture while an owned process remains.
Inspect and remove only the literal retained path after confirming that its
processes have exited. Do not use a wildcard.

Node tests remain a separate shared-runtime and dashboard boundary:

```sh
checks/node-tests
```

That executable wrapper builds the locked offline release binary, exports its
validated path, and runs the current Node suite. Those Node clients also use
`server/discover`, attach fresh standard metadata to every request, add worktree
metadata only for stateful tools, compare leader/follower result shapes, exercise
leader replacement and high contention, and finish with their owned processes
and disposable resources reaped.

The fast `reviewed-sequence-publication-availability` scenario exercises the
compiled sequence schema and exact 28-tool catalog through real stdio. It proves
direct and authenticated-follower mixed edits, exact receipts, stale/invalid
whole-batch rollback, immutable frozen review rendering, restart replay, purge,
declaration-without-cycle-work, and the absence of a public availability surface.
Run only that raw stdio scenario with:

```sh
PISCT_CONFORMANCE_SCENARIO=reviewed-sequence-publication-availability cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

Full projection-rebuild equivalence is separate focused Rust evidence. The
`sequence_ledger_replays_exact_projection` test restarts the persisted store,
rebuilds its projections, and compares the canonical sequence receipts and
projection bytes with their live values. Run that proof with:

```sh
cargo test --offline --locked --lib coordination::sequence_replay::sequence_ledger_replays_exact_projection -- --exact --nocapture
```

`checks/node-tests` independently pins the coordinator-edit sequence operation
union, cursor rule, closed receipt alternatives, exact tool inventory, and no
availability tool across leader and follower descriptors. The catalog-family
tests pin the ledger vocabulary to the reducer-supported `edited` event and the
compiled guidance check binds documentation and bundled guidance to the current
schema identity and digest.
