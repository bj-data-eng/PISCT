# MCP Conformance Harness Plan

**Status:** Complete

## 01. Purpose

Build a deterministic test harness that exercises the Surgeist coordination
server through its real MCP stdio boundary using the same tool discovery,
metadata, requests, results, and errors available to Codex agents.

The harness will prove both individual tool contracts and ordered coordination
workflows. It will cover coordinator, worker, reviewer, document,
administrative, Git, verification, dashboard, persistence, replay, and
multi-process behavior without requiring an LLM for deterministic correctness
testing.

This document is an implementation plan. It does not replace the coordination
plane's canonical PISCT documents, authorize publication, or change the current
repository state.

## 02. Outcomes

The completed harness must provide:

1. A black-box MCP client that starts the production binary and communicates
   over stdio JSON-RPC.
2. A declarative catalog of action and sequence scenarios.
3. An independent, test-owned lifecycle oracle for generated sequence testing.
4. Exact workspace metadata and real temporary Git repositories.
5. Isolated local Turso storage for every scenario.
6. Deterministic captures for generated values such as generations, context
   digests, cursors, revisions, and Git object IDs.
7. Failure-atomicity checks for rejected and interrupted operations.
8. Cross-workspace, multi-project, multi-worktree, and concurrent-process tests.
9. Restart and replay checks through the public MCP surface.
10. Compact diagnostics that identify the failing scenario, step, request,
    response, model state, process output, and reproducible seed.
11. A coverage check that prevents a tool, lifecycle transition, error family,
    or critical invariant from silently falling outside the matrix.
12. A separate, small real-agent usability exercise that validates prompt and
    tool comprehension without making nondeterministic model behavior a
    correctness gate.
13. Public, agent-useful reads for every state the black-box matrix is required
    to prove; the harness will not compensate for missing observability by
    reading Turso.

## 03. Non-Goals

The harness will not:

- call service methods directly when a behavior is intended to be an MCP
  conformance assertion;
- open, edit, or query Turso directly from black-box scenarios;
- add production-visible test endpoints or back doors;
- duplicate the production lifecycle implementation in full;
- use dashboard HTTP routes as a substitute for MCP tool calls;
- depend on a cloud database, remote service, network access, or published
  package;
- invoke an LLM for ordinary protocol, state-machine, replay, or concurrency
  tests;
- assert unstable UUIDs, wall-clock timestamps, ports, process IDs, or temporary
  paths as fixed literal values;
- infer correctness from one end-state snapshot when intermediate ordering is
  part of the contract; or
- replace focused Rust unit tests for reducers, validation phases, and internal
  invariants.

## 04. Governing Test Boundary

The production `surgeist-agent-mcp` binary is the system under test.

Every black-box scenario must:

1. start the compiled binary with `serve`;
2. perform the MCP initialize handshake;
3. send `notifications/initialized`;
4. discover tools and resources from the running server;
5. call tools through `tools/call`;
6. provide exact Codex workspace metadata where repository identity is required;
7. observe state through documented MCP reads;
8. close stdin for graceful shutdown or terminate the process for an explicit
   crash scenario; and
9. restart the same database only when the scenario is testing persistence,
   replay, leadership recovery, or idempotent retry.

The harness may manipulate temporary Git repositories and operating-system
processes because those are external authorities surrounding the MCP server. It
must never mutate coordination state except through an MCP tool.

Internal Rust tests remain responsible for inspecting ledger rows, projection
rows, reducer details, and transaction internals. The black-box harness proves
that those internals produce the correct public behavior.

### 04.1 Agent-Facing Contract Prerequisites

Complete and review these product contracts before treating the corresponding
black-box scenarios as required:

1. Add a read-only `tool_help` operation generated from the same typed contract
   registry as tool discovery. It accepts one declared tool name and returns its
   preconditions, accepted path kinds, parameter meanings, state effects, next
   calls, recovery guidance, and one minimal example. Version the independent
   expected tool inventory when it lands.
2. Add a read-only `git_evidence` operation, or an equivalently explicit
   agent-facing read, for one canonical hierarchy path. Its structured result
   distinguishes commits recorded directly against that path from commits
   recursively aggregated from descendants. It also returns the bounded Git
   basis and span needed by the assigned reviewer. Compact output preserves the
   distinction without returning unrelated hierarchy state.
3. Add an optional canonical `path` to `dashboard_open`. A supplied project or
   descendant path selects that project and exact dashboard focus. With no path,
   one project may be selected automatically; multiple projects must produce a
   workspace-level dashboard or a structured ambiguity response rather than
   choosing the first project.
4. Document the shared-runtime transport limits and observable overflow
   behavior. A follower frame above the declared byte limit must close or reject
   that connection deterministically without mutation. A session above the
   declared limit must be rejected without disturbing admitted sessions. The
   public contract must state whether each boundary returns JSON-RPC or closes
   the transport before its exact outcome becomes conformance evidence.
5. Extend an existing bounded planning read, preferably structured
   `document_read`, to expose the current typed dependency edges and planning
   snapshot basis needed by an author or coordinator. Dependency edits and
   snapshot publication must be reconcilable without selecting an action or
   reading storage internals.
6. Extend bounded coordinator status so the current assignment exposes the
   latest persisted required-gate bundle state and digest. After a lost
   `coordinator_verify` response, the coordinator must be able to distinguish a
   complete persisted bundle from no bundle without rerunning checks.
7. Provide a non-creating caller-workspace status read. It returns whether the
   repository workspace is registered, its incarnation and cursor when present,
   and its project paths. This may be an optional-path form of
   `coordinator_status`; it must not recreate a purged workspace merely by
   reading it.
8. Ensure bounded status exposes the assignment reservation and the identifiers
   and states of findings under the requested scope. Every modeled
   `admin_correct` result must be distinguishable from its guarded prior state
   without relying on an aggregate finding count.
9. Expose the current publication operation and recovery state to the
   coordinator. Prepared, externally applied, attested, recorded, and failed
   publication states must be distinguishable after process loss without
   repeating an external push blindly.

These are real agent capabilities, not test hooks. If a prerequisite is
rejected as a product decision, narrow the corresponding black-box acceptance
criterion and retain the lower-level invariant in private Rust tests.

## 05. Test Architecture

### 05.1 Protocol Driver

Implement a test-only Rust MCP driver that:

- spawns `env!("CARGO_BIN_EXE_surgeist-agent-mcp")`;
- keeps stdin, stdout, and stderr separate;
- writes one JSON-RPC message per line;
- rejects non-JSON output on stdout;
- continuously captures stderr for diagnostics;
- allocates monotonically increasing request IDs;
- correlates out-of-order responses by request ID;
- supports concurrent in-flight requests;
- continuously drains stdout while optionally withholding one matched response
  from delivery to the logical client, stores that response in a bounded
  private buffer, and can discard it after a second client observes committed
  state;
- applies a deadline to every request and process transition;
- reports the last valid protocol message on timeout;
- distinguishes JSON-RPC errors, MCP `isError` results, process exits, malformed
  responses, and assertion failures;
- supports `tools/list`, `resources/list`, `resources/read`, and `tools/call`;
- can send intentionally malformed or oversized input for transport tests; and
- shuts down without leaving a server, dashboard listener, runtime record, or
  temporary directory behind.

Use raw JSON-RPC values in the driver instead of calling production service
methods. This tests the serialized boundary and prevents production request
types from making an incompatible wire change appear valid to the harness.

### 05.2 Runtime Fixture

Each ordinary scenario owns:

- one temporary directory;
- one fresh Turso database path;
- one loopback dashboard address using port `0`;
- one or more temporary Git repositories;
- one or more canonical worktrees;
- one server process;
- zero or more follower MCP processes; and
- a deterministic scenario seed.

Database paths must be unique across concurrently running tests. A scenario may
share its database between processes only when shared-runtime behavior is the
subject of that scenario.

Before spawn, remove inherited `SURGEIST_*` runtime variables and set the exact
fixture database path plus `SURGEIST_DASHBOARD_ADDR=127.0.0.1:0`. Preserve only
the ordinary host variables required for the already-installed Git, Cargo,
Rust, temporary-directory, and platform runtime. Every leader candidate and
follower in one scenario receives the same database and loopback settings;
tests that intentionally supply an invalid setting declare it as the behavior
under test.

The fixture records runtime files before cleanup and verifies that no child
process remains alive. On failure, a developer option may retain the fixture
directory and print its path. Retention must be opt-in and must never affect the
asserted result.

### 05.3 Repository Fixture

The repository fixture must create real Git repositories with:

- a deterministic initial branch;
- configured local author and committer identity;
- committed `AGENTS.md`, `.surgeist/checks.json`, and minimal project files;
- controllable clean and dirty states;
- controllable commits, branches, ancestry, and changed paths;
- optional linked worktrees sharing one Git common directory; and
- stable labels that map scenario names to captured object IDs.

Git commit IDs are captured at runtime. Tests assert relationships and returned
values against those captures rather than embedding SHA-1 literals.

The fixture may invoke the already-required local Git executable. It must pass
arguments as an array, check every exit status, and include stderr in failures.
It must not execute scenario-authored shell strings.

Construct caller metadata through one test-owned raw JSON factory. For a normal
repository-scoped call it emits:

```json
{
  "_meta": {
    "x-codex-turn-metadata": {
      "workspace_kind": "project",
      "workspaces": {
        "<canonical-worktree-root>": {}
      }
    }
  }
}
```

The driver places this object in the exact `tools/call` params envelope beside
`name` and `arguments`. Context-free calls omit it. Negative factories produce
missing, malformed, relative, non-Git, nonexistent, and multiple-workspace
variants without hand-authoring metadata in individual scenarios.

### 05.4 Scenario Loader

Store declarative scenarios as checked-in JSON. JSON is selected because MCP
arguments and results are JSON, `serde_json` is already present, and the format
does not require a second expression language or parser dependency.

Deserialize scenario files into test-owned Rust structures using
`#[serde(deny_unknown_fields)]`. Reject:

- unknown fields;
- duplicate scenario or step IDs;
- references to undeclared clients, repositories, captures, or steps;
- invalid JSON Pointers;
- unsupported control operations;
- an MCP call missing its expected success or failure class;
- a destructive operation without an explicit expected state effect; and
- a scenario with no declared coverage.

### 05.5 Capture And Reference Engine

Scenarios need to carry dynamic values without manual UUID handling. Support:

- JSON Pointer capture from a prior response;
- capture from repository fixture facts, including commit IDs and paths;
- scalar substitution into later arguments;
- whole-value substitution for arrays and objects;
- equality references between two responses;
- normalized snapshots that redact declared volatile fields; and
- explicit absence assertions.

Reference syntax must be deliberately small. A value object of the following
shape is sufficient:

```json
{ "$ref": "steps.checkout.structuredContent.context_digest" }
```

String interpolation must not be supported. Paths and messages should be
constructed from explicit captured scalar fields so malformed concatenation
cannot hide in the test language.

### 05.6 Assertion Engine

Support these assertion classes:

- exact JSON value;
- JSON Pointer equals literal;
- JSON Pointer equals capture;
- field present or absent;
- array length and ordered member equality;
- string contains or matches an anchored test-owned regular expression;
- stable error code, retryability, path, and generation details;
- compact text contains required semantic lines;
- summary and JSON modes describe the same semantic result;
- response contains every stable field promised by its independently expected
  output contract;
- unchanged readback after a rejected operation;
- cursor unchanged or advanced by an exact amount;
- selected action path, role, stage, generation, and state;
- dashboard URL has exact workspace, project, and path selectors;
- Git span contains the expected captured commit set;
- restart readback equals normalized pre-restart readback; and
- repeated commands converge only where the operation contract is idempotent.

Do not use unconstrained snapshot testing for complete MCP responses. Explicitly
assert stable contract fields and normalize only fields documented as volatile.

### 05.7 Independent Lifecycle Oracle

Implement a small test-owned reference model for generated sequences. It must
not import production lifecycle enums, transition functions, dependency
reducers, or action selectors.

The oracle owns only externally observable concepts:

- project stage;
- planning revision and accepted snapshot generation;
- action role, kind, path, generation, and state;
- task dependencies;
- accepted implementation and task-review state;
- worktree reservation;
- invalidated and preserved assignments;
- next eligible action; and
- workspace cursor monotonicity.

The oracle receives semantic operations after the server accepts them. Before a
call, it predicts whether the operation should succeed and what public state
must follow. The runner compares the prediction with MCP responses and MCP
readback.

Keep canonical examples with explicit expected results even after the oracle is
available. The examples test the oracle as well as the server and make important
workflows readable without executing generated cases.

## 06. Declarative Scenario Shape

A scenario file should have this conceptual shape:

```json
{
  "schema": 1,
  "id": "dependency-waits-for-accepted-review",
  "summary": "A dependent task remains unavailable until its dependency review is accepted.",
  "tags": ["lifecycle", "dependency", "task-review", "fast"],
  "covers": {
    "tools": [
      "coordinator_next",
      "worker_prompt",
      "coordinator_submit",
      "reviewer_prompt"
    ],
    "transitions": [
      "implementation.checked_out->completed",
      "task_review.checked_out->accepted"
    ],
    "invariants": ["accepted-dependency-gating", "immediate-task-review"]
  },
  "repositories": [
    {
      "id": "crate-a",
      "project_packet": "fixtures/two-dependent-tasks"
    }
  ],
  "clients": [
    { "id": "coordinator", "repository": "crate-a" },
    { "id": "worker", "repository": "crate-a" },
    { "id": "reviewer", "repository": "crate-a" }
  ],
  "steps": [
    {
      "id": "next-t01",
      "client": "coordinator",
      "call": {
        "tool": "coordinator_next",
        "arguments": { "path": "P01/I01/S01/C01" }
      },
      "expect": {
        "ok": true,
        "fields": {
          "/structuredContent/path": "P01/I01/S01/C01/T01",
          "/structuredContent/role": "worker"
        }
      },
      "capture": {
        "generation": "/structuredContent/generation",
        "context": "/structuredContent/context_digest"
      }
    }
  ]
}
```

The final field names should follow the test-owned Rust model. Scenario files
must remain data, not become an embedded general-purpose programming language.

## 07. Control Steps

In addition to MCP calls, allow a closed enum of harness control steps:

| Control | Purpose |
| --- | --- |
| `git_commit` | Create one captured commit from declared file changes. |
| `git_dirty` | Apply declared uncommitted file changes. |
| `git_clean` | Restore only fixture-owned declared changes. |
| `server_restart` | Gracefully restart the same runtime. |
| `leader_kill` | Terminate the elected leader for recovery testing. |
| `parallel` | Execute a declared group of MCP calls concurrently. |
| `barrier` | Await all calls in a parallel group. |
| `readback` | Call a public MCP read and retain its normalized value. |

No generic `command`, `shell`, SQL, HTTP, filesystem-write, or sleep operation
is permitted in scenario data. Repository fixture setup translates declared
file changes into bounded filesystem operations. Synchronization waits on
protocol responses, process exits, runtime records, or public readback with an
explicit deadline; it never relies on an arbitrary sleep.

## 08. Action Matrix

Every tool must have at least one successful scenario where success is possible,
one applicable rejection scenario, schema coverage, annotation coverage, and a
help/discoverability check.

| Surface | Required success coverage | Required rejection or boundary coverage |
| --- | --- | --- |
| Tool discovery | Exact intended inventory, inlined schemas, annotations, descriptions | Missing/unknown schema shape, undeclared extra tool |
| `tool_help` prerequisite | Every tool has preconditions, path kinds, effects, next calls, recovery, parameters, example | Unknown tool name |
| `coordinator_start` | New project and idempotent retry | Non-project path, malformed caller metadata, conflicting title |
| `coordinator_next` | Select and reserve deterministic next action | Unknown scope, not started, no eligible action, other-worktree reservation |
| `coordinator_prompt` | Frozen prompt for every coordinator action class | Wrong role, stale generation, changed planning basis |
| `coordinator_edit` | Create every hierarchy kind; atomic section and dependency edit | Invalid parent, invalid generation, cycle, malformed heading, mixed create/edit |
| `coordinator_publish` | Revision, reviewed snapshot, lifecycle decision, publication attestation | Stale draft, invalid transition, unreviewed planning, changed Git basis |
| `coordinator_verify` | Required check bundle and persisted evidence | Unknown check, wrong role/stage, failed/stale evidence |
| `coordinator_submit` | Complete, accept, return, and modeled blocked outcome where valid | Wrong generation/digest, invalid outcome, unsatisfied required gate |
| `coordinator_status` | Project and nested scope in summary and JSON | Unknown workspace/project, ambiguous unscoped scope |
| `coordinator_generate` | Preview, write, and verify exact generated plans | Stale snapshot, dirty conflicting output, path escape |
| `worker_prompt` | Exact current worker envelope | Wrong role, stale/returned/invalidated assignment, wrong worktree |
| `worker_verify` | Applicable worker checks and bounded result | Wrong assignment, unauthorized check, changed Git/worktree basis |
| `reviewer_prompt` | Planning, task, holistic, sprawl, and integration envelopes where applicable | Revision path, wrong role, stale/invalidated assignment |
| `reviewer_verify` | Applicable reviewer checks and bounded result | Wrong assignment, unauthorized check, changed Git/worktree basis |
| `document_read` | Draft, immutable revision, paging, bounded sections, summary/JSON | Unknown path/revision, invalid offset/limit, excessive bound |
| `document_search` | Scoped deterministic matches and paging | Invalid scope/query/bounds |
| `commit_validate` | Valid message and each accepted trailer form | Every violation family, unknown/duplicate/conflicting trailer |
| `git_evidence` prerequisite | Direct and recursive commits, bounded basis, task/cycle/initiative/project spans | Unknown path, wrong workspace, missing object, unsupported scope |
| `dashboard_open` | Empty, workspace, project, and descendant scope; exact loopback selectors | Invalid/ambiguous path, invalid caller metadata, non-loopback startup |
| `admin_correct` | Every modeled correction and idempotent/convergent retry where specified | Wrong confirmation, generation, context, path, or illegal transition |
| `admin_import` | One project, second project in same repository, atomic multi-document packet | Invalid packet, duplicate/conflict, bad hierarchy/dependency/SHA |
| `admin_purge` | Preview then exact confirmation-bound purge | Stale cursor/incarnation, wrong confirmation, partial-scope attempt |

The expected inventory is versioned after the `tool_help` and `git_evidence`
prerequisites land. Removing either row requires an explicit product decision
and corresponding narrowing of acceptance; the harness must not compensate for
an undiscoverable API by reading Rust source.

## 09. Canonical Sequence Matrix

### 09.1 Discovery And Protocol

1. Initialize, notify, list tools, list resources, and read the widget resource.
2. Compare the discovered inventory with a checked-in independent allowlist.
3. Verify every input and output schema is fully inlined and contains no
   untyped nested object where a concrete contract exists.
4. Verify descriptions and annotations agree with the contract registry.
5. Call help for every tool and validate the documented path kinds,
   preconditions, effects, recovery, and minimal example.
6. Call an unknown tool and send malformed JSON-RPC.
7. Verify stdout remains protocol-only and diagnostics remain on stderr.
8. Verify graceful EOF shutdown.
9. Verify the inbound size limit and bounded error behavior.

### 09.2 Initial Project Authoring

1. Start a brand-new project with no published revision.
2. Select the initial author action.
3. Compile the author prompt from the unpublished basis.
4. Create initiative, sequence, cycle, and task entities.
5. Edit structured sections atomically.
6. Add valid dependency edges.
7. Publish revisions and a planning snapshot.
8. Return or accept planning review.
9. Confirm implementation cannot begin before planning acceptance.

### 09.3 Immediate Task Review

1. Implement `T01`.
2. Confirm `T02`, which depends on `T01`, remains unavailable.
3. Confirm review of `T01` is immediately next.
4. Return the `T01` review and confirm a fresh review generation.
5. Accept the `T01` review.
6. Confirm `T01` implementation becomes accepted.
7. Confirm `T02` is now eligible.
8. Repeat through multiple tasks and verify the project remains in its execution
   phase until every implementation and task review is accepted.
9. Confirm holistic cycle review becomes eligible directly after the final task
   review, without a postponed batch-review phase.

### 09.4 Dependency Graphs

Cover:

- no dependencies;
- one linear chain;
- a fan-out;
- a fan-in;
- two independent branches;
- cross-cycle dependencies if allowed;
- duplicate edge rejection;
- self-dependency rejection;
- cycle rejection;
- dependency on an unknown task;
- completed but unreviewed dependency;
- returned dependency review; and
- selectively invalidated dependency.

For every graph, deterministic ordering must be stable across restart and
independent of insertion order.

### 09.5 Worker And Reviewer Correction Loops

Cover:

- worker returns work without completion;
- coordinator retries a returned worker assignment;
- reviewer returns an implementation;
- corrected implementation receives a new generation;
- old generation and context digest fail closed;
- reviewer acceptance requires its own applicable passed check bundle;
- repeated submission does not duplicate effects;
- wrong SHA or attribution is corrected through the modeled correction path;
- completed or accepted actions reopen only through the explicitly modeled
  administrative transition; and
- worktree reservations are released and reacquired exactly when specified.

### 09.6 Active Planning Revision

1. Begin implementation from accepted snapshot `V01`.
2. Publish a proposed planning revision while implementation is active.
3. Route the proposed revision to planning review before it affects execution.
4. Reject one proposal and prove every existing assignment remains on `V01`.
5. Accept another proposal and record the interrupted project stage.
6. Preserve unaffected accepted work.
7. Invalidate affected pending, checked-out, completed, and reviewed work
   according to the final invalidation rules.
8. Seed newly introduced tasks and dependencies.
9. Reject every stale prompt, generation, context digest, and snapshot basis.
10. Resume the interrupted stage and choose the correct next action.
11. Restart and prove the same preserved, invalidated, and newly seeded state.

### 09.7 Lifecycle Closure

Cover the complete path from accepted planning through:

- implementation and immediate task reviews;
- holistic cycle review;
- initiative sprawl review;
- SemVer classification;
- generated planning snapshot;
- authorized publication; and
- complete.

For each boundary:

- the prior action must be accepted where acceptance is required;
- the next action must not appear early;
- the required role and path must be exact;
- returned work must remain in the same lifecycle boundary;
- invalid transitions must preserve state and cursor; and
- restart must preserve the selected boundary.

### 09.8 Verification Policy

Cover:

- required versus advisory checks;
- role applicability;
- lifecycle-stage applicability;
- accepted-tree policy rather than mutable-worktree policy;
- passed, failed, timed-out, truncated, missing, and stale results;
- complete versus partial required bundles;
- output byte limits;
- working-directory resolution;
- Git integrity providers;
- Cargo providers;
- repository-task providers; and
- rejection of shell strings or an unregistered command.

The fixture check commands must be deterministic and local. No scenario may
download dependencies or access the network.

Use three concrete accepted-tree fixture profiles:

1. **Git-only:** a committed `.surgeist/checks.json` containing only Git
   integrity providers. This is the smallest fixture for basis, ancestry,
   connectivity, and worktree-scope cases.
2. **Cargo:** a committed dependency-free Cargo workspace with `Cargo.toml`,
   `Cargo.lock`, source, and tests. Separate accepted commits provide passing,
   failing, warning, and test-failure states. Every Cargo invocation is offline
   and locked.
3. **Repository task:** compile one checked-in, dependency-free
   `tests/conformance/fixtures/check-helper.rs` with the active `rustc` into the
   fixture directory before server startup. Copy that platform-native
   executable into the temporary repository, mark it executable where the
   platform records that mode, reference it from the committed check policy,
   and commit it before checkout. Helper arguments produce pass, fail, timeout,
   and bounded or excessive output without invoking a shell.

The runner verifies that the accepted commit contains the policy and exact
repository-task executable before starting the action. It then alters the
mutable worktree copies in dedicated cases to prove verification still uses the
accepted-tree policy and executable. Fixtures never inherit the host
repository's `.surgeist/checks.json`.

Repository-task success, failure, timeout, and output-limit scenarios are
Unix-only because the current product contract rejects this provider on
non-Unix platforms. Non-Unix runs execute an explicit expected-rejection
scenario instead of silently skipping the provider. Cargo and Git-only profiles
provide the portable positive verification coverage. Scenario metadata may
declare a closed `unix` or `non_unix` applicability value; the coverage
meta-test must prove both sides of this platform contract are represented.

### 09.9 Git Authority And Attribution

Cover:

- clean accepted basis;
- dirty worktree at checkout;
- authorized and unauthorized changed paths;
- task-level direct commits;
- cycle-, initiative-, project-, and workspace-level recursive aggregation;
- multiple commits attached to one hierarchy level;
- the same commit observed from appropriate parent spans;
- non-ancestor and missing object IDs;
- SHA-1 repositories and any supported SHA-256 repository behavior;
- linked worktrees;
- branch movement after checkout;
- amended/replaced commits;
- author, committer, and source timestamp ownership;
- Git operation preview and execution where exposed; and
- restart/replay of Git attribution.

Assertions must distinguish direct commits recorded against the exact path from
recursive commits aggregated from descendants.

### 09.10 Documents And Generation

Cover:

- atomic section creation and replacement;
- ISO-numbered generated headings;
- canonical P/I/S/C/T paths and revision labels;
- deterministic section ordering;
- exact rendered folder and filename structure;
- paging and bounded search;
- revision immutability;
- snapshot digest stability;
- preview without mutation;
- write followed by verify;
- detection of edited generated files;
- no orphaned project, initiative, sequence, cycle, or task document; and
- generation after an accepted active-planning revision.

### 09.11 Workspace And Repository Topology

Cover:

- two independent repositories using the same project code;
- two projects in one workspace and repository;
- multiple worktrees for one repository;
- caller metadata selecting the correct repository;
- no workspace metadata;
- multiple ambiguous workspace entries;
- a non-Git directory;
- a repository path alias;
- workspace purge isolation; and
- dashboard selectors for every workspace/project combination.

No assertion may rely on a repository basename as identity.
Dashboard selector coverage depends on the scoped `dashboard_open` prerequisite
in section 04.1.

### 09.12 Administration

Cover:

- strict bootstrap import;
- dry failure leaving no partial projection;
- import of a second project into the existing repository record;
- purge preview;
- exact cursor/incarnation/confirmation-bound purge;
- stale purge rejection;
- modeled assignment return, reopen, or correction operations;
- forbidden raw transition or raw SQL shape; and
- complete audit-preserving correction readback.

### 09.13 Shared Runtime And Concurrency

Retain and migrate the behavior currently exercised by
`tests/shared-runtime.test.mjs`:

- two stdio clients converge on one leader;
- every follower exposes the same tools and resources;
- follower calls observe leader writes;
- exactly one dashboard binding exists;
- leader death terminates followers;
- a replacement generation reopens the same database;
- retry after recovery does not duplicate a command; and
- seventeen concurrent plugin processes converge on one recorded leader.

Add:

- three ordinary concurrent callers performing independent eligible work;
- simultaneous retries of one idempotent command;
- simultaneous conflicting writes at one expected cursor;
- independent writes in separate workspaces;
- one slow request while unrelated reads continue;
- maximum inbound session enforcement; and
- failure messages that distinguish contention from timeout or process loss.

Exact over-limit response assertions begin only after the transport contract in
section 04.1 is documented. Until then these cases are robustness
characterization tests and may assert only bounded termination, no mutation,
and preservation of already admitted sessions.

### 09.14 Crash And Failure Atomicity

The MCP matrix exhaustively tests ordinary success, rejection, and state
ordering for every tool and request branch. Process-kill timing is a separate
runtime concern and must not force a public introspection API for every internal
transition.

Use two complementary interruption suites:

1. **Black-box process recovery:** a bounded set of representative workflows
   sends a real MCP mutation, terminates the leader before its response, restarts
   the same database, and recovers through the same public operations an agent
   would use.
2. **Private transaction interruption:** Rust tests inject failures at
   transaction boundaries for every normalized coordination and Git command,
   then prove rollback or one complete committed event/projection result. These
   hooks remain private to `#[cfg(test)]` code and are never exposed through MCP.

The black-box suite must contain:

| Workflow | Recovery rule |
| --- | --- |
| Project start | Repeat the publicly idempotent `coordinator_start`; it must converge on one bound workspace, project, worktree, and started lifecycle regardless of which prerequisite already existed |
| Action checkout | Repeat the publicly idempotent `coordinator_next`; it must return one current assignment generation whether the interrupted path was a new checkout, returned retry, or blocked resume |
| Document edit | Read the complete draft generation; retain a fully applied batch or reissue once only when the complete prior generation remains |
| Verification | Read persisted required-gate status; retain a complete bundle or rerun the idempotent verification when no bundle exists |
| Assignment submission | Read assignment and derived-action status; retain the terminal outcome or reissue once only when the guarded source state remains |
| Bootstrap import | Read non-creating workspace status and all packet documents; retain the whole packet or reissue once only when the entire project is absent |
| Generated plans apply | Compare generate-preview/verify with external Git state; retain the exact generated commit/tree or reissue from the still-current basis |
| Workspace purge | Read non-creating workspace status; stop when absent or obtain a fresh preview before one new execution |
| Publication | Read publication-operation state and the local fixture remote; resume the modeled operation without repeating an already applied external push |

For each black-box case:

1. capture public state and external Git state before the request;
2. run a pre-observation interruption where the request may be committed or
   absent, restart, and follow the workflow-specific recovery rule;
3. run a committed-but-unacknowledged interruption with two clients: keep
   draining transport stdout but withhold the matched response from the
   initiating logical client, then use the second client plus the section 04.1
   public read to observe the complete committed effect;
4. after that observation barrier, terminate the leader before the initiating
   client consumes its response;
5. restart and follow the workflow-specific recovery rule without duplicating
   the observed effect;
6. prove both interruption cases converge on exactly one semantic effect;
7. restart again and compare normalized readback; and
8. report the exact outcome and observation barrier reached before recovery.

An external process kill cannot guarantee the instruction where termination
occurred in the pre-observation case. The two-client case deterministically
proves recovery after commit with a lost response. Together they prove public
recovery and end-state convergence, while the private suite supplies exhaustive
transaction fault placement without creating hidden production tools.

### 09.15 Read Formats

For every read-only tool:

- default output is compact text;
- JSON mode returns the complete typed value;
- compact output omits UUIDs, repeated hierarchy, and details unnecessary for
  the immediate decision;
- compact and JSON modes agree semantically;
- pagination is deterministic;
- cursor-only or smallest-scope reads do not return the full hierarchy unless
  that hierarchy is explicitly requested; and
- text output remains bounded as the hierarchy grows.

Measure response byte counts for representative small, medium, and large
fixtures. Treat a configured maximum as a contract assertion once the product
sets that limit.

## 10. Negative Input Matrix

Apply the following classes across every applicable tool:

- missing required field;
- unknown field;
- wrong scalar type;
- empty string;
- malformed canonical path;
- unsupported path kind;
- nonexistent path;
- revision path supplied where an assignment path is required;
- invalid enum;
- zero, overflow, stale, and future generation;
- malformed and stale context digest;
- invalid cursor;
- invalid pagination;
- oversized string, array, or body;
- duplicate operation in one batch;
- contradictory operations in one batch;
- caller metadata absent, malformed, nonabsolute, non-Git, or ambiguous;
- wrong worktree;
- wrong role;
- wrong lifecycle stage;
- operation after completion;
- unknown tool; and
- malformed JSON-RPC envelope.

Every rejected mutation must have an explicit atomicity assertion: no cursor
advance, no changed public state, and no newly eligible action.

## 11. Matrix Construction Strategy

Do not execute the unrestricted Cartesian product.

Use four complementary sets:

1. **Exhaustive transition coverage:** every lifecycle state and legal or illegal
   adjacent transition.
2. **Canonical sequences:** a small readable scenario for every critical
   end-to-end workflow.
3. **Pairwise parameter coverage:** roles, path kinds, outcomes, formats,
   workspace topology, worktree topology, and error classes.
4. **Generated model sequences:** deterministic seeds that explore valid and
   invalid operation ordering against the independent oracle.

Generated sequences should shrink failures to the shortest reproducing prefix.
If a property-testing dependency is proposed, it requires the normal explicit
dependency authorization before implementation. The initial harness can use a
small deterministic generator and prefix minimizer built from existing
dependencies.

## 12. Coverage Registry

Maintain a test-owned registry containing:

- expected MCP tool names;
- expected resource URIs;
- MCP request and state-dependent operation variants;
- lifecycle stages;
- assignment states;
- submission outcomes;
- path kinds;
- stable error codes;
- critical invariants; and
- transition edges.

Each scenario declares the entries it covers. A meta-test fails when:

- a discovered tool is absent from the registry;
- a registry tool is absent from discovery;
- a tool lacks success, rejection, schema, or help coverage;
- a request discriminator, outcome, or declared state-dependent operation
  variant lacks linked success and rejection scenarios;
- a lifecycle transition lacks a positive or negative case;
- a stable error code is untested;
- a critical invariant is uncovered; or
- a scenario declares nonexistent coverage.

This registry must remain independent of the production constant that generates
the tool inventory. Updating both production and expected coverage is a
deliberate reviewed change.

### 12.1 MCP Operation Catalog

Check in a test-owned MCP operation catalog. Every row contains:

- tool name;
- variant ID;
- discovered schema discriminator and value when the variant is request-shaped;
- named pre-state when the variant is state-dependent;
- success scenario IDs;
- rejection scenario IDs; and
- applicable platform.

The catalog explicitly includes all tagged request branches, submission
outcomes, generation modes, correction operations, publication targets, and
state-dependent `coordinator_next` results. A meta-test compares discovered
tagged schemas with the catalog and verifies every linked scenario exists and
declares the matching coverage. A deliberate source change to a non-schema
state branch must update the owning source test and catalog in the same reviewed
change.

Every stateful MCP tool boundary must classify its selected behavior with a
finite private decision enum before applying it. Examples include pending
checkout, existing checkout, returned retry, blocked resume, and no eligible
action for `coordinator_next`. A no-wildcard exhaustive match maps each decision
variant to the test-owned operation-catalog ID under `#[cfg(test)]`; a meta-test
compares those emitted IDs with the checked-in catalog. Adding a decision
variant therefore fails compilation until it is classified and linked to
scenarios. The enum is private implementation structure, not an MCP field.

### 12.2 Private Interruption Catalog

Route creation of every store-owned write transaction through one private
transaction wrapper that requires a finite `MutationProcedure` value. A source
contract test rejects direct write-transaction creation outside that wrapper.
Multi-transaction service orchestration, such as project startup, remains a
public recovery concern covered by section 09.14 rather than being mislabeled
as one atomic transaction.

In the owning Rust modules, construct a `#[cfg(test)]` interruption catalog
using exhaustive matches over `MutationProcedure`, its finite
`InterruptionPoint` enum, and private normalized command, lifecycle, planning,
Git journal, Git operation, and Git publication enums. Each row contains:

- typed command or operation variant;
- transaction boundary or failpoint;
- expected rollback or committed predicate;
- focused test ID; and
- replay-equivalence assertion.

Adding an enum variant without catalog classification must fail compilation.
The wrapper is the authoritative inventory of transaction procedures and
interruption points. A meta-test fails when a catalog row has no focused test,
a wrapper procedure or point is unclassified, or a test omits its
rollback/commit and replay predicates. Failpoint activation and catalog
inspection are test-only and do not appear in the public crate or MCP schemas.

## 13. Error Contract

Scenario assertions should classify failures as:

| Class | Required evidence |
| --- | --- |
| JSON-RPC protocol error | Numeric protocol code and bounded message |
| MCP tool error | `isError`, stable domain code, message, retryability |
| Domain rejection | Path/generation details and unchanged state |
| Process failure | Exit code or signal plus stderr |
| Timeout | Pending method, request ID, deadline, last response |
| Schema failure | Tool, schema location, offending value |
| Oracle divergence | Prior state, predicted result, observed result |
| Harness defect | Scenario and parser location without blaming server |

Tests should prefer stable codes and structured fields over complete prose.
Messages receive exact assertions only when wording is itself an agent-facing
contract.

## 14. Determinism And Time

- Sort scenario discovery by relative path.
- Sort coverage reports by registry key.
- Use deterministic project and hierarchy codes in fixtures.
- Capture generated IDs instead of predicting them.
- Compare cursor deltas rather than global absolute cursor values when setup may
  add events.
- Do not assert current wall-clock values.
- Where timestamp semantics matter, create Git commits with explicit author and
  committer times and assert their ownership separately.
- Give every randomized sequence a printed seed.
- Retain the minimal failing sequence after shrinking.
- Use event- or protocol-based waits with deadlines; never use arbitrary sleeps.
- Keep concurrency assertions about serializable outcomes, not scheduler order.

## 15. Test Tiers

### 15.1 Fast

Run on ordinary `cargo test --offline --locked --all-targets`:

- scenario parsing and coverage registry;
- protocol handshake and inventory;
- tool schema/help checks;
- compact action matrix cases;
- initial authoring;
- two-task immediate-review workflow;
- stale generation/context rejection;
- one workspace-isolation case;
- one restart/replay case; and
- stateless commit validation.

Target: predictable local runtime suitable for every implementation and review
gate.

### 15.2 Comprehensive

Run as a named ignored Rust test or repository check:

- all canonical scenarios;
- all negative input cases;
- document generation;
- Git spans and operations;
- active planning revision;
- complete lifecycle closure;
- all modeled administrative operations;
- multi-project and multi-workspace topology; and
- bounded generated sequences.

### 15.3 Stress

Run explicitly:

- seventeen-process election;
- session limit;
- repeated leader termination;
- conflicting concurrent writers;
- crash/reconcile matrix; and
- larger generated-sequence seed sets.

Stress tests must have bounded iterations and print exact reproduction commands.
They are not silently included in a fast gate.

### 15.4 Real-Agent Exercise

Run only when agent-facing usability requires evaluation:

- provide an agent only the installed tool surface and canonical path;
- prohibit source inspection as a way to discover the API;
- ask it to start or resume a representative coordinator, worker, or reviewer
  action;
- record tool calls, retries, errors, and unnecessary context volume;
- verify it uses `tool_help` rather than filesystem or database archaeology; and
- evaluate whether the generated prompt contains all required instructions.

This exercise produces usability evidence. It does not replace deterministic
MCP conformance.

## 16. Proposed Repository Layout

Use generic names that remain valid for every project code and participating
crate:

```text
tests/
  mcp_conformance.rs
  conformance/
    assertion.rs
    client.rs
    coverage.rs
    fixture.rs
    model.rs
    process.rs
    report.rs
    scenario.rs
    catalogs/
      mcp-operations.json
    cases/
      protocol/
      authoring/
      lifecycle/
      replanning/
      verification/
      git/
      documents/
      workspace/
      administration/
      runtime/
    fixtures/
      plans/
      repositories/
```

Keep the integration-test entry point small. Test-only helpers belong under
`tests/conformance/`; do not expose them from `src/lib.rs`.

Once equivalent scenarios are green, refactor the duplicated JavaScript MCP
client and shared-runtime setup into this harness. Remove the old duplication
only after behavior parity is proven.

## 17. Production Changes Permitted By The Harness

The harness should normally require no production-only accommodation. A
production change is justified only when it improves the real agent contract,
such as:

- adding the planned read-only `tool_help` surface;
- completing a genuinely missing schema;
- returning a stable structured error code;
- exposing a status field that agents also need to make the next decision; or
- making compact output bounded and semantically complete.

Do not add test-only flags, database queries, state mutation endpoints, clock
overrides, hidden tools, or weaker validation.

## 18. Dependency Strategy

Implement the first version with existing workspace dependencies where
practical:

- `serde` and `serde_json` for scenarios and protocol values;
- `tokio` for concurrent process and pipe management, enabling only the
  additional required feature if necessary;
- `uuid` or a test-owned monotonic counter for unique temporary paths; and
- the local Git executable already required by existing integration tests.

Do not rely on a transitive dependency without declaring it directly.

Possible later test-only dependencies:

- `proptest` for generated state-machine sequences and shrinking; and
- `tempfile` for hardened temporary-directory lifecycle.

These are proposals, not implicit acquisition authority. Evaluate the benefit
against a small test-owned implementation and obtain exact authorization before
changing the lockfile.

## 19. Implementation Phases

### 19.1 Phase A: Driver And Contract Baseline

Deliver:

- all reviewed agent-facing observability, help, dashboard, and transport
  prerequisites from section 04.1;
- process fixture;
- raw stdio JSON-RPC client;
- initialize/discovery/resource support;
- exact inventory registry;
- schema and annotation assertions;
- one context-free tool call;
- one workspace-scoped read/write/read sequence; and
- compact failure diagnostics.

Exit evidence:

- intentional tool inventory drift fails;
- non-JSON stdout fails;
- malformed response fails;
- process timeout reports the request; and
- all child processes and temporary files are cleaned.

### 19.2 Phase B: Scenario Language

Deliver:

- strict JSON scenario model;
- client and repository declarations;
- MCP call steps;
- captures and references;
- explicit assertions;
- coverage declarations;
- MCP operation catalog and scenario-link meta-tests;
- deterministic scenario discovery; and
- parser/meta-tests.

Exit evidence:

- unknown fields and dangling references fail before server startup;
- one scenario carries generation and context digest across calls; and
- a failing assertion prints a minimal useful trace.

### 19.3 Phase C: Core Lifecycle Matrix

Deliver:

- initial project authoring;
- planning review;
- immediate per-task review;
- accepted dependency gating;
- return/retry loops;
- holistic closure; and
- independent lifecycle oracle.

Exit evidence:

- the two-task cascade defect is caught;
- a completed but unreviewed dependency cannot unlock its dependent;
- every stale envelope fails closed; and
- generated and canonical scenarios agree.

### 19.4 Phase D: Replanning And Documents

Deliver:

- active planning proposal, review, acceptance, and rejection;
- precise invalidation and preservation;
- interrupted-stage resumption;
- new task seeding;
- document read/search;
- deterministic plan generation; and
- restart equivalence.

Exit evidence:

- rejected planning changes do not perturb execution;
- accepted changes invalidate only affected work;
- generated files match the accepted snapshot; and
- old assignments cannot submit.

### 19.5 Phase E: Git And Verification

Deliver:

- repository/worktree fixture;
- commit and changed-path controls;
- agent-facing direct and recursive Git evidence assertions;
- check-policy fixtures;
- worker/reviewer verification scenarios;
- stale Git basis rejection; and
- correction scenarios.

Exit evidence:

- attribution follows hierarchy and repository ownership;
- required gates cannot be bypassed;
- advisory checks do not become boolean gates; and
- no scenario supplies arbitrary commands to MCP.

### 19.6 Phase F: Multi-Tenant Runtime

Deliver:

- same project code in different workspaces;
- multiple projects in one repository;
- linked-worktree reservations;
- two-, three-, and seventeen-process cases;
- leader recovery;
- concurrent writes;
- representative public crash-recovery workflows;
- exhaustive private transaction-interruption coverage for normalized
  commands;
- compile-enforced private interruption catalogs and failpoint meta-tests; and
- dashboard selector assertions.

Exit evidence:

- workspace state never crosses repository identity;
- all processes expose one service generation;
- accepted retries produce one effect; and
- restart preserves public state.

### 19.7 Phase G: Consolidation

Deliver:

- migration of equivalent existing runtime tests to shared helpers;
- removal of duplicated clients only after parity;
- registered fast, comprehensive, and stress commands;
- complete coverage registry;
- developer documentation for running and diagnosing scenarios; and
- one realistic agent usability exercise.

Exit evidence:

- no tool or transition is uncovered;
- all registered commands run offline and locked;
- documentation names exact commands and tier costs; and
- the full repository gate remains clean.

## 20. Verification Commands

The implementation should converge on commands with these responsibilities:

```sh
# Existing complete Rust gate, including fast conformance scenarios.
cargo test --offline --locked --all-targets

# Named comprehensive conformance test.
cargo test --offline --locked --test mcp_conformance comprehensive -- --ignored --exact

# Named bounded stress test.
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact
```

The integration-test target and exact function names `mcp_conformance`,
`comprehensive`, and `stress` are stable command contracts. A later rename must
update this document, the registered check, and command-contract tests in the
same reviewed change. Any repository-task wrapper must forward arguments
without shell evaluation and must be registered in `.surgeist/checks.json`
according to its actual stage and cost.

The ordinary repository gates remain:

```sh
cargo fmt --check
cargo test --offline --locked --all-targets
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
```

## 21. Diagnostics And Reproduction

On failure, print:

- scenario ID and source file;
- deterministic seed;
- step ID and zero-based execution index;
- client and repository fixture IDs;
- MCP method or tool;
- normalized request;
- expected result;
- observed result or process failure;
- prior oracle state;
- captured stderr;
- last successful protocol message;
- retained fixture path when retention is enabled; and
- exact command and filter needed to rerun only that scenario.

Redact random runtime tokens from diagnostics. Do not redact paths, generations,
context digests, cursors, or Git IDs when they are needed to reproduce a local
failure.

## 22. Performance Budgets

Measure before fixing final limits. The harness should report:

- server startup latency;
- scenario duration;
- MCP call count;
- bytes sent and received;
- compact versus JSON response size;
- process count;
- generated sequence length; and
- retained fixture size on failure.

Initial design targets:

- one server startup per canonical scenario, not per step;
- reuse one initialized client within a scenario;
- no repeated full hierarchy read when a bounded status read is sufficient;
- fast tier measured in seconds rather than minutes;
- comprehensive and stress tiers explicitly separated; and
- concurrency tests bounded by deadlines and process counts.

A performance target becomes a failing contract only after repeated local
measurements establish a stable threshold with reasonable platform allowance.

## 23. Risks And Controls

| Risk | Control |
| --- | --- |
| Harness repeats production bugs | Independent test models and explicit canonical expected results |
| Scenario language becomes a programming language | Closed step enum, JSON Pointer references, no interpolation or shell |
| Tests pass by reading Turso internals | Black-box scenarios use only MCP; store inspection remains separate |
| Flaky concurrency timing | Assert serializable outcomes and await events with deadlines |
| Huge scenario maintenance burden | Canonical examples plus generated/pairwise coverage, not Cartesian products |
| Dynamic IDs make snapshots noisy | Capture and compare relationships; normalize documented volatile fields |
| Production API gains test hooks | Permit only agent-useful production contract improvements |
| Tool inventory silently drifts | Independent expected registry and coverage meta-test |
| Workspace identity is accidentally process-relative | Real repositories and exact Codex workspace metadata |
| Test process leaks | Fixture-owned child registry and mandatory teardown |
| Stress tests slow every edit | Explicit fast, comprehensive, and stress tiers |
| Agent exercise produces variable verdicts | Keep it outside deterministic correctness gates |
| Existing tests are removed too early | Require parity before consolidation |

## 24. Acceptance Criteria

The harness initiative is complete only when:

1. All MCP tools and resources are discovered through the production binary.
2. Every tool has successful, applicable rejection, schema, annotation, and help
   coverage.
3. Every lifecycle transition has explicit positive and negative coverage.
4. Immediate task review and accepted dependency gating are proven through MCP.
5. Active planning revision, review, selective invalidation, and resumption are
   proven through MCP.
6. Initial project authoring works before the first published revision.
7. Multiple projects can coexist in one repository workspace.
8. The same project code remains isolated across repositories.
9. The agent-facing Git evidence read independently proves direct and recursive
   attribution.
10. Required verification cannot be bypassed by partial, failed, or stale
    evidence.
11. Every rejected mutation proves unchanged public state and cursor.
12. Restart/replay preserves normalized public state.
13. Representative process-kill scenarios recover through public operations and
    converge on one semantic effect for both pre-observation and deterministically
    committed-but-unacknowledged cases, while private transaction-interruption
    tests cover every normalized state-writing command.
14. Two, three, and seventeen process scenarios prove shared-runtime ownership
    and recovery.
15. Compact reads are semantically complete and materially smaller than JSON
    reads for representative large state.
16. Scenario and coverage files are deterministic, strictly parsed, and free of
    unresolved references.
17. Failure output is sufficient to rerun one scenario without inspecting test
    source.
18. Fast, comprehensive, and stress commands are documented and pass in their
    intended environments.
19. Existing overlapping tests are retained until replacement parity is
    demonstrated.
20. No production-visible test endpoint, direct Turso mutation, cloud service,
    network dependency, arbitrary command surface, or `unsafe` code is added.
21. `dashboard_open` selects a requested project deterministically and never
    chooses the first of multiple projects implicitly.
22. Shared-runtime byte and session limits have documented observable outcomes
    before those outcomes are enforced as conformance assertions.
23. The public crash suite covers every workflow named in section 09.14, and the
    private interruption suite covers every normalized coordination and Git
    command without a production-visible failpoint.
24. Unix runs prove positive repository-task execution, while non-Unix runs
    prove the product's explicit unsupported-provider rejection.
25. The MCP operation catalog links every request discriminator, outcome, and
    state-dependent variant to success and rejection scenarios.
26. Exhaustive private typed catalogs make an unclassified normalized command,
    transaction boundary, or replay predicate fail compilation or its meta-test.
27. Every process receives the exact isolated runtime environment, and every
    scoped call receives metadata from the single raw-envelope factory.
28. Stateful tool decisions and store write transactions pass through their
    finite private classification and transaction-wrapper inventories.

## 25. Review Checklist

The reviewer should verify:

- the harness tests the MCP boundary rather than an internal substitute;
- the matrix covers every current and planned agent-facing operation;
- immediate review and accepted dependency ordering cannot regress;
- replanning invalidation is precise rather than global;
- cross-workspace and multi-project cases match the product's shared-service
  ownership model;
- the reference model is independent enough to detect production defects;
- failure atomicity assertions are observable and non-flaky;
- committed-but-unacknowledged recovery uses a two-client observation barrier;
- operation and interruption catalogs make exhaustive claims mechanical;
- scenario syntax remains bounded;
- test tiers keep ordinary development fast;
- no production-only testing accommodation is proposed;
- dependency additions are explicit rather than assumed;
- the plan can be implemented in bounded phases with testable exits; and
- acceptance criteria are objective and complete.
