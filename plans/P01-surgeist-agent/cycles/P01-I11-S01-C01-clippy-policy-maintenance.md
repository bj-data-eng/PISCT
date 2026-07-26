# P01-I11-S01-C01 Clippy Policy Maintenance

## 1 Header

- Cycle ID: `P01/I11/S01/C01`
- Owning repository: `/Users/codex/Development/surgeist-agent`
- Status: complete
- Cycle base: `6275580d834e578e6fd31998e1850fbd5f9f151f`
- Specification:
  `plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md`
- Specification revision: `P01/I11/V01`,
  `sha256:748c050c3fd6ca2675f33c283a2067ec8bcb5bd129843a1b0ad9386dc6e756a4`
- Specification clauses: `1` through `10`
- Implementation sequence: no sequence document; this is the initiative's
  single cycle in one repository. Telemetry sequence `P01/I11/S01` is bound to
  `P01/I11/V01`.
- Bounded outcome: add one focused Clippy policy-maintenance skill, replace
  ambiguous lint states with Required, Advisory, Disabled, and temporary
  Pending, make Advisory review markers durable modeling evidence, remove every
  active special function-length rule, and make initiative sprawl review
  partitionable and reviewer-authored without creating empty clean reports.

## 2 Boundary

- Implement only specification clauses `1` through `10` in
  `surgeist-agent`.
- Change plugin skills, their first-hop references and interface metadata,
  custom agent profiles, repository command guidance, and status fields in the
  current cycle plan.
- Treat the reviewed `P01/I11/V01` specification as immutable. Do not edit,
  replace, or republish it during this cycle.
- Do not choose or adopt a final lint roster, change Cargo or Clippy settings,
  create an evaluator, remediate lint diagnostics, edit Rust or UI source,
  change MCP behavior, mutate Turso directly, or touch another repository.
- Preserve `unsafe_code = "forbid"` as an absolute invariant outside the Clippy
  classes.
- Keep completed specifications, cycle plans, and sprawl reports unchanged as
  historical evidence. Stale-rule searches exclude `plans/` except the current
  P01/I11 packet.
- Keep one canonical owner per rule. `skills/clippy/` owns lint classification
  and maintenance; `skills/sprawl-review/SKILL.md` owns mechanical review;
  workflow routes and defines state transitions without duplicating either
  procedure.
- This is a behavioral skill-policy change. It receives deterministic
  acceptance traces under skill maintenance, not an independent implementation
  reviewer for the skill files themselves.

## 3 Impacts

| Concern | Cycle impact |
| --- | --- |
| Rust public API and runtime | None |
| MCP, persistence, and dashboard | None |
| Plugin skills | Add focused `clippy`; revise worker, review, sprawl, versioning, workflow, and maintenance routing |
| Agent profiles | Add one Terra/high read-only sprawl leaf; narrow parent write and delegation authority |
| Repository guidance | Align active Clippy command semantics and focused-skill inventory |
| Planning evidence | Add only P01/I11 specification and current cycle plan |
| Dependencies, features, and MSRV | Unchanged |
| Generated artifacts | None |
| Root and siblings | No mutation or authority claim |
| Safety | Absolute prohibition on Surgeist-owned executable `unsafe` remains |
| SemVer | Anticipated minor; final classification follows initiative closure |

## 4 Tasks

### 4.1 T01 Codify Clippy Classification And Maintenance

- Telemetry path: `P01/I11/S01/C01/T01`
- Files and area:
  - `skills/clippy/SKILL.md`
  - `skills/clippy/references/policy-maintenance.md`
  - `skills/clippy/agents/openai.yaml`
  - `skills/workflow/SKILL.md`
  - `skills/workflow/references/skill-maintenance.md`
  - `skills/workflow/references/invariants.md`
  - `skills/workflow/references/review-rubrics.md`
  - `skills/workflow/references/handoff-contracts.md`
  - `skills/worker/SKILL.md`
  - `skills/review/SKILL.md`
  - `AGENTS.md`
  - `README.md`
- Intended outcome:
  - Scaffold the focused skill through installed `skill-creator`, keeping the
    concise trigger and complete maintenance contract one reference hop apart.
  - Define only Required, Advisory, Disabled, and temporary Pending, with scope
    as a field rather than another class.
  - Define one exact initial-baseline procedure over `all`, `pedantic`,
    `restriction`, and requested out-of-group lints; one exact retained report
    schema; steady-state occurrence review; and catalog-diff maintenance after a
    Rust or Clippy change.
  - Make Required diagnostics fix-only, Advisory occurrences change-or-mark,
    Disabled central and reasoned, and Pending adoption-blocking.
  - Name `#[expect(..., reason = "...")]` a review marker, require
    `unfulfilled_lint_expectations`, inventory markers during affected and
    sprawl review, and prohibit source `allow` as a policy substitute.
  - Route policy creation and maintenance to `$surgeist-agent:clippy` without
    loading it for ordinary coordination, implementation, or review.
- Baseline evidence:
  - No `skills/clippy/` owner exists.
  - `skills/worker/SKILL.md`, `skills/review/SKILL.md`,
    `skills/workflow/references/invariants.md`, and
    `skills/workflow/references/review-rubrics.md` force one function-length
    lint and prohibit review markers for it.
  - Active guidance has no settled four-class vocabulary, one-time baseline
    boundary, catalog-diff maintenance rule, or retained evaluation schema.
- Acceptance:
  - Every specification classification, transition, report field, freshness
    predicate, and blocker is present under one canonical owner.
  - Required, Advisory, Disabled, and Pending traces produce distinct exact
    actions; no alternate state vocabulary remains in active guidance.
  - Initial baseline, ordinary source work, new scope, new Pending lint, and
    toolchain catalog-diff traces produce the specified bounded work.
  - Every T01-owned active policy surface uses the new classes and review-marker
    semantics without a forced function-length threshold; historical plans and
    reports remain unchanged.
  - All changed and newly created skills and interface metadata validate.
- Commands:
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/clippy`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/worker`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/review`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/sprawl-review`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/versioning`
  - `python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md plans/P01-surgeist-agent/cycles/P01-I11-S01-C01-clippy-policy-maintenance.md`
  - `! rg -n --pcre2 '(?:-F\s+clippy::too_many_lines|maximum threshold of 100|maximum 100-line threshold|forced at 100|function or method over 100 lines|split (?:a |the )?(?:longer )?function)' AGENTS.md README.md skills/clippy skills/worker skills/review skills/workflow/SKILL.md skills/workflow/references/invariants.md skills/workflow/references/review-rubrics.md skills/workflow/references/skill-maintenance.md skills/workflow/references/handoff-contracts.md`
  - `! printf '%s\n' 'clippy::too_many_lines follows ordinary baseline evaluation' 'an Advisory clippy::too_many_lines occurrence may carry a review marker' | rg -n --pcre2 '(?:-F\s+clippy::too_many_lines|maximum threshold of 100|maximum 100-line threshold|forced at 100|function or method over 100 lines|split (?:a |the )?(?:longer )?function)'`
  - `git diff --check`
- Dependencies: none.
- Intended commit: `docs(agents): codify clippy policy maintenance`

### 4.2 T02 Make Sprawl Review Partitionable And Reviewer-Owned

- Telemetry path: `P01/I11/S01/C01/T02`
- Files and area:
  - `.codex/agents/surgeist-sprawl-reviewer.toml`
  - `.codex/agents/surgeist-sprawl-sub-reviewer.toml`
  - `skills/sprawl-review/SKILL.md`
  - `skills/workflow/SKILL.md`
  - `skills/workflow/references/canonical-gate.md`
  - `skills/workflow/references/handoff-contracts.md`
  - `skills/workflow/references/skill-maintenance.md`
  - `skills/versioning/SKILL.md`
  - `README.md`
- Intended outcome:
  - Give only `surgeist-sprawl-reviewer` one-level authority to spawn exact
    zero-history Terra/high `surgeist-sprawl-sub-reviewer` leaves.
  - Keep leaves read-only, bounded, non-recursive, non-persistent, and unable to
    issue whole-crate status or opportunity decisions.
  - Run the parent in an isolated exact-SHA worktree. Permit it to iteratively
    edit only the canonical Pnn-Inn sprawl report and create exactly one final
    report-only commit after synthesis.
  - Implement exact `CLEAN`, `REPORT`, `REPORT_WITH_ESCALATIONS`, and `BLOCKED`
    return fields and transitions. `CLEAN` has literal `none` report path,
    digest, and commit and no Git mutation.
  - Make canonical gate, versioning, and final handoff use the reviewed source
    SHA for `CLEAN`, the published report commit for `REPORT`, and reject
    escalation or blocked results.
  - Make the coordinator verify, integrate, publish, and attribute a report
    commit without editing reviewer evidence.
  - Remove the remaining active special `clippy::too_many_lines` and numeric
    function-length rules from sprawl, canonical gate, versioning, profile, and
    complete active-policy surfaces. The lint follows ordinary baseline
    evaluation.
- Baseline evidence:
  - `.codex/agents/surgeist-sprawl-reviewer.toml` requires read-only work and
    prohibits spawning.
  - `skills/sprawl-review/SKILL.md` prohibits report edits, commits, and child
    review while forcing the function-length lint.
  - Canonical gate and versioning require a coordinator-authored published
    report for every successful sprawl review and define no no-report handoff.
  - No dedicated sprawl leaf profile exists.
- Acceptance:
  - Parent and leaf profiles expose exactly their named authority, model,
    reasoning, write boundary, and delegation boundary.
  - Complete inventory union, duplicate reconciliation, cross-partition review,
    prior-report reconciliation, limitations, and status selection remain
    parent-owned.
  - Every report status validates exact parentage, one-file diff, schema,
    normalized digest, and handoff fields; every no-report status validates
    literal `none` fields and a clean reviewer worktree.
  - A clean no-prior-report trace creates no artifact. A prior report forces a
    reconciled `REPORT`. Escalation and incomplete coverage block versioning.
  - No coordination-plane sprawl entity, event, or write is introduced.
- Commands:
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/sprawl-review`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow`
  - `python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/versioning`
  - `python3 -c 'import pathlib,tomllib; [tomllib.loads(p.read_text()) for p in pathlib.Path(".codex/agents").glob("*.toml")]'`
  - `python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md plans/P01-surgeist-agent/cycles/P01-I11-S01-C01-clippy-policy-maintenance.md`
  - `! rg -n --pcre2 '(?:-F\s+clippy::too_many_lines|maximum threshold of 100|maximum 100-line threshold|forced at 100|function or method over 100 lines|split (?:a |the )?(?:longer )?function)' AGENTS.md README.md skills .codex/agents`
  - `! printf '%s\n' 'clippy::too_many_lines follows ordinary baseline evaluation' 'an Advisory clippy::too_many_lines occurrence may carry a review marker' | rg -n --pcre2 '(?:-F\s+clippy::too_many_lines|maximum threshold of 100|maximum 100-line threshold|forced at 100|function or method over 100 lines|split (?:a |the )?(?:longer )?function)'`
  - `git diff --check`
- Dependencies: `T01`.
- Intended commit: `docs(agents): define partitioned sprawl review`

## 5 Behavioral Traces

### 5.1 T01 Classification Traces

Record `PASS` only when the final canonical clauses produce these exact
decisions:

| Baseline input | Required forward decision |
| --- | --- |
| Required diagnostic | Block completion until code changes; no review marker is legal |
| Advisory diagnostic that identifies a real issue | Change code and retain no marker |
| Advisory diagnostic for intentional preferable code | Add one narrow `#[expect(..., reason = "...")]` review marker |
| Stale Advisory review marker | Required `unfulfilled_lint_expectations` fails |
| Lint unsuitable for one explicit scope | Add one central Disabled row with rationale; add no source `allow` |
| Missing classification evidence | Keep Pending and block policy adoption |
| Initial baseline | Probe `all`, `pedantic`, `restriction`, and requested out-of-group lints; classify every lint and scope |
| Ordinary source change after adoption | Reuse settled classes and inspect only affected diagnostics and markers |
| Rust or Clippy update | Diff catalogs and reevaluate only added, removed, renamed, regrouped, or behaviorally changed lints |
| New target, feature matrix, or source scope | Reevaluate only affected classification rows |
| Any executable unsafe | Block outside all four Clippy classes; no review marker or Disabled row is legal |

### 5.2 T02 Sprawl Lifecycle Traces

Record `PASS` only when the final canonical clauses produce these exact
decisions:

| Baseline input | Required forward decision |
| --- | --- |
| Complete coverage with no opportunity, escalation, limitation, or prior report | `CLEAN`; path, digest, and commit are literal `none`; no report or commit; enter `SPRAWL_REVIEWED`; version from reviewed SHA |
| Complete coverage with opportunities or non-material limitations | `REPORT`; parent commits one canonical report; coordinator publishes unchanged; version from report commit |
| Assigned prior report with no current opportunity | `REPORT` with complete prior reconciliation |
| Complete coverage with correctness escalation | `REPORT_WITH_ESCALATIONS`; publish report; do not enter `SPRAWL_REVIEWED`; corrective cycle required |
| Incomplete coverage or evidence | `BLOCKED`; discard draft; all report fields `none`; no versioning or final handoff |
| Parent coverage exceeds one coherent pass | Spawn only fresh bounded `surgeist-sprawl-sub-reviewer` leaves and reconcile their union |
| Leaf receives a partition | Inspect read-only, return bounded evidence, and never spawn, persist, decide status, or write telemetry |
| Parent report iterations | Modify only the canonical report path and create one final commit whose parent is reviewed SHA |
| Final handoff after CLEAN | Carry reviewer IDs, reviewed SHA, and literal `none` report fields |
| Final handoff after REPORT | Carry reviewer IDs, reviewed SHA, canonical path, normalized digest, and published report commit |

## 6 Completion

Cycle acceptance:

1. Every I11 specification clause is represented by one canonical skill,
   reference, profile, or routing transition without duplicated procedure.
2. The final active skill surface contains no special function-length rule,
   alternate lint-class vocabulary, source-allow workaround, recursive generic
   delegation, coordinator-authored sprawl report, or mandatory empty clean
   report.
3. Every skill, profile, path, interface prompt, plan document, status trace,
   classification trace, report schema, and stale-rule search passes its
   deterministic validation.
4. The exact cycle range contains only P01/I11 planning and authorized plugin
   policy/profile changes.
5. The final exact candidate is published and remotely read back before cycle
   closure.

Final commands:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
python3 skills/workflow/scripts/validate_plan_document.py plans/P01-surgeist-agent/initiatives/P01-I11-clippy-policy-maintenance.md plans/P01-surgeist-agent/cycles/P01-I11-S01-C01-clippy-policy-maintenance.md
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/clippy
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/workflow
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/worker
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/sprawl-review
python3 /Users/codex/.codex/skills/.system/skill-creator/scripts/quick_validate.py skills/versioning
python3 -c 'import pathlib,tomllib; [tomllib.loads(p.read_text()) for p in pathlib.Path(".codex/agents").glob("*.toml")]'
git diff --check
```

Build and scan the complete owned-Rust manifest using the canonical executable
`unsafe` pattern:

```sh
owned_rust="$(git ls-files '*.rs'; git ls-files --others --exclude-standard '*.rs')"
test -n "$owned_rust"
! printf '%s\n' "$owned_rust" | xargs rg -n --pcre2 '#\s*\[\s*(?:unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^"]*")?\s*\{'
```

Inspect every textual match if the no-match predicate fails; comments or policy
declarations are not executable unsafe. Any executable match blocks completion.

No root or sibling handoff is required.
