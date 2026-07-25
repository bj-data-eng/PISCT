# P01-I07 Checkout Semantics And Dashboard Navigation

- Workspace: `surgeist-agent`
- Project: `P01` Surgeist Agent
- Initiative: `P01/I07`
- Owning repository: `surgeist-agent`
- Input directive:
  `plans/P01-surgeist-agent/P01-checkout-dashboard-directive.md`
- Directive revision:
  `sha256:997c70ae199d63407efc184bdf58d83331dc1cff06ae1892e09b8038b87e6f82`

## 1 Outcome

`surgeist-agent` uses one canonical resource-oriented task lifecycle:

```text
pending --check_out_next_task--> checked_out
checked_out --set_task_state(block)--> blocked
checked_out --set_task_state(complete)--> completed
checked_out --check_in_task--> pending
blocked --check_in_task--> pending
```

The task's coordinating workspace domain is recorded while the task is
`checked_out` or `blocked`. It is cleared when the task becomes `pending` or
`completed`. A checkout has no timer, lease, expiration, transient worker
identity, or independently recoverable owner.

The dashboard presents that lifecycle as `In Progress`, provides compact
workspace-first accordion navigation, shows only canonical `V0x` revision
labels, and removes the redundant next-work and top scope controls.

The bundled workflow also establishes `initiatives/` as the canonical
initiative-document directory and ISO 2145 clause numbering as the sole
section-reference system for project, initiative, sequence, cycle, and task
planning documents.

## 2 Non-Goals

- No new scheduling policy, dependency behavior, queue ordering, claim,
  recovery, timeout, lease, worker identity, authentication, authorization, or
  policy engine.
- No change to hierarchy notation, revision notation, Git attribution,
  supersession, project or initiative ownership, coordination runs, handoffs,
  candidates, archive behavior, purge behavior, or retrospective import
  intent.
- No removal or semantic change to `WorkQueue.next`; it remains the first
  eligible ready item in deterministic hierarchy order.
- No dashboard write controls, drag-and-drop hierarchy editing, persisted UI
  preferences, search, new HTTP endpoint, non-loopback listener, or widget
  change.
- No cloud support, remote database, runtime, Cargo, or committed npm
  dependency, CI workflow, Git hook, generator, root repository edit, or
  sibling repository edit. Real-browser verification uses only the
  already-installed Browser plugin's Playwright control.
- No deletion or replacement of the installed `surgeist-agent` workspace.
- No old tool aliases, Rust aliases, legacy status variants, dual serialized
  spellings, fallback decoding, or mixed check-in/check-out guidance in the
  final state.
- No change to the `P/I/S/C/T/V` telemetry hierarchy, no per-task plan files,
  and no document-local mnemonic section identifiers.

## 3 Current Evidence

At cycle base `400e410367332504688c3c76e8c567280d7569e4`, the repository is
clean and local `main` equals `origin/main`.

The current public model in `src/model.rs` defines `TaskStatus::CheckedIn`,
`CheckInNextTaskRequest`, `CheckOutTaskRequest`,
`checked_in_by_workspace_id`, `Command::CheckInNextTask`, and
`Command::CheckOutTask`. `EventPayload::TaskCheckedIn` currently means
reservation, while `EventPayload::TaskCheckedOut` currently means release.
`EventKind` and serialized `task_checked_in` / `task_checked_out` values follow
those reversed meanings.

The schema in `src/store.rs` is version `7`. Its task projection accepts
`checked_in` and stores `checked_in_by_workspace_id`. Startup accepts only
schema `7`; projection replay deserializes the current event payloads and
requires the stored event kind to agree with the derived payload kind.
Idempotent command replay compares the complete stored `command_json`, so an
exact semantic upgrade must transform command receipts as well as events and
projection rows.

The history-import authoring model accepts only `pending` and `completed`
terminal task states. Its resolved event representation nevertheless embeds
`TaskStatus`, so the schema upgrade must prove that all persisted status-bearing
structures are canonical after conversion.

The dashboard in `assets/dashboard.html` currently:

- renders project and initiative markers as `N revisions`;
- prefixes cycle and queue revision metadata with `Spec`;
- renders `checked_in` as `checked in`;
- contains a dedicated `Next Eligible Work` surface;
- contains a top `Workspace | Project` segmented control; and
- renders every workspace's project list permanently expanded.

The rail already owns workspace-qualified project selection and the URL helper
already serializes both `workspace` and `project`, so the top scope toggle is
not required for routing.

The canonical workflow currently names initiative documents under
`plans/Pnn-<project-slug>/specs/` in `skills/workflow/SKILL.md` and
`skills/workflow/references/canonical-gate.md`. The same reference requires
invented stable section identifiers and propagates “section IDs” through cycle
plans, reviews, completion reports, and handoffs. That vocabulary is not part
of the canonical telemetry hierarchy and previously produced ambiguous labels
such as `I07-S1` beside the real sequence `P01/I07/S01`.

Baseline verification passes:

- `cargo test --offline --locked --all-targets`: 162 passed;
- `cargo fmt --check`; and
- `cargo clippy --offline --locked --all-targets -- -F unsafe-code -F
  clippy::too_many_lines -D warnings`.

## 4 Ownership And Trust Boundaries

`surgeist-agent` owns task lifecycle terminology, MCP transport contracts,
event serialization, projection schema and replay, local Turso schema upgrade,
compact reads, dashboard rendering, bundled skills and profiles, tests, and
documentation.

The coordinator remains the only workflow-authorized writer. The target
workspace owns the work, while optional `actor_workspace_id` records the stable
crate/workspace domain performing an authorized write. It is provenance, not
authentication. A transient implementation worker is not an actor.

The ledger is authoritative audit evidence. The upgrade may change stored
representation only to correct the terminology while preserving each event's
semantic action, sequence, identity, command identity, actor, subject,
timestamp, and workspace. Git objects and repositories are outside the
database boundary and must not be changed.

## 5 Canonical Public Task Model

Replace the public request types with:

```rust
pub struct CheckOutNextTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub scope: Option<String>,
}

pub struct CheckInTaskRequest {
    pub command_id: String,
    pub workspace_id: String,
    pub actor_workspace_id: Option<String>,
    pub expected_workspace_sequence: i64,
    pub task_path: String,
    pub note: Option<String>,
}
```

`CheckOutNextTaskRequest` keeps the existing normalization, optional canonical
scope, deterministic selection, cursor, actor defaulting, and command
idempotency contracts. `CheckInTaskRequest` keeps the existing exact task path,
optional note, cursor, actor defaulting, and idempotency contracts.

Replace `TaskStatus::CheckedIn` with `TaskStatus::CheckedOut`. Its sole JSON,
schema, database, and compact-read spelling is `checked_out`.

Replace every public snapshot field named
`checked_in_by_workspace_id` with `checked_out_by_workspace_id`. The field is:

- `Some(actor_workspace_id)` for `checked_out` and `blocked`;
- `None` for `pending` and `completed`; and
- the stable workspace domain coordinating the work, not a worker session.

`src/lib.rs` reexports only the new request types and canonical snapshot shape.
No deprecated alias, Serde alias, conversion shim, duplicate field, or old
variant remains.

## 6 Canonical Command And Event Model

Replace the internal commands with:

```rust
Command::CheckOutNextTask {
    header: CommandHeader,
    scope: Option<EntityPath>,
}

Command::CheckInTask {
    header: CommandHeader,
    task_path: EntityPath,
    note: Option<String>,
}
```

Their serialized `command` tags are exactly `check_out_next_task` and
`check_in_task`.

The event model uses the action that actually occurred:

```rust
EventPayload::TaskCheckedOut {
    task_id: String,
}

EventPayload::TaskCheckedIn {
    task_id: String,
    previous: TaskStatus,
    checked_out_by_workspace_id: String,
    note: Option<String>,
}
```

`TaskCheckedOut` is the reservation event and derives
`EventKind::TaskCheckedOut` / `task_checked_out`.
`TaskCheckedIn` is the release event and derives
`EventKind::TaskCheckedIn` / `task_checked_in`.

`TaskStateChanged` uses `TaskStatus::CheckedOut` as the previous state for
ordinary block and complete transitions. Its event kind remains
`task_blocked` or `task_completed` according to the resulting state.

Event subjects, event and command IDs, actor workspace, target workspace,
cursor behavior, timestamps, immutable retry responses, and error envelopes
remain unchanged.

## 7 Task Transition Contract

`check_out_next_task` atomically selects the first eligible task in canonical
project, initiative, sequence, cycle, and task order. Eligibility requires:

- active task and ancestors;
- `pending` task status;
- every declared same-cycle dependency `completed`; and
- optional scope containment.

On success, the task becomes `checked_out`,
`checked_out_by_workspace_id` becomes the command actor workspace, and the task
leaves `ready` while entering `current`.

`check_in_task` accepts only `checked_out` or `blocked`. It returns the task to
`pending`, clears `checked_out_by_workspace_id`, clears `blocked_reason`, and
preserves the prior checkout domain and optional note in the immutable
`TaskCheckedIn` event. It does not require the command actor to equal the
recorded checkout domain because the coordinator controls all writes.

`set_task_state(complete)` accepts only `checked_out`, changes it to
`completed`, and clears the checkout domain. `set_task_state(block)` accepts
only `checked_out`, requires a nonblank note, changes it to `blocked`, and
retains the checkout domain and blocker. A blocked task returns to pending only
through `check_in_task`.

Pending work cannot be checked in, blocked, or completed. Checked-out work
cannot be checked out again. Completed work cannot transition. Existing stale
cursor, archived ancestor, unknown path, dependency, scope, and idempotency
failures retain their structured behavior while using canonical terminology.

## 8 Atomic Schema 8 Upgrade

Set the sole current schema version to `8`.

Startup behavior is:

1. a database without `telemetry_meta` receives the schema `8` definition;
2. schema `7` is transformed to schema `8` in one immediate Turso transaction;
3. schema `8` opens normally and performs the existing rebuild audit; and
4. every other schema value is rejected as unsupported with expected version
   `8`.

The schema `7` transformation must:

- serialize with all writers;
- transform stored reservation command tag `check_in_next_task` to
  `check_out_next_task`;
- transform stored release command tag `check_out_task` to `check_in_task`;
- transform reservation payload type `task_checked_in` to
  `task_checked_out`;
- transform release payload type `task_checked_out` to `task_checked_in`;
- rename its release payload field from `checked_in_by_workspace_id` to
  `checked_out_by_workspace_id`;
- transform status value `checked_in` to `checked_out` in every typed
  status-bearing event payload;
- transform the corresponding stored `kind` values so each still agrees with
  its transformed payload;
- replace the task projection definition with status `checked_out`, column
  `checked_out_by_workspace_id`, and the exact canonical state constraint;
- rebuild every projection from the transformed ledger;
- audit dependency and projection invariants; and
- write schema version `8` only after all transformation and replay checks
  succeed.

The implementation must parse and transform typed JSON structure. It must not
perform unrestricted textual replacement that could modify a title, note,
artifact URI, workspace ID, or another caller-authored string.

The transformation preserves byte-for-byte:

- event `sequence`, `event_id`, `command_id`, `observed_at_ms`,
  `workspace_id`, `actor_workspace_id`, `subject_id`, and `subject`;
- all non-task-coordination command and event data;
- task identity, hierarchy, dependencies, archive state, blocker text, and
  current semantic state; and
- projection results other than the canonical status and checkout-domain field
  spelling.

Any malformed command receipt, payload, impossible status, replay failure,
constraint failure, or audit failure rolls back the complete transaction. A
fresh connection must then observe schema version `7`, the same ledger rows
and values, the same command receipts, the same projection rows and values,
and the same projection cursor that were observable before the attempt.
Physical database, WAL, and journal bytes are not part of the contract. A
successful upgrade is restart-stable and never reruns.

The implementation may retain the exact schema `7` to `8` startup upgrade
needed by installed databases. It must not retain old public tools, runtime
event variants, status aliases, dual projection columns, or dual schema output
after the transaction commits.

## 9 MCP Contract

The MCP tool roster replaces exactly:

| Removed tool | Canonical tool |
| --- | --- |
| `check_in_next_task` | `check_out_next_task` |
| `check_out_task` | `check_in_task` |

`check_out_next_task` is described as atomically checking out the first
eligible pending task in deterministic hierarchy order, optionally within a
canonical hierarchy scope.

`check_in_task` is described as returning checked-out or blocked work to
pending without discarding history.

Both tools retain:

```text
readOnlyHint=false
destructiveHint=false
idempotentHint=true
openWorldHint=false
```

`set_task_state` is described as completing or blocking checked-out work.
Every input and output schema is fully inlined and exposes only the canonical
request, status, and field names. Tool discovery contains no old route.

Server instructions, README, `skills/coordination`, complete workflow
instructions, canonical gate reference, worker/reviewer guidance, and agent
profiles must agree on:

```text
get_work_queue -> check_out_next_task -> get_work_queue
-> set_task_state/check_in_task -> get_work_queue
```

## 10 Compact Read And History Import Contract

Compact queue output emits `checked_out` for the occupied state and emits the
checkout workspace domain in the existing domain field position. Full JSON
uses `checked_out_by_workspace_id`.

Timeline summary output emits `task_checked_out` for reservation and
`task_checked_in` for return. Full JSON uses the canonical event payload and
status forms.

History import continues to author only `pending` or `completed` task state.
Its resolved internal representation, stored import event, preview, apply,
replay, schemas, and tests compile and serialize against
`TaskStatus::CheckedOut` without broadening accepted authored states.

The deterministic queue partition remains:

- `ready`: eligible `pending` work;
- `current`: `checked_out` and `blocked` work;
- `blocked`: blocked subset of current; and
- `next`: first item in ready order or absent.

## 11 Revision Labels

A visible hierarchy revision marker contains only one canonical revision code,
for example:

```text
V01
```

It must not contain a count, the word `revision`, the prefix `Spec`, the
revision path, or explanatory text.

For each hierarchy kind:

- a project marker is its latest directly owned project specification revision
  by greatest `published_sequence`, or absent when the project owns none;
- an initiative marker is its latest directly owned initiative specification
  revision by greatest `published_sequence`, or absent when none exists;
- a sequence marker is its exact `adopted_spec_revision.revision`; and
- a cycle marker is its exact bound `spec_revision.revision`.

Queue rows may retain the canonical revision value as metadata, but when shown
it is the bare `V0x` label without `Spec`. No surface displays `0 revisions`,
`1 revision`, or any other revision count.

## 12 Task Status Presentation

Dashboard data uses canonical JSON status `checked_out`. Human-facing badges
map it to exact text `In Progress` and the existing restrained blue in-progress
visual treatment.

`pending`, `blocked`, and `completed` retain their existing human-facing
meanings. Activity text maps `task_checked_out` to `Checked out` and
`task_checked_in` to `Checked in`.

Queue and task evidence read `checked_out_by_workspace_id` and may continue to
show its coordinating domain. No visible surface calls occupied work
`Checked In`.

## 13 Workspace Accordion Navigation

The left rail becomes the sole workspace/project scope selector.

Each workspace has:

- one selectable workspace row for workspace scope;
- one adjacent icon control with an accessible name for expanding or
  collapsing that workspace's project children;
- `aria-expanded` and `aria-controls` bound to a stable project-list element;
- a project count and ready count using the current compact rail density; and
- project rows that select a workspace-qualified project scope.

Interactive controls must not be nested. Keyboard focus, Enter/Space
activation, visible focus, current-page semantics, and screen-reader labels
must remain correct.

Initial route resolution expands the workspace containing the selected
project. A project selection expands its workspace before reveal/scroll.
Explicit accordion state survives snapshot refreshes and ordinary re-renders
for the page lifetime. Adding a newly observed workspace initializes it
collapsed unless it contains the active route.

The rail heading contains a dynamic `Collapse All` / `Expand All` control
matching the main execution-plan control:

- when any workspace project list is expanded, activation collapses all;
- when every workspace project list is collapsed, activation expands all; and
- the label and each workspace's ARIA state update immediately.

The current responsive horizontal rail may remain horizontal, but each
workspace keeps the same collapsible child relationship and no project list is
forced visible by responsive CSS.

## 14 Removed Dashboard Surfaces

Delete the complete `Next Eligible Work` section, its DOM references,
renderer, styles, responsive rules, and tests. The main content grid begins
with `Execution Plan`. This does not remove or recalculate `WorkQueue.next`.

Delete the top `Workspace | Project` segmented control, its DOM references,
state handlers, styles, responsive rules, roles, and tests. Page title,
eyebrow, path, metrics, activity, and URL continue to reflect the scope
selected from the rail.

The resulting dashboard must have no empty gap, stale ID lookup, null
reference, unreachable workspace scope, route ambiguity, content overlap, or
horizontal overflow at supported desktop and mobile viewports.

## 15 Browser Verification Contract

Add deterministic repository fixtures and unit coverage without adding a
dependency:

- `tests/fixtures/dashboard-seed-v8.json` describes at least two workspaces,
  two projects under each workspace, multiple revisions whose publication
  order differs, and pending, checked-out, blocked, and completed tasks.
- `tests/dashboard-ui.test.cjs` uses Node built-ins to prove revision
  selection, status labels, workspace disclosure state, collapse/expand-all
  state, selected-route reveal, and absence of the removed surface IDs and
  listeners.
- `tests/dashboard-fixture.mjs` uses only Node built-ins and stdio MCP to seed a
  temporary database from that tracked manifest through canonical server
  tools. It never opens Turso directly.
- `node tests/dashboard-fixture.mjs verify` creates an isolated temporary
  database, seeds it, starts the real dashboard on `127.0.0.1:0`, fetches its
  normal `/api/snapshot`, verifies the required projected states, and
  terminates both child processes and removes the database on every exit.
- `node tests/dashboard-fixture.mjs serve` performs the same seed, starts the
  dashboard, prints its loopback URL, and remains alive for the real-browser
  gate until terminated; signal and failure cleanup stop the dashboard and
  remove the temporary database.
- Existing routing and widget tests remain separate deterministic gates.

Real rendering uses the already-installed Browser plugin's Playwright control,
not a package-manager command:

1. start `node tests/dashboard-fixture.mjs serve` and capture its emitted
   loopback URL;
2. open an isolated browser tab at the workspace-qualified project URL;
3. verify workspace/project routing and accordion interactions at `1440x900`
   and `390x844`, including selected-project reveal, per-workspace disclosure,
   collapse all, expand all, bare revision labels, exact `In Progress` text,
   absence of removed controls, viewport overflow, console errors, and failed
   network requests;
4. capture desktop and mobile screenshots beneath the ignored
   `target/dashboard-browser/` directory and inspect them for overlap,
   truncation, density, and readable hierarchy; and
5. close the tab, terminate and wait for the fixture process, and confirm its
   dashboard child and temporary database were removed.

Any failed assertion, console error, failed request, blank render, cleanup
failure, or missing screenshot blocks acceptance. The required Browser plugin
is already installed in the authorized execution surface. This initiative must
not invoke `npx`, acquire `@playwright/cli`, install a browser, create an npm
manifest or lockfile, or add another dependency surface.

## 16 Planning Document Contract

The workflow skill and its canonical planning, review, and handoff references
must define this packet:

```text
plans/
`-- Pnn-<project-slug>/
    |-- Pnn-<artifact-slug>.<ext>
    |-- initiatives/
    |   `-- Pnn-Inn-<initiative-slug>.md
    |-- sequences/
    |   `-- Pnn-Inn-Snn-<sequence-slug>.md
    `-- cycles/
        `-- Pnn-Inn-Snn-Cnn-<cycle-slug>.md
```

`initiatives/` replaces `specs/` in every canonical creation path, packet
description, template, and example. “Initiative specification” may continue to
describe the document's semantic role; `specs/` is not a canonical directory
name.

Every Markdown planning document owned by a `P`, `I`, `S`, `C`, or `T` path
uses ISO 2145 division numbering:

- the H1 document title is unnumbered and retains the flattened canonical owner
  identity and title;
- H2 divisions are `1`, `2`, `3`, and so on;
- each deeper heading appends its one-based position within its parent, such as
  `4.1`, `4.2`, and `4.2.1`;
- Arabic numerals have no leading zero;
- a full stop separates hierarchy levels but never follows the final number;
- siblings are consecutive within their parent; and
- unnumbered body headings and mnemonic identifiers such as `I07-M1`,
  `I07-S1`, `DEC`, or `ACC` are forbidden.

Task IDs remain canonical telemetry identities and ordered content inside a
cycle plan. For example, the first task under clause `4 Tasks` is headed
`4.1 T01 <title>`. This rule does not authorize a per-task plan file.

Specifications, sequences, cycle plans, reviews, handoffs, and completion
reports cite exact ISO 2145 clause numbers rather than invented section IDs.
Clause numbering does not change MCP hierarchy paths, immutable revision paths,
or flattened planning filenames.

The current project directive, initiative document, and cycle plan must
themselves conform before publication. Already reviewed historical artifacts
are not silently rewritten by this initiative.

## 17 Focused Test Contract

### 17.1 Model and public API

- New request normalization produces only `CheckOutNextTask` and
  `CheckInTask`.
- `TaskStatus` serializes/deserializes only `checked_out` for occupied work.
- Public schemas and `src/lib.rs` expose only canonical names.
- Old request, enum, field, and serialized names are absent from owned source
  outside the narrowly scoped schema-upgrade decoder and its fixtures.

### 17.2 Store and workflow

- Checkout is atomic, deterministic, dependency-aware, scope-aware, and records
  the actor workspace domain.
- Check-in accepts checked-out and blocked work, returns pending, and clears
  checkout and blocker projection fields.
- Block retains the checkout domain; complete clears it.
- Invalid transitions, archived ancestors, stale cursors, and idempotent
  command replay remain exact.
- Current, ready, blocked, next, and cycle phase derive correctly from
  `checked_out`.
- Projection rebuild from schema `8` events is stable.

### 17.3 Schema upgrade

- A representative schema `7` database containing pending, checked-in,
  blocked, completed, release, block, complete, cross-domain actor, note,
  dependency, and unrelated events upgrades atomically.
- Every preserved event identity and immutable metadata field is equal before
  and after.
- Reservation, release, status, ownership field, event kind, command receipt,
  projection, compact read, timeline, and idempotent retry meanings are
  canonical after upgrade.
- Caller-authored text containing `checked_in`, `check_in_next_task`,
  `task_checked_out`, or `checked_in_by_workspace_id` is unchanged when it is
  not a typed discriminator or field.
- Restart does not rerun or change the result.
- Injected malformed JSON and replay/audit failure roll back every write and
  retain schema `7`.
- Fresh databases are created directly at schema `8`; unsupported versions are
  rejected with expected `8`.

### 17.4 MCP and compact reads

- Tool discovery contains `check_out_next_task` and `check_in_task`, not the
  removed tools.
- Descriptions, annotations, input schemas, output schemas, and structured
  errors use canonical terminology.
- Queue and timeline summaries and JSON use canonical status, event, and
  checkout-domain spellings.
- History import remains fully typed and accepts only pending/completed authored
  task states.

### 17.5 Dashboard

- Revision helper selects the latest directly owned project/initiative
  revision by `published_sequence` and emits only `V0x`.
- Sequence and cycle markers emit only their bound revision code.
- Checked-out badges render exact `In Progress`; activity actions are correct.
- No next-work or scope-toggle DOM, CSS, reference, renderer, or listener
  remains.
- Workspace accordions initialize, toggle, collapse all, expand all, retain
  state across refresh, reveal selected projects, and preserve
  workspace-qualified URL routing.
- Keyboard and ARIA behavior is exact.
- `node --test tests/dashboard-ui.test.cjs` proves deterministic presentation
  and interaction state.
- `node tests/dashboard-fixture.mjs verify` proves the tracked manifest reaches
  the dashboard through normal MCP writes, Turso projection, and HTTP reads.
- The Browser plugin procedure in clause `15` proves real desktop/mobile
  rendering and leaves inspectable screenshots under `target/`.

### 17.6 Documentation and skills

- README, server instructions, every affected skill/reference, and every agent
  profile use one checkout meaning.
- Skill validation passes for every changed skill.
- A repository search proves no obsolete terminology remains except the
  isolated schema `7` upgrade decoder and explicit migration fixtures.
- Workflow source names `initiatives/` everywhere canonical paths are defined,
  uses ISO 2145 rules exactly, and asks all review/handoff consumers for clause
  numbers rather than section IDs.
- The current directive, initiative document, and cycle plan have one
  unnumbered H1, complete hierarchical clause numbers, no leading zero, no
  terminal full stop, no skipped sibling, and no unnumbered body heading.

## 18 Architecture Constraints

Implementation must keep every function below 100 lines without suppression.
Schema-upgrade responsibilities belong in typed decode, transformation,
transaction orchestration, and projection replay helpers rather than growing
`TelemetryStore::initialize` or another monolithic function.

Dashboard fixture loading and browser-process orchestration remain test-only.
Production dashboard code owns presentation and interaction, not fixture or
automation branches. Documentation and skill wording consume the public MCP
contract and do not duplicate storage-upgrade implementation detail.

Planning-path and clause-number rules belong in
`skills/workflow/references/canonical-gate.md`; review and handoff references
consume that authority rather than restating a divergent numbering scheme.

## 19 Product Impacts

| Concern | Impact |
| --- | --- |
| Rust public API | Breaking request, status variant, and snapshot-field rename. |
| MCP API | Breaking replacement of two task coordination tools and their schemas. |
| Persisted format | Schema `7` is atomically transformed to canonical schema `8`. |
| Compact reads | Breaking occupied-status and event spelling change. |
| Dashboard | Workspace accordion navigation, exact revision labels, `In Progress`, and two removed surfaces. |
| Skills and profiles | Checkout/check-in workflow terminology, canonical `initiatives/` paths, and ISO 2145 clause references change everywhere affected. |
| Dependencies/features | None. |
| History import authored format | No accepted-state change. |
| MSRV | Preserve Rust `1.97`. |
| Root integration | None required for this leaf capability. |
| Safety | No executable `unsafe`; Clippy warning-free with `too_many_lines` forced at 100 and no suppression. |

Because the crate is pre-1.0 and the public API, MCP API, and stored format all
change incompatibly, the anticipated SemVer closure is `0.3.0` to `0.4.0`.
The final classification occurs only after the required whole-crate sprawl
review. The plugin manifest version must match the crate core version with a
fresh Codex cachebuster.

## 20 Rejected Material Alternatives

### 20.1 Keep the current names and change only dashboard text

Rejected because the MCP verbs, event meanings, status, and storage would
remain reversed and agents would continue reasoning from an incorrect resource
model.

### 20.2 Add aliases for both naming systems

Rejected because two tool and serialization vocabularies make current state,
idempotent replay, documentation, and agent behavior ambiguous.

### 20.3 Delete or replace the installed database

Rejected because P01 contains real coordination history that must remain
auditable.

### 20.4 Leave schema 7 events unchanged and reinterpret them during reads

Rejected because the ledger, projection, tool output, and replay would no
longer share one meaning.

### 20.5 Remove `WorkQueue.next` with its dashboard surface

Rejected because deterministic next-work selection remains useful to agents;
only the dedicated visual bar is redundant.

### 20.6 Make the whole workspace row toggle instead of remaining selectable

Rejected because removing the top scope control still requires an efficient,
unambiguous way to select workspace scope. A sibling disclosure control keeps
selection and accordion behavior accessible.

### 20.7 Retain `specs/` or mnemonic section identifiers

Rejected because the document owner is an initiative, while `specs/` names an
artifact type, and mnemonic section IDs collide with canonical hierarchy
components. `initiatives/` plus ISO 2145 clauses gives every agent one
deterministic path and citation system.

## 21 Initiative Acceptance

Product acceptance requires:

1. all public, MCP, persisted, compact, documentation, and skill behavior uses
   the canonical checkout model;
2. the installed P01 database upgrades atomically to schema `8` with its
   semantic history and current state preserved;
3. the dashboard satisfies every revision, status, removed-surface, accordion,
   routing, responsive, and accessibility requirement;
4. every focused and complete verification command passes with no warning,
   suppression, unsafe code, stale fixture, or obsolete final-state name;
5. direct MCP discovery/readback proves the canonical tool roster and schema
   `8` data; and
6. the workflow creates initiative documents only under `initiatives/`, every
   P/I/S/C/T planning document uses ISO 2145 clauses, and reviews and handoffs
   cite those clauses without ad hoc identifiers; and
7. no unrelated repository, database workspace, dependency, CI, hook, cloud,
   or root integration change occurs.
