# C01 Guarded Workspace Purge

## Header

- Cycle ID: `P01/I06/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: complete
- Cycle base: `5081828e21c8ec9a375bccf755d7539adcf8d732`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I06-guarded-workspace-purge.md`
- Specification revision: `P01/I06/V01`,
  `sha256:d3590881d0898d67234a13824816ca22d90c86d1bef0cf34b7652ec8d8e1b337`
- Specification sections: `I06-O1`, `I06-N1`, `I06-E1`, `I06-B1`,
  `I06-M1`, `I06-M2`, `I06-S1`, `I06-S2`, `I06-F1`, `I06-A1`,
  `I06-T1`, `I06-I1`, `I06-P1`, `I06-D1`, and `I06-C1`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I06/S01` is bound to
  `P01/I06/V01`.
- Bounded outcome: one exact, incarnation-and-cursor-guarded MCP operation
  atomically removes a complete workspace ledger and projection without
  changing any retained workspace or deleting installed data during the cycle.

## Boundary

- Implement only the workspace-incarnation cursor contract, public purge model,
  transactional store operation, MCP route and failures, focused tests, README,
  server instructions, and coordination skill specified by `P01/I06/V01`.
- Preserve schema version `7`, dependencies, compact summary grammar, dashboard
  behavior, every retained-workspace event, ordinary command semantics, import,
  archive, correction, task, attribution, handoff, and scheduling behavior.
- Do not add per-entity deletion, live-data purge, a tombstone, purge event,
  command ID, actor field, compatibility type, optional incarnation, database
  migration, dependency, dashboard purge control, direct-SQL instruction, cloud
  path, authentication, authorization, CI rule, or Git hook.
- Keep the exact required `WorkspaceCursor` field and treat it as a breaking
  public change. Do not preserve the old JSON or Rust construction shape.
- Purge preparation and recovery use full cursor JSON. Compact cursor output
  remains the exact two-identity-and-sequence record already documented.
- Existing P01/I06 planning files are coordinator-owned. Workers preserve them
  and every unrelated file.
- The authority remote is `origin`, its URL is
  `https://github.com/bj-data-eng/surgeist-agent.git`, and local `main`,
  `origin/main`, and the cycle base agree before implementation.

## Impacts

| Concern | Cycle impact |
| --- | --- |
| Public API and SemVer | Breaking: required `workspace_incarnation` on public `WorkspaceCursor`. Additive: purge request, result, store operation, MCP route, and one domain error. Anticipated incompatible pre-1.0 line `0.2.0` to `0.3.0`; final classification follows the initiative sprawl review. |
| Dependencies and features | No dependency or feature changes. Use existing Turso, Tokio, UUID, Serde, Schemars, and RMCP facilities. |
| Schema and migration | Preserve schema version `7`; no schema, index, trigger, or migration change. |
| Generated artifacts | None. |
| Documentation and examples | Update README, server instructions, and `skills/coordination/SKILL.md`. |
| MSRV | Preserve Rust `1.97`. |
| Dashboard | No UI, HTTP route, or snapshot change. |
| Root follow-up | None required for the leaf capability. |
| Safety | All owned Rust remains free of executable `unsafe`; Clippy remains warning-free with `too_many_lines` forced at 100 and no suppression. |

## Tasks

### T01 Expose Non-Reusable Workspace Incarnation

- Telemetry path: `P01/I06/S01/C01/T01`
- Files and area:
  - `src/model.rs`
  - `src/store.rs`
  - `src/read_output.rs`
  - `src/mcp.rs` cursor fixtures and exact cursor route tests only
  - affected in-module tests
- Intended outcome:
  - Add required public `workspace_incarnation: String` to
    `WorkspaceCursor`.
  - Derive it from the first event ID in the requested workspace, selected by
    lowest global sequence.
  - Preserve the exact compact cursor summary while exposing the required field
    in full JSON and its inlined output schema.
  - Keep unknown-workspace behavior and every other cursor field unchanged.
  - Do not add purge request, store deletion, route, or documentation yet.
- RED evidence:
  - Add focused tests named with `workspace_cursor_incarnation` before source
    implementation.
  - Run
    `cargo test --offline --locked --lib workspace_cursor_incarnation`.
  - Record failures caused by the absent first-event identity and JSON field,
    while the exact-summary assertion remains the behavior oracle.
- Acceptance:
  - Full cursor JSON returns the canonical lowercase hyphenated UUID of the
    first workspace event.
  - Later workspace writes change the cursor but not the incarnation.
  - Two independently created workspaces have distinct incarnations.
  - Summary output is byte-for-byte unchanged.
  - The cursor output schema is fully inlined and requires the new field.
- Commands:
  - `cargo test --offline --locked --lib workspace_cursor_incarnation`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
- Dependencies: none.
- Intended commit: `feat(mcp)!: expose workspace incarnation`

### T02 Purge One Complete Workspace Atomically

- Telemetry path: `P01/I06/S01/C01/T02`
- Files and area:
  - `src/model.rs`
  - `src/store.rs`
  - `src/lib.rs`
  - focused model and store tests
- Intended outcome:
  - Add the exact authored and normalized purge request, canonical UUID
    incarnation wrapper, exact confirmation invariant, public purge result, and
    front-door reexports from `I06-M1`.
  - Add the dedicated writer-serialized, contention-retried, immediate Turso
    transaction from `I06-S1`.
  - Validate existence, incarnation, and cursor inside every attempt; count and
    delete the complete target partition; synchronize the projection marker;
    audit retained dependencies; and commit or roll back as one unit.
  - Add the semantic incarnation-mismatch store error without registering the
    MCP route.
  - Keep every function below 100 lines through responsibility-bounded helpers,
    without a generic administration framework.
- RED evidence:
  - Add the `workspace_purge_*` model/store tests from `I06-T1` before
    implementation.
  - Run `cargo test --offline --locked --lib workspace_purge`.
  - Record failures caused by missing normalization, purge transition, deletion
    evidence, rollback, rebuild, recreation, and reused-cursor protection.
- Acceptance:
  - Exact confirmation accepts every workspace ID valid at the live command
    boundary, including embedded TAB, LF, and CR, and rejects the specified
    invalid values.
  - The full-partition fixture deletes every target ledger/projection family
    with exact counts and preserves a second workspace byte-for-byte.
  - Unknown, stale, incarnation-mismatch, contention, and audit failures leave
    no partial deletion.
  - Reopen/rebuild is stable after deleting the highest event.
  - A recreated workspace with a reused numeric cursor rejects the old
    incarnation-bound request.
  - No schema or dependency change occurs.
- Commands:
  - `cargo test --offline --locked --lib workspace_purge`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
- Dependencies: `T01`.
- Intended commit: `feat(store)!: purge complete workspaces atomically`

### T03 Expose And Document Guarded Purge

- Telemetry path: `P01/I06/S01/C01/T03`
- Files and area:
  - `src/mcp.rs`
  - `README.md`
  - `skills/coordination/SKILL.md`
  - focused MCP tests
- Intended outcome:
  - Register exactly one `purge_workspace` route with the exact typed schemas,
    destructive/non-idempotent annotations, bounded success result, and
    structured failure mapping from `I06-A1`.
  - Add `workspace_incarnation_mismatch` with exact non-retryable details while
    preserving existing workspace errors.
  - Update server instructions, README, and the coordination skill with exact
    preparation, confirmation, postcondition, and uncertain-result recovery.
  - Require an explicit user instruction naming an installed workspace before
    live purge and keep direct Turso access forbidden.
  - Do not add another hard-delete route, summary format, dashboard control, or
    compatibility surface.
- RED evidence:
  - Add the focused MCP `workspace_purge_*` tests from `I06-T1` before route
    implementation.
  - Run `cargo test --offline --locked --lib workspace_purge`.
  - Record failures caused by the missing route, schemas, annotations,
    structured error, and result.
- Acceptance:
  - Discovery exposes exact required request fields and complete output fields
    with no `$ref` or unknown schemas.
  - Success returns only the typed bounded result.
  - Invalid input, unknown workspace, stale cursor, replaced incarnation, and
    internal failures retain the specified MCP boundary.
  - Tool roster contains no per-entity hard-delete operation.
  - README, server instructions, and coordination skill define one consistent
    workflow and no direct database procedure.
  - Coordination skill validation and deterministic writing checks pass.
- Commands:
  - `cargo test --offline --locked --lib workspace_purge`
  - `cargo test --offline --locked --all-targets`
  - `node --test tests/widget_bridge.test.mjs`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination`
  - `! rg -n '[[:blank:]]+$|TO[D]O|TB[D]|FIXM[E]|\?{3}' README.md skills/coordination/SKILL.md`
- Dependencies: `T02`.
- Intended commit: `feat(mcp)!: expose guarded workspace purge`

## Completion

Cycle acceptance:

1. Every `I06-C1` criterion applicable before publication and versioning is
   proven against source, the full MCP router, Turso behavior, README, and the
   coordination skill.
2. The exact cycle range contains only P01/I06 planning, implementation, tests,
   documentation, and administrative status transitions.
3. Every task review and the complete cycle holistic review are `CLEAN`.
4. No installed workspace is purged during implementation, review,
   verification, publication, installation, or smoke testing.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/dashboard-routing.test.cjs tests/widget_bridge.test.mjs
cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
git diff --check
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination
! rg -n '[[:blank:]]+$|TO[D]O|TB[D]|FIXM[E]|\?{3}' README.md skills/coordination/SKILL.md plans/P01-surgeist-agent/P01-workspace-purge-directive.md plans/P01-surgeist-agent/initiatives/P01-I06-guarded-workspace-purge.md plans/P01-surgeist-agent/cycles/P01-I06-S01-C01-guarded-workspace-purge.md
```

Landing, task review, holistic review, remote publication, initiative sprawl
review, version closure, plugin installation, and readback follow the installed
focused Surgeist skills. The leaf candidate requires no root integration
handoff in this cycle. A live workspace purge remains outside this cycle and
requires a later explicit instruction naming its exact workspace ID.
