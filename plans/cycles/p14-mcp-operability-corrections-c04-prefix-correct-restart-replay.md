# P14-C04 Prefix-Correct Restart And Replay

## Header

- Cycle ID: `P14-C04`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `b8263a25deb5382cce54fc0f982a58715e4a3ccc`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `5c96c58522dea13f15cd2d31c0fd205f4d266cc600a9f55892ec44b79cfb12be`,
  committed at `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed sequence: `plans/sequences/p14-mcp-operability-corrections.md`
- Sequence revision: normalized SHA-256
  `53de7f7194053a8c49fbef2ff9d699d301e332ebb891881747a66de8ba013e65`,
  committed at `694dbb78198a16f986a8b7fd817ed682d0f681b5`
- Sequence entry: `P14-C04 Prefix-correct restart and replay`
- Specification sections: P14-S02 evidence for D15 and the server-restart
  portion of D13; P14-S07.2 startup/prefix paragraphs; restart case in P14-S08;
  applicable P14-S09 restart/rebuild obligations; P14-S10 clauses 12 through 14
  and 16.
- Bounded outcome: historical materialization and sequence-reopen authority is
  validated at the event prefix or through immutable identity; every accepted
  prefix rebuilds deterministically; a fresh server opens current v11 state after
  later valid planning edits. C03 cancellation and Codex transport rebind remain
  outside this cycle.

## Boundary

### Current evidence

- C02 published exact v11 typed target/event/projection contracts at the cycle
  base. Its mandatory handoff probes isolate three historical reopen failures:
  `accepted_reopened_sequence_preserves_historical_reopen_authority`,
  `sequence_only_reclosure_accepts_i_p_then_generates_and_publishes`, and
  `sequence_reopen_copies_exact_reviewed_graph`. Each fails because current
  sequence authority is newer than the sequence document generation.
- The raw `direct-pisct-reopen-transport` scenario completes 119 successful tool
  calls, including exact reopen retry and conflicting-retry rejection, then a
  fresh server rejects rebuild with `sequence authority and projection differ`.
  Its harness reports `process_live=0`.
- Historical materialization validation reads the current cycle entity/document
  projection but requires materialization-time title, generation zero, and exact
  event sequence. Later valid document edits advance those mutable fields and are
  falsely classified as corrupt.
- Rebuild already has a ledger-only materialization mode before clearing and
  replaying projections. Relational startup and live dependency/reopen checks need
  a precise split between immutable event authority, prefix projection, and
  present-day projection; no second event model is required.

### Prefix contract

- An immutable event validates its canonical command/payload/digest, workspace,
  subject, entity/document/allocation identity, causal allocation authority, and
  referenced immutable basis.
- Historical mutable fields—document generation/content/title/placement,
  projection last-sequence, and current sequence generation—are compared only to
  a projection reduced through that event's prefix. They are never required to
  equal later current projection fields.
- Current-state validation reduces the complete accepted ledger and compares that
  result to the complete current projection. Reopen events remain part of that
  reducer; validation must not switch to a partial projection shape merely because
  a reopen exists.
- Rebuild clears and reconstructs derived projections only after the immutable
  ledger and causal authority pass read-only validation. Every prefix proof runs
  in isolation and never truncates or rewrites the stored ledger.
- Corruption of immutable IDs, canonical bytes, causal sequence/allocation,
  declaration receipt, or reduced current projection remains fail-closed and
  byte-preserved.

### Constraints and non-goals

- Preserve all 28 MCP operation names, P/I/S/C/T grammar, request-local authority,
  v11 schema/family identity, typed bindings, append-only events, immutable
  candidates, retry keys, purge semantics, and one-MiB limits.
- Do not change C03 guard/cancellation behavior, C05-C09 surfaces, C10 general
  performance closure, `P14-EXT02`, or any public request/result schema.
- Add no migration, compatibility decoder, projection snapshot ledger, parallel
  reducer, process supervisor, dependency, feature, version, cachebuster, MSRV
  change, public Rust front-door change, or `unsafe`.
- Installed skills, `no-mcp/`, raw-file parsers, and unrelated plans/tooling are
  unchanged.

## Impacts

| Concern | Classification |
| --- | --- |
| v11 event bytes and schema identity | unchanged |
| Historical authority validation | corrected to immutable/prefix evidence |
| Current sequence projection validation | corrected to complete reduced state |
| Rebuild/startup | accepts every valid prefix; corruption still fails closed |
| MCP schemas/help/operation inventory | unchanged |
| Cancellation and host transport rebind | unchanged; C03 and `P14-EXT02` |
| Dependencies/features/MSRV/versions | unchanged |
| Unsafe | repository-owned Rust remains free of executable `unsafe` |

## Tasks

### T1 Make reopened sequence authority projection-complete

- Files/area: `src/coordination/sequence_storage.rs`,
  `src/coordination/lifecycle/sequence.rs`,
  `src/coordination/lifecycle/reducer/direct_reopen.rs`, and the three exact
  `src/coordination/direct_reopen_tests.rs` failures. Touch
  `src/coordination/direct_reopen_storage.rs` only if its validator owns the
  proven divergence.
- RED evidence: run the three exact C02 handoff tests and capture their current
  generation/projection failures. Preserve exact retry, changed-retry rejection,
  and the accepted graph/declaration bytes before correction.
- Acceptance:
  - reopen reduction produces one canonical complete sequence authority state and
    the validator compares it with the matching complete projection shape;
  - a reopened sequence graph generation is not rejected merely because the
    sequence document was not edited in the same operation;
  - original and superseding reopen retries remain deterministic, graph/declaration
    history is not rewritten, materialized descendants retain immutable authority,
    and reclosure regenerates only modeled actions;
  - the three named handoff tests pass without weakening missing, extra, divergent,
    impossible-order, stale-generation, or changed-retry corruption cases;
  - no C03 cancellation/guard or public transport contract changes enter the task.
- Exact commands:
  - `cargo test --offline --locked coordination::direct_reopen_tests::sequence::accepted_reopened_sequence_preserves_historical_reopen_authority -- --exact --nocapture`
  - `cargo test --offline --locked coordination::direct_reopen_tests::reclosure::sequence_only_reclosure_accepts_i_p_then_generates_and_publishes -- --exact --nocapture`
  - `cargo test --offline --locked coordination::direct_reopen_tests::sequence::sequence_reopen_copies_exact_reviewed_graph -- --exact --nocapture`
  - `cargo test --offline --locked direct_reopen`
  - `cargo test --offline --locked sequence_storage`
  - `cargo fmt --all -- --check`
- Dependencies: reviewed C04 plan and published C02 base.
- Intended commit: `fix(reopen): preserve complete sequence authority`.

### T2 Separate materialization identity from later document state

- Files/area: `src/coordination/lifecycle/sequence_materialization.rs`, its direct
  lifecycle tests, and `src/coordination/database_family.rs` only for focused
  startup classification assertions. Do not change sequence-reopen reduction.
- RED evidence: materialize one cycle, then validly edit its document generation,
  title, content, placement, and sequence metadata one dimension at a time. Prove
  current startup/relational validation rejects each accepted state with
  `materialized cycle entity or document diverges`.
- Acceptance:
  - historical event validation uses canonical stored event authority and either
    immutable entity/document/allocation identity or an event-prefix projection;
  - later valid generation, title, content, placement, and last-sequence changes
    do not invalidate materialization;
  - present-day existence, active identity, workspace/incarnation, allocation,
    declaration materialization basis, and causal cursor remain required;
  - missing/extra materialization events and corrupted event bytes, entity ID,
    document ID, parent ID, allocation path/code, or causal authority fail closed
    without modifying the family;
  - the exact v11 schema metadata and event payload bytes do not change.
- Exact commands:
  - `cargo test --offline --locked sequence_materialization`
  - `cargo test --offline --locked database_family::tests::materialization`
  - `cargo test --offline --locked restart_after_materialized_cycle_document_edits_preserves_ledger`
  - `cargo fmt --all -- --check`
- Dependency: T1 clean-reviewed.
- Intended commit: `fix(replay): validate materialization at its prefix`.

### T3 Prove every accepted prefix and rebuild path

- Files/area: `src/coordination/sequence_replay.rs`,
  `src/coordination/reopen_replay.rs`, `src/coordination/store/mod.rs`, focused
  replay/database-family tests, and shared test support only when necessary.
- RED evidence: for one accepted lifecycle containing materialization, document
  edits, sequence edits, direct reopen, exact retry, reclosure, and purge-capable
  authority, reopen/rebuild a cloned family at every event prefix. Record which
  prefixes currently fail or reconstruct nonmatching projections.
- Acceptance:
  - each accepted prefix independently reopens and rebuilds to the byte-equivalent
    projection/receipt state produced when that prefix was current;
  - complete-ledger startup and explicit rebuild produce the same current
    projection, including reopened sequence authority and later document state;
  - validation occurs before destructive projection clearing; any corrupt prefix
    leaves the original database and sidecars byte-preserved;
  - retry receipts, current graph, declaration materialization state, allocation
    cursor/history, planning documents, purge, and status readback agree after
    reopen and rebuild;
  - immutable corruption fixtures continue to fail at their exact owning event,
    not as a later generic projection mismatch.
- Exact commands:
  - `cargo test --offline --locked sequence_replay`
  - `cargo test --offline --locked reopen_replay`
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked every_accepted_event_prefix_rebuilds_to_its_exact_projection`
  - `cargo fmt --all -- --check`
- Dependency: T2 clean-reviewed.
- Intended commit: `test(replay): cover every accepted event prefix`.

### T4 Close release restart and transport parity

- Files/area: existing direct-reopen conformance scenario and focused registration
  in `tests/conformance/direct_reopen_transport.rs`,
  `tests/conformance/scenarios.rs`, `tests/conformance/contract.rs`, and
  `tests/coordination_runtime_contract.rs`. Production source may change only to
  resolve a C04-owned mismatch exposed by the actual optimized restart path.
- RED evidence: run the exact `direct-pisct-reopen-transport` scenario at the T3
  parent and prove all 119 pre-restart calls succeed before startup rejects the
  accepted family. Capture `process_live=0`.
- Acceptance:
  - the scenario completes its restart, current-state reads, exact retries,
    conflicting-retry rejection, rebuild, and purge/readback assertions with no
    expected failure classification;
  - a fresh optimized server opens the accepted v11 family after later valid
    materialization/document/sequence/reopen events and returns the same current
    projection as the original server;
  - malformed immutable authority still fails closed before MCP publication;
  - all 28 operation names, schemas/help fingerprints, v11 family/workflow digest,
    and C02 typed target/event bytes remain exact;
  - harness metrics finish with `process_live=0`; no result claims Codex in-session
    rebind or changes `P14-EXT02`.
- Exact commands:
  - `cargo test --offline --locked sequence`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `PISCT_CONFORMANCE_SCENARIO=direct-pisct-reopen-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo fmt --all -- --check`
- Dependency: T3 clean-reviewed.
- Intended commit: `test(conformance): close restart replay parity`.

## Configured task verification

Before each task review, run the task's focused commands and the repository's
current required `task_focused` checks on that task head:

```sh
cargo fmt --all -- --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git fsck --no-dangling
```

No task may classify a failure in this configured gate as pre-existing. The task
remains in progress until its own change and all earlier C04 task changes compose
with the unqualified gate.

## Completion

Cycle acceptance requires four clean task reviews over their exact ordered ranges,
status `complete`, a clean holistic review over the exact cycle range, and these
focused plus configured `cycle_unit` commands on the reviewed head:

```sh
cargo fmt --all -- --check
cargo test --offline --locked sequence
cargo test --offline --locked direct_reopen
cargo test --offline --locked sequence_materialization
cargo test --offline --locked sequence_replay
cargo test --offline --locked reopen_replay
cargo test --offline --locked database_family
cargo test --offline --locked --test coordination_runtime_contract
PISCT_CONFORMANCE_SCENARIO=direct-pisct-reopen-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
git fsck --no-dangling
cargo build --offline --locked --release --bin pisct-mcp
git diff --check b8263a25deb5382cce54fc0f982a58715e4a3ccc..HEAD
pisct_c04_paths=$(git diff --name-only b8263a25deb5382cce54fc0f982a58715e4a3ccc..HEAD) || exit 1
pisct_c04_disallowed=$(printf '%s\n' "$pisct_c04_paths" | rg -v '^(plans/cycles/p14-mcp-operability-corrections-c04-prefix-correct-restart-replay\.md|src/coordination/(database_family|direct_reopen_storage|direct_reopen_tests|reopen_replay|sequence_replay|sequence_storage|tests)\.rs|src/coordination/(lifecycle/(sequence|sequence_materialization)|lifecycle/reducer/direct_reopen|store/mod)\.rs|tests/(coordination_runtime_contract|conformance/(contract|direct_reopen_transport|scenarios))\.rs)$')
pisct_c04_inventory_status=$?
test "$pisct_c04_inventory_status" -eq 0 -o "$pisct_c04_inventory_status" -eq 1
test -z "$pisct_c04_disallowed"
test -n "$(git ls-files --cached --others --exclude-standard -- '*.rs' | sed -n '1p')"
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_c04_unsafe_status=$?; test "$pisct_c04_unsafe_status" -eq 1; fi
```

After the clean reviewed candidate is published and remote `main` reads back the
exact head, confirm zero role-owned processes, run `cargo clean`, record its
result, and hand the next coordinator the proven prefix/current-state contract,
restart/rebuild evidence, and exact remote SHA. Cleanup failure blocks handoff
without invalidating the published candidate.
