# P11-C01 Atomic PISCT Product Identity

## Header

- Cycle ID: C01
- Owning repository: `surgeist-agent`
- Status: `in_progress`
- Cycle base: `ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e`
- Reviewed specification: `plans/specs/p11-pisct-domain-cutover.md` at
  `d0a95dc21968983372abef706eba39a924ba7404`, normalized SHA-256
  `afea69b671b23087e86357e47c3d8b326c2743b8fb309c78eea411df0fbf9bfe`.
- Specification sections: P11-S00 through P11-S08.
- Reviewed sequence: none; P11 is one atomic cycle in one repository.
- Bounded outcome: publish one coherent PISCT-only package, runtime, protocol,
  plugin, UI, role, check, and guidance identity without changing coordination
  behavior.

## Boundary

### Current evidence and decisions

- The package, executable, plugin, MCP, runtime, persistence, UI, check policy,
  bundled skills, committed profiles, tests, and guidance all contain current
  former-domain identities.
- Machine identities and human guidance are coupled by exact-contract tests and
  validators. Both tasks land in this cycle before any publication.
- The current installed workflow and profiles remain the execution authority for
  this cycle; the repository does not install or edit Codex-global artifacts.
- Package and plugin advance together to `0.9.0`; edition, MSRV, dependencies,
  features, tool inventory, data model, and behavior stay unchanged.

### Non-goals

- No root, sibling, installed-skill, installed-profile, GitHub-setting, local
  checkout-path, or Git-remote change.
- No edit to historical `plans/` content other than this P11 packet, and no edit
  to `no-mcp/`.
- No compatibility alias, migration, schema-shape change, operation rename,
  lifecycle change, or architecture change.

## Impacts

- Public API: breaking package, library, binary, environment, policy-path,
  plugin, role, resource, schema-identity, and deterministic-frame rename.
- Dependencies/features: unchanged.
- Version: Cargo and plugin `0.9.0`; lockfile synchronized; fresh plugin
  cachebuster.
- Generated artifacts: exact test manifests and fixtures updated from their
  owning PISCT producers; root API artifacts do not apply.
- Documentation/examples: current README, docs, conformance plan, skills,
  profiles, templates, and UI copy updated.
- MSRV: Rust 1.97 unchanged.
- Root/sibling follow-up: none in this cycle.
- Safety: PISCT-owned Rust remains free of `unsafe`.

## Tasks

### P11-C01-T01. Cut machine and runtime identity to PISCT

- Files/area: `Cargo.toml`, `Cargo.lock`, `.surgeist/checks.json` moved to
  `.pisct/checks.json`, `.gitignore`, `.mcp.json`, Rust source, behavior-bearing
  Rust and Node tests, conformance fixtures, and machine-facing check scripts.
- Intended outcome: the compiled package, binary, runtime configuration,
  persistence/protocol domains, policy discovery, MCP/UI resource identities,
  test harnesses, and exact fixtures use only canonical PISCT identifiers and
  version `0.9.0`, with unchanged behavior.
- RED evidence: first change exact identity assertions to require `pisct`,
  `pisct-mcp`, `PISCT_*`, `.pisct/checks.json`, `ui://pisct/...`, and
  `pisct:coordination:*`; show they fail against the current compiled/runtime
  identities before implementation.
- Acceptance criteria:
  - Cargo metadata exposes package/library `pisct` version `0.9.0` and binary
    `pisct-mcp`; the lockfile contains the renamed local package;
  - runtime accepts only `PISCT_*` controls, resolves the `pisct` data folder,
    and discovers only `.pisct/checks.json`;
  - MCP discovery, widget URI, dashboard schemas, canonical v8 identity,
    projection identity, all current deterministic frames, diagnostics, fixtures,
    and conformance markers use PISCT;
  - the SQL catalog, MCP 2026-07-28 protocol, 28 operations, routes, limits,
    ordering, replay, atomicity, and authorization behavior remain unchanged;
  - no dependency, feature, edition, or MSRV change is introduced.
- Exact commands:
  1. `cargo metadata --offline --format-version 1`
  2. `cargo metadata --offline --locked --format-version 1`
  3. `cargo test --offline --locked --lib coordination::tests -- --nocapture`
  4. `cargo test --offline --locked --lib coordination::mcp_tests::protocol_foundation -- --nocapture`
  5. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  6. `checks/node-tests`
  7. `cargo fmt --check`
  8. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
  9. `cargo run --offline --locked --bin pisct-mcp -- --help`
  10. `cargo run --offline --locked --bin pisct-mcp -- print-path`
- Dependencies: reviewed P11-C01 plan only.
- Intended commit: `refactor(identity)!: cut runtime and protocol to pisct`

### P11-C01-T02. Cut plugin, roles, and guidance to PISCT

- Files/area: `.codex-plugin/plugin.json`, committed `agent-profiles/`, bundled
  `skills/`, `assets/`, `AGENTS.md`, README, current docs,
  `MCP-CONFORMANCE-HARNESS-PLAN.md`, `checks/guidance-validation`,
  `checks/plugin-validation`, and directly coupled source-contract tests.
- Intended outcome: every current tracked distribution and human-facing surface
  is project-agnostic PISCT, all committed role/profile identifiers use
  `pisct-*`, and deterministic validation rejects remaining current
  former-domain names.
- RED evidence: update the plugin/profile/guidance inventory assertions and
  active-domain absence check to require the canonical PISCT manifest, role
  filenames, prompts, URLs, UI text, and project-agnostic authority; show failure
  against the remaining current distribution before correcting it.
- Acceptance criteria:
  - plugin name, version core, future repository URLs, default prompts, bundled
    skill calls, profile filenames/roles/prompts, UI copy, current guidance, and
    commands use only PISCT;
  - the plugin version has core `0.9.0` and a cachebuster different from the
    cycle-base manifest;
  - bundled general workflow guidance derives arbitrary repository facts from
    that repository and contains no Surgeist root/crate/sibling assumptions;
  - specialized Rust/Clippy guidance remains explicitly optional and scoped;
  - current tracked paths and contents outside `plans/` and `no-mcp/` contain no
    case-sensitive former-domain token;
  - historical planning and `no-mcp/` bytes are unchanged;
  - plugin and guidance validation pass without adding another validator.
- Exact commands:
  1. `checks/plugin-validation`
  2. `checks/guidance-validation ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e`
  3. `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  4. `checks/node-tests`
  5. `sh -c 'paths=$(git ls-files | rg -v "^(plans/|no-mcp/)"); test -n "$paths"; ! printf "%s\n" "$paths" | rg "surgeist|Surgeist|SURGEIST"; ! git grep -n -I -e surgeist -e Surgeist -e SURGEIST -- ":!plans/**" ":!no-mcp/**"'`
  6. `sh -c 'test -z "$(git diff --name-only ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e..HEAD -- no-mcp/)"; test -z "$(git diff --name-only ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e..HEAD -- plans/ | rg -v "^plans/(specs/p11-pisct-domain-cutover.md|cycles/p11-pisct-domain-cutover-c01-atomic-product-identity.md)$" || true)"'`
  7. `sh -c 'base_version=$(git show ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e:.codex-plugin/plugin.json | sed -n "s/.*\\\"version\\\": \\\"\\([^\\\"]*\\)\\\".*/\\1/p"); current_version=$(sed -n "s/.*\\\"version\\\": \\\"\\([^\\\"]*\\)\\\".*/\\1/p" .codex-plugin/plugin.json); test "$base_version" != "$current_version"; printf "%s\\n" "$current_version" | rg "^0\\.9\\.0\\+codex\\.[0-9]{14}$"'`
  8. `git diff --check`
- Dependencies: P11-C01-T01 task-clean.
- Intended commit: `refactor(distribution)!: cut roles and guidance to pisct`

## Completion and handoff

Cycle acceptance requires both task ranges task-clean, this plan marked
`complete` in a separate status commit, a clean holistic review over
`ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e..cycle_head`, and a clean worktree
after these commands:

1. `cargo fmt --check`
2. `cargo test --offline --locked --all-targets`
3. `checks/conformance-comprehensive`
4. `checks/conformance-stress`
5. `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
6. `cargo build --offline --locked --release --bin pisct-mcp`
7. `checks/node-tests`
8. `checks/plugin-validation`
9. `checks/guidance-validation ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e`
10. `cargo metadata --offline --locked --format-version 1`
11. `cargo run --offline --locked --bin pisct-mcp -- --help`
12. `cargo run --offline --locked --bin pisct-mcp -- print-path`
13. `sh -c 'paths=$(git ls-files | rg -v "^(plans/|no-mcp/)"); test -n "$paths"; ! printf "%s\n" "$paths" | rg "surgeist|Surgeist|SURGEIST"; ! git grep -n -I -e surgeist -e Surgeist -e SURGEIST -- ":!plans/**" ":!no-mcp/**"'`
14. `sh -c 'test -z "$(git diff --name-only ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e..HEAD -- no-mcp/)"; test -z "$(git diff --name-only ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e..HEAD -- plans/ | rg -v "^plans/(specs/p11-pisct-domain-cutover.md|cycles/p11-pisct-domain-cutover-c01-atomic-product-identity.md)$" || true)"'`
15. `sh -c 'base_version=$(git show ee3837a1ab47cbc59769a9aef97b69f6ab1a4d8e:.codex-plugin/plugin.json | sed -n "s/.*\\\"version\\\": \\\"\\([^\\\"]*\\)\\\".*/\\1/p"); current_version=$(sed -n "s/.*\\\"version\\\": \\\"\\([^\\\"]*\\)\\\".*/\\1/p" .codex-plugin/plugin.json); test "$base_version" != "$current_version"; printf "%s\\n" "$current_version" | rg "^0\\.9\\.0\\+codex\\.[0-9]{14}$"'`
16. `git diff --check`
17. `sh -c 'files=$( { git ls-files "*.rs"; git ls-files --others --exclude-standard "*.rs"; } | sort -u); test -n "$files"; ! rg -n --pcre2 '\''#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\'' $files'`
18. `git status --short --branch`

The reviewed candidate is published to the currently configured `origin/main`
and read back there. The completion handoff records the immutable PISCT candidate
SHA and tells the user that the external repository rename remains theirs. An
installed-artifact, sibling/root, dependency, migration, compatibility, or
architecture requirement is a blocker rather than an expansion of this cycle.
