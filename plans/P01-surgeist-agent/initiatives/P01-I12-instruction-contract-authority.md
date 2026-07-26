# P01-I12 Instruction Contract Authority

## 1 Objective

Make the `surgeist-agent` instruction system internally consistent without
changing the established delivery discipline. Each structured inter-agent result,
execution-state fact, runtime configuration fact, and durable documentation
topic has one canonical owner. Independent instruction review must evaluate
instruction changes against user-approved requirements, repository evidence,
and runtime schemas rather than treating the edited prose as proof of its own
correctness.

The completed initiative leaves the plugin smaller in automatically loaded
policy, removes demonstrated contradictions, and preserves every accepted
correctness and release gate.

## 2 Evidence

The accepted scope comes from direct repository inspection of externally
reported findings:

| Finding | Current evidence | Required resolution |
| --- | --- | --- |
| Review result conflict | `skills/review/SKILL.md` emits `CLEAN`, while `skills/workflow/references/review-rubrics.md` requires `VERDICT: CLEAN` | One review result contract owned by the focused review skill |
| Worker result conflict | `skills/worker/SKILL.md` and `skills/workflow/references/handoff-contracts.md` define different `SURGEIST_TASK_RESULT` fields | One worker result contract owned by the focused worker skill |
| Duplicate execution state | The coordination projection owns cycle state, while `canonical-gate.md` also requires mutable plan status and status-only commits | Projection-only execution state; planning documents remain semantic |
| Runtime coupling | Normative workflow and sprawl prose names model slugs, reasoning settings, orchestration request fields, lifecycle calls, and fixed waits | Profiles own model configuration; policy states required properties and roles |
| Circular skill acceptance | Skill maintenance forbids independent review and relies on the modified instruction system's deterministic checks | Independent instruction-consistency review plus deterministic structural checks |
| README responsibility sprawl | `README.md` combines onboarding with lifecycle, storage, migration, protocol, launcher, and complete tool-reference detail | Concise README with durable detail moved to focused `docs/` references |

`AGENTS.md` already provides a bounded repository-fact discovery entry point
and is not a remediation target.

## 3 Preserved Decisions

This initiative does not adopt unverified recommendations from the external
review. Preserve all of the following:

1. The canonical hierarchy remains
   `project -> initiative -> sequence -> cycle -> task`; a sequence remains
   required after every initiative.
2. Planning depth, naming, paths, revisions, and deterministic numeric ordering
   remain uniform across Surgeist repositories.
3. Implementation keeps separate task and holistic correctness review, fresh
   reviewer identities, and the existing adjudication and root-integration
   boundaries.
4. Required reviewer profiles remain mandatory. Their checked-in profile files
   continue to select Terra at high reasoning; worker profile configuration
   remains unchanged.
5. The coordination plane remains mandatory for persisted planning,
   implementation, review, attribution, publication, and closure.
6. Standard completed implementation still follows the current reviewed
   publication and remote-readback procedure.
7. Whole-crate sprawl review remains required after every completed initiative.
8. Every completed initiative still advances the owning Cargo package version.
   Cargo remains the crate version authority; `Cargo.lock` and the plugin
   manifest remain synchronized from it.
9. The absolute executable-unsafe prohibition, external-software acquisition
   authority, ownership rules, test-first behavior work, warning-denied Required
   Clippy gate, and evidence-backed completion remain unchanged.
10. Product Rust behavior, MCP schemas, Turso storage, coordination events,
    dashboard behavior, and historical planning evidence remain unchanged.

## 4 Authority Map

### 4.1 Result Contracts

| Result | Canonical owner | Non-owner behavior |
| --- | --- | --- |
| Worker implementation result | `skills/worker/SKILL.md` | Workflow and handoff guidance link to it without copying fields |
| Correctness review verdict and findings | `skills/review/SKILL.md` | Rubrics define acceptance criteria and link to the result contract |
| Sprawl partition and parent review results | `skills/sprawl-review/SKILL.md` | Workflow consumes the parent status without copying either schema |
| Authored commit result | `skills/git-commits/SKILL.md` | Other policy invokes the owner without copying its schema |
| Cross-repository work directive, blocker, crate candidate, and root promotion | `skills/workflow/references/handoff-contracts.md` | Other policy links to the applicable handoff contract |

The owner contains the complete structured field order, legal values, and
malformed-result behavior. A deterministic validator proves that each canonical
marker appears in exactly its owning document and that non-owners contain no
competing fenced schema.

MCP tool responses are not authored text-result contracts. Their generated
source schemas and typed Rust response models remain authoritative.

#### 4.1.1 Worker Result

`skills/worker/SKILL.md` owns this exact field order:

```text
SURGEIST_TASK_RESULT
task_path: <complete canonical hierarchy task path or stable brief id>
brief_sha256: <sha256: plus 64 lowercase hexadecimal characters or not_applicable>
status: IMPLEMENTED | BLOCKED
repository: <absolute path>
assignment_base_sha: <full Git commit SHA>
assignment_head_sha: <full Git commit SHA>
assignment_span: <full base SHA>..<full head SHA>
commits:
- <full SHA and subject, or none>
red_evidence:
- <command, expected failure or not_applicable reason, and exit status>
green_evidence:
- <command, result or not_applicable reason, and exit status>
additional_checks:
- <command, result or not_applicable reason, and exit status>
api_effect: <additive, breaking, internal_only, or none; affected entry points>
dependency_feature_effect: <none or exact details>
generated_artifact_effect: <none or exact details>
unsafe_check: no executable unsafe introduced or retained
diff_scope: <changed files and intent, or none>
git_status: <exact short status>
blocker: <none or exact blocker>
```

Every field is required. A planning task uses `brief_sha256: not_applicable`; a
brief uses its canonical digest. `IMPLEMENTED` requires at least one commit,
applicable GREEN evidence, and `blocker: none`. `BLOCKED` permits
`assignment_head_sha` to equal the base, `commits: - none`, and inapplicable
GREEN evidence, but requires an exact blocker and evidence for the stopping
condition. A documentation or mechanical task may record RED as not applicable
with its authoritative-check reason.

The coordinator rejects a missing, extra, reordered, malformed, or
condition-inconsistent field. It does not infer omitted evidence. It preserves
any reported commits, keeps the task checked out, reconciles assignment state,
and obtains one well-formed result under the existing failed-assignment rules.

#### 4.1.2 Review Result

`skills/review/SKILL.md` owns this exact field order:

```text
SURGEIST_REVIEW_RESULT
verdict: CLEAN | NOT CLEAN
scope: <artifact path and digest, exact full-SHA range, or finding id>
reviewed_sha: <full Git commit SHA or not_applicable>
evidence:
- <command or inspected surface and result>
findings:
- none
verification: <checks run and exact inspection limits>
blocker: <none or next mandatory coordinator action>
```

For `NOT CLEAN`, replace `- none` with one or more findings in this exact field
order:

```text
- severity: P0 | P1 | P2 | P3
  title: <short title>
  location: <tight file:line or artifact clause>
  violated_contract: <exact requirement>
  evidence: <specific observed fact>
  consequence: <observable failure or missing proof>
  required_correction: <smallest required outcome>
```

`CLEAN` requires `findings: - none` and `blocker: none`. `NOT CLEAN` requires at
least one complete actionable finding and an exact blocker. Planning review may
use `reviewed_sha: not_applicable`; Git-range reviews require the exact head SHA.
Non-actionable commentary is omitted.

A malformed result, mixed clean verdict and finding, missing required evidence,
or actionable prose outside the finding structure fails closed as
`NOT CLEAN`. The coordinator preserves any actionable content and dispatches a
fresh reviewer for one well-formed result; it never repairs reviewer evidence.

### 4.2 Execution State

Planning documents own desired behavior, decisions, decomposition, acceptance,
and immutable semantic revisions. The coordination projection alone owns
pending, checked-out, blocked, completed, reviewed, published, and closed
execution state.

Canonical planning documents contain no mutable execution status. Administrative
state transitions create no planning edit, semantic revision, or status-only
commit. Existing historical planning documents remain immutable evidence; their
old status text is not read as current state and is not rewritten.

Task or cycle correction continues through projection transitions and the
existing invalidation rules. Semantic planning changes still publish a new
immutable revision and invalidate only evidence that consumed the changed
decision.

### 4.3 Runtime And Profiles

Normative Markdown may require:

- an independent role;
- a fresh clean context;
- bounded delegation;
- a mandatory named plugin profile;
- read-only or write ownership;
- completion, cancellation, and evidence properties; and
- blocking when a mandatory role is unavailable.

Normative Markdown does not prescribe orchestration request-field names, tool
method names, fixed polling or wait durations, lifecycle cleanup calls, model
slugs, or reasoning-setting values. The active runtime owns its invocation API.
Checked-in `.codex/agents/*.toml` profiles own model and reasoning selection.

A deterministic validator parses every required profile, proves its unique
name, focused-skill route, model configuration, and role boundary, and fails
when a mandatory profile is absent or malformed. Policy does not silently fall
back to a generic role.

### 4.4 Instruction Review

Add the mandatory `surgeist-instruction-reviewer` profile. Its focused owner is
`skills/instruction-review/SKILL.md`; its review criteria are the instruction
consistency section of
`skills/workflow/references/review-rubrics.md`; and its result is the canonical
`SURGEIST_REVIEW_RESULT` owned by `skills/review/SKILL.md`.

The profile is read-only, uses Terra at high reasoning, and cannot coordinate,
implement, publish, mutate telemetry, or spawn another agent. It receives:

- the user-approved objective and preserved decisions;
- exact base and head SHAs or an uncommitted diff;
- the changed instruction, profile, template, schema, and documentation files;
- deterministic validator results;
- current runtime tool/profile schemas when relevant; and
- representative route traces for affected task classes.

It independently checks unique authority, trigger and permission consistency,
reference validity, profile availability, runtime neutrality, output-contract
consistency, prompt routing, and preserved decisions. The edited instruction
text is evidence under review, not its own acceptance authority.

Instruction review returns the canonical correctness-review result owned by
`skills/review/SKILL.md`. Any actionable finding is `NOT CLEAN`. Behavioral or
structural instruction changes require this review; a spelling-only editorial
change requires deterministic validation but no independent dispatch.

The profile does not yet exist in the installed plugin at the migration base.
This initiative therefore has one explicit, migration-only dispatch exception
after the implementation candidate is committed but before normal holistic
review:

1. Dispatch the already-installed `surgeist-planning-reviewer` profile in a
   fresh zero-history context. This is the only bootstrap profile; a generic
   role is forbidden.
2. For this one review, extend that profile's normal artifact scope from a
   planning document to the exact committed instruction-system candidate. The
   profile remains read-only, cannot delegate, and retains its own checked-in
   model and reasoning configuration. The coordinator supplies no model or
   reasoning override.
3. Give the reviewer only this clean specification, the exact base and
   candidate SHAs, the deterministic validator output, the current runtime
   schemas, and the instruction-consistency criteria defined here. The
   candidate instruction text is evidence under review, not review authority.
4. Require the canonical `SURGEIST_REVIEW_RESULT`. A malformed or non-clean
   result fails closed.

This exception authorizes one source-critical instruction review; it does not
authorize the planning reviewer for later instruction changes and cannot replace
task or holistic review. After the refreshed plugin is installed, every later
behavioral or structural instruction change uses the dispatchable
`surgeist-instruction-reviewer` profile. Generic or planning-reviewer
substitution is then forbidden.

### 4.5 Documentation

`README.md` owns:

- product purpose;
- plugin and server quick start;
- high-level hierarchy and work model;
- local storage location;
- build and run commands;
- common verification; and
- links to focused durable documentation.

Move retained detail into:

- `docs/coordination-model.md`;
- `docs/storage-and-history.md`;
- `docs/mcp-reference.md`; and
- `docs/dashboard-and-launcher.md`.

Source and generated MCP schemas remain authoritative for exact request and
response fields. Documentation explains durable semantics and points to source;
it does not create a second protocol contract.

## 5 Behavior

### 5.1 Contract Resolution

| Condition | Required result |
| --- | --- |
| Canonical marker appears only in its owner | Validation passes |
| Non-owner repeats a complete result schema | Validation fails with owner and duplicate path |
| Focused role returns the canonical schema | Coordinator may consume it |
| Result omits, adds, or contradicts required fields | Coordinator fails closed and requests a fresh well-formed result |
| Rubric needs result semantics | Rubric links to the focused owner and defines only review criteria |

### 5.2 Planning And Projection

| Change | Planning effect | Projection effect |
| --- | --- | --- |
| Checkout, check-in, block, complete, review, publish, or close | None | Record the exact state transition |
| Corrective reopening or added open-cycle task | None unless semantic contract changes | Invalidate dependent review and update task state |
| Semantic specification, sequence, or cycle-plan decision changes | Publish and review a new semantic revision | Rebase only affected open work under existing rules |
| Historical plan contains old status text | Preserve as history; never consult it for current state | Projection remains authoritative |

### 5.3 Runtime Neutrality

| Surface | Allowed content |
| --- | --- |
| Normative skills and references | Role properties, profile names, authority, evidence, stop conditions |
| Agent profile TOML | Model slug, reasoning setting, role-specific developer instructions |
| Runtime integration tests | Current invocation fields and capability discovery |
| User-facing workflow policy | No invocation JSON, fixed wait, polling, or lifecycle API choreography |

### 5.4 Instruction Review Gate

| Change class | Deterministic validation | Independent instruction review |
| --- | --- | --- |
| Behavioral | Required | Required |
| Structural | Required | Required |
| Editorial only | Required | Not required |
| Instruction plus implementation code | Required | Instruction review plus normal task and holistic code reviews |

## 6 Validation

`skills/workflow/scripts/validate_instruction_system.py` owns deterministic
instruction-system validation. It accepts the repository root, emits one
diagnostic per failed predicate, and exits nonzero on any failure.
`skills/workflow/scripts/tests/test_validate_instruction_system.py` owns focused
tests. Tests construct minimal temporary instruction trees and cover:

- one valid tree with every canonical result owner, mandatory profile, and
  representative first-hop route;
- a duplicate result schema rejected with both owner and duplicate path;
- an absent, duplicate, malformed, or misrouted mandatory profile;
- a broken first-hop reference and a route that does not reach its canonical
  result owner; and
- each prohibited runtime-coupling and mutable-plan-status class.

The validator must provide deterministic checks for:

1. unique canonical ownership of `SURGEIST_TASK_RESULT`,
   `SURGEIST_REVIEW_RESULT`, `SURGEIST_SPRAWL_PARTITION`,
   `SURGEIST_SPRAWL_REVIEW`, `SURGEIST_COMMIT_RESULT`, and every
   `SURGEIST_HANDOFF` result;
2. valid focused-skill and first-hop reference paths;
3. valid skill frontmatter and agent UI metadata;
4. complete mandatory profile registration and focused-skill routing;
5. absence of runtime invocation fields, model slugs, reasoning values, and
   fixed wait choreography from normative Markdown;
6. absence of mutable planning-status procedure and status-only commit rules;
7. README links resolving to the four focused documents;
8. no duplicate complete MCP field catalog outside the MCP reference and source;
9. every representative worker, review, sprawl, coordination, and release route
   reaching one result owner; and
10. preservation of the decisions in section `3`.

The existing plan validator, skill validator, Cargo checks, Node tests, and
plugin manifest checks remain required where applicable.

## 7 Impacts

| Area | Impact |
| --- | --- |
| Rust API and product behavior | None |
| MCP and persistence | None |
| Planning documents | Current state removed prospectively; historical artifacts retained |
| Plugin skills | Canonical contracts, runtime-neutral routing, and instruction review |
| Agent profiles | One focused instruction reviewer; existing model choices preserved |
| README and docs | Onboarding reduced; durable detail split by responsibility |
| Dependencies and MSRV | None |
| Root and siblings | No mutation; updated plugin applies prospectively after installation |
| SemVer | Backward-compatible plugin-guidance correction; normal initiative version closure applies |

## 8 Acceptance

The initiative is complete when:

1. the two demonstrated result-schema conflicts no longer exist;
2. each structured inter-agent result has one validated owner;
3. current execution state is read only from the coordination projection;
4. no future workflow step requires a planning-status edit or status-only
   commit;
5. normative policy contains no host invocation fields, model identifiers,
   reasoning values, fixed wait durations, or lifecycle-call choreography;
6. checked-in profiles still enforce the established worker and reviewer model
   choices and are deterministically validated;
7. behavioral and structural instruction changes require an independent,
   source-critical instruction review;
8. `README.md` is a concise front door and all moved documentation remains
   reachable and accurate;
9. all deterministic instruction checks and repository verification commands
   pass;
10. an independent review finds no authority, trigger, permission, state,
    schema, runtime, or preserved-decision conflict; and
11. post-initiative sprawl and Cargo-led version synchronization complete under
    the unchanged release discipline.

## 9 Non-Goals

- Risk-tiered or structurally variable planning.
- Removal of task, holistic, sprawl, or root-integration review.
- Reviewer identity reuse.
- Optional coordination for persisted work.
- Local-only completion or changed publication authority.
- Release-only versioning or removal of per-initiative Cargo version changes.
- MCP, database, dashboard, Git-history, or product-code changes.
- Rewriting historical planning or review evidence.
