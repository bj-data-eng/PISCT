# P01/I11 Sprawl Review

## 1 Scope
- status: `REPORT`
- initiative_path: `P01/I11`
- repository: `/Users/codex/Development/surgeist-agent`
- reviewed_sha: `647211d6d880ed7c9f0475d7ceced92d99b05d9e`
- parent_reviewer_id: `F488DECF-7C55-481E-84AA-430A6BADED1B`
- leaf_reviewer_ids: `none`
- prior_report_paths: `plans/P01-surgeist-agent/P01-I11-sprawl-review.md`, `plans/P01-surgeist-agent/P01-I10-sprawl-review.md`

## 2 Inventory
One coherent parent partition covered all 118 tracked Surgeist-owned files (52,645 physical lines); no leaf partition was needed. Its complete union was:

- Rust production code and inline tests: `src/**` (30 files, 31,444 lines), including the public front door, MCP adapter, domain model and normalization, ledger facade, command preparation, projection, reads, purge, schema migration, history import, compact output, dashboard server and launcher, and focused storage/import tests.
- Dashboard and UI assets: `assets/**` (3 files, 3,356 lines), with their direct Rust providers and Node consumers.
- Node tests and fixture support: `tests/**` (6 files, 2,112 lines), including dashboard fixture lifecycle, routing, UI, and widget-bridge coverage.
- Bundled skills, references, and repository tooling: `skills/**` (36 files, 4,860 lines), including the Clippy configuration-resolution owner, sprawl-review contract, plan validator, and their consumer boundaries.
- Agent profiles: `.codex/agents/**` (8 files, 107 lines), including the bounded sprawl sub-reviewer profile.
- Plugin and runtime configuration: `.codex-plugin/plugin.json`, `.mcp.json`, `Cargo.toml`, and `Cargo.lock` (4 files, 2,866 lines).
- Plans and retained reports: `plans/**` (28 files, 7,270 lines), including the I11 V01/V02 planning evidence, completed cycles, and assigned report baseline.
- Repository policy, documentation, and ignore configuration: `AGENTS.md`, `README.md`, and `.gitignore` (3 files, 630 lines).

Excluded as non-owned refactor targets: `.git/`, `target/`, dependency and build caches, vendor roots, and generated output. No separately owned generated-output root exists.

The structural survey verified the public module boundary; the private store `command`, `projection`, `purge`, and `read` responsibility modules; domain-specific command preparation and projection transition families; read assembly; history import; schema upgrade; serialization; dashboard routing and launch; and focused Rust and Node test support. The `61492db3c3be98f7cdf6afdeb5552cce4a600ee8..647211d6d880ed7c9f0475d7ceced92d99b05d9e` initiative range changes 26 owned policy, skill, profile, plan, manifest, lockfile, and documentation files, but no Rust, UI, or test implementation surface. Repeated validation, conversion, transition, query, fixture, and dispatch families retain domain-specific inputs or outputs; no behavior-preserving shared extraction boundary with demonstrated drift risk was found.

## 3 Commands
- `git rev-parse HEAD && git status --porcelain=v1 --untracked-files=all`: passed; the intake worktree was clean with no untracked residue and HEAD was `647211d6d880ed7c9f0475d7ceced92d99b05d9e`.
- `printf 'CLIPPY_CONF_DIR=%s\\n' "${CLIPPY_CONF_DIR-unset}"; printf 'CARGO_MANIFEST_DIR=%s\\n' "${CARGO_MANIFEST_DIR-unset}"; cargo metadata --offline --locked --no-deps --format-version 1;` plus the ordered ancestor config inventory: passed. Configuration-resolution identity for the Required command: cwd `/Users/codex/Development/surgeist-agent-i11-final-sprawl.asgLoo/review`; process `CLIPPY_CONF_DIR` `unset`; Cargo invocation `CARGO_MANIFEST_DIR` `/Users/codex/Development/surgeist-agent-i11-final-sprawl.asgLoo/review`; selected root that manifest directory; searched `/Users/codex/Development/surgeist-agent-i11-final-sprawl.asgLoo/review`, `/Users/codex/Development/surgeist-agent-i11-final-sprawl.asgLoo`, `/Users/codex/Development`, `/Users/codex`, `/Users`, `/`; discovered configuration `none`; effective ownership classes `none`; candidate configuration `none`.
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`: passed under Clippy 0.1.97 with no Required diagnostic.
- Advisory Clippy command: `none`; no lint roster or settings have been adopted.
- `cargo test --offline --locked --all-targets --quiet`: passed; 203 Rust tests passed.
- `node --test tests/*.test.cjs tests/*.test.mjs`: passed; 28 Node tests passed.
- `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/clippy`, `skills/sprawl-review`, and `skills/workflow`: passed.
- `python3 skills/workflow/scripts/validate_plan_document.py` for the I11 initiative, S01 sequence, and C02 plan: passed. The same validator reports the C01 V01 reference mismatch against the current V02 initiative, retained below as historical evidence rather than rewritten.
- `rg -n --glob '*.rs' '#\\[(expect|allow)\\(|\\bunsafe\\b' src`, module/type/function/test-support surveys, duplicate-plumbing surveys, policy-owner/consumer surveys, initiative-diff inspection, and `git diff --check`: completed. The two narrow `#[expect]` markers remain supported (`src/mcp.rs:248` and `src/sha256.rs:112`); there is no source `#[allow]` and no executable unsafe.

## 4 Prior Reconciliation
- `plans/P01-surgeist-agent/P01-I11-sprawl-review.md`: `resolved`; its report recorded no opportunity and reconciled the I10 storage split as resolved. Current source still has `src/store.rs` as a facade over private `command`, `projection`, `purge`, and `read` responsibility modules, and I11 changes no Rust or UI boundary.
- `plans/P01-surgeist-agent/P01-I10-sprawl-review.md`: `resolved`; it recorded no opportunity and its prior I08/I09 storage-split evidence remains satisfied by the same focused store modules and test support. No former monolithic storage boundary remains.

## 5 Opportunities
None.

## 6 Escalations
None.

## 7 Limitations
- Non-material historical-plan limitation: `plans/P01-surgeist-agent/cycles/P01-I11-S01-C01-clippy-policy-maintenance.md` deliberately retains its completed `P01/I11/V01` digest `748c050c3fd6ca2675f33c283a2067ec8bcb5bd129843a1b0ad9386dc6e756a4`; the current initiative is V02 with digest `56373517bc35fddba544899c85358ec46418d502fa88a24ed8b7b88f401dca1e`. The general current-reference validator therefore reports a mismatch for C01, while the initiative forbids retroactive rewriting of completed cycle plans and the V02 C02 plan validates. This does not affect the Required command, owned source, or mechanical-review conclusion.
