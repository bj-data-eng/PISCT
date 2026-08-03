# MCP Conformance Harness

The conformance harness starts the production `surgeist-agent-mcp serve`
binary, speaks JSON-RPC over stdio, supplies real Codex caller metadata, and
observes coordination state only through public MCP reads. Each scenario owns
temporary local Turso storage, a real Git repository, child processes, and
cleanup. The harness never opens Turso directly and adds no production hook,
network dependency, or alternate lifecycle oracle.

## Tiers

Every named runner first loads the sorted schema-v1 files, validates their IDs
and minimum tiers against the public-operation catalog, and runs the complete
registry/catalog consistency foundation. `SURGEIST_CONFORMANCE_SCENARIO`
selects one eligible stable ID after that foundation passes. The runner prints
`SURGEIST_CONFORMANCE_FILTER` with the exact single-ID command before every
selected case.

Fast conformance is part of the ordinary `--all-targets` gate. It runs every
declarative `fast` scenario, then the retained fast imperative overlay:

```sh
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
```

Comprehensive conformance is ignored by the ordinary gate. It runs the same
foundation, every declarative `fast` and `comprehensive` member, the retained
fast imperative overlay, the generated lifecycle matrix, and the comprehensive
observability, replanning, topology, and C05 dependency/replanning coverage
overlays:

```sh
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

Stress conformance is also ignored. It runs the same registry/catalog
consistency foundation first, then only `stress` membership. At the C02 freeze
that membership is the retained seventeen-process imperative overlay; no
stress-only case supplies mandatory fast or comprehensive catalog evidence.

```sh
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
```

These are exact single-ID reproductions for one declarative fast scenario, one
comprehensive overlay, and the stress overlay:

```sh
SURGEIST_CONFORMANCE_SCENARIO=public-operation-contract cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=legacy-fast-production-boundary cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-observability cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-replanning cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
SURGEIST_CONFORMANCE_SCENARIO=legacy-stress-seventeen-processes cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
```

The generated runner accepts either no generated filter or both exact filter
variables. The seed is frozen and the prefix is canonical, positive decimal no
greater than the derived selected-case bound. Validation completes before a
fixture or process starts. This is the exact first-case reproduction:

```sh
SURGEIST_CONFORMANCE_SCENARIO=generated-lifecycle-model SURGEIST_CONFORMANCE_GENERATED_SEED=5040342d47454e31 SURGEIST_CONFORMANCE_GENERATED_PREFIX=1 cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

An absent/present mismatch, unknown seed, signed, zero, padded, malformed,
overflowing, or over-bound prefix fails closed. A failure report prints the
same seed plus the shortest freshly re-executed failing prefix and its exact
rerun command.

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

The harness stops or reaps every owned server before deleting its fixture root.
If a background reaper is still pending, cleanup fails closed and prints
`SURGEIST_CONFORMANCE_RETAINED` with `reason=process_reaper_pending`; the harness
never deletes a directory while its process count is nonzero. For an opted-in
failed fixture, inspect the exact printed `path`, wait until no process from that
case remains, and remove only that literal directory. Do not use a wildcard or
delete another `surgeist-mcp-conformance-*` directory. Successful runs require
no manual cleanup.

## C02 Frozen Foundation

The checked-in JSON is authoritative; this guide identifies the exact C02
handoff inputs without copying their contents into a second catalog. Counts and
SHA-256 values below are over the committed bytes at the C02 T08 boundary.

| Frozen input | Exact source | Count | SHA-256 |
| --- | --- | ---: | --- |
| public operation IDs and lifecycle pre-states | `tests/conformance/catalog/public-operations.json` | 41 operations, 1 resource, 20 pre-states | `d5c84a5d654903ca4d28357e3ce818ce34abcb1ad29ccaa42a97038acb09a9b6` |
| coverage keys | `tests/conformance/catalog/coverage-registry.json` | 104 | `4443164a4247356a3e6bbb0b968887b3ae4e872d0aeefd77288d04228bfcdc48` |
| private stateful-decision IDs | `tests/conformance/catalog/stateful-decisions.json` | 70 boundary/decision rows | `653a0c55470c20d8ef51146cd737a19e1b1a31f5e0bb8ca2406d61c7be45f756` |
| mutation procedure IDs and read classifications | `tests/conformance/catalog/mutation-procedures.json` | 27 procedures, 4 deferred reads, 1 write opener | `071128f1e92767f882367f9a3a3d73c6717bc39d20435670d748766524adde0a` |
| focused evidence IDs | `tests/conformance/catalog/focused-test-evidence.json` | 3 | `0f5c4bcbcad565dad698a3d444e76f3c8888361775083556033342aa981ad57f` |

The six declarative scenario IDs are `admin-import-contract`,
`control-results`, `minimal-status`, `public-operation-contract`,
`runner-controls`, and `stable-error-contract`. All six have minimum tier
`fast`; their exact file-to-ID mapping is validated at runtime rather than
maintained in a separate manifest.

The `error:corrupt_ledger` key is bound to focused evidence ID
`corrupt-ledger-startup-replay-no-effect`. That receipt runs a real file-backed
replay and production CLI startup rejection; strict scenarios do not mutate
Turso bytes or add a database-corruption control.

The test-owned lifecycle pre-state vocabulary is exactly: `any`,
`coordinator_assignment_reserved`, `coordinator_assignment_verified`,
`document_draft`, `generation_authorized`, `hierarchy_authored`,
`initial_workspace`, `planning_review_assignment_reserved`,
`planning_review_assignment_verified`, `planning_accepted`,
`planning_published`, `project_authored`, `project_started`,
`publication_accepted`, `publication_authorized`, `publication_prepared`,
`purge_previewed`, `stateless`, `task_review_assignment_reserved`, and
`worker_assignment_reserved`. The ordered `pre_states` array in the public
operation catalog is the authority; adding, removing, reordering, or renaming a
value fails the meta-tests.

The five retained overlay IDs are
`legacy-comprehensive-observability`, `legacy-comprehensive-replanning`,
`legacy-comprehensive-topology`, `legacy-fast-production-boundary`, and
`legacy-stress-seventeen-processes`. They remain supplementary imperative
evidence and never satisfy catalog linkage or mandatory tier rows. Node cases
remain outside this registry for the parity reasons below.

## C04 Generated Lifecycle Handoff

The C04 comprehensive overlay is supplementary. It cannot satisfy a catalog
row whose required evidence is `fast`, and the named fast lifecycle and
negative scenarios remain mandatory. The checked registry now contains 13
sorted entries: seven declarative scenarios and six imperative overlays. The
additional overlay ID is `generated-lifecycle-model`, with minimum tier
`comprehensive`.

Every unfiltered generated run derives its inventory and bounds from the closed
test model, executes the 20 selected cases through fresh production stdio
fixtures, and constructs one `ObservedLifecycleReceipt` only after the
`ExecutedLifecycleReceipt`, public readback, oracle expectation, and fixture
and process cleanup are closed. The stable report currently derives 166
required pairs, 376 excluded pairs, 18 generated transitions, a case bound of
20, a step bound of 2300, and a minimization-evaluation bound of 20. These
numbers are report output checked against the live inventories; they are not
generator inputs or copied acceptance authority.

```text
generated_lifecycle_coverage=v1
seed=5040342d47454e31
selected_cases=20
executed_receipts=20
required_pairs=166
excluded_pairs=376
generated_transitions=18
case_bound=20
step_bound=2300
minimization_evaluation_bound=20
pair_report_digest=sha256:7e381f5b8b54663a851748a452679eae7c88808f9986592890fa855aef9846a0
covering_report_digest=sha256:0f4763ba0d95ac597645062c47f7ea1294e1c7ea3198d4ad7c1df1f43d3f4578
```

The exact derived pair report digest is
`sha256:7e381f5b8b54663a851748a452679eae7c88808f9986592890fa855aef9846a0`.
The exact greedy covering report digest is
`sha256:0f4763ba0d95ac597645062c47f7ea1294e1c7ea3198d4ad7c1df1f43d3f4578`.
The runtime report validates each authoritative semantic digest internally,
then emits receipt witnesses as ordinal plus derived tuple. Receipt witnesses
are ordered by ordinal and pair and transition witnesses by their typed keys,
so independent executions of equal source produce byte-identical output even
when fresh fixture workspace identities differ.

The C05 input is frozen at these owned sources:

- `GeneratedLifecycleAxes`, `AuthoredLifecycleTuple`,
  `CompatibleLifecycleCase`, `ExecutedLifecycleReceipt`,
  `ObservedLifecycleTuple`, and `ObservedLifecycleReceipt` are distinct
  test-owned phases under `tests/conformance/`.
- `generated_lifecycle_compatibility.rs` owns the exact required/excluded pair
  report, while `generated_lifecycle_templates.rs` owns the six schema-v1
  family capability inventories and their explicit effect/no-effect readbacks.
- The executed receipt schema contains the actual normalized request, client
  workspace, target, public pre-state, oracle revision and transition, raw
  result, public post-state/no-effect readback, closed assignment ledger, and
  pending-expectation closure. Seed, ordinal, family, case, step, and labels are
  diagnostic only and contribute no coverage or semantic digest byte.
- Generated filtering is only the exact seed/prefix pair documented above;
  there is no canonical fallback, narrative witness, silent omission, or
  dependency-topology axis.
- At the C04 handoff, C05 still owned no-dependency, add/remove, chain, fan-in,
  fan-out, independent branch, duplicate, self, cycle, unknown-target,
  ordering, readiness/no-effect readbacks, and active replanning proposal,
  freeze, nesting, and rollback rows. The active reviewed C05 plan now closes
  that bounded pre-submission scope.

## C05 Dependency And Replanning Coverage

The C05 authority contains exactly 32 rows in reviewed matrix block order:
`TOP-01..10`, `NEG-01..14`, `RPL-01..03`, `RES-03`, and `COV-01..04`.
Owner counts are T03 10, T04 14, T05 3, T06 1, and T07 4; family counts are
topology 10, invalid topology 14, replanning 3, resumption 1, and coverage 4.
The matrix, typed program inventory, runner registration, coverage entries,
report rows, and evidence links must be bidirectionally equal. Duplicate,
missing, unowned, extra, unexecuted, stale-count/digest, wrong-case/link,
receipt-free, or planning-review-submission credit fails closed.

The `replanning-dependency-topology` imperative overlay has minimum tier
`comprehensive` and is registered exactly once. Its exact reproduction is:

```sh
SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
```

The named tier contracts remain:

```sh
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact --nocapture
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture
```

The overlay executes the real TOP, NEG, RPL, and RES evidence functions. Each
of those 28 rows contributes one committed receipt linked to its exact result,
normalized repeated public readback, and cleanup result. `RES-03` consumes the
T06 private interruption receipt bridge rather than reconstructing a label or
descriptor. Only after all 28 close are the four `COV` receipts derived through
typed proof-consuming constructors: `COV-01` follows inventory and
bidirectional operational closure; `COV-03` follows overlay and mandatory fast
authority; `COV-04` follows independent documentation/index and absent-C06 plan
checks; and `COV-02` follows byte stability of the completed non-`COV-02`
authority. Each coverage entry retains that opaque proof and validation requires
the matching `COV-01`, `COV-02`, `COV-03`, or `COV-04` representation; rebuilding
the same visible row fields without the proof receives no credit. C05
comprehensive evidence supplements and cannot replace mandatory fast-only
coverage; stress remains supplementary.

The report begins `c05_dependency_topology_coverage=v1`, records the reviewed
matrix digest and exact counts, and emits one pipe-delimited row per case in
matrix block order. Every row contains owner, family, result, evidence class,
stable evidence link, receipt closure, readback closure, and cleanup closure.
No timestamp, random workspace, temporary path, or descriptive label enters the
report. Reordered equivalent evidence renders byte-identically; a semantic
result, observed pre/post readback, required-readback binding, cleanup, case,
link, owner, family, count/header, line order, matrix/report digest, unexecuted
receipt, or planning-review submission-credit mutation rejects. Its frozen
digest is exactly
`sha256:ded8a7e98216edb7941de6bf2000e628ad1340ea7b6b44008a83f0ff73018ba9`.
Receipt-link canonicalization retains actual program/token identity, result
class/operations/target, normalized pre/post public state, required readback,
and cleanup. The program token names a stable fixture definition; the distinct
runtime `FixtureIdentity` binds that definition to the independently prepared
workspace, repository head, and status-digest anchors. Before candidate
observation normalization, the pending observation expectation materializes a
sealed per-phase, per-slot runtime provenance record from its fixture, program,
and execution captures. Receipt construction receives and validates that record
instead of copying the candidate observation.

Canonicalization substitutes a runtime value only when the retained provenance
admits the same slot and exact original value; it does not infer volatility from
field position or a string pattern. The canonical material retains every
unmarked Git and digest value verbatim. Focused probes corrupt the actual
pre-canonical Git head and status digest before constructing a new receipt while
holding provenance unchanged; each mutation changes the link and fails coverage
validation. Separate missing, stale, and tampered provenance probes fail receipt
construction.

Successful evidence requires zero residue as a coverage condition, not advisory
cleanup: it has no live process, pending reaper, retained fixture, database
residue, or temporary fixture root. Failure-only retention remains governed by
the earlier diagnostic contract and receives no coverage credit.

The C06 handoff freezes `RPL-04..07`, `REC-01..09`, and `RES-01/02/04/05` plus
the C06 structured review-report writer. Those 17 submission-dependent cases
receive no C05 evidence.
No detailed C06 plan exists before C05 publication.

## Contract Coverage

The fast tier independently fixes the 23-tool and one-resource inventory,
requires inlined input and output schemas, checks every finalized annotation,
and compares `tool_help` for every operation with its discovered descriptor.
Its production-boundary cases construct every cross-workspace execution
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
