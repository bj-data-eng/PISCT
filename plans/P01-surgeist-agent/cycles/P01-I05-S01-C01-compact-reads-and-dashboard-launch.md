# C01 Compact Reads And Dashboard Launch

## Header

- Cycle ID: `P01/I05/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: complete
- Cycle base: `eabd3913802326761e12eeb3acbeefb7a418130a`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I05-compact-reads-and-dashboard-launch.md`
- Specification revision: `P01/I05/V01`,
  `sha256:b7add5340c44b564003ec4bea578d8d4eac8280e65fcb19abed270c1b242d2ec`
- Specification sections: `I05-O1`, `I05-N1`, `I05-E1`, `I05-B1`,
  `I05-F1`, `I05-F2`, `I05-A1`, `I05-W1`, `I05-S1`, `I05-T1`,
  `I05-C1`, and `I05-X1`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I05/S01` is bound to
  `P01/I05/V01`.
- Bounded outcome: every agent-facing read tool defaults to its exact compact
  text contract, exposes complete typed JSON only through `format: "json"`,
  uses `get_workspaces` as its sole workspace-discovery name, and launches the
  service-owned loopback dashboard through the bounded MCP launcher.

## Boundary

- Implement only the read representation, public request/result naming, MCP
  routes and schemas, local dashboard launch bridge, widget behavior, focused
  tests, README, server instructions, and affected bundled skills specified by
  `P01/I05/V01`.
- Preserve Turso storage, ledger events, projection queries, hierarchy and
  scheduling semantics, Git-attribution semantics, import application,
  mutation responses, dashboard HTTP routes, and loopback binding.
- Do not add a compatibility alias, response negotiation outside `format`, new
  dependency, feature, cloud path, arbitrary command or URL input, shell
  invocation, production-visible test hook, generated artifact, CI rule, Git
  hook, or root integration change.
- Derive summary and JSON representations from one validated result object.
  Do not issue a second store query for summary mode.
- Existing untracked canonical I05 planning artifacts are coordinator-owned.
  Workers preserve them and all unrelated files.
- The installed non-mutating skill validator is available at
  `/Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py`;
  its dependencies are present and both affected skills pass before editing.
- The authority remote is `origin`, its URL is
  `https://github.com/bj-data-eng/surgeist-agent.git`, and local `main`,
  `origin/main`, and the cycle base agree before implementation.

## Impacts

| Concern | Cycle impact |
| --- | --- |
| Public API and SemVer | Breaking: `list_workspaces`, `ListWorkspacesRequest`, and `WorkspaceList` are removed; compact text becomes the default successful representation for every read tool. Additive: `ReadFormat`, `GetWorkspacesRequest`, `WorkspacesResult`, `OpenDashboardRequest`, and `launch_dashboard`. Final SemVer classification occurs after the required initiative sprawl review. |
| Dependencies and features | No new dependency or feature. Use existing Rust standard library, Tokio time/channel facilities, RMCP, Serde, Schemars, and Serde JSON. |
| Generated artifacts | None. Source, HTML, tests, README, and bundled skills are owned files. |
| Documentation and examples | Update README tool and representation contracts, MCP server instructions, `skills/coordination/SKILL.md`, and `skills/history-import/SKILL.md`. |
| MSRV | Preserve Rust `1.97`. |
| Root follow-up | None in this cycle. The published leaf candidate may be handed to root separately. |
| Safety | All owned Rust remains free of executable `unsafe`; no lint allowance or expectation may suppress `clippy::too_many_lines`. |

## Tasks

### T01 Remove Oversized-Function Exceptions

- Telemetry path: `P01/I05/S01/C01/T01`
- Files and area:
  - `src/history_import_store.rs`
  - `src/mcp.rs`
  - `src/store.rs`
  - focused existing characterization tests
- Intended outcome:
  - Split every function currently carrying
    `#[expect(clippy::too_many_lines)]` into named, responsibility-bounded
    helpers below the 100-line threshold.
  - Remove every `clippy::too_many_lines` expectation without changing storage,
    import, MCP error, projection, replay, or test behavior.
  - Preserve local dataflow and error ordering; do not introduce a generic
    abstraction merely to reduce physical lines.
- RED evidence:
  - Baseline `cargo test --offline --locked --all-targets` passes `109` tests at
    cycle base.
  - `rg -n 'clippy::too_many_lines' src` returns fourteen existing expectation
    matches.
  - The no-match assertion `! rg -n 'clippy::too_many_lines' src` therefore
    fails before refactoring. Treat that failed assertion as the structural RED
    condition; existing tests remain the behavior characterization oracle.
- Acceptance:
  - The forced Clippy command passes with no expectation or allowance for
    `clippy::too_many_lines`.
  - All `109` baseline tests and any mechanically necessary focused tests pass.
  - No public API, SQL statement, event ordering, error code/message,
    transaction boundary, or observable result changes.
- Commands:
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `! rg -n 'clippy::too_many_lines' src`
- Dependencies: none.
- Intended commit: `refactor(code): split oversized functions`

### T02 Compact Read Model And Renderer

- Telemetry path: `P01/I05/S01/C01/T02`
- Files and area:
  - `src/model.rs`
  - `src/commit_message.rs`
  - `src/history_import.rs`
  - `src/read_output.rs` (new)
  - `src/lib.rs`
  - `src/mcp.rs` (public type references and request fixtures only)
  - `src/store.rs` (read request fixtures only)
  - `src/history_import_tests.rs` (read request fixtures only)
  - focused in-module tests
- Intended outcome:
  - Add public `ReadFormat` with `summary` and `json`.
  - Add optional `format` to all nine read request types and add the typed
    `OpenDashboardRequest`.
  - Replace workspace-discovery public Rust names with
    `GetWorkspacesRequest` and `WorkspacesResult`; remove the old names.
  - Implement one crate-owned compact response abstraction and the exact,
    lossless field encoder/decoder from `I05-F1`.
  - Implement deterministic summary renderers for every result type and exact
    record grammar in `I05-F2`, including archive distinctions, repository
    identity, import timestamps, run nesting, empty strings, sentinels, and
    final-newline behavior.
  - Update existing read request literals and MCP type references only as
    required for the public request fields and final workspace Rust names to
    compile. The input schema may expose `format` as the direct consequence of
    the typed request field. Keep route names, output selection, annotations,
    output schemas, store calls, and live MCP response behavior unchanged until
    `T03`; do not add a temporary request type or compatibility alias.
  - Keep formatter functions and tests below the configured 100-line function
    threshold without lint suppression.
- RED evidence:
  - Add focused `compact_read_*` tests first.
  - Run `cargo test --offline --locked --lib compact_read`.
  - Record failures caused by the absent format model, encoder, renamed
    workspace types, and summary records rather than fixture or setup failure.
- Acceptance:
  - Every exact formatter fixture in `I05-T1` passes.
  - Encoding round-trips all specified escapes, boundary whitespace, literal
    sentinels, and a present empty string; malformed encodings are rejected.
  - JSON serialization of existing result objects is unchanged apart from the
    intentional workspace result type name.
  - Public reexports contain only the final names.
- Commands:
  - `cargo test --offline --locked --lib compact_read`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
- Dependencies: `T01`.
- Intended commit: `feat(mcp)!: add compact read representations`

### T03 Compact MCP Routes And Agent Guidance

- Telemetry path: `P01/I05/S01/C01/T03`
- Files and area:
  - `src/mcp.rs`
  - `src/read_output.rs`
  - `README.md`
  - `skills/coordination/SKILL.md`
  - `skills/history-import/SKILL.md`
- Intended outcome:
  - Register `get_workspaces` and remove `list_workspaces` completely from the
    live MCP/Rust/documentation surface.
  - Return exactly one text block and no `structuredContent` by default for all
    nine read tools.
  - Return complete typed `structuredContent` and no duplicate text for
    `format: "json"`.
  - Preserve fully inlined discovery input and JSON-mode output schemas and
    reject unknown format values at the RMCP parameter boundary.
  - Keep domain and protocol failure behavior unchanged.
  - Teach server instructions and focused skills to select the smallest
    sufficient summary read and request JSON only when required data is absent.
  - Keep MCP route helpers and tests structurally bounded; split code into
    owned modules rather than enlarging an already broad function.
- RED evidence:
  - Add route-level `compact_mcp_*` tests first for the renamed tool, both
    formats, content shape, exact output, schema inlining, unknown format, and
    old-name absence.
  - Run `cargo test --offline --locked --lib compact_mcp`.
  - Record the expected failures against the current JSON-only routes and old
    tool name.
- Acceptance:
  - All nine read routes pass omitted-format, explicit-summary, explicit-JSON,
    exact-output, and schema assertions.
  - Tool discovery contains `get_workspaces`, excludes `list_workspaces`, and
    contains no `$ref` or unknown nested schemas.
  - README, server instructions, and affected focused skills use only the final
    tool name and exact format contract.
  - Mutation tools and their result shapes remain unchanged.
- Commands:
  - `cargo test --offline --locked --lib compact_mcp`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/history-import`
  - `rg -n '[[:blank:]]+$|TODO|TBD|FIXME|\?\?\?' README.md skills/coordination/SKILL.md skills/history-import/SKILL.md`
- Dependencies: `T02`.
- Intended commit: `feat(mcp)!: default reads to compact summaries`

### T04 Bounded Dashboard Launcher And Widget

- Telemetry path: `P01/I05/S01/C01/T04`
- Files and area:
  - `src/dashboard_launch.rs` (new)
  - `src/mcp.rs`
  - `src/lib.rs`
  - `assets/widget.html`
  - `tests/widget_bridge.test.mjs`
  - `README.md`
- Intended outcome:
  - Add argument-free `launch_dashboard` with the exact schema, annotations,
    platform command mapping, service-owned URL boundary, success record, and
    structured failure contracts in `I05-A1`.
  - Own the child process on a private launcher thread, bound the normal wait to
    10 seconds and cleanup acknowledgement to one additional second, and retain
    child ownership in the background reaper when necessary.
  - Make the widget call `launch_dashboard`, correlate `OPENED` to its hydrated
    loopback URL, serialize clicks, display exact failures, and permit retry.
  - Remove `ui/open-link`, `window.open`, anchor navigation, caller launch
    arguments, and false success.
- RED evidence:
  - Update the production-script Node test and add focused Rust launcher tests
    before implementation.
  - Run `node --test tests/widget_bridge.test.mjs` and
    `cargo test --offline --locked --lib dashboard_launch`.
  - Record failures that demonstrate the current host link acknowledgment and
    missing launcher lifecycle.
- Acceptance:
  - Widget tests cover summary and JSON hydration, rejection, one call per
    click, no URL argument, exact success correlation, visible failure, retry,
    and complete removal of `ui/open-link`.
  - Rust tests cover platform selection, unknown argument rejection,
    annotations, exact URL, success, opener failure, timeout, all cleanup
    classifications, unsupported target, and absence of widget metadata.
  - No arbitrary URL, program, argument, shell, dependency, or
    production-visible test hook is introduced.
- Commands:
  - `node --test tests/widget_bridge.test.mjs`
  - `cargo test --offline --locked --lib dashboard_launch`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings`
- Dependencies: `T03`.
- Intended commit: `fix(widget): launch local dashboard through MCP`

## Completion

Cycle acceptance:

1. Every `I05-C1` criterion is proven against the final MCP router, source
   models, formatter tests, production widget script, README, and affected
   focused skills.
2. `list_workspaces`, `ListWorkspacesRequest`, and `WorkspaceList` remain only
   in immutable historical planning evidence.
3. All task reviews and the complete cycle holistic review are `CLEAN`.
4. The exact cycle range contains only I05 planning, implementation, tests,
   documentation, and administrative status transitions.

Task and holistic reviews follow `$surgeist-agent:workflow`
`references/canonical-gate.md` Section 4 and
`references/review-rubrics.md` Sections 6 and 7. Landing, push, readback, and
resource cleanup follow `references/canonical-gate.md` Section 5. Initiative
closure follows its Sections 5.1 and 5.2 together with the focused sprawl and
versioning skills.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
node --test tests/dashboard-routing.test.cjs tests/widget_bridge.test.mjs
cargo clippy --offline --locked --all-targets -- -F unsafe-code -F clippy::too_many_lines -D warnings
! rg -n 'clippy::too_many_lines' src
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
git diff --check
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/coordination
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/history-import
rg -n '[[:blank:]]+$|TODO|TBD|FIXME|\?\?\?' README.md skills/coordination/SKILL.md skills/history-import/SKILL.md
git ls-files -co --exclude-standard -- '*.rs'
git ls-files -co --exclude-standard -z -- '*.rs' | xargs -0 rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'
git ls-files -co --exclude-standard -z -- . ':(exclude)plans/**' | xargs -0 rg -n --hidden 'list_workspaces|ListWorkspacesRequest|WorkspaceList'
```

The unsafe and obsolete-name searches must return no executable-unsafe or live
API matches respectively. The manifest includes tracked and non-ignored
untracked files. Canonical and historical planning artifacts are semantic
evidence rather than live API surfaces and are the only excluded path family in
the obsolete-name search. The writing scan must return no matches, and both
already-installed skill-validator calls must pass.

Required handoff:

- Publish the reviewed cycle candidate to authority remote `origin/main`.
- Read back local `main`, `origin/main`, and remote `main`; prove the candidate
  is reachable and all three refs agree.
- Because this is I05's only cycle, run the required whole-crate sprawl review
  and SemVer/version synchronization before declaring the initiative complete.

Unresolved blockers: none.
