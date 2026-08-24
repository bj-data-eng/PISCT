# P13-C01 Unified Planning, Sprawl, and Verification Workflow

## Header

- Cycle ID: `P13-C01`
- Owning repository: `PISCT`
- Status: `in_progress`
- Cycle base: `8ffeeb70b6dcecca7035db2ecb20cef0813c83db`
- Reviewed specification: `plans/specs/p13-initiative-sprawl-review.md`
- Specification revision: normalized SHA-256 `07ad4bdd487a9368d2105a2cd8f8b3e07f2795c2c35b7e3e16e4acbb7856ccd6`, committed at `f68a20d2c9284f97c59cda4e61971f66d3bbf0f1`
- Specification sections: `P13-S00` through `P13-S11`
- Sequence: none; P13 is one cycle in one repository
- Bounded outcome: publish one fresh-baseline PISCT implementation whose declarative workflow, unified planning sessions, initiative sprawl/cleanup/finalization chain, verification profiles, projections, and bundled guidance satisfy the reviewed P13 contract while preserving all 28 MCP operation names and P/I/S/C/T paths.

## Boundary

### Current evidence

- Base source uses schema family `pisct:coordination:v9`, static lifecycle-stage/action catalogs, coordinator `author` assignments, stage-coupled check applicability, and initiative-to-project review without plane-owned sprawl or cycle cleanup.
- Existing planning snapshots, selective reconciliation, direct reopen, Git attribution, check execution, process cleanup, version-decision storage, sprawl guidance/profiles, event replay, and conformance harness are reusable foundations.
- P13 planning commits from `3a6514c` through `f68a20d` belong to this cycle and preserve the design-review history.

### Constraints and non-goals

- Preserve all 28 MCP operation names and the P/I/S/C/T path grammar.
- Use no new dependency, feature, runtime acquisition, `unsafe`, migration, compatibility alias, supervisor, process daemon/registry, CI, hook, generated product artifact, or public Rust front-door module.
- Do not edit installed skills, `no-mcp/`, raw-guidance parsers, package/plugin versions, MSRV, or unrelated plans.
- Target repositories never need a process supervisor; roles close only proven owned processes.
- Each task leaves the repository buildable/testable and owns one logical commit. Breaking commits carry the required `BREAKING-CHANGE:` trailer.

## Impacts

| Concern | Classification |
| --- | --- |
| Public MCP operations | names unchanged; request/result schemas change incompatibly |
| Public Rust types | breaking serialized stage/action/check-policy contracts; no new front-door module |
| Persistence | exact fresh family `pisct:coordination:v10`; no migration |
| Dependencies/features/MSRV | unchanged |
| Generated artifacts | none; schemas/help remain source-derived runtime output |
| Docs/examples | README, MCP/storage/dashboard docs, bundled skills/profiles, and repository-guide template update |
| Root follow-up | none |
| Unsafe | repository-authored/generated Rust remains free of `unsafe` |

## Tasks

### T1 Declare reusable workflow identities and verification profiles

- Files/area: `src/coordination/workflow.rs`, workflow-facing domain/role/schema code, `src/coordination/check_policy.rs`, `src/coordination/verification.rs`, `.pisct/checks.json`, exact workflow/check-policy fixtures and unit tests.
- Intended outcome: replace static consumer stage catalogs with validated string-backed definition IDs; declare reusable capabilities, prerequisites, profiles, actions, policies, and publication-profile mapping; bind check schema 2 to profiles; establish exact v10 family identity while retaining compile-valid current lifecycle behavior for T2 replacement.
- RED evidence:
  - add `definition_fixture_stage_reuses_primitives_without_consumer_catalog_edits` and prove the current static consumer catalog rejects or omits the fixture stage;
  - add unknown profile/capability/prerequisite and check-policy profile cases and prove current validation accepts or cannot represent them;
  - add profile-selection tests proving current stage arrays cannot select the P13 gate matrix.
- Acceptance:
  - definition digest covers profiles, capabilities, stages, and transitions;
  - stage schema/readback derives from the definition;
  - every definition/check-policy reference validates fail-closed;
  - profile selection distinguishes task, cycle, initiative, project, and publication kind;
  - production still compiles and no parallel static consumer stage list remains.
- Exact commands:
  - `cargo test --offline --locked workflow::tests`
  - `cargo test --offline --locked check_policy`
  - `cargo test --offline --locked verification`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `cargo fmt --check`
- Dependencies: reviewed P13 specification only.
- Intended commit: `feat(workflow)!: declare capabilities and gate profiles` with a breaking-change trailer naming the dynamic stage/check-policy schema.

### T2 Unify initial planning, replanning, and direct reopen

- Files/area: lifecycle planning/reopen reducers and storage, `role.rs`, `mcp.rs`, tool help, command boundaries, schema/events/projections, planning/reopen/MCP tests.
- Intended outcome: remove live `author` actions and implement one event-sourced project planning session with prompt/create/edit/publish/withdraw/return contracts, candidate immutability, project-wide quiescence, immutable generation revision, selective reconciliation, and direct-reopen constraints.
- RED evidence:
  - add the named P13 planning tests for initial/active prompt without assignment, quiescence, candidate immutability/withdrawal race, return/reopen history, and remaining-work reallocation;
  - prove current `coordinator_prompt` rejects planning mode and current creation requires a checked-out author;
  - prove current active replan is implementation-only and cannot revise/reallocate as specified.
- Acceptance:
  - no live action/stage/schema/help path exposes `author` or `authored_planning`;
  - planning-mode prompt returns the exact session context and assignment mode remains guarded;
  - candidate review cannot mutate; only eligible pending withdrawal or review return resumes drafting;
  - project-wide active/blocked work prevents candidate publication without auto-return;
  - initial, replacement, and direct-reopen acceptance use one reconciliation engine and preserve immutable history;
  - retry, replay, purge, restart, and stale failures are deterministic.
- Exact commands:
  - `cargo test --offline --locked planning_session`
  - `cargo test --offline --locked planning_review`
  - `cargo test --offline --locked direct_reopen`
  - `cargo test --offline --locked coordination::mcp::tests::hierarchy_lifecycle`
  - `cargo test --offline --locked coordination::mcp::tests::assignment_review`
  - `cargo fmt --check`
- Dependencies: T1 definition/profile contracts.
- Intended commit: `feat(coordination)!: unify coordinator planning sessions` with a breaking-change trailer naming the prompt/create/edit/publish/submit contract.

### T3 Close cycles, initiatives, and projects through reusable protocols

- Files/area: workflow action rows; lifecycle/review/Git/publication reducers; new narrowly owned planning-resolution, sprawl, cleanup, and finalization modules when needed; schema/replay/purge; role/MCP contracts; focused unit and transport tests.
- Intended outcome: add cycle publication and cleanup receipts, separate no-Git-span initiative sprawl results, generic acyclic planning-resolution links, project finalization, and one project-scoped version decision, all through reusable definition protocols.
- RED evidence:
  - add named tests for initiative-to-sprawl ordering, all-sprawl gating, escalation resolution, no-Git-span controls, cleanup eligibility/recovery, one project version decision, and non-version finalization rejection;
  - prove current workflow selects project review before sprawl, has no cleanup prerequisite, and persists version decisions by initiative;
  - prove invalid/stale/cross-project/cyclic resolution input is rejected only after the new model exists.
- Acceptance:
  - cycle review -> cycle publication -> cycle cleanup gates the next cycle and containing initiative;
  - cleanup failure preserves publication and recovers only through a fresh cleanup generation;
  - initiative review runs after every descendant cleanup receipt and sprawl runs after its exact correctness receipt;
  - sprawl verdicts/retries/replay are separate from correctness findings/receipts and never create Git spans;
  - only reviewed coordinator planning binds escalations to project-local acyclic remediation paths;
  - project finalization waits for all closure, changes only version-owned paths, records one project decision/span, and precedes project review/generation/publication.
- Exact commands:
  - `cargo test --offline --locked sprawl`
  - `cargo test --offline --locked cycle_cleanup`
  - `cargo test --offline --locked planning_resolution`
  - `cargo test --offline --locked project_finalization`
  - `cargo test --offline --locked review_graph`
  - `cargo test --offline --locked git_span`
  - `cargo fmt --check`
- Dependencies: T1 and T2.
- Intended commit: `feat(coordination)!: add sprawl and project finalization` with a breaking-change trailer naming lifecycle/submission/storage changes.

### T4 Integrate projections, conformance, and distributed guidance

- Files/area: status/dashboard/search/rendering, database-family validation, MCP schemas/help and conformance fixtures, README/docs, `.pisct/checks.json`, `skills/workflow`, `skills/coordination`, `skills/sprawl-review`, `skills/versioning`, worker/reviewer guidance, `skills/agents-template/references/repository-guide-template.md`, profiles, Node/plugin tests.
- Intended outcome: expose bounded current planning/sprawl/resolution/cleanup/finalization state, complete exact v10 admission/rebuild/readback, align all source-owned guidance, and prove role-owned process hygiene plus post-cycle `cargo clean` without assuming a target supervisor.
- RED evidence:
  - add v10 exact-family rejection and rebuild cases and prove v9/source expectations fail;
  - add router/schema/dashboard/conformance expectations for unchanged 28 names and new values;
  - add guidance traces for repositories with/without documented processes, unknown-process no-kill, gate tiers, project versioning, and cleanup ordering; prove current guidance lacks or contradicts them.
- Acceptance:
  - v10 initializes atomically and rejects pre-v10/future/partial/extra/digest-mismatched families byte-preserved;
  - replay/retry/reopen/purge/status/dashboard present equivalent bounded state;
  - schemas/help/conformance expose exactly 28 names and no live author values;
  - check policy and prompts select the required verification tier without a path-impact graph;
  - each role closes its processes, coordinator audits known ownership, unknown processes are never killed, and repository guide process inventory is optional/source-backed;
  - cycle remote readback precedes `cargo clean`; cleanup is never correctness evidence;
  - installed skills, `no-mcp/`, raw parsers, versions, dependencies, features, and MSRV remain untouched.
- Exact commands:
  - `cargo test --offline --locked database_family`
  - `cargo test --offline --locked dashboard`
  - `cargo test --offline --locked mcp_tests::router_schema`
  - `cargo test --offline --locked --test coordination_runtime_contract`
  - `checks/node-tests`
  - `checks/plugin-validation`
  - `checks/guidance-validation 8ffeeb70b6dcecca7035db2ecb20cef0813c83db`
  - `cargo fmt --check`
- Dependencies: T1 through T3.
- Intended commit: `feat(coordination): expose unified closure state`.

## Completion

Cycle acceptance requires all four task ranges and fresh task reviews clean, cycle-plan status `complete`, the complete cycle range clean under a fresh holistic review, and these exact final commands on local `main`:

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
checks/guidance-validation 8ffeeb70b6dcecca7035db2ecb20cef0813c83db
```

The complete repository must contain no executable `unsafe` construct. The changed-file inventory must stay inside the P13 envelope and exclude installed skills, `no-mcp/`, raw parsers, versions, dependencies, features, MSRV, and unrelated files.

After landing, push authority `main`, fetch/read back the exact remote, prove the candidate is reachable and local/tracking/remote `main` agree, audit all role-owned processes, run `cargo clean` at the PISCT Cargo root, and return the published candidate handoff. Missing authorized tooling, unowned conflicting work, an ownership-ambiguous process that interferes with closure, or inability to publish after the canonical retries is a genuine blocker.
