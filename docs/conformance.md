# MCP Conformance Harness

The conformance harness starts the production `surgeist-agent-mcp serve`
binary, speaks JSON-RPC over stdio, supplies real Codex caller metadata, and
observes coordination state only through public MCP reads. Each scenario owns
temporary local Turso storage, a real Git repository, child processes, and
cleanup. The harness never opens Turso directly and adds no production hook,
network dependency, or alternate lifecycle oracle.

## Tiers

Fast conformance is part of the ordinary `--all-targets` gate. Its exact
development command is:

```sh
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

Comprehensive conformance is ignored by the ordinary gate and runs all
lifecycle, replanning, topology, administration, generation, Git-evidence, and
representative recovery cases:

```sh
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

A failed comprehensive case prints one of these exact single-case commands:

```sh
SURGEIST_CONFORMANCE_CASE=observability cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_CASE=topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_CASE=replanning cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

Stress conformance is also ignored by the ordinary gate. It starts seventeen
production server processes against one database, contends on one idempotent
project start, compares public status and dashboard ownership, and closes every
process:

```sh
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
```

## Measurements

Each production-bound scenario emits one
`SURGEIST_CONFORMANCE_METRICS` line. The fields have stable meanings:

- `duration_ms` measures the whole scenario from metric construction.
- `startup_*` measures each process from immediately before OS spawn through
  the successful `notifications/initialized` write.
- `requests` counts successfully written JSON-RPC request frames.
- `tool_calls` is the `tools/call` subset of `requests`.
- `sent_bytes` and `received_bytes` count exact UTF-8 protocol bytes including
  each newline delimiter.
- `process_total`, `process_peak`, and `process_live` count harness-owned child
  processes, not an independent operating-system scan.

The first measured debug-profile run on the development macOS host completed
fast conformance in 3.45 seconds, comprehensive conformance in 5.77 seconds,
and seventeen-process stress in 2.14 seconds. These observations describe
expected local cost; they are not timing budgets. Timing gates must not be
introduced until measurements from representative hosts establish a defensible
bound.

## Failure Diagnostics

Lifecycle failures print the scenario, numbered step trace, bounded request and
response, captured dynamic values, last protocol message, bounded server
stderr, metrics, seed (`none` for the deterministic current cases), and an exact
rerun command. Transport deadlines are deterministic and diagnostics remain
bounded.

To retain a failed scenario's repository and Turso files:

```sh
SURGEIST_CONFORMANCE_RETAIN_FAILURES=1 cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

Retention is exact opt-in, applies only while a scenario is failing, and prints
the retained path plus its regular-file byte total. Successful scenarios always
clean up, even when retention is enabled.

## Contract Coverage

The fast tier independently fixes the 23-tool and one-resource inventory,
requires inlined input and output schemas, checks every finalized annotation,
and compares `tool_help` for every operation with its discovered descriptor.
Its T08 production-boundary cases construct every cross-workspace execution
binding through public `coordinator_create` and owner-issued
`coordinator_start`; a source guard rejects direct Turso projection access from
the fixture and scenario layers. They cover omitted/null and selected
executors, owner-only and repeated-start precedence, zero/one/many foreign
resolution, deferred checkout, reopen/replay, and purge/rebootstrap staleness
without local fallback.
The comprehensive tier exercises successful public operations and a rejection
for every registered operation. Domain failures require stable tool-error
`code`, `message`, `retryable`, optional canonical path, and paired generation
fields. Closed-schema rejection for an unknown `tool_help` enum is asserted at
the MCP `isError` boundary because parameter decoding intentionally precedes
domain dispatch. Invalid commit text is a typed `valid: false` result. A stale
document edit specifically proves retryable expected and observed generations
without matching incidental prose.

Dashboard and widget Node cases independently hold equal project paths in
distinct full-provenance workspaces, preserve the selected workspace/project
through navigation and refresh, constrain hierarchy labels, and reject
label-based or non-loopback launcher routes.

## Existing Parity

The Rust harness now owns public stdio discovery, lifecycle, immediate review,
accepted dependencies, replanning, correction, generation, administration,
repository isolation, three-process recovery, and seventeen-process public
contention. The Node shared-runtime tests remain because they additionally
inspect the private runtime owner record, seed a corrupt record, identify the
elected process, verify follower exit after leader loss, and compare replacement
generations. Those behaviors do not yet have demonstrated Rust parity.

Run the retained Node evidence after building the release binary:

```sh
cargo build --offline --locked --release --bin surgeist-agent-mcp
node --test tests/*.test.cjs tests/*.test.mjs
```

## Repository Tasks

The `repository_task` verification provider executes only the exact executable
blob and mode from the accepted Git tree. On Unix, focused typed tests prove
materialization, execution, and rejection of symlinks, changed bytes, missing
blobs, and lost executable mode. On non-Unix platforms, repository tasks reject
with the stable statement that executable-mode verification is required.

The cross-platform black-box fixtures use the internal Git-integrity provider;
they do not pretend that a Unix executable test ran on another platform.
`cargo test --offline --locked --all-targets` selects the applicable typed
platform branch.
