# C01 Effective Repository Import Contract

## Header

- Cycle ID: `P01/I01/S01/C01`
- Owning repository: `surgeist-agent`
- Status: `complete`
- Cycle base: `f1e360d5c8cd440c5e289a0dcdd6d0d8690da2bc`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I01-repository-history-import.md`
- Specification revision: `P01/I01/V01`
- Specification digest:
  `sha256:daaedee90101e48d6b5a361c492ab9d803f82dafc641fcbe36dd7c89597a7e97`
- Specification commit: `e20288359a4e459c1a00fe3458c9ee1d3cc9e09d`
- Specification sections:
  `I01-O1`, `I01-N1`, `I01-E1`, `I01-B1`, `I01-M1`, `I01-S1`, `I01-H1`,
  `I01-T1`, `I01-A1`, `I01-V1`, `I01-D1`, `I01-U1`, `I01-R1`,
  `I01-C1`, and `I01-X1`
- Sequence: telemetry entity `P01/I01/S01`; this is the specification's
  one-cycle, single-repository sequence and has no separate sequence document.
- Bounded outcome: Codex receives fully concrete MCP schemas, repository-history
  manifests contain no authored timestamp metadata, Git-derived timestamps are
  resolved and replayable, and a fresh Terra/high reviewer can preview a
  164-commit import using the installed plugin without inspecting source for JSON
  shape.

## Boundary

### Non-Goals

- No manifest builder, export tool, planning-document parser, or workspace
  inference.
- No cloud Turso behavior, Git fetch, hook, CI, release automation, or SemVer
  policy.
- No compatibility parser, event adapter, migration path, or retained alternate
  manifest representation.
- No unrelated dashboard, coordination lifecycle, commit-validator, or visual
  change.

### Current Evidence

- `rmcp` and Schemars generate complete schemas containing local `$defs` and
  `$ref`, while this Codex client's active declarations expose referenced values
  as `unknown`.
- `src/mcp.rs` currently proves only that selected schema words occur somewhere
  in serialized JSON.
- `HistoryGitCommitInput` currently accepts caller-authored
  `GitSourceMetadata`; the resolver copies it without verification.
- Local Git accepts one bounded `git log --no-walk=unsorted
  --format='%H %at %ct' --stdin` query and returns the full commit ID plus author
  and committer Unix timestamps for an arbitrary input set.
- General command replay already checks an existing workspace-scoped
  `command_id` before cursor and payload preparation; import-specific evidence
  must prove that Git-derived timestamps preserve that behavior.

### Constraints And Resolved Decisions

- Rust request and result types remain the only authored schema source.
- Route schemas are structurally expanded once at tool-router construction.
  Expansion preserves `$ref` siblings and rejects missing, unsupported, or cyclic
  internal references as an internal invariant.
- Manifest format is exactly `3`; authored import structs reject unknown fields.
- Resolved Git timestamps are signed Unix epoch milliseconds and use checked
  seconds-to-milliseconds conversion.
- Git verification remains bounded per repository and never spawns one process
  per commit.
- Persisted import-event shape and local database schema advance together to
  schema `7`; development installation starts from a fresh local database.
- The focused `history-import` skill owns import procedure. README owns stable
  user-facing repository facts. Neither duplicates the complete workflow.
- Existing dependencies, features, Rust `1.97`, public crate boundary, and
  absolute no-unsafe rule remain unchanged.

## Impacts

| Area | Classification |
| --- | --- |
| Public API | Breaking: remove authored `GitSourceMetadata`; expose required resolved Git timestamp metadata and manifest format `3` |
| MCP protocol | Breaking local schema and manifest contract; all route input and output schemas become self-contained |
| Persistence | Local database schema `7`; resolved import events contain Git-derived timestamp metadata |
| Dependencies/features | Unchanged |
| Generated artifacts | None |
| Skills/docs | Update only `skills/history-import/SKILL.md` and `README.md` for format `3`, timestamp ownership, and retry behavior |
| MSRV | Remains Rust `1.97` |
| Root follow-up | None; root may later promote the reviewed leaf candidate independently |
| Safety | All owned Rust remains free of `unsafe` |

## Tasks

### T01 Inline Effective Tool Schemas

- Path: `P01/I01/S01/C01/T01`
- Files/area: `src/mcp.rs` and its tracked tests.
- Outcome: every registered route presents self-contained input and output
  schemas with concrete nested arrays, objects, enums, descriptions, and required
  fields.
- RED evidence:
  1. Add a recursive registered-route test that rejects `$ref` or `$defs`; prove
     it fails on the baseline route schemas.
  2. Add focused structural traversal from history-import `manifest.projects`
     through nested tasks plus representative participant, transition,
     replacement, plan, effect, and event values; prove the baseline exposes a
     reference instead of the required concrete shape.
- Acceptance:
  - Route construction expands local definitions without handwritten duplicate
    tool schemas.
  - Reference siblings are retained.
  - Missing, external, or cyclic references cannot silently become untyped.
  - Every registered input and output schema passes recursive structural checks.
  - Existing annotations, request handling, result serialization, and route set
    remain unchanged.
- Exact commands:

  ```sh
  cargo test --offline --locked --all-targets tool_schemas_are_fully_inlined
  cargo test --offline --locked --all-targets history_import_schema_exposes_nested_manifest_types
  cargo test --offline --locked --all-targets mcp::tests
  cargo fmt --check
  cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
  ```

- Dependencies: none.
- Intended commit: `fix(mcp): inline effective tool schemas`

### T02 Make Git The Timestamp Authority

- Path: `P01/I01/S01/C01/T02`
- Files/area: `src/history_import.rs`, `src/history_import_store.rs`,
  `src/history_import_tests.rs`, `src/store.rs`, `src/lib.rs`, focused MCP/schema
  tests affected by format `3`, `README.md`, `skills/history-import/SKILL.md`,
  and `.codex-plugin/plugin.json` for the installed candidate cachebuster.
- Outcome: authored import data contains no timestamp/source metadata; bounded
  local Git verification produces required author and committer timestamps in
  preview, digest, persisted event, replay, documentation, and the installed
  client contract.
- RED evidence:
  1. Add serialization tests proving format `2`, unknown fields, and authored
     `source` metadata are currently accepted or fail to produce the required
     format `3` rejection.
  2. Create a real commit with distinct author and committer dates; prove the
     baseline preview cannot return both Git-owned millisecond values.
  3. Add focused parser tests for malformed, duplicate, missing, non-integer, and
     overflowing Git timestamp output; prove the parser contract is absent.
  4. Add an import retry test that deletes the source repository after apply;
     prove the identical command must return the original event without Git and
     a differing command ID payload must conflict.
- Acceptance:
  - `HistoryGitCommitInput` contains exactly action, target path, repository, and
    commit SHA.
  - Public authored import structs reject unknown fields and require format `3`.
  - One bounded repository query resolves complete, unique author and committer
    timestamps with deterministic repairable failures.
  - Preview plans expose documented `git_author_time_ms` and
    `git_committer_time_ms`; digest and event replay preserve them.
  - `source_time_ms` and generic source metadata are absent from public and
    persisted final contracts.
  - Byte-identical retries preserve the original response without Git; differing
    command reuse conflicts before Git or writes.
  - Local schema is `7`; README and focused installed skill match the final
    contract without workflow duplication.
  - The candidate plugin version is cache-busted, validated, and ready for the
    coordinator's local installation.
- Exact commands:

  ```sh
  cargo test --offline --locked --all-targets history_import
  cargo test --offline --locked --all-targets end_to_end_import_handles_164_commits_in_one_apply
  cargo test --offline --locked --all-targets identical_history_import_retry_does_not_consult_git
  cargo test --offline --locked --all-targets
  cargo fmt --check
  cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
  python3 /Users/codex/.codex/skills/.system/plugin-creator/scripts/validate_plugin.py .
  for skill in skills/*; do python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py "$skill"; done
  ```

- Dependencies: `T01` completed.
- Intended commit:
  `feat(telemetry)!: derive Git import timestamps` with the required
  `BREAKING-CHANGE` trailer.

## Completion

Cycle acceptance requires:

1. Both tasks satisfy their exact acceptance criteria and receive clean,
   independent task reviews.
2. The candidate plugin is installed from its exact committed local source after
   the schema `6` development database is removed.
3. A fresh Terra/high reviewer first uses only the installed
   `$surgeist-agent:history-import` skill and effective MCP declarations to author
   and successfully preview the specified 164-commit manifest in an isolated
   workspace. It does not inspect implementation source for JSON shape before
   reporting the exercise result.
4. This client's declarations contain no `unknown` for any registered nested
   input or output covered by the schema contract.
5. The retry, replay, malformed Git metadata, rollback, concurrency, direct
   attribution, recursive review, local-only, dashboard, and commit-validator
   regressions remain green.

### Preserved RED Evidence

At detached baseline `8333e4a8596e0bef3cb6135579b4f7b30db33a42`,
test-only versions of the two T01 contract checks produced:

- `cargo test --offline --locked --all-targets tool_schemas_are_fully_inlined -- --nocapture`
  exited `101` after reporting registered `$defs` and `$ref` values, including
  `preview_repository_history_import/inputSchema/properties/manifest`.
- `cargo test --offline --locked --all-targets history_import_schema_exposes_nested_manifest_types -- --nocapture`
  exited `101` because `manifest` was only
  `{"$ref":"#/$defs/AuthoredRepositoryHistoryImport",...}` and did not expose
  concrete `projects`.

The same named checks pass in the completed T01 projection.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
python3 /Users/codex/.codex/skills/.system/plugin-creator/scripts/validate_plugin.py .
for skill in skills/*; do python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py "$skill"; done
if matches=$(rg -n 'unsafe[[:space:]]*(fn|trait|impl|extern)|unsafe[[:space:]]*\{' --glob '*.rs' .); then printf '%s\n' "$matches"; exit 1; else rg_status=$?; test "$rg_status" -eq 1; fi
```

The required handoff is the reviewed full candidate SHA on remote `main`, exact
command evidence, installed plugin version, realistic exercise verdict, and a
note that root integration is independently owned. A missing authorized local
tool, failed check, non-clean review, source-dependent exercise, unresolved
`unknown`, or inability to reset the development database is a blocker.
