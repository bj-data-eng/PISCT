# P12 Declarative Workflow Definitions

## P12-S00 Outcome

Make one validated, compiled workflow definition the authority for PISCT
lifecycle stage identity, action topology, project-stage membership, transition
routing, MCP stage schemas, persistence admission, dashboard classification, and
check-policy stage selection.

The production definition preserves the current observable lifecycle exactly.
After this initiative, inserting, removing, or reordering a stage that composes
existing PISCT engine primitives requires changing only the definition in
`src/coordination/workflow.rs` plus source-backed expectations for the intended
new behavior. It must not require another stage enum, parser match, SQL stage
list, successor match, dashboard list, or check-policy vocabulary edit.

## P12-S01 Scope, ownership, and non-goals

This repository owns the complete change. It includes the private Rust workflow
model and its lifecycle, persistence, MCP, verification, projection, replay,
dashboard, documentation, and test consumers.

The initiative does not:

- change the fixed Project/Initiative/Sequence/Cycle/Task hierarchy, path grammar,
  allocation, generation, parentage, or revision model;
- add, remove, rename, or reorder a production lifecycle stage;
- change an operation name, the 28-tool inventory, role, report shape, finding
  shape, authority boundary, review level, verification provider, publication
  target, or dashboard capability;
- expose workflow authoring or mutation through MCP, configuration, a database,
  a plugin, or a repository file;
- support migration, compatibility aliases, or dual operation with an older
  database family;
- edit installed skills, `no-mcp/`, raw-guidance parsers, CI, hooks, dependencies,
  Cargo features, MSRV, package version, or plugin version;
- add a general-purpose workflow engine, arbitrary expression language, dynamic
  code loading, callbacks, scripts, or shell execution.

The active definition is compiled product source. “Declarative” means that
existing closed engine primitives are composed by validated data in one module;
it does not mean that an MCP client can mutate workflow authority at runtime.

## P12-S02 Current evidence and resolved design

At cycle base `d1ed132c05dca05446cac8ec4c19b75780cf60b4`, lifecycle
authority is duplicated across these observed surfaces:

| Concern | Current authority duplication |
| --- | --- |
| Domain stage identity | `src/coordination/domain.rs::LifecycleStage` |
| MCP stage identity and JSON Schema | `src/coordination/role.rs::LifecycleStageInput` |
| Persistence text conversion | `stage_text` and `parse_stage` in `src/coordination/lifecycle.rs` |
| Default progression | `next_lifecycle_stage` in `src/coordination/lifecycle.rs` |
| Action topology and precedence | `seed_planned_actions`, `authored_planning_action`, and `review_action` |
| Project-stage membership | lifecycle and dashboard copies of `action_stage_is_current` |
| Submission semantics | stage matches in `src/coordination/mcp.rs` |
| Reopen/replay selection | literal SQL stage lists in direct-reopen storage and replay |
| Persistence admission | lifecycle-stage `CHECK` lists in `src/coordination/schema.rs` |
| Policy admission | deserialization of stage enums in `src/coordination/check_policy.rs` |

The selected design is one private compiled `WorkflowDefinition`, validated once
before a service can open. PISCT retains closed Rust enums for true engine
primitives—roles, action kinds, selectors, triggers, report kinds, submission
effects, and invalidation classes—because adding new semantics legitimately
requires implementation. Stage identity and composition are open within that
closed vocabulary.

Rejected alternatives:

- Keeping the stage enum and centralizing only `next` links leaves schema,
  persistence, seeding, dashboard, and replay edits coupled to every stage.
- Loading TOML or JSON at runtime adds configuration authority, file parsing,
  provenance, reload, and failure modes that the requested baseline does not
  need.
- Fully programmable stage callbacks weaken deterministic replay and permit
  behavior outside PISCT's typed authority model.

## P12-S03 Owner and semantic model

`src/coordination/workflow.rs` is the sole owner of the active workflow
definition, stage identity, definition validation, canonical definition digest,
and queries over workflow semantics.

### P12-S03.1 Stage identity

`LifecycleStage` becomes a private semantic newtype over a canonical static stage
identifier. It remains `Copy`, ordered, hashable, serializable, and usable as a
map/set key. Callers cannot construct an arbitrary stage. Deserialization and
persistence parsing resolve authored text through a validated definition and
reject an unknown identifier with a semantic error.

The stage identifier grammar is:

```text
[a-z][a-z0-9]*("_"[a-z0-9]+)*
```

Identifiers are non-empty, unique, ASCII, at most 64 bytes, and serialized
exactly as authored in the definition. Display, JSON, MCP values, check-policy
values, ledger payloads, and projections use the same identifier.
The exact identifier `stay` is reserved for the canonical transition destination
sentinel and cannot name a definition or stage.

One internal declaration macro or equivalent single declaration block may
generate the production associated constants and stage rows together. It must
not maintain a separately ordered index. Current internal associated names may
remain source-compatible when generated from that block.

`LifecycleStageInput` must no longer own a second stage list. MCP request and view
types use the same semantic stage type directly or through a transparent alias.
Its JSON Schema string enumeration is generated from the active definition in
declaration order.

### P12-S03.2 Definition types

The normalized compiled model contains:

```text
WorkflowDefinition
├── definition_id
├── stages: ordered StageDefinition[]
└── transitions: ordered TransitionDefinition[]

StageDefinition
├── stage
├── active_project_stage
├── engine_primitive
├── action: optional ActionDefinition
├── review_kind: none | planning | boundary
├── submission_policy
├── invalidation_class
└── terminal

ActionDefinition
├── activation
├── target_selector
├── role
├── action_kind
├── precedence
└── dependency_selector

TransitionDefinition
├── source: unstarted | stage
├── trigger
├── predicate
├── destination: stay | stage
└── recovery
```

The least-powerful closed enums are:

| Concept | Required existing semantic choices |
| --- | --- |
| Engine primitive | symbolic, planning authoring, planning review, task implementation, boundary review, planning generation, publication, terminal |
| Activation | project creation, accepted planning snapshot, task implementation completion, normal stage acceptance, replanning, direct reopen |
| Target selector | project, every task, every cycle, every initiative, completed task |
| Dependency selector | none, declared task predecessors, descendant tasks, descendant cycles, descendant initiatives, same-task implementation, project boundary |
| Review kind | none, planning, boundary |
| Submission policy | normal release, planning-review return, worker Git completion, generated-planning completion, publication completion |
| Invalidation class | none, planning, execution, boundary, generation, publication |
| Transition trigger | `project_started`, `authoring_completed`, `planning_review_accepted`, `stage_accepted`, `replanning_requested`, `planning_review_returned`, `planning_finding_corrected`, `boundary_changes_requested`, `accepted_task_review_reopened`, `direct_reopen` |
| Transition predicate | always, snapshot absent/present, candidate published/accepted, all current actions accepted, preserved execution accepted, project boundary accepted, exact interrupted stage, exact observed stage |

Names may differ in source when a narrower representation expresses the same
closed choices. The definition, not consumer-side matches, owns their combination.

The production definition identifier is exactly `pisct_default_workflow_v1`.
Definition identifiers use the stage grammar from P12-S03.1 and the same 64-byte
limit. They are diagnostic and digest identities, not user-selected names.

### P12-S03.3 Phases and construction

The declaration is authored compile-time data. Validation produces the one
normalized runtime definition. A service, store, schema emitter, check-policy
parser, or dashboard consumer receives only the normalized definition.

Use a safe process-wide immutable initializer such as `OnceLock`; do not use
process-global mutable state. Initialization is deterministic, contains no I/O,
and returns a typed definition error. A service must fail before opening or
mutating a database when the active definition is invalid.

Test-only definitions use the same validator and query implementation as
production. They must not add production-visible constructors or bypass
validation.

## P12-S04 Definition invariants and failures

Validation must reject every definition with any of these properties:

1. invalid or duplicate definition/stage identity;
2. empty stage or transition collections;
3. no `unstarted` transition, overlapping `unstarted` predicates, or an
   `unstarted` predicate set that does not select exactly one entry for every
   supported startup context;
4. zero terminal stages, or a terminal stage with an outgoing normal transition
   or action;
5. a dangling stage, active-project-stage, or transition reference;
6. an action stage active under a stage that is not a project stage;
7. an unreachable routed/action stage or a nonterminal routed stage that cannot
   reach a terminal; a `symbolic` stage is intentionally exempt and must have no
   action or transition;
8. duplicate or ambiguous `(source, trigger, predicate)` transitions, including
   two predicates that can be true for the same normalized context;
9. a normal transition cycle; cycles are legal only when every back edge is
   explicitly classified as recovery/replanning/direct-reopen;
10. a role, action kind, review kind, submission policy, target selector,
    dependency selector, or engine primitive combination that PISCT cannot
    execute safely;
11. missing or duplicate positive precedence among actions active in the same
    project stage when deterministic ordering would be ambiguous;
12. a dependency selector whose source/target hierarchy relationship is invalid;
13. a planning, boundary, generation, publication, or terminal stage without its
    required typed authority and submission behavior;
14. a definition whose canonical representation or digest cannot be produced.

`WorkflowDefinitionError` or an equivalently focused type distinguishes identity,
reference, reachability, transition, cycle, action, authority, precedence, and
serialization failures. External input errors remain invalid input; persisted
unknown stages remain corruption; startup definition failures remain service-open
failures. No path panics on authored, stored, or configured data.

## P12-S05 Canonical production definition

The production definition contains these exact stage IDs and observable
relationships:

| Stage | Active project stage | Primitive/action owner | Precedence |
| --- | --- | --- | ---: |
| `directive` | `directive` | symbolic schema/status compatibility; never a persisted project state and no selectable action | — |
| `authored_planning` | `authored_planning` | coordinator authoring on project | 2 |
| `planning_review` | `planning_review` | reviewer planning report on project | 3 |
| `implementation` | `implementation` | worker implementation on every task | 5 |
| `task_review` | `implementation` | reviewer boundary report on completed task | 4 |
| `holistic_cycle_review` | `implementation` | reviewer boundary report on every cycle | 6 |
| `initiative_review` | `implementation` | reviewer boundary report on every initiative | 7 |
| `project_review` | `implementation` | reviewer boundary report on project | 8 |
| `generated_planning_snapshot` | `generated_planning_snapshot` | coordinator generation on project | 9 |
| `authorized_publication` | `authorized_publication` | coordinator publication on project | 10 |
| `complete` | `complete` | terminal state; no selectable action | — |

The current persisted normal project progression remains:

```text
unstarted
  -> authored_planning
  -> planning_review
  -> implementation
  -> generated_planning_snapshot
  -> authorized_publication
  -> complete
```

Task review, holistic cycle review, initiative review, and project review remain
ordered action stages active under the `implementation` project stage. A project
cannot advance from implementation until the existing dependency, accepted-review,
and project-boundary predicates are satisfied.

`directive` remains a valid serialized/MCP stage symbol because removing it would
change the production vocabulary, but baseline project startup never persists it:
`ProjectStarted` records `from = None` and selects `authored_planning` when no
snapshot exists or `planning_review` when one exists. The definition therefore
classifies `directive` with the closed `symbolic` engine primitive. Symbolic stages
participate in identity, serialization, JSON Schema, canonical digest, and unknown
stage rejection, but never in routing, action activation, reachability, or
persistence as a project stage.

Existing exceptional routes remain exact:

- a new or revised snapshot routes authoring to planning review;
- accepted planning review enters implementation or resumes the exact interrupted
  state under the existing planning-projection rules;
- planning changes requested returns only through existing candidate/reauthoring
  behavior;
- boundary changes requested rewinds a later observed project stage to
  implementation and retains current selective invalidation/reseed semantics;
- active replanning routes the eligible interruption state to planning review and
  returns through its frozen resume authority;
- direct reopen routes complete work to implementation with the same generation,
  receipt, invalidation, sibling-retention, and publication rules;
- accepted project boundary review routes implementation directly to generated
  planning; accepted generation routes to publication; accepted publication
  routes to complete.

### P12-S05.1 Exhaustive production transition rows

`stay` means that the reducer applies its existing invalidation/reseed effects
without emitting a lifecycle-advance event. Predicates receive only the frozen
typed facts named below; they cannot query arbitrary state or execute callbacks.

| Source | Canonical trigger | Predicate | Destination | Recovery |
| --- | --- | --- | --- | --- |
| unstarted | `project_started` | no published snapshot exists | `authored_planning` | no |
| unstarted | `project_started` | a published snapshot exists | `planning_review` | no |
| `authored_planning` | `authoring_completed` | author action completed and its candidate snapshot is published | `planning_review` | no |
| `planning_review` | `planning_review_accepted` | candidate snapshot accepted through the specialized planning-review decision | `implementation` | no |
| `planning_review` | `stage_accepted` | all current actions accepted and preserved implementation plus task-review actions are accepted | `holistic_cycle_review` | no |
| `planning_review` | `stage_accepted` | all current actions accepted and the preserved-execution shortcut is false | `implementation` | no |
| `implementation` | `stage_accepted` | accepted current project-target boundary review | `generated_planning_snapshot` | no |
| `generated_planning_snapshot` | `stage_accepted` | accepted generation action and all current actions accepted | `authorized_publication` | no |
| `authorized_publication` | `stage_accepted` | accepted publication action and all current actions accepted | `complete` | no |
| `implementation` | `replanning_requested` | accepted snapshot exists and a replacement candidate is published | `planning_review` | yes |
| `planning_review` | `planning_review_returned` | interrupted stage is `authored_planning` | `authored_planning` | yes |
| `planning_review` | `planning_review_returned` | interrupted stage is `implementation` | `implementation` | yes |
| `planning_review` | `planning_finding_corrected` | interrupted stage is `authored_planning` | `authored_planning` | yes |
| `planning_review` | `planning_finding_corrected` | interrupted stage is `implementation` | `implementation` | yes |
| `implementation` | `boundary_changes_requested` | observed stage is `implementation` | stay | yes |
| `implementation` | `accepted_task_review_reopened` | observed stage is `implementation` | stay | yes |
| `holistic_cycle_review` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `initiative_review` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `project_review` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `generated_planning_snapshot` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `authorized_publication` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `complete` | `boundary_changes_requested` | observed stage is the source | `implementation` | yes |
| `holistic_cycle_review` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `initiative_review` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `project_review` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `generated_planning_snapshot` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `authorized_publication` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `complete` | `accepted_task_review_reopened` | observed stage is the source | `implementation` | yes |
| `complete` | `direct_reopen` | exact completed project and frozen reopen closure validated | `implementation` | yes |

The trigger-to-reducer/event mapping is exact:

| Trigger | Existing normalized reducer/event boundary |
| --- | --- |
| `project_started` | `RoleEventPayload::ProjectStarted` / `project_started` |
| `authoring_completed` | completed authored-planning `AssignmentSubmitted` with a published candidate |
| `planning_review_accepted` | `RoleEventPayload::PlanningSnapshotAccepted` / `planning_snapshot_accepted` |
| `stage_accepted` | accepted current action handled by `lifecycle_advance_after` or accepted project boundary decision |
| `replanning_requested` | `RoleEventPayload::PlanningSnapshotProposed` carrying the implementation-to-review advance |
| `planning_review_returned` | `RoleEventPayload::PlanningSnapshotReturned` / `planning_snapshot_returned` |
| `planning_finding_corrected` | `RoleEventPayload::FindingResolved` carrying `PlanningReviewCorrection` |
| `boundary_changes_requested` | `RoleEventPayload::BoundaryReviewChangesRequested` |
| `accepted_task_review_reopened` | `RoleEventPayload::AcceptedReopened` |
| `direct_reopen` | direct-reopen command/receipt reducer applying complete-to-implementation |

Planning-candidate currentness rejects boundary correction or accepted-task
reopen while the project is in `planning_review`; this remains the reducer-owned
`PlanningCandidateActive` guard and does not become a transition. Review action
stages do not advance merely because an individual review is accepted. Task,
cycle, initiative, and project dependency closure remains the reducer-owned
predicate that makes the project boundary row eligible.

The definition owns every source/trigger/predicate/destination combination in
the table. Reducers own only the named typed predicate inputs, atomic mutation,
and emitted evidence. An observed stage and trigger with no applicable row is an
invalid lifecycle transition; it is never routed by a fallback successor.

The definition owns the destinations and stage membership. Existing lifecycle
reducers continue to own atomic event application, frozen authority, currentness,
generation, receipt, and invalidation calculations.

## P12-S06 Generic action topology

Action construction must resolve its stage, role, action kind, target set,
precedence, activation, and dependency selector from the active definition.
The lifecycle engine continues to resolve concrete P/I/S/C/T instances,
generations, snapshot authority, and dependency paths.

The production templates preserve:

| Stage | Target selection | Dependency selection | Activation |
| --- | --- | --- | --- |
| authored planning | project | none | project creation or authorized reauthoring |
| planning review | project | none | accepted candidate snapshot |
| implementation | each task | declared task predecessors | accepted planning |
| task review | completed task | same-task implementation | implementation completion |
| holistic cycle review | each cycle | descendant tasks | accepted planning |
| initiative review | each initiative | descendant cycles | accepted planning |
| project review | project | descendant initiatives | accepted planning |
| generated planning snapshot | project | project boundary | accepted planning |
| authorized publication | project | project boundary | accepted planning |

The project planning review and project boundary review may continue to require
distinct generations because they share target path and action kind. That
generation rule remains an engine invariant and must be derived from the two
definition entries rather than a hard-coded stage-name list.

Consumer code may compare a named stage only inside the closed adapter that
implements the stage's selected engine primitive. Such a comparison must not own
registration, serialized identity, ordering, project membership, successor,
schema enumeration, or generic action topology. Adding another stage that selects
an existing primitive must not require another consumer edit.

## P12-S07 Persistence and audit binding

The fresh-only database family advances to exact
`pisct:coordination:v9`. No migration or fallback is provided.

Canonical metadata contains:

- `schema_identity = pisct:coordination:v9`;
- the compiled schema-contract digest;
- `workflow_contract_digest`, computed from the complete normalized active
  definition with domain separator
  `pisct:coordination:workflow-definition:v1`.

The digest includes definition identity, declaration order, every stage field,
every action field, and every transition field. Equivalent active definitions
produce identical bytes and digest; any semantic workflow change changes the
digest. Database-family admission verifies schema and workflow metadata before a
writer, dashboard, projection, or request service is published. An older,
missing, partial, extra, or mismatched family fails closed without mutation.

### P12-S07.1 Canonical workflow bytes

Canonical workflow bytes are compact UTF-8 JSON with no whitespace or trailing
newline. They are one positional frame with this exact order:

```text
[
  "pisct:coordination:workflow-definition:v1",
  definition_id,
  [
    [stage_id, active_project_stage_id, engine_primitive,
     action_or_null, review_kind, submission_policy, invalidation_class,
     terminal_boolean]
  ],
  [
    [source_stage_or_null, trigger, predicate,
     destination_stage_or_"stay", recovery_boolean]
  ]
]
```

An action is encoded as this positional frame:

```text
[activation, target_selector, role, action_kind,
 precedence_unsigned_decimal, dependency_selector]
```

All identifiers and enum choices are their canonical lowercase snake-case
strings. `null` is used only for an unstarted transition source or absent action.
Booleans are JSON `true`/`false`; precedence is an unquoted base-10 JSON integer.
Stage and transition arrays retain validated declaration order. No map/object,
omitted value, alternate escape, insignificant whitespace, or platform newline
participates in the canonical representation.

The workflow contract digest is lowercase hexadecimal SHA-256 of those exact
bytes, stored as `sha256:` followed by 64 hexadecimal characters.

The required canonical fixture is:

```json
["pisct:coordination:workflow-definition:v1","fixture_v1",[["start","start","planning_authoring",["project_created","project","coordinator","author",1,"none"],"none","normal_release","planning",false],["done","done","terminal",null,"none","terminal","none",true]],[[null,"project_started","no_published_snapshot","start",false],["start","stage_accepted","all_active_actions_accepted","done",false]]]
```

It is exactly 399 bytes and its required digest is:

```text
sha256:c34912da8a8bec8dccad19eb4780435119f5610f7a6a917afe44da9b7f4bc38d
```

SQL stores canonical stage text but no longer enumerates the complete lifecycle
vocabulary in `CHECK` constraints or literal query lists. Typed reducers and
replay parse stored stage text through the active definition. Queries that select
workflow classes obtain the relevant stage IDs from definition properties and
bind them as values or filter typed results; they do not embed a copied list.

Ledger and receipt shapes remain unchanged unless the workflow digest is required
in existing family metadata. All replay, rebuild, direct-reopen, stale-context,
idempotency, and byte-equivalent retry behavior remains exact under the bound
definition.

## P12-S08 MCP, policy, dashboard, and documentation

The 28-operation MCP surface and request/result JSON remain unchanged for the
production definition. Every JSON Schema location that accepts or emits a
lifecycle stage enumerates the active definition's exact stage IDs through the
semantic stage type. No hand-maintained MCP enum remains.

`.pisct/checks.json` continues to select checks by role and lifecycle stage. Its
stage values deserialize through the active definition; unknown values fail
policy admission. The policy file itself retains its current values and behavior.

Lifecycle prompt selection, verification applicability, submission handling,
read output, and status views use definition queries or closed primitive adapters.
Dashboard current-action and review-level derivation uses the same
`active_project_stage` relationship as lifecycle selection.

Update current README and focused documentation from v8 to v9 and describe the
compiled workflow-definition/digest authority where persistence, lifecycle, MCP
schema, or conformance behavior is already documented. Do not add a second stage
catalog to prose. Source and MCP schemas remain authority for the exact stage
set.

Bundled PISCT skills change only if source evidence shows that they duplicate a
runtime stage catalog or contradict the new owner. Installed skills and
`no-mcp/` remain untouched.

## P12-S09 Behavior and error matrix

| Condition | Required result |
| --- | --- |
| Production definition validates | Service may proceed to database-family admission |
| Production definition invalid | Service open fails before filesystem/database mutation |
| Known stage parsed from JSON, policy, or storage | One canonical `LifecycleStage` value |
| Unknown external stage | Existing invalid-input or policy-invalid failure; no mutation |
| Unknown persisted stage | Corrupt-ledger/catalog failure; no replay substitution |
| Definition has dangling transition or action reference | Definition validation failure |
| Definition has ambiguous trigger | Definition validation failure |
| Definition has unintended cycle or dead end | Definition validation failure |
| Exact v9 schema and workflow digest | Family may reopen after typed read-only validation |
| Missing or mismatched workflow digest | Non-retryable family rejection without mutation |
| Existing production scenario | Same actions, roles, ordering, transitions, receipts, and output as cycle base |
| Test definition inserts a stage using existing primitives | Generic schema, routing, currentness, and action planning include it without consumer edits |
| Test definition removes that stage and reconnects valid edges | Generic consumers omit it and the definition remains valid |

## P12-S10 Concrete source and test outline

### P12-S10.1 Definition owner

- Add `src/coordination/workflow.rs` and register it from
  `src/coordination/mod.rs`.
- Move lifecycle stage identity, text parsing, serialization, JSON Schema,
  definition validation, canonical digest, stage queries, project membership,
  transition lookup, and action-template queries into that owner.
- Remove the domain and role stage enums and the lifecycle parser/successor
  tables they replace.
- Add focused unit tests beside the owner for every P12-S04 rejection and stable
  canonical digest behavior.

### P12-S10.2 Runtime consumers

- Convert lifecycle action seeding, task-review derivation, currentness,
  progression, replanning, direct reopen, replay, submission selection, prompt,
  verification, check policy, read output, and dashboard classification to the
  definition queries or closed primitive adapters.
- Remove copied complete stage lists from production SQL and source matches.
- Preserve atomicity and existing reducer/event shapes.
- Add focused lifecycle tests proving production parity and an inserted/removed
  fixture stage across routing, action topology, and project-stage membership.

### P12-S10.3 Family, protocol, and documentation

- Bind the normalized definition digest into exact v9 family metadata and update
  database classification/readback without migration.
- Generate MCP stage enums from the definition and retain exact current values.
- Update current v9 documentation and exact contract/conformance expectations.
- Add direct tests for invalid startup definition, workflow-digest mismatch,
  exact v9 reopen, MCP schema parity, check-policy rejection, dashboard parity,
  replay/rebuild, and direct-reopen parity.

## P12-S11 Verification and process hygiene

Behavior tasks use named focused RED tests that fail because the old closed lists
or matches do not consult a definition. GREEN evidence must exercise the same
production boundary; a test-only duplicate implementation is not evidence.

Before every focused or final gate, audit active processes for this repository's
`pisct-mcp`, Cargo, rustc, Clippy, Rust test binaries, Node fixtures, and dashboard
processes. Reap only finished, stale, or cycle-owned processes after resolving
their exact PID, parent, command, working directory, and ownership. Never signal
an unrelated process or run concurrent commands that contend for the same Cargo
target directory.

Task closure runs focused tests for the changed definition, lifecycle,
persistence, MCP, dashboard, replay, and policy systems. Cycle closure runs the
repository's applicable cycle-level checks from `.pisct/checks.json` and the
committed command inventory, including formatting, all targets, Required Clippy,
comprehensive/stress conformance, Node tests, plugin validation when tracked
plugin files change, release build, binary help/path checks, Git integrity, diff
inspection, and a complete PISCT-owned executable-unsafe scan.

After the reviewed candidate is published and remote `main` is fetched and
verified, audit the same process families and require zero active cycle-owned
processes. Only then run `cargo clean`, record its removal counts, and repeat the
process audit. `cargo clean` is never a pre-test repair, never runs concurrently
with Cargo or a PISCT process, and never substitutes for runtime cleanup.

## P12-S12 Acceptance

The initiative is complete only when:

1. `src/coordination/workflow.rs` is the single production owner of stage
   registration, identity, ordering, project membership, action composition, and
   transition destinations;
2. the production definition validates and reproduces every current stage,
   action, dependency, precedence, transition, authority, review, verification,
   reopening, publication, and audit outcome;
3. no second complete stage enum, parser table, SQL stage list, successor table,
   dashboard grouping, or MCP stage vocabulary remains in production source;
4. fixture definitions prove insertion and removal of a stage using existing
   primitives without editing consumers;
5. exact v9 family admission binds both schema and workflow digests and rejects
   mismatches without mutation;
6. unknown external and persisted stages fail at their typed boundaries;
7. P/I/S/C/T behavior, the 28 tools, dependencies, features, MSRV, package/plugin
   versions, installed skills, `no-mcp/`, and raw-guidance parsers are unchanged;
8. focused task evidence, independent task reviews, final cycle gates, and an
   independent holistic review are clean;
9. logical commits contain only the planned artifacts and the canonical worktree
   is clean;
10. the immutable candidate is published to authority `main`, fetched back, and
    proven equal to local and tracking `main`; and
11. the post-publication zero-process predicate, `cargo clean`, removal counts,
    and final zero-process audit are recorded.
