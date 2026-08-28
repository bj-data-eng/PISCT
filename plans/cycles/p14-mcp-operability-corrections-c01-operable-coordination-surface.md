# P14-C01 Operable Coordination Surface

## Header

- Cycle ID: `P14-C01`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Reviewed specification: `plans/specs/p14-mcp-operability-corrections.md`
- Specification revision: normalized SHA-256
  `5c96c58522dea13f15cd2d31c0fd205f4d266cc600a9f55892ec44b79cfb12be`,
  committed at `3d3f0afa45b132e846de3dccdc74367a1bb7c528`
- Specification sections: `P14-S00` through `P14-S10`
- Sequence: none; P14 is one cycle in one repository
- Bounded outcome: replace the unusable v10 coordination surface with one
  fresh-family v11 implementation that exposes stable planning identities,
  completes bounded mutations promptly, reopens accepted state exactly,
  provides usable issue and verification contracts, and keeps the dashboard
  current without changing the 28-operation inventory or P/I/S/C/T grammar.

## Boundary

### Current evidence

- The reviewed P14 register contains open PISCT defects `P14-D01` through
  `P14-D05` and `P14-D09` through `P14-D15`; `P14-D06` through `P14-D08` are
  already resolved distribution evidence.
- `coordinator_edit` can recursively acquire `planning_transition_guard`, and a
  timed-out caller can leave later mutations queued while reads continue.
- restart validation compares historical materialization events with later
  mutable document projection fields, rejecting accepted edited state.
- section reads expose ordinal locators while mutations require hidden UUIDv7
  identities; sequence declarations persist unchecked prose references.
- issue search, issue file-reference preflight, verification, stale-cursor, and
  import failures currently use the incorrect outcomes recorded in P14.
- dashboard assets perform one initial fetch and no live refresh.
- Host limitations `P14-EXT01` and `P14-EXT02` are outside PISCT mutation
  authority. This cycle must preserve their exact fail-closed diagnostics and
  must not claim to implement Codex profile registration or transport rebind.

### Constraints and non-goals

- Preserve all 28 MCP operation names, P/I/S/C/T paths, declarative lifecycle,
  request-local authority, immutable history, and read-only loopback dashboard.
- Introduce exactly fresh database family `pisct:coordination:v11`; admit no v10
  store and provide no migration, alias, compatibility decoder, or reset path.
- Add no dependency, feature, process supervisor, server push transport, public
  Rust front-door module, `unsafe`, CI rule, hook, or external installation.
- Do not edit installed skills, `no-mcp/`, raw guidance parsers, unrelated plans,
  package/plugin versions, cachebuster metadata, MSRV, or dependencies.
- `agent-profiles/` remains PISCT's source set. Do not copy profiles into
  `.codex/agents`, global configuration, installed cache, or a parallel registry.
- Every behavioral task establishes focused RED before production correction,
  leaves the repository buildable, owns one logical commit, and terminates every
  role-owned process before return.

## Impacts

| Concern | Classification |
| --- | --- |
| MCP operation inventory | unchanged at 28 exact names |
| MCP request/results | breaking concise section grammar and typed sequence bindings; corrective errors and verification outcomes |
| Persistence | breaking fresh family v11; no migration |
| Public Rust front door | unchanged ownership; internal serialized contracts change |
| Dependencies/features/MSRV | unchanged |
| Generated artifacts | none; schemas and help remain source-derived runtime output |
| Dashboard | browser-neutral external-open guidance plus bounded client polling |
| Guidance/profiles | PISCT-bundled sources only; exact host blockers remain truthful |
| Root follow-up | none |
| Unsafe | all repository-owned Rust remains free of executable `unsafe` |

## Tasks

### T1 Publish stable section identities and typed sequence bindings

- Files/area: `src/coordination/command_boundary.rs`, `search.rs`, `read_output.rs`,
  `sequence.rs`, sequence storage/replay/materialization, planning document and
  renderer/prompt surfaces, role/MCP schemas, database-family identity, and their
  focused unit/MCP/conformance tests.
- Intended outcome: make UUIDv7 `section_id` the sole public section selector;
  expose insert and mutation identities; replace declaration prose with guarded
  `{path,section_id}` draft bindings and frozen `{revision_path,section_id}`
  targets; remove serialized section numbers; and store/replay only the v11
  typed representation.
- RED evidence:
  - demonstrate read/search cannot currently round-trip a returned UUID through
    replace, move, and archive;
  - demonstrate current sequence input accepts unresolved prose and cannot bind
    exact current specification sections;
  - demonstrate v10 records or numeric section selectors can reach current
    schema/readback paths.
- Acceptance:
  - every grammar, continuation, prompt, generated plan, status/dashboard row,
    declaration digest, receipt, and replay path uses the exact P14 identity;
  - ownership, active/archive, generation, candidate-publication, and race guards
    reject invalid targets atomically;
  - v11 admission rejects v10, partial, extra, and digest-mismatched stores
    byte-preserved;
  - the named P14-S09 identity/binding/replay obligations pass.
- Exact commands:
  - `cargo test --offline --locked document`
  - `cargo test --offline --locked sequence`
  - `cargo test --offline --locked planning_review`
  - `cargo test --offline --locked renderer`
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `cargo fmt --check`
- Dependencies: reviewed P14 specification only.
- Intended commit: `feat(coordination)!: bind planning sections by identity`
  with a `BREAKING-CHANGE:` trailer naming the concise grammar, declaration
  schema, and fresh v11 family.

### T2 Make planning mutation cancellable and replay prefix-correct

- Files/area: planning edit command boundary, lifecycle/store guard ownership,
  transaction boundary, protocol request cancellation, sequence materialization
  validation, startup/rebuild/replay, and focused concurrency/restart tests.
- Intended outcome: establish single-layer lock acquisition, rollback and guard
  release on cancellation, independent later-request progress, and exact restart
  after materialization followed by legitimate document mutations.
- RED evidence:
  - reproduce dependency edit recursive locking with a bounded deadline;
  - cancel a waiting or mutating edit and prove the following edit currently
    cannot complete independently;
  - materialize, edit the cycle document, restart/rebuild, and prove the current
    prefix validator reports false corruption.
- Acceptance:
  - all guarded primitives declare whether they acquire or consume an existing
    transition/writer/repository guard and no call path reacquires one;
  - cancellation within 500 ms rolls back, drops guards, reaps request-owned
    processes, and permits the next request within its own deadline;
  - every accepted event prefix rebuilds to the same exact projection and later
    document generation/content never invalidates immutable materialization
    identity;
  - a fresh server reopens durable state while `P14-EXT02` remains an explicit
    host rebind blocker.
- Exact commands:
  - `cargo test --offline --locked planning_session`
  - `cargo test --offline --locked transaction_boundary`
  - `cargo test --offline --locked sequence_materialization`
  - `cargo test --offline --locked replay`
  - `cargo test --offline --locked protocol_transport`
  - `cargo fmt --check`
- Dependencies: T1 v11 event and projection model.
- Intended commit: `fix(coordination): release planning guards on cancellation`.

### T3 Correct issue search, repository references, and import inputs

- Files/area: issue status/search/mutation/storage, request workspace and Git
  repository observations, administrative import admission, MCP error mapping,
  and focused issue/import tests.
- Intended outcome: return empty issue pages with a current cursor, validate file
  references against the authorized worktree, retain canonical Git identity for
  object references, and classify missing/malformed/wrong-kind/unreadable import
  inputs without leaking unrelated host paths.
- RED evidence:
  - valid zero-match search currently returns `not_found`;
  - a tracked file accepted by Git is rejected when the common directory is
    incorrectly treated as the worktree;
  - a missing import source currently returns retryable `backend_error`.
- Acceptance:
  - empty searches are deterministic successes and exact missing issue reads
    remain `not_found`;
  - normal and linked worktrees preserve the existing policy for both tracked
    and present untracked in-root files, and invalid reference errors name the
    rejected repository-relative input and reason;
  - hierarchy and Git-object reference authority is unchanged;
  - import error classes and retryability match P14-S07.3 and P14-S08.
- Exact commands:
  - `cargo test --offline --locked issue_tests`
  - `cargo test --offline --locked mcp_tests::issue_tools`
  - `cargo test --offline --locked admin_import`
  - `cargo test --offline --locked workspace_admission`
  - `cargo fmt --check`
- Dependencies: T1 v11 family only.
- Intended commit: `fix(coordination): correct issue and import admission`.

### T4 Keep the external dashboard current without embedded routing

- Files/area: `assets/dashboard.html`, dashboard routing/presentation assets,
  `dashboard_open` schema/help, PISCT coordination guidance, dashboard runtime
  tests, and the existing Node asset harness.
- Intended outcome: distinguish URL retrieval from explicit system-browser open,
  and install one visibility-aware non-overlapping snapshot refresh loop that
  preserves selection and last-good state with bounded backoff.
- RED evidence:
  - explicit open intent currently has no browser-neutral system-open contract;
  - fake-time/fetch evidence shows no second snapshot fetch after startup;
  - overlapping slow fetch, hidden visibility, failure recovery, and duplicate
    listener cases cannot satisfy the P14-S05/S06 state machine.
- Acceptance:
  - URL-only requests never launch a browser; explicit open uses only an
    already-present system default-browser facility or returns an exact blocker;
  - refresh runs only while visible, performs one immediate refresh on resume,
    never overlaps, uses bounded backoff, and installs/releases listeners once;
  - project/initiative/sequence/cycle/task selection survives compatible
    snapshots, disappears only when absent, and transient failure retains the
    last good view with a stale indicator;
  - guidance never routes this dashboard to the Codex embedded browser.
- Exact commands:
  - `cargo test --offline --locked dashboard`
  - `cargo test --offline --locked mcp_tests::dashboard_runtime`
  - `checks/node-tests`
  - `checks/plugin-validation`
  - `cargo fmt --check`
- Dependencies: T1 readback grammar for dashboard section targets.
- Intended commit: `feat(dashboard): refresh external coordination state`.

### T5 Close verification roles, stale errors, and profile diagnostics

- Files/area: verification selection/execution/persistence, role and MCP
  boundaries, allocation/materialization errors, tool help, `agent-profiles/`,
  plugin validation, bundled PISCT workflow/coordination guidance, and focused
  tests.
- Intended outcome: reject wrong-role verification before checks, return
  gate-satisfying explicit `not_applicable` evidence for zero selected checks,
  classify stale allocation as retryable with exact recovery, and validate/report
  all nine shipped profiles without generic fallback or fictitious registration.
- RED evidence:
  - coordinator verification currently accepts a reviewer assignment;
  - zero applicable checks currently return `incomplete` with no omissions;
  - a stale materialization cursor currently returns nonretryable authority
    denial;
  - existing plugin validation does not prove the complete profile source
    contract and host-unavailable diagnostic.
- Acceptance:
  - each verifier admits only its owned assignment/action; wrong-role calls run
    and persist no checks;
  - zero-applicability evidence satisfies its gate, while `incomplete` always
    names at least one required omission;
  - stale generations/cursors/contexts/tokens use the typed retryable partition
    and name their canonical inspect/retry path;
  - the nine source profiles validate exactly and host dispatch failure reports
    `P14-EXT01` with no generic role accepted as coverage.
- Exact commands:
  - `cargo test --offline --locked verification`
  - `cargo test --offline --locked sequence_materialization`
  - `cargo test --offline --locked role_tests`
  - `cargo test --offline --locked mcp_tests::verification_git`
  - `checks/plugin-validation`
  - `cargo fmt --check`
- Dependencies: T1 typed target schemas and T2 independent request progress.
- Intended commit: `fix(coordination): close verification and stale outcomes`.

### T6 Prove bounded public transport and complete contract parity

- Files/area: actual release MCP conformance driver, operation catalog/schema/help
  assertions, performance fixtures/metrics, maximum-bound test builders,
  dashboard and storage projections, README/API/storage/dashboard documentation,
  `.pisct/checks.json`, and minimal production optimizations exposed by the
  required black-box evidence.
- Intended outcome: exercise every public operation and legal/error variant under
  the hard P14 deadlines, prove cancellation recovery and prefix replay through
  actual transport, and align every source-owned public description with v11.
- RED evidence:
  - capture at least one current deadline breach through release transport before
    accepting an optimization;
  - demonstrate the existing harness omits the specified 1,000-request,
    maximum-bound, cancellation-follow-up, or prefix-rebuild obligation;
  - demonstrate every public schema/help/documentation mismatch before changing
    its oracle.
  - add
    `v11_guidance_profiles_and_schemas_are_exact_and_host_blockers_remain_truthful`
    to the existing runtime contract and prove the current v10 guidance/profile
    assertions cannot satisfy it.
- Acceptance:
  - all 25 non-verification operations, legal variants, and at least one invalid,
    stale, or inapplicable case each meet 500 ms server control and 750 ms local
    release round-trip deadlines;
  - 1,000 total requests at concurrency 32 and every applicable maximum-bound
    case meet the same individual deadline without hidden background work;
  - verification control segments meet 500 ms around only the configured process
    interval and cancellation performs bounded owned-process cleanup;
  - all 28 operation names, schemas, help, status/dashboard, replay, purge, and
    documentation agree with v11 and every P14-S09 proof obligation is covered;
  - the named runtime contract validates the exact nine-profile source set,
    focused workflow/coordination guidance, v11 schema/help statements, and
    truthful `P14-EXT01`/`P14-EXT02` outcomes;
  - the complete `cycle_base..cycle_head` changed-path inventory contains only
    the exact P14-owned source, test, asset, guidance, profile, check-policy,
    documentation, and current-cycle-plan patterns admitted below;
  - no performance correction weakens guards, durability, error semantics, or
    result bounds.
- Exact commands:
  - `cargo test --offline --locked --test mcp_conformance`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `cargo test --offline --locked --test coordination_runtime_contract -- v11_guidance_profiles_and_schemas_are_exact_and_host_blockers_remain_truthful`
  - `checks/conformance-comprehensive`
  - `checks/conformance-stress`
  - `checks/node-tests`
  - `checks/plugin-validation`
  - `cargo fmt --check`
- Dependencies: T1 through T5.
- Intended commit: `test(conformance): enforce bounded v11 operations` plus a
  `BREAKING-CHANGE:` trailer when the commit owns compiled public contract
  changes not already introduced by T1.

## Completion

Cycle acceptance requires all six task ranges and fresh task reviews to be clean,
cycle-plan status `complete`, the complete cycle range clean under a fresh
holistic review, and these exact final commands on local `main`:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo clippy --offline --locked --all-targets -- -A warnings -W clippy::pedantic -W clippy::nursery
cargo build --offline --locked --release --bin pisct-mcp
cargo run --offline --locked --bin pisct-mcp -- --help
cargo run --offline --locked --bin pisct-mcp -- print-path
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
checks/plugin-validation
git diff --check 3d3f0afa45b132e846de3dccdc74367a1bb7c528..HEAD
pisct_cycle_paths=$(git diff --name-only 3d3f0afa45b132e846de3dccdc74367a1bb7c528..HEAD) || exit 1
test -n "$pisct_cycle_paths"
pisct_disallowed_paths=$(printf '%s\n' "$pisct_cycle_paths" | rg -v '^(plans/cycles/p14-mcp-operability-corrections-c01-operable-coordination-surface\.md|src/coordination/.*\.rs|tests/.*\.(rs|json|cjs|mjs)|assets/(dashboard\.html|dashboard-routing\.js)|skills/(coordination|workflow)/.*|agent-profiles/pisct-[a-z-]+\.toml|\.pisct/checks\.json|docs/.*\.md|README\.md)$')
pisct_inventory_status=$?
test "$pisct_inventory_status" -eq 0 -o "$pisct_inventory_status" -eq 1
test -z "$pisct_disallowed_paths"
test -n "$(git ls-files --cached --others --exclude-standard -- '*.rs' | sed -n '1p')"
if git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 rg -n --pcre2 '#!?\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b|link_section\b|naked\b)|(?:allow|expect)\s*\([^)]*\b(?:unsafe_code|unsafe_op_in_unsafe_fn)\b|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'; then exit 1; else pisct_unsafe_scan_status=$?; test "$pisct_unsafe_scan_status" -eq 1; fi
```

The unsafe scan fails on every textual match and on scan errors; compiler-enforced
Clippy independently forbids unsafe code. The changed-path allowlist is the sole
P14 mutation inventory: any other path fails completion, including installed
skills, `no-mcp/`, raw parsers, versions, cachebusters, dependencies, features,
MSRV, and unrelated plans.

After a clean holistic verdict, rerun the complete final commands on local
`main`, push authority `main`, fetch/read back the remote tip, prove the reviewed
candidate is reachable and local/tracking/remote `main` agree, audit all
role-owned Cargo/test/MCP/Node processes, run `cargo clean`, and return the
published handoff. `P14-EXT01` or `P14-EXT02` is a genuine external blocker only
when the host capability remains absent after PISCT's exact owned diagnostic and
server-recovery behavior are proven; neither permits a generic fallback,
repository-local profile copy, supervisor, or claim of in-session rebind.
