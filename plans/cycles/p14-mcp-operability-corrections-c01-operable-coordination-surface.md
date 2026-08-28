# P14-C01 Stable Public Section Identity Round Trip

## Header

- Cycle ID: `P14-C01`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `5c96c58522dea13f15cd2d31c0fd205f4d266cc600a9f55892ec44b79cfb12be`,
  committed at `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed sequence: `plans/sequences/p14-mcp-operability-corrections.md`
- Sequence revision: normalized SHA-256
  `53de7f7194053a8c49fbef2ff9d699d301e332ebb891881747a66de8ba013e65`,
  committed at `694dbb78198a16f986a8b7fd817ed682d0f681b5`
- Sequence entry: `P14-C01 Stable public section identity round trip`
- Specification sections: P14-S00; P14-S01 section-identity boundary;
  P14-S02 evidence for D01; P14-S03.1 through P14-S03.3 excluding declaration
  binding; applicable document cases in P14-S08; applicable P14-S09 identity
  obligations; P14-S10 clauses 1, 2, 8, and 16.
- Bounded outcome: an authorized coordinator can copy the existing UUIDv7
  `section_id` from public document search/read output, apply a guarded planning
  edit with that exact identity, and read the resulting draft generation in every
  specified drafting-capable state. No typed declaration, prompt/renderer,
  receipt-expansion, or persistence-family work belongs to this cycle.

## Boundary

### Current evidence

- At the cycle base, public document search/read emits ordinal locators such as
  `01`, while replace, move, archive, and restore require a canonical UUIDv7
  `section_id` obtainable only from private state.
- Existing mutation guards already bind project, session, generation, context,
  workspace cursor where applicable, and source ownership. This cycle changes
  selector discovery and public round-trip behavior, not guard strength.
- Planning commits `3161eefc80067a5583cd8db5e663a7e5273263e6`,
  `339517ca67b443b7fb34103ef0f7a3639b3f90b4`, and
  `694dbb78198a16f986a8b7fd817ed682d0f681b5` preserve the superseded-plan and
  reviewed-sequence history inside the cycle range.
- An interrupted worker left uncommitted source/test edits spanning C01 and C02.
  They are unaccepted evidence. Before implementation, the coordinator preserves
  their exact patch under an agent-owned Git provenance/stash resource, restores
  a clean canonical worktree, and records the resource identity. A fresh worker
  establishes RED from clean C01 source before consulting that evidence.

### Constraints and non-goals

- Preserve all 28 MCP operation names, P/I/S/C/T grammar, request-local authority,
  planning-session lifecycle, immutable revisions, and one-MiB result ceiling.
- Preserve sequence declarations as current free-text inputs and persistence as
  exact v10 for this intermediate cycle; P14-C02 exclusively owns typed bindings,
  frozen targets, edit-receipt expansion, prompt/renderer identity, and v11.
- Do not change issue, verification, error classification, dashboard, profile,
  deadline/conformance, installed-skill, `no-mcp/`, raw-parser, dependency,
  feature, MSRV, version, cachebuster, or public Rust front-door behavior.
- Add no compatibility selector, numeric alias, migration, dependency, feature,
  process supervisor, external installation, or `unsafe`.
- Every accepted implementation hunk must be recreated or independently justified
  by the fresh worker after behavior-revealing RED; the interrupted patch is never
  accepted merely because it compiles or resembles the desired result.

## Impacts

| Concern | Classification |
| --- | --- |
| MCP operation names | unchanged |
| Document search/read requests and concise output | breaking: UUIDv7 `section_id` replaces ordinal locator for section selection |
| Guarded edit input | existing UUIDv7 contract retained and made publicly discoverable |
| Sequence declarations and prompt/renderers | unchanged; owned by C02 |
| Persistence | unchanged exact v10; C02 owns v11 |
| Dependencies/features/MSRV/versions | unchanged |
| Documentation | focused MCP/help text only when required by the changed public selector |
| Unsafe | repository-owned Rust remains free of executable `unsafe` |

## Tasks

### T1 Expose stable UUID selectors and guarded public round trips

- Files/area: document search/read command inputs, `search.rs`, `read_output.rs`,
  `concise_output.rs`, MCP schema/help/tool registry, and exact focused document
  unit/MCP/runtime-contract tests. The request-filter test and every positive raw
  document-read or continuation fixture in the existing conformance scenario
  module own exact production-wire parity. The conformance contract fixture owns
  source-derived descriptor and compact-help expectations for the two changed
  document commands. Guarded edit command and `lifecycle.rs` routing may change
  only when the fixed public state matrix exposes a C01-owned defect. Do not edit
  prompt, renderer, sequence, event, replay, database-family, dashboard, issue, or
  verification code.
- Intended outcome: section search rows, outline rows, body frames, section-read
  requests, and continuations use lowercase UUIDv7 `section_id`; title rows use
  `outline`; outline rows expose parent UUID or `root`; numeric, heading, and body
  text never select a section. The returned identity completes one public guarded
  edit/readback in every drafting-capable state.
- RED evidence:
  - through the public command boundary, show current output exposes an ordinal
    but no copyable UUID, that baseline numeric section read succeeds, and that
    copying the same ordinal into an edit is rejected for the expected UUID
    identity mismatch;
  - add focused framing/continuation cases for root, child, archived-policy, body
    chunk, page reduction, UUID-only section read, and post-change numeric-selector
    rejection; prove RED because the baseline rejects UUID reads and still accepts
    numeric reads;
  - before production change, add this exact state/operation/readback matrix and
    prove every row fails at public identity acquisition:

    | Drafting-capable state | Operation | Public readback |
    | --- | --- | --- |
    | initial planning draft | replace active section | body contains replaced content at new draft basis |
    | concurrent replacement draft | move active section | outline reports new parent and order |
    | eligible candidate withdrawal returned to drafting | archive active section | default read rejects it; archived-policy read returns the same UUID |
    | planning-review changes requested | restore fixture-archived section | default read returns the same UUID as active |
    | direct-reopen draft | replace active section | body contains replaced content at new draft basis |

  - prove candidate-review immutability and stale, wrong-source, wrong-generation,
    and numeric identities remain rejection paths rather than matrix successes;
  - prove test-built request deserialization rejects retired `locator` exactly as
    production does; run the real `fast` conformance tier and prove its positive
    raw document reads are RED where they still send that retired field.
- Acceptance:
  - the exact P14-S03.1 grammars and field names are used with unchanged UTF-8,
    ordering, counted-body, paging, continuation integrity, and byte accounting;
  - active and permitted archived UUID reads work; malformed, unknown, wrong
    source, and numeric inputs fail closed without disclosing unrelated sections;
  - every fixed matrix row obtains identity only from public search/read, preserves
    atomic session/generation/context/workspace/ownership guards, and observes the
    specified result on the returned immutable draft basis;
  - returning an unpublished session produces a usable next planning prompt;
    candidate review stays immutable and exact accepted retries stay deterministic;
  - schemas/help and runtime contract retain exactly 28 operation names, expose no
    second selector, and add no C02-owned receipt or renderer field;
  - direct, test-built, and raw release-transport requests share the exact
    `section_id` wire contract; every positive raw read copies a public
    search-derived UUID, `locator` remains only in explicit rejection input, and
    descriptor and compact-help expectations match the changed public commands.
- Exact commands:
  - `cargo test --offline --locked document`
  - `cargo test --offline --locked read_output`
  - `cargo test --offline --locked concise_output`
  - `cargo test --offline --locked planning_session`
  - `cargo test --offline --locked direct_reopen`
  - `cargo test --offline --locked mcp_tests::document_tools`
  - `cargo test --offline --locked mcp_tests::planning_session`
  - `cargo test --offline --locked mcp_tests::router_schema`
  - `cargo test --offline --locked document_search_wire_input_rejects_legacy_locator`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `PISCT_CONFORMANCE_SCENARIO=concise-document-evidence-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture`
  - `cargo fmt --check`
- Dependencies: reviewed specification and sequence only.
- Intended commit: `feat(coordination)!: expose stable section selectors` with a
  `BREAKING-CHANGE:` trailer naming the concise document grammar and request-field
  replacement.

## Completion

Cycle acceptance requires the task range and fresh task review clean, status
`complete`, a clean holistic review of the exact cycle range, and these final
commands on the reviewed head:

```sh
cargo fmt --check
cargo test --offline --locked document
cargo test --offline --locked read_output
cargo test --offline --locked concise_output
cargo test --offline --locked planning_session
cargo test --offline --locked direct_reopen
cargo test --offline --locked mcp_tests::document_tools
cargo test --offline --locked mcp_tests::router_schema
cargo test --offline --locked document_search_wire_input_rejects_legacy_locator
cargo test --offline --locked --test coordination_runtime_contract
PISCT_CONFORMANCE_SCENARIO=concise-document-evidence-transport cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin pisct-mcp
git diff --check 3d3f0afa45b132e846de3dccdc74367a1bb7c528..HEAD
pisct_c01_paths=$(git diff --name-only 3d3f0afa45b132e846de3dccdc74367a1bb7c528..HEAD) || exit 1
pisct_c01_disallowed=$(printf '%s\n' "$pisct_c01_paths" | rg -v '^(plans/(cycles/p14-mcp-operability-corrections-c01-operable-coordination-surface|sequences/p14-mcp-operability-corrections)\.md|src/coordination/(command_boundary|concise_output|document|document_tests|direct_reopen_tests|lifecycle|mcp|mcp_filter_tests|read_output|role|search|tests|tool_registry)\.rs|src/coordination/mcp_tests/(document_tools|planning_session|router_schema)\.rs|tests/(coordination_runtime_contract|conformance/(contract|scenarios))\.rs)$')
pisct_c01_inventory_status=$?
test "$pisct_c01_inventory_status" -eq 0 -o "$pisct_c01_inventory_status" -eq 1
test -z "$pisct_c01_disallowed"
test -n "$(git ls-files --cached --others --exclude-standard -- '*.rs' | sed -n '1p')"
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_c01_unsafe_status=$?; test "$pisct_c01_unsafe_status" -eq 1; fi
```

The changed-path allowlist is exact and excludes C02 declaration/prompt/renderer/
event/replay/family work and every later-cycle boundary. The unsafe scan fails on
every textual match and scan error across tracked and nonignored untracked Rust;
compiler-enforced Clippy independently forbids unsafe code.

After the clean reviewed candidate is published and its authority-remote SHA is
read back, record zero role-owned Cargo/test/MCP/Node processes, perform the
required post-publication Cargo workspace cleanup, record its result, and hand
C02 the stable public selector/guard grammar plus the exact remote SHA. Failure
of cleanup blocks the handoff without invalidating the published candidate.
