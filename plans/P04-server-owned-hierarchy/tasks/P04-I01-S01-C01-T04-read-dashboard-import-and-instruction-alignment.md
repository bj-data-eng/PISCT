# P04/I01/S01/C01/T04 Read Dashboard Import And Instruction Alignment

## 01. Outcome

Align every agent-facing read, visual, administrative, configuration,
documentation, and bundled instruction surface with the finalized creation
contract.

## 02. Dependency

Accepted `P04/I01/S01/C01/T03`, including its immediate task review.

## 03. RED Evidence

Add deterministic failures for missing actor/target observability, UUID leakage,
ambiguous dashboard selection, explicit-path leakage outside import, fixed
project-code configuration, stale skill examples, and profile/model routing that
does not match the checked-in role policy.

## 04. Work

Own `src/coordination/dashboard.rs`, `read_output.rs`, `bootstrap.rs`, focused
dashboard/bootstrap/read tests, `assets/`, `.surgeist/checks.json`, `README.md`,
owned `docs/`, `skills/`, and `.codex/agents/`.

Keep `admin_import` as the only explicit-path creation surface and prove its
atomic packet validation. Make generated-plan verification project-scoped
without a fixed code. Update stable workflow guidance so exact checked-in
profiles are mandatory for review and code writing, while profile-less planning
or investigation delegation uses Terra/high. Do not hand-edit generated
planning projections; the coordinator owns later generation.

## 05. Acceptance

1. Compact and JSON reads expose allocated path and actor/target provenance
   without internal UUIDs.
2. Dashboard workspace/project/path selection is exact and unambiguous.
3. Import remains atomic, explicit-path, and separate from ordinary allocation.
4. No production configuration or instruction privileges one project code.
5. Documentation and skills route creation through parent context and then use
   the returned path.
6. Review and code assignments require their checked-in profiles without
   fallback; planning/investigation explorers use Terra/high.
7. Plugin profiles, skill routing, MCP registration, and runtime boundary remain
   internally consistent.
8. Node and plugin-validation tests cover changed visual and instruction
   contracts.

## 06. Evidence

Run focused Rust read/dashboard/bootstrap tests, all Node suites, plugin
validation, deterministic instruction checks, accepted-tree formatting, Rust
tests, and Required Clippy. A fresh instruction reviewer is required after the
task review because behavioral skills change.

## 07. Commit

Commit only owned read, dashboard, import, configuration, documentation,
instruction, profile, asset, and focused test changes. Generated P03/P04 plans
remain coordinator-owned.
