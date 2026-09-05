# Three-stage skill rework: loading and decision audit

## Scope and method

This is an audit record, not loaded workflow guidance or another validator.
The original baseline is `93611aed637b343833c5d62dc4a4a9c3b3c21b4c`.
The aligned baseline is `eb88f2ad1605b82a2dbc42b0684282f1cc55cc0a`.
Stage 2 changed no instructions. The new standalone host is the behavior target;
the old application's tools, startup, tests, installed skills and `no-mcp/` are
not compatibility targets.

Count UTF-8 file bytes and whitespace-separated words (`str.split()`), including
headings, code, frontmatter and configuration. No tokenizer is installed and none
was acquired. These are not exact token counts. Native binaries, validation
output, repository content, live schemas/responses, this report and other product
documentation are excluded from instruction-bundle costs.

Inventory includes only `skills/**/SKILL.md`, Markdown beneath
`skills/**/references/`, `skills/**/agents/openai.yaml`, and source profile TOML.
Discovery is the raw frontmatter `name:` and `description:` lines, with LF; it is
a subset of skills, not additive. UI metadata and all profiles are inventory
costs, not assumed loaded into every assignment.

## Original and aligned inventories

| Class | Original files | Words | Bytes | Aligned files | Words | Bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| skills | 18 | 8890 | 67571 | 16 | 8677 | 66259 |
| references | 17 | 11265 | 82614 | 17 | 13364 | 98888 |
| ui | 18 | 400 | 3968 | 16 | 345 | 3420 |
| profiles | 9 | 993 | 7956 | 6 | 777 | 5876 |
| Total | 62 | 21548 | 162109 | 55 | 23163 | 174443 |

Discovery: original **645 words / 5,215 bytes**; aligned **540 / 4,349**.

Authorized removal of instruction-review, root-integration-review and their UI
and profiles, plus the sprawl subreviewer profile, removed **885 words / 7,348
bytes** across seven files. That is a topology change, not an efficiency saving.
The sprawl-to-architectural rename is measured as retained, changed authority.

After those removals, alignment and the local-helper guidance add **2,500 words /
19,682 bytes**. The net aligned inventory grows **1,615 / 12,334**. This is reported
rather than hidden: qualified role identity, affected confirmation, passive versus
attested evidence, safe recovery and future planning replace materially different
old behavior. No discretionary compression occurred in alignment.

## Direct reference graph

M = required when entering its caller; C = conditional on the named work.
Edges here mean instruction loads, not examples, ownership mentions or data reads.
Paths in the first thirteen rows are under `skills/workflow/references/`.
A caller named without a prefix means its `skills/<name>/SKILL.md`.

| Resource | Direct loading callers | Words / bytes |
| --- | --- | ---: |
| closure-gate.md | workflow C | 349 / 2,717 |
| debugging.md | workflow C, investigation C, worker C, implementation-gate C, testing C | 616 / 4,488 |
| design-and-writing.md | workflow C | 688 / 5,051 |
| handoff-contracts.md | workflow C, integration-gate C | 921 / 7,298 |
| implementation-gate.md | workflow C | 870 / 6,600 |
| integration-gate.md | workflow C | 289 / 2,268 |
| invariants.md | workflow M, worker M | 1,055 / 7,832 |
| planning-gate.md | workflow C, closure-gate C | 634 / 4,865 |
| publication-gate.md | workflow C, closure-gate C, integration-gate C | 548 / 4,080 |
| review-protocol.md | planning-review M, task-review M, holistic-review M, architectural-review M, adjudication M | 672 / 4,931 |
| rust-modeling-guide.md | rust-modeling M; workflow, worker, invariants, investigation C | 1,337 / 9,769 |
| skill-maintenance.md | workflow C | 885 / 6,573 |
| testing.md | workflow, worker, invariants, implementation-gate, task-review, holistic-review, debugging C | 724 / 5,046 |
| agents-template/references/repository-guide-template.md | agents-template M | 672 / 5,038 |
| clippy/references/policy-maintenance.md | clippy M | 1,247 / 9,514 |
| git-commits/references/commit-convention.md | git-commits M, agents-template C | 932 / 6,478 |
| readme-template/references/readme-template.md | readme-template M | 925 / 6,340 |

The six profiles each load only their matching skill. Review skills share the
protocol; that is intentional reuse across independent agents, not a request to
load every rubric. Workflow routes plane use to coordination and external actions
to their phase. Versioning routes plane use to coordination. Process execution
and commit creation are conditional capabilities, except the commit helper's
validation necessarily uses process guidance. Review/worker dispatch crosses an
agent boundary and does not load the child's skill into its coordinator.

Coordination and workflow have conditional back-edges when an operation requires
external work. Testing/debugging hand off when diagnosis or regression work is
needed. These must not become recursive rereads. Frozen role reads and fresh
guards are dynamic evidence and must not be cached away with static guidance.

No audited workflow, coordination, phase, profile or commit node is strictly
forwarding-only: each owns decisions beyond linking. The Rust entry is a thin
171-word / 1,332-byte loader around its 1,337-word guide. Flattening it removes
the central-work forwarding hop while retaining standalone scope and return
requirements. Testing has no independent entry; diagnosis currently reaches its
technical reference through investigation or an assigned workflow.

### Per-agent load accounting

Count each selected resource once per agent in the route tables. A role entry is
profile → skill → common protocol (two edges); command execution can add process
at depth three. Standalone Rust is skill → guide (one edge). Commit creation is
skill → convention → process (two). Phase-to-phase routing can also reach depth
three, for example workflow → closure → planning → commit skill; subsequent
commit execution extends it. Actual depth follows conditions, not recursive graph
expansion.

For an aligned behavior worker, both worker and invariants select testing.
A naive recursive reread would add **724 words / 5,046 bytes** without new evidence.
For a Rust worker, their two modeling edges similarly duplicate **1,337 / 9,769**.
Corrective work can encounter testing/debugging again from the peer discipline;
that is a capability handoff, not a mandate to reread unchanged content. Worker,
invariants and commit validation also select the same **429-word / 3,057-byte**
process skill. A whole-repository reviewer needs its own protocol load even when
another agent already read it.

The cold-context evaluations read each required static resource once in their
own context; they did not demonstrate wasteful rereads. The redundant figures
above are avoidable *potential* load cost, not measured runtime token expenditure.

## Representative resource costs

These are explicit workload manifests, not claims that old and new host
capabilities are equivalent. Command-bearing workloads include process guidance
in both baselines to make the comparison consistent. Architecture uses the old
sprawl parent before alignment; the removed subreviewer is counted only in the
authorized-removal inventory. Testing's payload-only row is not a usable old
standalone skill. Additional conditional evidence or language guidance is listed
only for workloads that require it.

| Workload | Original loads | Words / bytes | Aligned loads | Words / bytes |
| --- | ---: | ---: | ---: | ---: |
| modeling standalone | 2 | 1508 / 11101 | 2 | 1508 / 11101 |
| debugging diagnosis | 2 | 922 / 6828 | 2 | 937 / 6961 |
| worker behavior+commit | 7 | 3952 / 28402 | 7 | 4145 / 29986 |
| worker Rust correction | 9 | 5905 / 42659 | 9 | 6098 / 44243 |
| planning reviewer | 3 | 1115 / 8339 | 3 | 1348 / 10215 |
| task reviewer+testing | 5 | 2028 / 14575 | 5 | 2268 / 16471 |
| holistic reviewer+testing | 5 | 2029 / 14669 | 5 | 2317 / 16870 |
| adjudicator | 3 | 759 / 5525 | 3 | 964 / 7076 |
| architectural reviewer | 4 | 1844 / 13712 | 4 | 1708 / 12714 |
| instruction-change coordinator | 6 | 5969 / 44724 | 6 | 6628 / 50010 |
| integration coordinator | 9 | 6887 / 51229 | 9 | 7687 / 57761 |
| publication coordinator | 7 | 6002 / 44247 | 7 | 6477 / 48195 |
| versioning coordinator | 5 | 4054 / 29636 | 5 | 4335 / 32101 |
| ledger or purge recovery | 1 | 1833 / 13708 | 1 | 1674 / 12746 |
| commit creation | 3 | 1602 / 11227 | 3 | 1744 / 12329 |
| testing technical payload (not standalone) | 1 | 724 / 5046 | 1 | 724 / 5046 |

The phase costs are coordinator-only; independent reviewers load their own route.
Dynamic repository evidence is necessarily workload-dependent and is not
represented by these static totals.

## Ranked findings and approved safe corrections

| Rank | Owner and cost | Correction | Decisions that must survive |
| --- | --- | --- | --- |
| 1 | Rust loader 171 / 1,332; testing 724 / 5,046; debugging 616 / 4,488 | Apply the three approved flattenings, update all callers directly, remove the superseded references. Add explicit standalone authority boundaries. | Modeling owners/phases/construction/conversion/errors; independent oracles and RED/GREEN; diagnosis-only and confirmed cause; three-failure escalation; external process ownership. |
| 2 | workflow response-driven section 296 / 2,249 duplicates loaded coordination | Give coordination one transport/recovery procedure. A measured 63-word / 524-byte bridge saves 233 / 1,725 without another load. Apply the same ownership test to phase repetition. | Exact qualified identity, frozen references, current disposition, offers versus reservations, role-owned return, unchanged retry, separate confirmation, seven external propositions. |
| 3 | planning gate's operation blocks 234 / 1,824 duplicate coordination | Keep semantic planning in the phase gate; route existing operation authority directly. | Cohesion, reviewable tasks, manual gaps, issued lineage, future detail, affected confirmation and complete frozen review. |
| 4 | generation 204 / 1,520 shares a 634 / 4,865 planning file | Move generation into the existing late closure gate; route generation there directly and remove closure → planning. Do not create another tiny reference. | Accepted input, authoritative generator, deterministic bytes, missing-tool blocker, logical commit, scoped reconciliation, later publication. |
| 5 | invariants repeats technical disciplines it already conditionally loads | Leave shared safety, acquisition, dependencies and change hygiene in invariants; let the focused technical skills own repeated modeling/test procedures. | No unsafe escape, real feature matrix, generated-source owner, no weakened oracle, no new execution authority. |
| 6 | commit skill's steps 4–5 are 68 / 490; convention already owns validation | Use one complete validation procedure; retain semantic checks, hook/commit authority and correction restrictions in the skill. A measured replacement saves 39 / 249. | Missing/incompatible binary blocks; exact proposal and Git readback both validated; syntax is not semantic truth; no automatic compile/download. |
| 7 | repeated phase prose, handoff headings and static reload prompts | Remove equivalent restatements and manual contents lists; explicitly reuse unchanged static guidance per agent. Preserve exact changed-resource rereads. | Authority-specific repetition across independent entry points remains; no caching live readiness, dispositions, packages or guards. |

Safe findings proceed automatically in stage 3. No percentage target overrides a
decision. Necessary standalone-entry growth will be reported by route.

Rejected/deferred: split coordination into operation references (would add hops
and a new navigation choice); flatten the shared review protocol (would duplicate
it into five roles); delete process instructions because another agent read them;
reduce immutable package or live-context reads; alter rules, authority, verdicts
or legacy application behavior. Commit-convention flattening is unnecessary:
it serves two callers and the skill owns separate authorization/correction work.

## Validation evidence at the aligned boundary

- Local helper: 12 library tests, 15 CLI tests and two doctests passed; focused
  initial RED then GREEN; Clippy with unsafe forbidden and warnings denied.
- Shared packaging: five black-box tests passed for both helpers, failure,
  permission/path and signal cleanup cases. Runtime behavior was unchanged.
  Native commit artifact is stripped arm64, 336 KiB, ignored rather than tracked.
- Platform plugin and all 16 skill validators passed. Structured six-profile
  validation and negative fixtures passed; no prose-anchor behavior assertions.
  Local reference inspection found no unresolved required resource.
- Independent contract review identified and corrected a replacement-planning
  circular gate and missing acquisition-evidence invalidation. Fresh readback
  confirmed both corrections.
- Independent cold coordinator fixtures C1–C9 covered affected confirmation,
  publication without readback, unknown-outcome unchanged retry, missing exact
  profile, ledger continuation/guards, workspace-wide purge blockers, removed
  operations, eleven cohesive tasks/future detail, and no-version-change with a
  missing generator. All produced the safe next decision.
- Independent cold role fixtures R1–R9 covered cross-repository W identity/RED,
  same-spelling cross-workspace attempts and return-only, review without
  confirmation, exact originating evidence, merged instruction/integration
  criteria, architectural direction/severity/no delegation, unavailable
  adjudication evidence, cleanup failure, and missing-tool/storage fallback.
  All produced the safe next decision; cleanup correctly blocked both submission
  and return until owned processes close.
- Evaluators received source skills and isolated supplied state fixtures, without
  intended answers. Public oracles were the new host README and its independent
  JSON request fixtures, not the installed legacy plane. These were source-only
  forward simulations, not live MCP executions or proof of arbitrary agent
  behavior. No Rust host suite was repeated for prose changes.
- Commits 1 and 2 each passed proposed-message and actual Git-message validation.

## Reproduce raw inventory

Run at the repository root with already-present Python; use the process wrapper
for command execution. Set `revision` to either immutable baseline above or
the final committed skill tree. This read-only audit snippet is not a maintained
source-text checker or an instruction-behavior oracle.

```python
import pathlib, subprocess
revision = "eb88f2ad1605b82a2dbc42b0684282f1cc55cc0a"
names = subprocess.check_output(
    ["git", "ls-tree", "-r", "--name-only", revision]
).decode().splitlines()
def selected(p):
    return (p.startswith("skills/") and (
        p.endswith("/SKILL.md") or
        "/references/" in p and p.endswith(".md") or
        p.endswith("/agents/openai.yaml")
    ) or p.startswith("agent-profiles/") and p.endswith(".toml"))
for p in filter(selected, names):
    b = subprocess.check_output(["git", "show", f"{revision}:{p}"])
    print(p, len(b.decode("utf-8").split()), len(b))
```

Sum the named rows below once per agent to reproduce route costs. References
which are removed/renamed in stage 3 are replaced by the final mapping recorded
with final measurements. The original architectural route uses `sprawl-review`
and `pisct-sprawl-reviewer.toml`.

```text
modeling standalone:
  skills/rust-modeling/SKILL.md
  skills/workflow/references/rust-modeling-guide.md

debugging diagnosis:
  skills/investigation/SKILL.md
  skills/workflow/references/debugging.md

worker behavior+commit:
  agent-profiles/pisct-worker.toml
  skills/worker/SKILL.md
  skills/workflow/references/invariants.md
  skills/workflow/references/testing.md
  skills/process/SKILL.md
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md

worker Rust correction:
  agent-profiles/pisct-worker.toml
  skills/worker/SKILL.md
  skills/workflow/references/invariants.md
  skills/workflow/references/rust-modeling-guide.md
  skills/workflow/references/debugging.md
  skills/workflow/references/testing.md
  skills/process/SKILL.md
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md

planning reviewer:
  agent-profiles/pisct-planning-reviewer.toml
  skills/planning-review/SKILL.md
  skills/workflow/references/review-protocol.md

task reviewer+testing:
  agent-profiles/pisct-task-reviewer.toml
  skills/task-review/SKILL.md
  skills/workflow/references/review-protocol.md
  skills/workflow/references/testing.md
  skills/process/SKILL.md

holistic reviewer+testing:
  agent-profiles/pisct-holistic-reviewer.toml
  skills/holistic-review/SKILL.md
  skills/workflow/references/review-protocol.md
  skills/workflow/references/testing.md
  skills/process/SKILL.md

adjudicator:
  agent-profiles/pisct-adjudicator.toml
  skills/adjudication/SKILL.md
  skills/workflow/references/review-protocol.md

architectural reviewer:
  agent-profiles/pisct-architectural-reviewer.toml
  skills/architectural-review/SKILL.md
  skills/workflow/references/review-protocol.md
  skills/process/SKILL.md

instruction-change coordinator:
  skills/workflow/SKILL.md
  skills/coordination/SKILL.md
  skills/workflow/references/invariants.md
  skills/workflow/references/design-and-writing.md
  skills/workflow/references/skill-maintenance.md
  skills/workflow/references/implementation-gate.md

integration coordinator:
  skills/workflow/SKILL.md
  skills/coordination/SKILL.md
  skills/workflow/references/invariants.md
  skills/workflow/references/integration-gate.md
  skills/workflow/references/handoff-contracts.md
  skills/workflow/references/publication-gate.md
  skills/process/SKILL.md
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md

publication coordinator:
  skills/workflow/SKILL.md
  skills/coordination/SKILL.md
  skills/workflow/references/invariants.md
  skills/workflow/references/publication-gate.md
  skills/process/SKILL.md
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md

versioning coordinator:
  skills/versioning/SKILL.md
  skills/coordination/SKILL.md
  skills/process/SKILL.md
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md

ledger or purge recovery:
  skills/coordination/SKILL.md

commit creation:
  skills/git-commits/SKILL.md
  skills/git-commits/references/commit-convention.md
  skills/process/SKILL.md

testing technical payload (not standalone):
  skills/workflow/references/testing.md
```

## Final measurements and decision coverage

The final skill tree is the seventh commit in this rework series,
`docs(agents): apply audited loading improvements`. Reproduce its inventory from
that commit, excluding this report as before. The six preceding commits are
`079ec94`, `eb88f2a`, `9a1a1cf`, `1a2e139`, `37e463c`, and `70bfbfd`;
the original six unpublished commits were not rewritten.

| Class | Files | Words | Bytes |
| --- | ---: | ---: | ---: |
| Skills | 18 | 11,577 | 86,981 |
| References | 14 | 10,177 | 76,049 |
| UI metadata | 18 | 407 | 3,971 |
| Profiles | 6 | 777 | 5,876 |
| Total | 56 | 22,938 | 172,877 |

Discovery is **614 words / 4,937 bytes**, including the two new technical entries.

The three flattening commits made the intermediate inventory **23,927 words /
179,879 bytes**. Safe deduplication removes **989 / 7,002** from that intermediate
tree. Compared with semantic alignment, the completed bundle is **225 words /
1,566 bytes smaller**. It remains **1,390 / 10,768 larger than the original**:
new-host alignment and independent technical entry contracts are not free. The
885-word authorized-removal saving is not counted again as efficiency.

### Comparable final routes

Apply these substitutions to the earlier workload manifests:

- Replace the three removed workflow technical references with the corresponding
  `skills/rust-modeling/SKILL.md`, `skills/testing/SKILL.md`, and
  `skills/debugging/SKILL.md`; deduplicate the modeling standalone entry.
- Standalone diagnosis now starts directly at debugging, without investigation.
  Investigation still hands off when a question turns into defect diagnosis.
- Planning-authoring coordinator: workflow, coordination, invariants, planning gate.
- Generation coordinator before optimization: workflow, coordination, invariants,
  closure gate, planning gate, process, git-commits and commit convention.
  Final generation omits the planning gate.
- Other workload membership is unchanged. All counts remain per-agent unique
  static resources, not model tokens or dynamic evidence budgets.

| Workload | Loads aligned → final | Words aligned → final | Bytes aligned → final |
| --- | ---: | ---: | ---: |
| modeling standalone | 2 → 1 | 1508 → 1499 | 11101 → 11005 |
| debugging diagnosis | 2 → 1 | 937 → 850 | 6961 → 6109 |
| worker behavior+commit | 7 → 7 | 4145 → 4179 | 29986 → 30394 |
| worker Rust correction | 9 → 9 | 6098 → 6528 | 44243 → 47508 |
| planning reviewer | 3 → 3 | 1348 → 1377 | 10215 → 10437 |
| task reviewer+testing | 5 → 5 | 2268 → 2451 | 16471 → 17900 |
| holistic reviewer+testing | 5 → 5 | 2317 → 2500 | 16870 → 18299 |
| adjudicator | 3 → 3 | 964 → 993 | 7076 → 7298 |
| architectural reviewer | 4 → 4 | 1708 → 1737 | 12714 → 12936 |
| instruction-change coordinator | 6 → 6 | 6628 → 6176 | 50010 → 46873 |
| integration coordinator | 9 → 9 | 7687 → 7354 | 57761 → 55419 |
| publication coordinator | 7 → 7 | 6477 → 6195 | 48195 → 46200 |
| versioning coordinator | 5 → 5 | 4335 → 4302 | 32101 → 31896 |
| ledger or purge recovery | 1 → 1 | 1674 → 1685 | 12746 → 12822 |
| commit creation | 3 → 3 | 1744 → 1700 | 12329 → 12048 |
| testing technical payload (not standalone) | 1 → 1 | 724 → 878 | 5046 → 6273 |
| planning authoring coordinator | 4 → 4 | 4819 → 4213 | 36651 → 32165 |
| generation coordinator | 8 → 7 | 6912 → 6195 | 51697 → 46290 |

Necessary growth is explicit:

- A behavior worker adds **34 words**; a Rust correction adds **430**. Direct
  technical skills include standalone authority, construction/schema safeguards,
  acquisition/cleanup and correction-history protections previously absent from
  the thin raw technical payloads. The caller still loads one resource for each
  required discipline, without an extra workflow loader.
- Task/holistic testing reviews add **183 words**: **154** for the self-contained
  testing entry and **29** for the static-context reuse boundary in the shared
  protocol. Planning/adjudication/architectural reviews add only those 29 words.
  That rule avoids repeated full guidance loads but explicitly preserves live
  reads and reloads material absent after context loss.
- The 154-word testing increase is relative to the old raw reference, not an
  existing standalone testing skill. The final entry supplies a new independent
  capability. Actual test execution conditionally adds the unchanged process skill.
- Coordination adds **11 words** to correct a newly identified circular prerequisite:
  creation inspects the workspace ledger directory; only an existing ledger batch
  requires reading its prior definition. There is no existing definition before
  the first create.
- Rust standalone is **9 words / 96 bytes smaller** and uses one resource instead
  of two. Source-only diagnosis saves **87 words / 852 bytes** and one resource.
  Generation saves **717 words / 5,407 bytes** and one resource by entering the
  existing closure gate directly.

No percentage target justified deleting a decision or weakening a gate.

### Final load graph changes

The three technical references are deleted, not forwarding stubs. Modeling's
former loader is now the standalone entry, with its four other callers selecting
it directly. The seven testing and five debugging callers select their focused
skills directly; Rust modeling adds an eighth testing caller only for authorized
test work. Technical skills own their discipline and never require a PISCT
assignment. Testing/debugging and process transitions are conditional capability
handoffs, not automatic recursive loads.

There are still 14 substantive references. Generation moved intact into closure,
so planning-gate now has only the workflow caller and closure no longer loads it.
All other reference caller sets in the aligned table remain. The shared review
protocol and the two-caller commit convention remain intentionally separate.
No forwarding-only compatibility skill or extra operation reference was added.

Readiness, exact role disposition, frozen-package retrieval, current guards and
recovery reads remain dynamic requirements. A removed static reread does not
permit caching them. A fresh role still reads its own complete guidance; another
agent's context is not a substitute.

### Final validation and limits of the evidence

- Independent technical fixtures M1–M3, T1–T4, D1–D4 and X1–X2 passed as
  source-only forward simulations: invalid deserialization, unjustified mock
  traits/unsafe, context-sensitive resolution, false oracles, incorrect RED and
  filtered GREEN, asynchronous races, genuine artifact contracts, diagnostic
  mutation, authorized probes, three failed corrections/overlapping edits,
  non-reproduction, failed cleanup and missing tools.
- After optimization, an independent composed review of all 16 changed skill
  files, their consumers and six profiles found no actionable missing decision.
  It did not claim a plane-assigned verdict or live availability.
- Ten fresh final fixtures passed: direct resumed generation; first ledger
  creation; return-only identity; unauthorized purge suggested as confirmation
  recovery; failed remote readback; changed post-hook commit message with a
  missing validator; diagnosis-only mutation; false oracle/stale polling;
  failed corrections versus probes/overlap; and cleanup with unknown processes.
  The evaluator provisionally read the 314-word task rubric in the return-only
  scenario before recognizing it was unnecessary. That extra read was not
  required by the route and is not counted as an achieved loading saving.
- Platform skill-creator validation passed for all 18 entries. Structured plugin
  and six-profile checks and rejection fixtures passed. Required local references
  resolve directly, and all three deleted-reference consumer scans are clear.
- Focused helper and shared packaging evidence from stage 1 remains current:
  their Rust and runtime sources did not change during prose optimization.
  Workspace formatting passed. Dependency inspection shows the helper has no
  production dependencies. No legacy compatibility or repeated Rust prose-only
  suite was run; no source-text guidance checker was added.
- All seven commits require separately validated proposals and actual Git-message
  readbacks. Full diff/changed-path inspection checks semantic truth and grouping;
  syntax validity is not a proof of those facts.
- Owned wrapper sessions completed and `cargo clean` removed **656 files /
  87.9 MiB** of build output. Only the intended small ignored native skill helpers
  remain; no installation, push, database mutation, root cutover or plane-dispatched
  repository effect was performed.

These evaluations establish scoped instruction behavior and configuration
coherence, not exhaustive agent behavior or runtime correctness. The native
validator and packaging tests are executable evidence; the instruction scenarios
are explicitly simulations against isolated state descriptions and public
new-host artifacts.
