# P01-I12-S01-C01 Instruction Contract Authority

## 1 Header

- Cycle path: `P01/I12/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Cycle base: `c6dc289189a496e40a473bb2590b49181e765818`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I12-instruction-contract-authority.md`
- Specification revision: `P01/I12/V02`
- Specification digest:
  `sha256:e44e73d6c58178a255b04f7a98706fab672f67fed4c709f5100b2f4c1d5b648a`
- Applicable specification clauses: `1` through `9`
- Sequence:
  `plans/P01-surgeist-agent/sequences/P01-I12-S01-instruction-contract-authority.md`
- Sequence commit: `c6dc289189a496e40a473bb2590b49181e765818`
- Sequence digest:
  `sha256:0185a1650705f1bfb104db85dba91331ead3290e3517760bc972394189183d83`
- Applicable sequence entry: `3.1`
- Bounded outcome: establish one authoritative, runtime-neutral instruction
  system and a concise documentation front door without changing product
  behavior or delivery rigor.

Current execution state is intentionally absent from this plan. The
coordination projection is authoritative.

## 2 Boundary

- Change only plugin instructions, one agent profile, deterministic
  instruction validation, README responsibility, and focused documentation.
- Preserve task and holistic review, mandatory named profiles, deterministic
  hierarchy, coordination, publication, sprawl review, initiative versioning,
  warning-denied Required Clippy, and the absolute executable-unsafe
  prohibition.
- Do not change Rust source, MCP or persistence schemas, dashboard assets,
  dependencies, MSRV, Cargo settings, `AGENTS.md`, historical plans, another
  repository, CI, hooks, or release publication.
- Add no compatibility layer, legacy result parser, temporary profile, or
  bootstrap procedure.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust API, CLI, MCP, persistence, dashboard | None |
| Plugin policy | Unique result owners, projection-only state, runtime-neutral routing, independent instruction review |
| Agent profiles | Add one read-only instruction reviewer; preserve existing profile configuration |
| Validation | Add deterministic instruction-system validator and focused tests |
| README and docs | Split durable detail into four focused documents |
| Dependencies, features, MSRV | None |
| SemVer | Compatible plugin-guidance correction; initiative closure owns the version |

## 4 Tasks

### 4.1 P01/I12/S01/C01/T01 Split Durable Product Documentation

**Write scope**

- `README.md`
- `docs/coordination-model.md`
- `docs/storage-and-history.md`
- `docs/mcp-reference.md`
- `docs/dashboard-and-launcher.md`

**Outcome**

- Keep the README as the concise product and quick-start front door defined by
  V02.
- Move retained coordination semantics, storage/history behavior, MCP
  reference material, and dashboard/launcher detail into the four owning
  documents.
- Preserve exact user-visible commands, local-only behavior, database
  location, hierarchy, and links without duplicating generated MCP schemas.

**RED evidence**

- `README.md` exceeds 500 lines and owns storage internals, history import,
  lifecycle detail, the full MCP catalog, and launcher behavior.
- None of the four focused documents exists at cycle base.

**Acceptance**

- README owns only the seven topics in V02 clause `4.5`.
- Every retained detail is reachable through a valid relative link.
- The four documents have distinct responsibility and identify source or
  generated schema as authority for exact protocol fields.
- Commands and local paths remain accurate against `Cargo.toml`, `.mcp.json`,
  `.codex-plugin/plugin.json`, and source.
- `git diff --check` passes and no non-documentation file changes.

**Dependency**

None.

**Intended commit**

`docs(readme): split durable product references`

### 4.2 P01/I12/S01/C01/T02 Establish Instruction Contract Authority

**Write scope**

- `.codex/agents/surgeist-instruction-reviewer.toml`
- `skills/instruction-review/SKILL.md`
- `skills/instruction-review/agents/openai.yaml`
- `skills/worker/SKILL.md`
- `skills/review/SKILL.md`
- `skills/coordination/SKILL.md`
- `skills/sprawl-review/SKILL.md`
- `skills/workflow/SKILL.md`
- `skills/workflow/references/canonical-gate.md`
- `skills/workflow/references/handoff-contracts.md`
- `skills/workflow/references/review-rubrics.md`
- `skills/workflow/references/skill-maintenance.md`
- `skills/workflow/scripts/validate_instruction_system.py`
- `skills/workflow/scripts/tests/test_validate_instruction_system.py`

**Outcome**

- Make the worker and review skills the sole owners of their exact V02 result
  contracts and route every consumer without copying those schemas.
- Remove mutable planning-status and status-only commit procedure; retain
  semantic revision and projection invalidation behavior.
- Replace runtime request fields, lifecycle calls, fixed waits, model slugs,
  and reasoning values in normative Markdown with role and profile
  requirements; retain model configuration in profile TOML.
- Add the focused instruction-review skill/profile/rubric and require it for
  behavioral or structural instruction changes.
- Add the deterministic validator and focused temporary-tree tests defined by
  V02 clause `6`.

**RED evidence**

```sh
rg -n 'SURGEIST_TASK_RESULT' skills
rg -n 'VERDICT: CLEAN|VERDICT: NOT CLEAN|^CLEAN$|^NOT CLEAN$' skills
rg -n 'fork_context|agent_type|wait_agent|timeout_ms|gpt-5' skills
rg -n 'administrative-status|status-only|cycle-plan status' \
  skills/workflow skills/coordination
```

At cycle base these searches expose competing result contracts, runtime API
details, and duplicate execution-state procedure.

**Acceptance**

- The canonical markers and exact field orders match V02 clause `4.1`.
- Non-owners contain no competing complete schema.
- Every mandatory profile parses, routes to one focused skill, owns its model
  configuration, and forbids generic fallback.
- Normative Markdown contains no runtime request fields, fixed wait
  choreography, model identifier, or reasoning value.
- Active policy contains no mutable plan status or status-only commit rule.
- Instruction review is independent, read-only, source-critical, and uses the
  canonical review result.
- Validator diagnostics are deterministic and its focused tests prove valid
  routing plus duplicate, profile, reference, route, runtime, and state
  failures.
- All changed skills, plans, and repository checks pass.

**Dependency**

`P01/I12/S01/C01/T01`, so the repository-level validator sees the final README
links and focused documents.

**Intended commit**

`refactor(agents): establish instruction contract authority`

## 5 Verification

```sh
python3 skills/workflow/scripts/validate_plan_document.py \
  plans/P01-surgeist-agent/initiatives/P01-I12-instruction-contract-authority.md \
  plans/P01-surgeist-agent/sequences/P01-I12-S01-instruction-contract-authority.md \
  plans/P01-surgeist-agent/cycles/P01-I12-S01-C01-instruction-contract-authority.md
python3 skills/workflow/scripts/tests/test_validate_instruction_system.py
python3 skills/workflow/scripts/validate_instruction_system.py .
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/instruction-review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/worker
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/coordination
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/sprawl-review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py \
  skills/workflow
git diff --check
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
node --test tests/widget_bridge.test.mjs
```

## 6 Completion

The cycle is accepted when both tasks are independently implemented and
task-clean in dependency order, final checks pass on their integrated exact
range, the holistic result is clean, the reviewed commit is published and read
back from remote `main`, and the cycle is explicitly closed. The resulting
final initiative head then receives the mandatory whole-crate sprawl review
before Cargo-led version synchronization.

Block on a malformed result contract, duplicate authority, unresolved runtime
coupling, mutable planning-state procedure, missing profile, invalid route,
failing validator, changed product behavior, unsafe weakening, verification
failure, or remote readback mismatch.
