# P12 C01 Single Workflow-Definition Authority

## 1 Header

- Cycle ID: `P12-C01`
- Owning repository: `/Users/codex/Development/PISCT`
- Status: `in_progress`
- Cycle base: `d1ed132c05dca05446cac8ec4c19b75780cf60b4`
- Specification: `plans/specs/p12-declarative-workflow-definitions.md`
- Reviewed specification commit:
  `c23d72c92983f376719cf462d4e057f9ea902a82`
- Reviewed specification SHA-256:
  `9eb27aeea30c59b6d1ba3f3b89f7624c2961b75b16cd40a29a2ce2a1497d3b33`
- Applicable specification sections: `P12-S00` through `P12-S12`
- Implementation sequence: none; this is one cycle in one repository.
- Bounded outcome: make one validated compiled definition own lifecycle-stage
  composition and exact v9 workflow binding without changing P/I/S/C/T or
  production workflow behavior.

## 2 Boundary

- Change only current PISCT Rust source, behavior tests, exact conformance
  fixtures/expectations, current documentation, and this P12 planning packet.
- Preserve the exact production stage set, 28 tools, path hierarchy, actions,
  roles, findings, review decisions, checks, transitions, reopening, generation,
  publication, replay, dashboard, and authority outcomes specified by P12.
- Use a private compiled definition and closed engine primitives. Do not add
  runtime workflow configuration, arbitrary expressions/callbacks, dependencies,
  features, public workflow mutation, migration, or aliases.
- Do not edit installed skills, `no-mcp/`, raw-guidance parsers, CI, hooks,
  package/plugin versions, MSRV, or unrelated source and plans.
- Treat `directive` as the definition-owned symbolic compatibility stage specified
  by P12-S05, never as a newly persisted project state.
- Run task-focused evidence in dependency order. Run the repository-wide gates
  only after all three tasks are clean and integrated.
- Before every test/gate, resolve active PISCT/Cargo/rustc/Clippy/test/Node
  processes. Reap only exact stale or cycle-owned processes. Do not run
  contending Cargo commands concurrently.
- Run `cargo clean` only after publication and remote readback, with zero
  cycle-owned processes before and after.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust model | Internal breaking refactor: semantic stage newtype and validated definition replace two enums and copied maps |
| MCP | Same 28 operations and production JSON values; stage schema enumeration is definition-derived |
| Persistence | Fresh-only exact family advances from v8 to v9 and binds a workflow digest; no migration |
| Lifecycle/review | No intended behavior change; action topology, routing, correction, reopen, and publication become definition-driven |
| Dashboard/policy | Same output and applicability; both consume the definition |
| Dependencies/features/MSRV | Unchanged; Rust 1.97 and edition 2024 remain |
| Package/plugin versions | Unchanged |
| Docs/examples | Current storage, MCP, conformance, dashboard, and README facts move from v8 to v9 and name definition authority without copying a stage catalog |
| Generated artifacts | None; source-owned exact fixtures/expectations change where v9 metadata or schema bytes require it |
| Root/cross-repository follow-up | None |
| Unsafe | PISCT-owned Rust remains `#![forbid(unsafe_code)]`; no unsafe construct or allowance is permitted |

## 4 Tasks

### 4.1 P12-C01-T01 Own and validate the workflow definition

**Files/area**

- `src/coordination/workflow.rs`
- `src/coordination/mod.rs`
- `src/coordination/domain.rs`
- `src/coordination/role.rs`
- directly affected workflow/model/schema unit tests

**Outcome**

Add the single owner and exact normalized model from P12-S03 through P12-S05.
Generate production stage constants/rows from one declaration, validate every
P12-S04 invariant, expose typed queries, serialize/deserialize the semantic stage,
generate MCP stage schema values, and produce the P12-S07.1 canonical bytes and
digest. Remove the two independent stage enums.

**RED evidence**

Add named tests that initially fail because no definition owner exists:

```sh
cargo test --offline --locked workflow_definition_rejects_invalid_models
cargo test --offline --locked workflow_definition_matches_canonical_digest_vector
cargo test --offline --locked lifecycle_stage_schema_comes_from_definition
```

Record the expected failure for duplicate/dangling/unreachable/ambiguous/cyclic/
invalid-action definitions, the exact 399-byte fixture digest, and the current
MCP stage set before implementing GREEN.

**Acceptance**

- One declaration owns every production stage identity and row.
- The stage type is canonical, private, safe, copyable, ordered, hashable, and
  fails unknown external/persisted text at the correct boundary.
- The active definition validates before service/database work.
- Test-only definitions use the production validator and prove every P12-S04
  rejection without public test seams.
- Canonical bytes and digest match the exact P12-S07.1 vector.
- MCP stage schema contains the same eleven production values in definition
  order without a second enum.
- `directive` is symbolic and exempt only under the exact validated rule.
- No dependency, feature, package version, plugin version, or unsafe change.

**Focused commands**

```sh
cargo fmt --check
cargo test --offline --locked workflow
cargo test --offline --locked role_tests
cargo test --offline --locked router_schema
cargo clippy --offline --locked --lib --tests -- -F unsafe-code -D warnings
git diff --check
```

**Dependency**

None.

**Intended commit**

`refactor(workflow): centralize stage definitions`

### 4.2 P12-C01-T02 Drive lifecycle consumers from the definition

**Files/area**

- `src/coordination/lifecycle.rs` and `src/coordination/lifecycle/`
- `src/coordination/mcp.rs`
- `src/coordination/prompt.rs`
- `src/coordination/verification.rs`
- `src/coordination/check_policy.rs`
- `src/coordination/direct_reopen_storage.rs`
- `src/coordination/reopen_replay.rs`
- `src/coordination/dashboard_projection/`
- `src/coordination/read_output.rs`
- directly affected lifecycle, review, reopen, replay, dashboard, prompt,
  verification, policy, and MCP tests

**Outcome**

Replace copied progression, active-stage grouping, action seeding, submission,
review classification, reopen selection, and dashboard classification with
definition queries or the closed primitive adapters specified by P12-S05 and
P12-S06. Preserve every current event, receipt, generation, dependency,
currentness, and error outcome.

**RED evidence**

Add named tests that insert and remove one fixture boundary-review stage using
existing primitives. Before consumer conversion, they must fail because routing,
action planning, dashboard currentness, or submission behavior still comes from
hard-coded stage matches:

```sh
cargo test --offline --locked declarative_stage_insertion_drives_consumers
cargo test --offline --locked declarative_stage_removal_drives_consumers
cargo test --offline --locked production_workflow_preserves_lifecycle_topology
```

**Acceptance**

- Production actions retain exact targets, generations, roles, kinds,
  precedence 2 through 10, dependencies, activation, and selectable ordering.
- Every P12-S05.1 row resolves through the definition; no fallback successor
  exists.
- Planning acceptance/return/correction, boundary changes, accepted-task reopen,
  direct reopen, generation, publication, and stay behavior remain exact.
- Generic fixture insertion/removal changes routing, action topology,
  project-stage currentness, stage schema, and dashboard classification without
  consumer-source edits.
- Check-policy stages parse through the active definition and unknown values fail.
- Runtime lifecycle/reopen queries in this task contain no copied complete
  lifecycle-stage list; schema-catalog constraints are removed in T03.
- Named stage comparisons remain only inside closed primitive adapters and own no
  registration, serialized identity, order, project membership, successor,
  schema, or generic action topology.

**Focused commands**

```sh
cargo fmt --check
cargo test --offline --locked declarative_stage
cargo test --offline --locked hierarchy_lifecycle
cargo test --offline --locked assignment_review
cargo test --offline --locked direct_reopen
cargo test --offline --locked reopen_replay
cargo test --offline --locked dashboard_projection
cargo test --offline --locked check_policy
cargo test --offline --locked verification
cargo clippy --offline --locked --lib --tests -- -F unsafe-code -D warnings
git diff --check
```

**Dependency**

P12-C01-T01.

**Intended commit**

`refactor(lifecycle): drive execution from workflow definition`

### 4.3 P12-C01-T03 Bind exact v9 storage and close public contracts

**Files/area**

- `src/coordination/schema.rs`
- `src/coordination/database_family.rs`
- `src/coordination/store/`
- directly affected runtime, MCP, conformance, family, replay, and contract tests
- current `README.md` and `docs/`
- exact source-owned fixtures/expectations affected by v9 metadata

**Outcome**

Advance the fresh-only family to exact v9, bind the schema and active workflow
digests before service publication, reject every mismatch without mutation, and
update source-backed current documentation and exact contract evidence. Preserve
the public tool inventory and all production lifecycle behavior.

**RED evidence**

Add named tests that initially fail against v8 metadata and unbound startup:

```sh
cargo test --offline --locked exact_v9_binds_workflow_contract_digest
cargo test --offline --locked workflow_digest_mismatch_rejects_without_mutation
cargo test --offline --locked production_mcp_stage_schema_matches_workflow
```

**Acceptance**

- Exact metadata contains `pisct:coordination:v9`, schema digest, and
  `workflow_contract_digest` with the required `sha256:` encoding.
- Missing, prior, future, partial, extra, altered, or workflow-mismatched families
  fail closed before writer/dashboard/service publication and preserve bytes.
- Schema-catalog constraints contain no copied complete lifecycle-stage list;
  stage admission is bound to the validated definition and workflow digest.
- Exact v9 reopens only after typed ledger/receipt validation; replay, rebuild,
  purge, direct reopen, leader/follower, and cancellation semantics remain exact.
- MCP tools/list schemas derive the same current eleven stage values from the
  definition and the compiled inventory remains 28.
- Current README/docs say v9 and name source/digest authority without copying a
  stage catalog.
- Changed Markdown is UTF-8/LF with exactly one final newline, no trailing
  whitespace or unresolved marker; every changed relative link resolves; every
  named path, command, stage owner, schema identity, and digest field agrees with
  current source; the changed-artifact inventory remains inside this cycle.
- Installed skills, bundled skills unless contradictory, `no-mcp/`, raw-guidance
  parsers, dependencies, versions, and unrelated plans remain unchanged.

**Focused commands**

```sh
cargo fmt --check
cargo test --offline --locked database_family
cargo test --offline --locked workflow_digest
cargo test --offline --locked direct_reopen
cargo test --offline --locked reopen_replay
cargo test --offline --locked --test coordination_runtime_contract
cargo test --offline --locked --test mcp_conformance lifecycle
cargo clippy --offline --locked --lib --tests -- -F unsafe-code -D warnings
sh -c 'rg -n "TODO|TBD|FIXME|\\?\\?\\?|\\[\\[[^]]+\\]\\]" README.md docs; test "$?" -eq 1'
rg -n 'pisct:coordination:v9|workflow_contract_digest' README.md docs
git diff --name-only d1ed132c05dca05446cac8ec4c19b75780cf60b4..HEAD
git diff --check
```

Inspect the documentation-command output against `Cargo.toml`, `AGENTS.md`,
`.pisct/checks.json`, and the exact owning source. Verify changed relative links
with `test -e`, and verify UTF-8/LF plus exactly one final newline for every
changed Markdown file before commit.

**Dependency**

P12-C01-T02.

**Intended commit**

`feat(storage)!: bind v9 stores to workflow definitions`

## 5 Completion

Before final gates, require a clean crate-process audit and no stale or
cycle-owned PISCT/Cargo/rustc/Clippy/test/Node/dashboard process. Then run:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
checks/plugin-validation
cargo build --offline --locked --release --bin pisct-mcp
cargo run --offline --locked --bin pisct-mcp -- --help
cargo run --offline --locked --bin pisct-mcp -- print-path
sh -c 'rg -n --glob "*.rs" --glob "!no-mcp/**" "(^|[^[:alnum:]_])unsafe[[:space:]]*(\\{|fn|trait|impl|extern)|#\\[unsafe\\(|#!?\\[(allow|expect|warn)\\([^]]*unsafe_code" .; test "$?" -eq 1'
git fsck --full
git diff --check
```

The unsafe scan passes only when `rg` returns the exact no-match status `1`;
status `0` (a construct found) and status `2` (scan failure) both fail the gate.
The final documentation evidence repeats T03's normalization, marker, link,
path/command/source, and changed-inventory predicates on the integrated range.

Treat the legacy raw-guidance parser only as an unchanged comparison and do not
edit it.

After all three task ranges are independently clean, mark this plan `complete` in
its required status-only commit. Then run the final commands and obtain an
independent holistic `CLEAN` verdict over the resulting exact cycle range. The
cycle is accepted only when that reviewed immutable candidate is published and
read back from authority `main` with a clean worktree.

After remote readback, audit exact process ownership again and require zero active
cycle-owned processes. Run `cargo clean`, record removed files and bytes, repeat
the zero-process audit, and leave the published source worktree clean.

Block on an invalid or ambiguous definition, changed production topology,
unknown-stage substitution, v9 family mutation on rejection, authority/review/
verification/reopen/publication drift, unsafe, unowned process, failing focused or
final evidence, review finding, remote mismatch, or cleanup ownership ambiguity.
