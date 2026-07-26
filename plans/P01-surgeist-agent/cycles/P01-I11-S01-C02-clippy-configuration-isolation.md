# P01-I11-S01-C02 Clippy Configuration Isolation

## 1 Header

- Cycle path: `P01/I11/S01/C02`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: complete
- Cycle base: `1fb4b8d81b49f3f763412aacecf5132e1c09a3a5`
- Specification: `plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md`
- Specification revision: `P01/I11/V02`
- Specification digest:
  `sha256:56373517bc35fddba544899c85358ec46418d502fa88a24ed8b7b88f401dca1e`
- Applicable specification clauses: `1`, `3`, `5.1`, `5.2`, `5.3`, `7`,
  `8`, and `9`
- Sequence: `plans/P01-surgeist-agent/sequences/P01-I11-S01-clippy-policy-maintenance.md`
- Sequence revision: commit
  `1fb4b8d81b49f3f763412aacecf5132e1c09a3a5`, clause `3.2`, digest
  `sha256:afef9c7979eef59233d397737983cb9b6b36aed69dcb4397787a6e0c9fd09a2f`
- Bounded outcome: make every Clippy result prove its effective configuration
  chain, isolate disposable candidate settings, and reject ambient unowned
  configuration without choosing a lint policy or changing repository settings.

## 2 Boundary

- Change only focused plugin policy and this cycle plan.
- `skills/clippy/references/policy-maintenance.md` remains the sole owner of
  configuration-resolution and candidate-probe procedure.
- `skills/clippy/SKILL.md` routes the focused procedure.
- `skills/sprawl-review/SKILL.md` and
  `skills/workflow/references/invariants.md` consume only the clean-resolution
  precondition and blocker.
- Do not edit Cargo manifests, lockfiles, repository Clippy configuration,
  toolchain files, Rust, tests, UI assets, MCP behavior, profiles, plugin
  manifests, README, AGENTS.md, another plan, or another repository.
- Do not classify or adopt any lint, run an automatic fixer, add a source lint
  attribute, create a reusable script, add a dependency, or acquire tooling.
- Treat `/tmp/clippy.toml` and its companion closure probe as removed ambient
  residue, not repository artifacts or retained planning evidence.
- Preserve the absolute executable-unsafe prohibition.
- This is a skill-policy-only range. Skill maintenance requires deterministic
  acceptance rather than an independent implementation reviewer for the edited
  skill files.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust public API, CLI, MCP, persistence, dashboard | None |
| Plugin policy | Clarify Clippy configuration resolution, ownership, report evidence, and cleanup |
| Agent profiles | None |
| Cargo, Clippy, dependency, feature, MSRV settings | None |
| Tests and generated artifacts | None |
| Root and siblings | No mutation or authority claim |
| Safety | Executable `unsafe` remains absolutely prohibited |
| SemVer | Additive plugin-guidance correction; initiative versioning owns final classification |

## 4 Task

### 4.1 P01/I11/S01/C02/T01 Codify Clippy Configuration Isolation

**Files and area**

- `skills/clippy/SKILL.md`
- `skills/clippy/references/policy-maintenance.md`
- `skills/sprawl-review/SKILL.md`
- `skills/workflow/references/invariants.md`
- this cycle plan only for final status

**Outcome**

- Record command working directory, process-level `CLIPPY_CONF_DIR`, every
  affected invocation's `CARGO_MANIFEST_DIR`, each precedence-selected search
  root, and every discovered config from those roots through filesystem root.
- Classify configs only as `repository-owned`, one
  `invocation-owned candidate`, or `unowned`; any unowned config blocks
  accepted command evidence.
- Restrict the invocation-owned candidate class to one authorized non-denying
  probe using a dedicated disposable directory selected by
  `CLIPPY_CONF_DIR`, normalized digest, deterministic success/failure cleanup,
  and final absence proof.
- Prohibit candidate config for Required, adopted Advisory, correctness-review,
  and sprawl-review commands.
- Map every retained Evaluation Matrix command row to one complete
  configuration-resolution row and include the table and cleanup evidence in
  freshness.
- Make sprawl and workflow consumers reject an unowned effective chain without
  duplicating the Clippy procedure.

**RED evidence**

At cycle base, active policy does not contain `CARGO_MANIFEST_DIR`,
`invocation-owned candidate`, command-to-resolution report mapping, or an
ancestor-chain blocker. These pre-edit assertions therefore fail:

```sh
rg -n 'CARGO_MANIFEST_DIR' skills/clippy skills/sprawl-review skills/workflow/references/invariants.md
rg -n 'invocation-owned candidate' skills/clippy skills/sprawl-review skills/workflow/references/invariants.md
rg -n 'config_resolution_id' skills/clippy/references/policy-maintenance.md
```

**Acceptance**

- The Clippy owner exactly matches V02's search precedence, three ownership
  classes, candidate isolation, report mapping, validation, and freshness
  rules.
- Required and adopted Advisory command evidence cannot use candidate config.
- An unowned config in any effective chain yields one exact blocker and a clean
  worktree relocation requirement; consumers do not delete or mask it.
- A candidate probe creates no shared-root `clippy.toml` or `.clippy.toml`,
  cleans its exact owned directory on success and failure, and proves absence.
- Sprawl review intake records the effective chain and blocks before Clippy
  when it is contaminated.
- No changed active policy reintroduces a hardcoded function-length rule,
  weakens unsafe, or adopts a lint roster or repository setting.
- Every changed skill and planning artifact validates.

**Commands**

```sh
python3 skills/workflow/scripts/validate_plan_document.py \
  plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md \
  plans/P01-surgeist-agent/sequences/P01-I11-S01-clippy-policy-maintenance.md \
  plans/P01-surgeist-agent/cycles/P01-I11-S01-C02-clippy-configuration-isolation.md
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/clippy
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/sprawl-review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow
rg -n 'CARGO_MANIFEST_DIR|invocation-owned candidate|config_resolution_id' \
  skills/clippy skills/sprawl-review skills/workflow/references/invariants.md
test ! -e /tmp/clippy.toml
test ! -e /tmp/clippyclosure.rs
test ! -e /tmp/clippyclosure
git diff --check
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
node --test tests/widget_bridge.test.mjs
```

**Dependency**

The published, planning-clean V02 specification and reviewed S01 sequence.

**Intended commit**

`docs(agents): isolate clippy configuration probes`

## 5 Completion

The cycle is accepted when T01's pre-edit RED traces are retained as expected
failures, every acceptance item and command passes on the committed candidate,
the policy-only deterministic review is clean, the exact commit is published
and authoritatively read back on remote `main`, and the cycle is explicitly
closed. Because C02 becomes the final I11 cycle, a fresh whole-crate sprawl
review must cover its published head before versioning.

Block on an unowned effective configuration, unresolved resolution input,
candidate cleanup residue, changed repository setting, missing installed
offline tool, unsafe weakening, invalid skill or plan, failing Required command,
or remote readback mismatch. Report the exact path or command, observed state,
required state, and next owner.
