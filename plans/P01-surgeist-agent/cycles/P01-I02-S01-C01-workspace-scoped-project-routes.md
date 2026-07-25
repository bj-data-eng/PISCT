# C01 Workspace-Scoped Project Routes

## Header

- Cycle ID: `P01/I02/S01/C01`
- Owning repository: `surgeist-agent`
- Status: `complete`
- Cycle base: `d1b8c629803e30f3b5954b1ec4657348963c55df`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I02-dashboard-project-routing.md`
- Specification revision: `P01/I02/V01`
- Specification digest:
  `sha256:a27b1893878a85857f3edb01f1dace96908d5c7f3e3f7ae0cea6a662dc0c46c9`
- Specification commit: `7637003219cbf2222162a6d578ad79de73ee13d7`
- Specification sections:
  `I02-O1`, `I02-N1`, `I02-E1`, `I02-B1`, `I02-R1`, `I02-S1`,
  `I02-T1`, `I02-C1`, and `I02-X1`
- Sequence: telemetry entity `P01/I02/S01`; this one-task sequence has no
  separate sequence document.
- Bounded outcome: dashboard project URLs, selection, state, coordination runs,
  and activity are scoped by both workspace ID and project path, with one tested
  dependency-free production routing helper.

## Boundary

### Non-Goals

- No dashboard visual redesign, telemetry mutation, MCP change, snapshot-shape
  change, frontend framework, package dependency, or build step.
- No compatibility route, global project lookup, general router, or retained
  alternate selection model.
- No change outside dashboard assets and serving tests, README route facts, and
  the plugin cache identity required for installation.

### Current Evidence

- Both `surgeist-agent` and `surgeist-generator` contain `P01`.
- Selecting a project currently produces
  `?view=current&project=P01`, deleting the workspace selector.
- Reload resolution, active project buttons, collapse keys, coordination-run
  filters, and activity subject assembly compare project paths without closing
  over workspace identity.
- Existing dashboard tests exercise loopback binding only.
- Node is already available; the implementation requires only its built-in test
  runner and CommonJS loader.

### Constraints And Decisions

- The exact helper path, UMD/CommonJS export, eight-function API, value schemas,
  sentinels, ordering, normalization cases, and predicate semantics are fixed by
  `P01/I02/V01`.
- The helper is the production implementation. Tests do not duplicate its
  selection algorithm.
- `assets/dashboard.html` must consume the helper loaded from the exact route;
  a correct but unused helper is a failed implementation.
- `src/dashboard.rs` may add only `/dashboard-routing.js`; existing dashboard,
  snapshot, health, method, and loopback behavior stays unchanged.
- Workspace ordering uses ECMAScript UTF-16 relational ordering.
- Unknown URL parameters, path, and fragment survive normalization.
- Existing dependencies, Rust `1.97`, locked/offline operation, and absolute
  no-unsafe rules remain unchanged.

## Impacts

| Area | Classification |
| --- | --- |
| Dashboard behavior | Correct project and project-derived state become workspace-scoped |
| Local HTTP | Add one read-only static `/dashboard-routing.js` route |
| JavaScript | Add one dependency-free classic UMD/CommonJS production helper and Node built-in test |
| Rust API/data | Unchanged |
| MCP protocol | Unchanged |
| Persistence | Unchanged |
| Documentation | README lists the complete local HTTP route surface |
| Plugin | Cache identity changes so installation contains the reviewed assets |
| Safety/MSRV | Unchanged; no unsafe and Rust `1.97` |

## Tasks

### T01 Scope Dashboard Project Routes By Workspace

- Path: `P01/I02/S01/C01/T01`
- Files/area: `assets/dashboard-routing.js`, `assets/dashboard.html`,
  `src/dashboard.rs`, `tests/dashboard-routing.test.cjs`, `README.md`, and
  `.codex-plugin/plugin.json`.
- Outcome: every project-sensitive dashboard operation and URL uses the
  workspace/project pair, while invalid input normalizes deterministically and
  no foreign same-path project data leaks into coordination or activity views.
- RED evidence:
  1. Add the production-helper Node test first and prove the missing helper or
     baseline path-only behavior fails duplicate-`P01` selection/reload,
     compound active/key state, malformed URL normalization, run filtering, and
     activity filtering.
  2. Add dashboard HTTP tests and prove `/dashboard-routing.js` or its HTML
     linkage is absent.
  3. Reproduce the supplied live URL and record that selecting one workspace's
     `P01` omits `workspace` or reloads the other workspace.
- Acceptance:
  - `assets/dashboard-routing.js` implements exactly the frozen eight-function
    API and value contracts in `P01/I02/V01`.
  - The page loads the served helper before application code and delegates every
    specified routing, state, run, and activity operation to it.
  - Project URLs contain one workspace and one project selector; workspace URLs
    contain one workspace selector and no project selector.
  - Every empty, missing, invalid, repeated, and unrelated URL case normalizes
    exactly as specified.
  - Duplicate `P01` values have isolated active state, hierarchy state,
    coordination runs, handoffs, candidates, and activity.
  - Rust route/linkage tests and Node production-helper tests cover every
    specification case.
  - README documents `/dashboard-routing.js`; plugin cache identity is refreshed
    and validates without marketplace edits or installation.
  - Existing full Rust tests, dashboard visuals, read-only/loopback behavior,
    MCP/persistence behavior, Clippy, format, MSRV, and no-unsafe gates pass.
- Exact commands:

  ```sh
  node --test tests/dashboard-routing.test.cjs
  cargo test --offline --locked --all-targets dashboard
  cargo test --offline --locked --all-targets
  cargo fmt --check
  cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
  cargo build --offline --locked --release --bin surgeist-agent-mcp
  python3 /Users/codex/.codex/skills/.system/plugin-creator/scripts/validate_plugin.py .
  ```

- Dependencies: none.
- Intended commit: `fix(dashboard): scope project routes by workspace`

## Completion

Cycle acceptance requires:

1. T01 satisfies the exact task contract and receives a clean independent
   Terra/high task review.
2. Coordinator reruns every exact task command and the repository final gates.
3. The candidate plugin is installed from the exact reviewed commit.
4. The live loopback dashboard is loaded with duplicate `P01` workspaces.
5. Selecting and reloading each `P01` preserves the exact workspace/project URL,
   selected navigation, coordination runs, and activity.
6. A fresh Terra/high holistic reviewer returns clean for the full cycle range.

Final commands:

```sh
node --test tests/dashboard-routing.test.cjs
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
python3 /Users/codex/.codex/skills/.system/plugin-creator/scripts/validate_plugin.py .
if matches=$(rg -n 'unsafe[[:space:]]*(fn|trait|impl|extern)|unsafe[[:space:]]*\{' --glob '*.rs' .); then printf '%s\n' "$matches"; exit 1; else rg_status=$?; test "$rg_status" -eq 1; fi
```

The handoff is the reviewed full candidate SHA on remote `main`, exact command
evidence, installed plugin version, and live duplicate-project routing evidence.
Root integration remains independently owned.
