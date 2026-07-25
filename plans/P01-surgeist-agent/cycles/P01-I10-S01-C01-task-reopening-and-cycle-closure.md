# P01-I10-S01-C01 Task Reopening And Explicit Cycle Closure

## 1 Header

- Cycle ID: `P01/I10/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: in_progress
- Cycle base: `50db5d1e48492a6d741328e38f0dacd47fabf5aa`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I10-task-reopening-and-cycle-closure.md`
- Specification revision: `P01/I10/V01`,
  `sha256:95f362d603b04252662b52f8ec85bd3c2423de9aafe4ae6ea1027b54fc5d9855`
- Specification clauses: `1` through `13`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I10/S01` is bound to
  `P01/I10/V01`.
- Bounded outcome: make completed task work reopenable, preserve dependency and
  review invalidation atomically, permit task append until explicit closure,
  and expose one schema-nine lifecycle through the MCP server, local dashboard,
  README, and focused coordination guidance.

## 2 Boundary

- Implement only specification clauses `1` through `13` in `surgeist-agent`.
- Preserve the append-only event ledger, current Git attribution and
  supersession history, canonical paths, coordinator-only writes, stale-cursor
  and idempotency behavior, local-only Turso boundary, and existing public crate
  front door.
- Add exactly `reopen_task`, `record_cycle_review`, and `close_cycle`; add no
  alias, generic state setter, cycle reopen, direct database path, or alternate
  compact grammar.
- Keep repository-history import format `3`. Closed subtrees are exact-reuse
  only; changed open reviews carry resolved invalidations in the persisted
  import event.
- Upgrade schema `8` to `9` atomically and create fresh stores at `9`. Existing
  cycles migrate open.
- Retain Rust `1.97`, current dependencies and features, and zero executable
  `unsafe`.
- The dashboard remains loopback-only and read-only. It gains lifecycle and
  review presentation, not mutation controls.
- The installed coordination database remains unopened by implementation
  workers and reviewers. Tests use in-memory or disposable databases.
- Existing planning files outside P01/I10 and unrelated repository content are
  coordinator-owned and remain untouched.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust public API | Existing `src/lib.rs` exports remain exact |
| MCP | Three additive mutations, additive JSON cycle evidence, intentional seven-field compact `C` record |
| Persistence | Schema `9`; exact atomic schema-eight upgrade; no event or attribution deletion |
| History import | Format `3` unchanged; closed subtree is exact-reuse only |
| Dashboard | Read-only complete/review-invalidated/closed presentation |
| Dependencies and features | Unchanged |
| Generated artifacts | None |
| Documentation | README and focused coordination/workflow authority only |
| MSRV | Preserve Rust `1.97` |
| Root follow-up | None |
| Safety | All owned Rust remains free of executable `unsafe` |
| SemVer | Anticipated minor; final classification follows canonical initiative closure |

## 4 Tasks

### 4.1 T01 Persist Reopenable Cycle Lifecycle

- Telemetry path: `P01/I10/S01/C01/T01`
- Files and area:
  - `src/model.rs`
  - `src/store.rs`
  - `src/store/command.rs`
  - `src/store/projection.rs`
  - `src/store/read.rs`
  - `src/workflow.rs`
  - `src/schema_upgrade.rs`
  - focused files under `src/store/tests/`
- Intended outcome:
  - Add the authored/normalized commands, review and closure models, exact JSON
    snapshots, three events, cycle phase, and replay-safe invalidation vector
    from specification clauses `4` through `8`.
  - Implement `reopen_task` preparation over transitive dependency closure,
    rejecting checked-out or blocked dependents and persisting the exact
    completed dependent set.
  - Return the target and persisted dependent set to pending while preserving
    identity, dependency rows, event history, and Git attribution.
  - Record and replace current cycle reviews, invalidate exact review sequences,
    and close only a non-empty fully completed roster against one valid clean
    review, identical commit, and validated publication attestation.
  - Enforce the live closed-cycle mutator behavior for add, rebase, task state,
    entity administration, Git recording, review, closure, archive
    presentation, and supersession.
  - Create schema `9`, implement atomic schema-eight migration, and make replay
    and projection audit prove review/closure consistency.
- RED evidence:
  - Add focused tests that first fail because completion has no reopen command,
    `add_task` rejects complete cycles, cycle reviews and closure do not exist,
    and schema-eight stores do not expose schema-nine columns.
  - Include branching and transitive dependencies, a checked-out and blocked
    dependent rejection, no-active-task review rejection, archived incomplete
    closure rejection, and exact event-payload assertions.
- Acceptance:
  - Every transition and failure in specification clauses `4`, `5`, and `6`
    is enforced atomically.
  - Current review replacement and invalidation retain earlier ledger events.
  - Reopen preserves every direct Git attribution and dependency edge.
  - Active closed cycles report `closed`; archived closed cycles report
    `archived` and return to `closed` after restore.
  - Schema-eight migration preserves all existing tables and rows, leaves cycles
    open, rolls back on failure, and reopens as schema `9`.
  - Full ledger rebuild produces the same task, review, closure, and cursor
    projection.
- Commands:
  - `cargo test --offline --locked --lib store::tests`
  - `cargo test --offline --locked --lib schema_upgrade::tests`
  - `cargo test --offline --locked --lib workflow::tests`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --lib -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: none.
- Intended commit: `feat(coordination): model reopenable cycle lifecycle`

### 4.2 T02 Guard Bulk History And Attribution Changes

- Telemetry path: `P01/I10/S01/C01/T02`
- Files and area:
  - `src/history_import.rs`
  - `src/history_import_store.rs`
  - `src/history_import_tests.rs`
  - `src/store/command.rs`
  - `src/store/projection.rs`
  - `src/store/read.rs`
  - focused Git-attribution and projection tests under `src/store/tests/`
- Intended outcome:
  - Resolve deterministic review invalidations for every reviewed open cycle
    changed by one format-three import and persist them in
    `RepositoryHistoryImported`.
  - Permit only exact cycle/task/dependency/current-attribution reuse beneath a
    closed cycle; reject every create or update in that subtree during preview
    and apply.
  - Repeat closure validation inside apply so a close after preview rejects the
    complete write.
  - Resolve zero, one, or two open-cycle invalidations for Git supersession while
    allowing audited retirement, replacement, or movement from or into closed
    cycles without invalidating closed evidence.
- RED evidence:
  - Add failing preview/apply tests for task create, cycle/task update,
    dependency change, and attribution create beneath a closed cycle.
  - Add failing replay tests for an import that changes multiple reviewed open
    cycles and supersession across open/open, open/closed, and closed/closed
    scopes.
- Acceptance:
  - Closed-subtree reuse is effect-free and produces no review invalidation.
  - Every prohibited closed-subtree manifest returns structured issues in
    preview and no partial event or projection in apply.
  - Open-cycle import invalidation order is deterministic and replay consumes
    only the persisted vector.
  - Git supersession follows specification clauses `4.5`, `5.5`, and `7`
    without weakening direct-record closure guards.
- Commands:
  - `cargo test --offline --locked --lib history_import_tests`
  - `cargo test --offline --locked --lib store::tests::git_attribution`
  - `cargo test --offline --locked --lib store::tests::projection_and_replay`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --lib -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T01`.
- Intended commit: `feat(import): preserve closed cycle boundaries`

### 4.3 T03 Expose Review And Closure State

- Telemetry path: `P01/I10/S01/C01/T03`
- Files and area:
  - `src/mcp.rs`
  - `src/read_output.rs`
  - `src/dashboard.rs`
  - `assets/dashboard.html`
  - `tests/dashboard-routing.test.cjs`
  - `tests/dashboard-ui.test.cjs`
  - `tests/widget_bridge.test.mjs`
  - `tests/dashboard-fixture-lifecycle.test.mjs`
  - `tests/dashboard-fixture.mjs`
  - `tests/fixtures/dashboard-seed-v8.json`, renamed for schema `9`
- Intended outcome:
  - Expose the three exact mutation tools with fully inlined request schemas,
    precise annotations, path-based diagnostics, and no obsolete route.
  - Emit the exact seven-field compact cycle record and exact nested JSON review
    and closure evidence from specification clause `8`.
  - Update server instructions and schema/roster assertions to make completion,
    review validity, publication attestation, and closure discoverable.
  - Render complete, clean/not-clean, invalidated, closed, and archived-closed
    states in the existing dense read-only dashboard without route, accordion,
    workspace, project, or widget regressions.
- RED evidence:
  - Update exact tool-roster, schema, compact-output, JSON, dashboard-fixture,
    and UI assertions before implementation.
  - Prove the existing six-field cycle record and dashboard state model fail the
    new expectations.
- Acceptance:
  - MCP schemas expose every field and enum directly and return structured
    lifecycle failures.
  - Summary output has exactly the specified field order and no duplicate JSON.
  - JSON preserves nullability and field names exactly.
  - Desktop and mobile dashboard views distinguish lifecycle states without
    overlap, truncation, stale route selection, console errors, or failed
    requests.
- Commands:
  - `cargo test --offline --locked --lib mcp::tests`
  - `cargo test --offline --locked --lib read_output::tests`
  - `cargo test --offline --locked --lib dashboard::tests`
  - `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs`
  - `node tests/dashboard-fixture.mjs verify`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --lib -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T02`.
- Intended commit: `feat(mcp): expose cycle review and closure`

### 4.4 T04 Codify Reopening And Closure Discipline

- Telemetry path: `P01/I10/S01/C01/T04`
- Files and area:
  - `README.md`
  - `skills/coordination/SKILL.md`
  - `skills/workflow/SKILL.md`
  - directly affected files under `skills/workflow/references/`
  - deterministic skill and plan validators
- Intended outcome:
  - Replace README schema-eight and terminal-completion descriptions with the
    exact schema-nine lifecycle, commands, events, compact grammar, migration,
    and persistence inventory.
  - Teach focused coordination guidance when reopening/appending invalidates a
    review, how active dependent work blocks reopening, what closure attests,
    which administrative corrections remain, and why later source work uses a
    new cycle.
  - Reference rather than duplicate canonical task-review, holistic-review,
    status, publication, and remote-readback procedure.
  - Keep worker/reviewer prompts focused; add no migration internals or
    coordinator mutation procedure to roles that do not own them.
- RED evidence:
  - Update exact textual assertions before source guidance.
  - Retain stale-contract searches for schema-eight, terminal-completion, and
    six-field compact-cycle wording in live guidance.
- Acceptance:
  - README, coordination skill, workflow authority, and directly affected
    references agree with the T03 server instructions and state one
    non-conflicting lifecycle.
  - Every changed skill passes `quick_validate.py`.
  - Prompt growth is limited to command/state facts required by the new
    lifecycle; no copied review or publication workflow is added.
  - No obsolete live schema or completion-as-closure statement remains outside
    exact migration history.
- Commands:
  - `cargo test --offline --locked --lib mcp::tests`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow`
  - `python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/P01-task-reopening-and-cycle-closure-directive.md plans/P01-surgeist-agent/initiatives/P01-I10-task-reopening-and-cycle-closure.md plans/P01-surgeist-agent/cycles/P01-I10-S01-C01-task-reopening-and-cycle-closure.md`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T03`.
- Intended commit: `docs(workflow): codify reopenable cycle lifecycle`

## 5 Completion

Cycle acceptance:

1. Every criterion in `P01/I10/V01` is observable through source, typed MCP
   schemas, event replay, schema migration, compact and JSON reads, history
   import, Git correction, dashboard state, README, and focused skills.
2. Each task has focused RED/GREEN evidence and a clean independent task review.
3. The complete cycle range has clean final checks and a clean independent
   holistic review.
4. The final exact reviewed commit is published and remotely read back before
   `close_cycle` records the matching publication attestation.
5. Existing events, dependencies, and Git attribution remain auditable, and
   every schema-eight cycle remains open after migration.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs tests/dashboard-fixture-lifecycle.test.mjs
node tests/dashboard-fixture.mjs verify
cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/P01-task-reopening-and-cycle-closure-directive.md plans/P01-surgeist-agent/initiatives/P01-I10-task-reopening-and-cycle-closure.md plans/P01-surgeist-agent/cycles/P01-I10-S01-C01-task-reopening-and-cycle-closure.md
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow
git diff --check
```

Build and scan the complete owned-Rust manifest using the canonical executable
`unsafe` pattern from the workflow gate. The scan must inspect tracked and
untracked non-ignored `*.rs` files and return no match.

The leaf completion report is the publication-attestation artifact recorded by
`close_cycle`. No root or sibling handoff is required.
