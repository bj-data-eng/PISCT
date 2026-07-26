# P01/I11 Sprawl Review

## 1 Scope
- status: `REPORT`
- initiative_path: `P01/I11`
- repository: `/Users/codex/Development/surgeist-agent-i11-sprawl.k8vrsM/review`
- reviewed_sha: `9e7c03f69ff0300b4bba5a73a3c41c24bd1d5dd7`
- parent_reviewer_id: `D6672D35-726F-4AAB-8673-CA35BCB237AE`
- leaf_reviewer_ids: `none`
- prior_report_paths: `plans/P01-surgeist-agent/P01-I10-sprawl-review.md`

## 2 Inventory
One coherent parent partition covered all 115 tracked Surgeist-owned files (52,151 physical lines); no leaf partition was needed. Its complete union was:

- Rust production code and inline tests: `src/**` (30 files, 31,444 lines), including the public front door, MCP adapter, domain model and normalization, ledger facade, command preparation, projection, reads, purge, schema migration, history import, compact output, dashboard server and launcher, and focused storage/import tests.
- Dashboard and UI assets: `assets/**` (3 files, 3,356 lines), with their direct Rust providers and Node consumers inspected.
- Node tests and fixture support: `tests/**` (6 files, 2,112 lines), including dashboard fixture lifecycle, routing, UI, and widget-bridge coverage.
- Bundled skills, references, and repository tooling: `skills/**` (36 files, 4,768 lines), including the owned Python plan validator and the I11 Clippy and sprawl-review contracts.
- Agent profiles: `.codex/agents/**` (8 files, 107 lines), including the new bounded sub-reviewer profile.
- Plugin and runtime configuration: `.codex-plugin/plugin.json`, `.mcp.json`, `Cargo.toml`, and `Cargo.lock` (4 files, 2,866 lines).
- Plans and retained reports: `plans/**` (25 files, 6,868 lines), including the I11 specification, cycle plan, and assigned I10 baseline.
- Repository policy, documentation, and ignore configuration: `AGENTS.md`, `README.md`, and `.gitignore` (3 files, 630 lines).

Excluded as non-owned refactor targets: `.git/`, `target/`, dependency and build caches, vendor roots, and generated output. No separately owned generated-output root exists.

The structural survey verified distinct command-preparation, event-projection, read-assembly, history-import, serialization, dashboard-routing, and test-support boundaries. Repeated validation, conversion, transition, query, fixture, and dispatch families retain domain-specific inputs or outputs; no shared behavior-preserving extraction boundary with demonstrated drift risk was found. The I11 range from `61492db3c3be98f7cdf6afdeb5552cce4a600ee8` changes 23 owned policy, skill, profile, plan, manifest, and documentation files; it does not alter the Rust or UI implementation boundaries.

## 3 Commands
- `git rev-parse HEAD && git status --porcelain=v1`: passed; HEAD is `9e7c03f69ff0300b4bba5a73a3c41c24bd1d5dd7` and the intake worktree was clean with no untracked residue.
- `git ls-files -z | xargs -0 wc -l`: passed; complete owned tracked-file inventory is 115 files and 52,151 physical lines.
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`: passed under Clippy 0.1.97 with no Required diagnostic.
- Advisory Clippy command: `none`; no lint roster or baseline has been adopted.
- `rg -n --glob '*.rs' '#\\[(expect|allow)\\(' src` and `rg -n --glob '*.rs' '\\bunsafe\\b' src`: passed review; two supported narrow `#[expect]` markers (`src/mcp.rs:248` and `src/sha256.rs:112`), no source `#[allow]`, and no executable unsafe.
- Exact-worktree `clippy.toml` and `.clippy.toml` inventory: none.
- Full module/type/function/test-support, duplicate-content, stale-structure, routing, asset/provider, and initiative-diff surveys: completed; no reportable mechanical opportunity or correctness escalation.

## 4 Prior Reconciliation
- `plans/P01-surgeist-agent/P01-I10-sprawl-review.md`: `resolved`; its Opportunities section records none and its reconciliation states that the earlier I09/I07 storage split was resolved. Current source independently confirms that `src/store.rs` is a facade over the private `command`, `projection`, `purge`, and `read` responsibility modules, with focused `src/store/tests/` support and domain modules; no former monolithic storage boundary remains.

## 5 Opportunities
None.

## 6 Escalations
None.

## 7 Limitations
None.
