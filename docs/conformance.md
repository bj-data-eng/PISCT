# MCP Conformance Harness

The conformance harness starts the production `surgeist-agent-mcp serve`
binary, speaks JSON-RPC over stdio, supplies real caller metadata, and observes
coordination state only through public MCP responses. It creates isolated local
Turso storage, Git repositories, and child processes for each case. Harness
code lives in [`tests/conformance/`](../tests/conformance/), and
[`tests/mcp_conformance.rs`](../tests/mcp_conformance.rs) owns the three test
entry points.

The running router and public behavior are authority. Scenario source and the
runner determine current membership; this guide does not duplicate a scenario
registry, case total, digest, or planning ledger.

## Runner Tiers

Fast conformance is part of the ordinary all-targets gate. It executes the
registered fast cases and fast imperative behavior, including compiled
discovery/help parity, the exact 25-tool inventory, closed issue schemas, and
structured planning-review and first-class issue transport:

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

Set `SURGEIST_CONFORMANCE_SCENARIO` to one registered stable scenario ID. The
selected runner validates membership, prints `SURGEIST_CONFORMANCE_FILTER` with
the exact reproduction command, and executes only that case after its runner
foundation succeeds. For the structured planning-review public transport case:

```sh
SURGEIST_CONFORMANCE_SCENARIO=structured-planning-review-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

An unknown ID or a scenario assigned to another tier fails before a fixture or
server starts. Generated-case controls, when applicable to a selected generated
scenario, are validated by the generated runner and printed in its failure
reproduction. The runner source owns those bounds.

## Public Transport Contract

The harness uses `tools/list`, `tools/call`, resource discovery, and
`tool_help` through the real stdio client. It checks fully inlined closed
schemas, annotations, compact help, JSON help equality, structured success, and
structured `ToolFailure` errors. Product-semantic cases build hierarchy,
documents, revisions, planning snapshots, assignments, reports, and readback
through public operations rather than direct Turso access or private service
calls.

Structured planning-review transport proves accepted-clean and
returned-changes-requested decisions, normalized authored findings, exact retry,
changed retry rejection, invalid report rejection, cursor-pinned JSON pages,
compact counts, and no-effect public readback. The harness does not derive
acceptance from test names, source parsing, planning identifiers, or a prose
checklist.

First-class issue transport proves `coordinator_issue` creation, exact retry,
changed stale rejection, compact `issue_read` listing, and JSON detail/history
readback through public stdio. Discovery also proves the two closed issue schemas
and their place in the exact inventory. Focused service contracts outside this
executable harness cover edit, comment, state transition, cursor-pinned
continuation, compact/JSON parity, and P/I/S/C/T attachment, including
completed and archived entities. They also cover exact-versus-descendant scope,
structured error framing, and
no lifecycle, assignment, planning-review, or finding effect. The running router
and observed responses, not issue prose, remain the contract authority.

## Diagnostics And Cleanup

Failures print the scenario ID, bounded step trace, bounded request and response
content, captured values, last protocol message, bounded server stderr, process
metrics, and an exact rerun command. Transport deadlines and diagnostic output
are bounded by harness source.

To retain only a failing fixture for inspection, set the exact opt-in value:

```sh
SURGEIST_CONFORMANCE_RETAIN_FAILURES=1 cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

The harness prints `SURGEIST_CONFORMANCE_RETAINED` with the literal retained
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
validated path, and runs the current Node suite.
