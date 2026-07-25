# P01/I08 Sprawl Review

## 1 Scope

- initiative: `P01/I08`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed SHA: `61966fab3c2d4aa2b4291e236567e1690eb42689`
- reviewer ID: `019f997f-ca1d-7311-b007-0123251d28bd`
- result: `COMPLETE`
- prior report:
  `plans/P01-surgeist-agent/P01-I09-sprawl-review.md`
- earlier referenced report:
  `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`
- limitations: none

## 2 Inventory

- Rust production and module tests (`src/`): 29 files, 26,932 lines
- Dashboard and UI assets (`assets/`): 3 files, 3,299 lines
- Node tests and fixture (`tests/`): 6 files, 1,912 lines
- Bundled skills, references, and validation script (`skills/`): 33 files,
  4,289 lines
- Agent profiles (`.codex/agents/`): 7 files, 88 lines
- Plugin manifest (`.codex-plugin/`): 1 file, 39 lines
- Cargo manifest, lockfile, and MCP registration: 3 files, 2,827 lines
- Plans and retained reports (`plans/`): 18 files, 4,859 lines
- Repository policy, documentation, and ignore config: 3 files, 518 lines
- Total owned tracked surface: 103 files, 44,763 lines
- Excluded: `.git`, `target/`, Cargo registry and dependencies, vendor roots,
  and generated output; no owned generated-output root is declared

## 3 Commands

- `git rev-parse HEAD && git status --short && git branch --show-current &&
  git rev-parse main && git rev-parse origin/main`: passed; clean `main`,
  `HEAD`, local `main`, and `origin/main` equal the reviewed SHA
- `git ls-remote origin refs/heads/main`: passed; observed remote `main`
  equals the reviewed SHA
- `git ls-files -z | tr '\0' '\n'` and the corresponding `wc -l` inventory:
  completed for the full owned file set
- Structural `rg` surveys and full inspection of public boundaries,
  initiative-touched modules, store facade and children, test support,
  Node and UI surfaces, skills, profiles, manifests, plans, `README.md`,
  `AGENTS.md`, and tooling: completed
- `git diff --find-renames --name-status
  37eabe09dabe399165bf0f84f2467909e0068e92..61966fab3c2d4aa2b4291e236567e1690eb42689`:
  inspected the private store-module and test reorganization
- `rg -n 'clippy::too_many_lines|#!\[allow\(|#\[allow\(' --glob '*.rs'
  --glob 'Cargo.toml' .`: no owned allowance or expectation; the configured
  threshold remains 100 lines
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
  clippy::too_many_lines -D warnings`: passed
- `python3 skills/workflow/scripts/validate_plan_document.py
  plans/P01-surgeist-agent/initiatives/P01-I08-storage-responsibility-modules.md
  plans/P01-surgeist-agent/cycles/P01-I08-S01-C01-storage-responsibility-modules.md`:
  passed
- `git diff --check && git diff --cached --check`: passed
- Coordinator final evidence at the reviewed SHA: 171 Rust tests, 27 Node
  tests, dashboard-fixture verification, formatting, release build, CLI
  smoke tests, and the explicit executable-unsafe scan passed

## 4 Prior Reconciliation

- `plans/P01-surgeist-agent/P01-I09-sprawl-review.md`, opportunity 1:
  `resolved`; `src/store.rs` is now a 1,091-line facade declaring private
  `command`, `projection`, `purge`, and `read` modules, with
  responsibility-based tests in `src/store/tests/`. The former 9,774-line
  co-location no longer exists. Narrow `pub(super)` sharing and retained
  `crate::store` projection reexports preserve the specified internal
  boundary.
- `plans/P01-surgeist-agent/P01-I07-sprawl-review.md`, opportunity 1:
  `resolved`; P01/I09 was the current baseline and the same I08 split resolves
  its carried finding.

## 5 Opportunities

None.

## 6 Escalations

None.
