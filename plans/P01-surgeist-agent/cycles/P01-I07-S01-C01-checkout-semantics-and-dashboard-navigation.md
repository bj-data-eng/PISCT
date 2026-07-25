# P01-I07-S01-C01 Checkout Semantics And Dashboard Navigation

## 1 Header

- Cycle ID: `P01/I07/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: in_progress
- Cycle base: `400e410367332504688c3c76e8c567280d7569e4`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I07-checkout-semantics-and-dashboard-navigation.md`
- Specification revision: `P01/I07/V01`,
  `sha256:ea1399a30c2bb17e3f2c43c422409fa12920cd983957326a475263f97ace0dea`
- Specification clauses: `1` through `21`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I07/S01` is bound to
  `P01/I07/V01`.
- Bounded outcome: one canonical checkout task lifecycle, an atomic schema `8`
  upgrade preserving the installed P01 ledger, and a denser accessible
  workspace-accordion dashboard.

## 2 Boundary

- Implement only the public, MCP, ledger, projection, compact-read,
  history-import-internal, dashboard, test, documentation, skill, and profile
  changes required by `P01/I07/V01`.
- Preserve deterministic hierarchy ordering, dependency eligibility, command
  idempotency, actor-workspace provenance, Git attribution, revisions,
  coordination runs, handoffs, candidates, archive, purge, history-import
  authoring, workspace-qualified routing, and loopback-only serving.
- Preserve every installed P01 event's identity, order, immutable metadata, and
  semantic action through the schema `7` to `8` transaction. Do not open or
  upgrade the installed database during implementation tasks or task review.
- Remove old public and runtime task-coordination vocabulary. Old serialized
  spellings may appear only in the isolated schema `7` upgrade decoder and
  explicit upgrade fixtures.
- Add no runtime, Cargo, or committed npm dependency. The installed Codex
  Browser plugin's Playwright control is authorized only for the
  real-rendering verification specified by `P01/I07/V01`; do not acquire a
  package or browser.
- Replace canonical initiative paths under `specs/` with `initiatives/` and
  replace invented section IDs with ISO 2145 clause numbers in the workflow,
  review, and handoff sources. Do not silently rewrite already reviewed
  historical planning artifacts.
- Do not add a dashboard write control, remove `WorkQueue.next`, change the
  widget, edit another repository, or introduce cloud, CI, hook,
  authentication, authorization, generator, or root-integration work.
- Existing P01/I07 planning files are coordinator-owned. Workers preserve them
  and every unrelated file.
- The authority remote is `origin`, its URL is
  `https://github.com/bj-data-eng/surgeist-agent.git`, and local `main`,
  `origin/main`, and the cycle base agree before implementation.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust public API and SemVer | Breaking request, status variant, and snapshot-field rename. Anticipated incompatible pre-1.0 bump `0.3.0` to `0.4.0`; final classification remains after sprawl review and version closure. |
| MCP API | Breaking replacement of `check_in_next_task` / `check_out_task` with `check_out_next_task` / `check_in_task`. |
| Schema and migration | Atomic schema `7` to `8` ledger/receipt/projection transformation; fresh databases use `8`. |
| Compact reads | Canonical `checked_out`, `task_checked_out`, `task_checked_in`, and checkout-domain output. |
| Dashboard | Bare current `V0x`, `In Progress`, workspace accordions, rail Collapse All, and removal of two surfaces. |
| Documentation | README, server instructions, focused skills/references, and affected profiles use one checkout meaning, `initiatives/`, and ISO 2145 clauses. |
| Dependencies/features | No committed dependency or feature change. Real-browser checks use the already-installed Browser plugin. |
| Generated artifacts | None. Browser screenshots stay ignored under `target/`. |
| MSRV | Preserve Rust `1.97`. |
| Root follow-up | None required for the leaf capability. |
| Safety | All owned Rust remains free of executable `unsafe`; Clippy remains warning-free with `too_many_lines` forced at 100 and no suppression. |

## 4 Tasks

### 4.1 T01 Canonicalize Task Coordination And Upgrade Schema

- Telemetry path: `P01/I07/S01/C01/T01`
- Files and area:
  - `src/model.rs`
  - `src/store.rs`
  - `src/schema_upgrade.rs`
  - `src/workflow.rs`
  - `src/read_output.rs`
  - `src/history_import.rs`
  - `src/history_import_store.rs`
  - `src/mcp.rs`
  - `src/lib.rs`
  - focused in-module Rust tests
- Intended outcome:
  - Replace the public and internal task lifecycle with
    `CheckOutNextTaskRequest`, `CheckInTaskRequest`,
    `TaskStatus::CheckedOut`, and `checked_out_by_workspace_id`.
  - Register only `check_out_next_task` and `check_in_task`; update
    `set_task_state`, schemas, descriptions, errors, compact reads, timeline,
    workflow derivation, and history-import internals.
  - Implement the typed, immediate, rollback-safe schema `7` to `8`
    transformation and direct schema `8` initialization from the exact
    specification.
  - Preserve idempotent replay by transforming task command receipts as well
    as event payloads, kinds, and projection.
  - Keep all old serialized discriminators isolated in the private upgrade
    decoder and focused fixtures. Do not add aliases to live types.
  - Do not edit dashboard assets, README, skills, profiles, crate/plugin
    versions, or planning files.
- RED evidence:
  - Add focused tests whose names begin with `checkout_semantics_` and
    `schema_eight_upgrade_` before source implementation.
  - Run
    `cargo test --offline --locked --lib checkout_semantics_` and
    `cargo test --offline --locked --lib schema_eight_upgrade_`.
  - Record failures caused by absent canonical types/routes and schema
    transformation before making them pass.
  - Run
    `rg --pcre2 -n 'CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b|checked_in_by_workspace_id|check_in_next_task|check_out_task' src --glob '!schema_upgrade.rs'`
    and retain its baseline matches as stale-name RED evidence.
- Acceptance:
  - Every transition, dependency, actor-domain, stale cursor, archive,
    idempotency, queue, timeline, schema, and rollback criterion in the
    specification has a focused passing test.
  - A schema `7` fixture round-trips every required event shape into schema `8`
    while preserving exact observable identity and unrelated authored strings.
  - Fresh and upgraded schema `8` databases rebuild and reopen identically.
  - Full MCP discovery exposes only canonical tools and inlined schemas.
  - `rg` confirms old names occur only in the isolated upgrade decoder and
    explicit upgrade fixtures.
  - Every changed or added function is below 100 lines without suppression.
- Commands:
  - `cargo test --offline --locked --lib checkout_semantics_`
  - `cargo test --offline --locked --lib schema_eight_upgrade_`
  - `cargo test --offline --locked --all-targets`
  - `! rg --pcre2 -n 'CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b|checked_in_by_workspace_id|check_in_next_task|check_out_task' src --glob '!schema_upgrade.rs'`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: none.
- Intended commit: `feat(mcp)!: use checkout task semantics`

### 4.2 T02 Build Workspace Accordion Dashboard

- Telemetry path: `P01/I07/S01/C01/T02`
- Files and area:
  - `assets/dashboard.html`
  - `assets/dashboard-routing.js` only if an existing pure routing helper needs
    a directly related adjustment
  - `src/dashboard.rs` focused static-asset tests
  - `tests/dashboard-routing.test.cjs`
  - `tests/dashboard-ui.test.cjs`
  - `tests/dashboard-fixture.mjs`
  - `tests/fixtures/dashboard-seed-v8.json`
- Intended outcome:
  - Render project and initiative current revisions, sequence adoption, and
    cycle binding as bare canonical `V0x` markers.
  - Render `checked_out` as exact human text `In Progress` and consume
    `checked_out_by_workspace_id`.
  - Remove the entire Next Eligible Work and top Workspace/Project toggle
    surfaces, references, handlers, styles, and responsive rules.
  - Make workspaces collapsible rail accordions with sibling scope-selection
    and disclosure controls, project children, active-route reveal, stable
    render-time state, exact ARIA, and dynamic Collapse All/Expand All.
  - Add the tracked multi-workspace fixture and dependency-free Node UI-state
    tests from the specification.
  - Use exact fixture workspace IDs `dashboard-alpha` and `dashboard-beta`,
    with project paths `P01` and `P02` under each, so browser routes and
    assertions are deterministic.
  - Seed only a disposable Turso database through stdio MCP canonical tools;
    support bounded `verify` and long-running `serve` fixture modes with exact
    process and database cleanup.
  - Do not edit Rust task-state semantics, README, skills, profiles, versions,
    or planning files.
- RED evidence:
  - Add/update Node and Rust assertions for the required DOM, state, and removed
    surfaces before dashboard implementation.
  - Run
    `node --test tests/dashboard-ui.test.cjs`,
    `node --test tests/dashboard-routing.test.cjs`, and the focused
    `cargo test --offline --locked --lib dashboard::tests`.
  - Record failures caused by missing accordions, stale controls, and old
    presentation.
- Acceptance:
  - DOM/unit tests prove exact labels, revision choice, routing, accordion
    state, disclosure behavior, and removed IDs/listeners.
  - `node tests/dashboard-fixture.mjs verify` proves that the tracked seed
    reaches the normal dashboard snapshot through MCP, Turso, and HTTP without
    direct database access.
  - The installed Browser plugin procedure passes at desktop and mobile
    viewports, leaves both screenshots under `target/dashboard-browser/`,
    reports no console/network failure, and cleans up its tab, process, route,
    and temporary database.
  - Screenshot inspection shows a dense, readable, non-overlapping layout with
    the active project visible and no empty gap from removed surfaces.
  - Existing widget and routing behavior remain passing.
- Browser gate:
  1. Start `node tests/dashboard-fixture.mjs serve` in a PTY and capture the
     emitted loopback URL.
  2. With the already-installed Browser plugin, open
     `<url>?workspace=dashboard-beta&project=P02&view=current` at `1440x900`.
  3. Assert the selected `P02` belongs to `dashboard-beta`, revision markers
     contain only `V0x`, checked-out status reads `In Progress`, removed
     controls are absent, and console/network logs are clean.
  4. Activate rail `Collapse All`, prove all project groups are hidden,
     activate `Expand All`, prove all four project rows are visible, and save
     `target/dashboard-browser/desktop.png`.
  5. Resize to `390x844`, repeat selected-route, accordion, overflow, console,
     and network checks, and save `target/dashboard-browser/mobile.png`.
  6. Inspect both screenshots for overlap, truncation, density, and hierarchy;
     close the tab; send Ctrl-C to the fixture process; wait for clean exit and
     its `CLEANED` confirmation.
- Commands:
  - `cargo test --offline --locked --lib dashboard::tests`
  - `node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs`
  - `node tests/dashboard-fixture.mjs verify`
  - `node tests/dashboard-fixture.mjs serve` followed by the exact Browser gate
    above
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T01`.
- Intended commit: `feat(dashboard): streamline workspace navigation`

### 4.3 T03 Codify Checkout Coordination

- Telemetry path: `P01/I07/S01/C01/T03`
- Files and area:
  - `README.md`
  - `skills/coordination/SKILL.md`
  - `skills/workflow/SKILL.md`
  - affected files under `skills/workflow/references/`
  - `skills/workflow/scripts/validate_plan_document.py`
  - affected role profiles under `.codex/agents/`
  - focused source tests that assert server instructions or tool roster text
- Intended outcome:
  - Define checkout as reservation and check-in as return everywhere an agent
    can discover or execute task coordination.
  - Replace the tool sequence, status, checkout-domain field, event meaning,
    schema version, database inventory, compact grammar labels, MCP roster, and
    recovery wording with the canonical specification.
  - Preserve the coordinator-only writer discipline, fresh queue reads,
    dependency and scope checks, no lease/worker identity, assignment
    continuation, task review occupancy, and check-in safety proof.
  - Keep detailed schema-upgrade mechanics in README/source documentation, not
    role prompts that do not need them.
  - Replace canonical `specs/` paths with `initiatives/`; codify ISO
    2145-compliant headings for every P/I/S/C/T planning document; and replace
    section-ID requests with exact clause-number requests across planning,
    reviews, handoffs, and completion reports.
  - Preserve canonical `P/I/S/C/T/V` telemetry identifiers and the prohibition
    on separate task plan files.
  - Do not edit dashboard assets, Rust behavior beyond narrow text-roster
    assertions, versions, or planning files.
- RED evidence:
  - Update exact textual contract assertions before documentation/source text
    changes where such assertions exist.
  - Run focused MCP/server-instruction tests.
  - Run
    `rg --pcre2 -n 'check_in_next_task|check_out_task|checked_in_by_workspace_id|CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b' README.md skills .codex/agents`
    and
    `rg -n 'plans/Pnn-<project-slug>/specs/|/specs/Pnn-Inn|section IDs' skills/workflow`
    to retain exact stale-contract RED evidence.
- Acceptance:
  - README, server instructions, affected skills/references, and profiles state
    one unambiguous lifecycle and exact current tool names.
  - Workflow source contains no canonical `specs/` path or invented
    specification section-ID requirement.
  - Exact ISO 2145 rules cover title, divisions, subdivisions, one-based
    sibling order, no leading zero, and no terminal full stop.
  - The current directive, initiative document, and cycle plan comply, and all
    internal paths and digests resolve.
  - The focused validator ignores fenced-code headings, rejects malformed
    heading depth/order/identity, and accepts all three current P01/I07
    planning documents.
  - Every changed skill passes `quick_validate.py`.
  - No stale live-workflow name remains outside the schema-upgrade decoder and
    explicit migration fixtures.
  - Prompt size grows only where necessary to replace the contract; no copied
    schema-upgrade procedure is added to focused worker/reviewer skills.
- Commands:
  - `cargo test --offline --locked --lib mcp::tests`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow`
  - `python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/P01-checkout-dashboard-directive.md plans/P01-surgeist-agent/initiatives/P01-I07-checkout-semantics-and-dashboard-navigation.md plans/P01-surgeist-agent/cycles/P01-I07-S01-C01-checkout-semantics-and-dashboard-navigation.md`
  - `! rg --pcre2 -n 'check_in_next_task|check_out_task|checked_in_by_workspace_id|CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b' README.md skills .codex/agents`
  - `! rg -n 'plans/Pnn-<project-slug>/specs/|/specs/Pnn-Inn|section IDs' skills/workflow`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `git diff --check`
- Dependencies: `T01`.
- Intended commit: `docs(workflow): codify checkout coordination`

## 5 Completion

Cycle acceptance:

1. Every product criterion in `P01/I07/V01` applicable before version closure
   is proven against source, typed schemas, Turso upgrade/replay, compact
   output, dashboard behavior, README, skills, and profiles.
2. The exact cycle range contains only P01/I07 planning, implementation, tests,
   documentation, and status transitions.
3. Every task review and the complete cycle holistic review are `CLEAN`.
4. The installed P01 database remains unopened by the new binary until the
   cycle is published and all final pre-upgrade telemetry writes are complete.
5. Canonical workflow source uses `initiatives/`, ISO 2145 clauses, and exact
   clause references without changing the telemetry hierarchy.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/dashboard-routing.test.cjs tests/dashboard-ui.test.cjs tests/widget_bridge.test.mjs
node tests/dashboard-fixture.mjs verify
cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
git diff --check
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow
python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/P01-checkout-dashboard-directive.md plans/P01-surgeist-agent/initiatives/P01-I07-checkout-semantics-and-dashboard-navigation.md plans/P01-surgeist-agent/cycles/P01-I07-S01-C01-checkout-semantics-and-dashboard-navigation.md
! rg --pcre2 -n 'CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b|checked_in_by_workspace_id|check_in_next_task|check_out_task' src --glob '!schema_upgrade.rs'
! rg --pcre2 -n 'check_in_next_task|check_out_task|checked_in_by_workspace_id|CheckInNextTask|CheckOutTask|\bCheckedIn\b|\bchecked_in\b' README.md skills .codex/agents
! rg -n 'plans/Pnn-<project-slug>/specs/|/specs/Pnn-Inn|section IDs' skills/workflow
```

Build and scan the explicit all-owned-Rust manifest:

```sh
owned_rust_manifest=target/surgeist-owned-rust-files.txt
{ git ls-files '*.rs'; git ls-files --others --exclude-standard '*.rs'; } | sort -u > "$owned_rust_manifest"
test -s "$owned_rust_manifest"
unsafe_matches=0
while IFS= read -r owned_rust_file; do
  if rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{' "$owned_rust_file"; then
    unsafe_matches=1
  fi
done < "$owned_rust_manifest"
test "$unsafe_matches" -eq 0
```

Run the exact T02 Browser gate after the terminating commands and retain both
screenshots as holistic-review evidence.

Landing, review, publication, whole-crate sprawl review, SemVer closure, plugin
installation, installed schema upgrade, direct MCP readback, and live dashboard
inspection follow the installed focused Surgeist skills. The leaf candidate
requires no root integration handoff.
