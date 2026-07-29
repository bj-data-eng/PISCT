# P04/I01 Server-Owned Path Allocation

## 01. Objective

Replace caller-selected P/I/S/C/T creation with one transactionally allocated,
retry-safe contract, correct the workspace/revision/replay invariants, and
complete the reusable black-box conformance system that mechanically covers the
final coordination API.

## 02. Owner And Phase Model

`surgeist-agent` owns allocation, normalized commands, ledger and receipt
persistence, projection application, lifecycle eligibility, MCP transport,
public reads, local dashboard, verification, Git attribution, deterministic
plan projection, bundled plugin instructions, and its conformance harness.

Creation passes through four phases:

1. authored parent context, normalized title, expected target cursor, and caller
   repository metadata;
2. normalized typed intent bound to canonical actor and target workspace
   incarnations;
3. one runtime transaction that allocates and records the result; and
4. a returned canonical path used by every later action.

The conformance system remains test-owned. It uses production MCP types only as
wire data and never imports production lifecycle or transition logic into its
oracle.

## 03. Observable Creation Contract

1. `coordinator_create` accepts `parent`, `title`, and
   `expected_workspace_cursor`; parent is absent only for a project.
2. Caller canonical repository context resolves actor workspace and
   incarnation.
3. Project creation targets the actor workspace. Child creation targets the
   workspace owning the parent resolved from the caller or one exact frozen
   coordinator assignment.
4. Parent kind determines child kind.
5. The response returns the allocated path, operation, resulting target cursor,
   and concise result.
6. Exact normalized retry returns the same response identity.
7. Changed title, parent, actor, target, incarnation, or expected cursor is a
   distinct guarded intent.
8. `coordinator_start(path)` rejects unknown projects and has no title.
9. `coordinator_edit` has no creation variant.

## 04. Storage And Replay Invariants

1. Projects are unique within target workspace; children are unique within
   immediate parent and kind.
2. Allocation consults immutable history, not only active projections.
3. Allocation, document and entity creation, ledger append, projection apply,
   and receipt persistence commit or roll back together.
4. A receipt immutably maps one normalized intent to one event and path.
5. Receipt lookup precedes cursor rejection for response-loss convergence.
6. Target workspace owns event sequence and path; actor workspace is separate
   provenance.
7. Revision-path uniqueness is scoped by workspace.
8. Every child event stores both textual parent path and internal parent ID;
   replay proves both resolve to the same exact parent before applying.
9. Import preserves explicit paths without calling the ordinary allocator.
10. Codes and paths never move or become reusable.

## 05. Planning And Lifecycle

Initial project creation creates its document; `coordinator_start` makes initial
authoring eligible. A child created during active work enters only the candidate
planning graph. Its durable path cannot produce implementation work until a
published replacement snapshot receives clean planning review and promotion.
Rejection or archival retains allocation history.

Changed planning invalidates only affected assignments and dependency closure.
Every implementation task is followed immediately by task review. A completed
but unreviewed dependency cannot make its dependent eligible.

## 06. Conformance Architecture

The harness uses:

- the production stdio server and raw JSON-RPC;
- one exact caller-metadata factory and real temporary Git repositories;
- per-scenario local Turso and loopback runtime fixtures;
- strict checked-in JSON scenario and catalog files;
- closed typed control, capture, reference, assertion, and diagnostic engines;
- an independent lifecycle oracle and deterministic generated sequences;
- independent operation, coverage, mutation, and interruption catalogs;
- public MCP readback for black-box assertions; and
- focused private Rust tests for ledger, reducer, transaction, and replay
  internals.

No black-box scenario reads Turso, calls service internals, supplies arbitrary
commands, or gains a production test endpoint.

## 07. Required Matrices

The completed matrix covers:

1. initialize, discovery, resources, schemas, annotations, help, transport
   limits, malformed protocol, and shutdown;
2. every tool success, applicable rejection, format, path kind, request
   discriminator, state-dependent branch, and stable error;
3. initial authoring, immediate task review, dependency graphs, correction
   loops, holistic closure, sprawl, SemVer, generation, and publication;
4. active replanning proposal, review, acceptance, rejection, selective
   invalidation, seeding, interruption, and resumption;
5. documents, ISO numbering, immutable revisions, search, paging, snapshots,
   generation drift, and orphan prevention;
6. direct and recursive Git evidence, topology, attribution, timestamp
   ownership, stale basis, worktrees, operations, and replay;
7. required and Advisory verification, provider applicability, failures,
   timeouts, truncation, immutable accepted policy, and platform behavior;
8. import, purge, modeled correction, recovery, and audit readback;
9. multi-project, multi-workspace, same-code, alias, non-Git, worktree,
   revision, replay, and dashboard-selector isolation;
10. graceful restart, pre-observation interruption,
    committed-but-unacknowledged recovery, and publication reconciliation;
11. two, three, and seventeen processes, leader loss, follower convergence,
    conflicts, independent writes, slow reads, and session limits; and
12. compact/JSON semantic parity, bounded response size, diagnostics,
    performance metrics, UI interaction, and real-agent usability.

## 08. Failure Semantics

Reject malformed or task parent paths, unknown or archived parents, ambiguous
targets, stale incarnations or cursors, numeric exhaustion, conflicting
receipts, duplicate explicit imports, invalid lifecycle state, wrong role,
stale planning or Git basis, and malformed scenario/catalog data with typed
evidence. A rejected mutation does not advance cursor or public state. Backend
failure leaves either no effect or one complete replayable effect according to
the normalized transaction boundary.

## 09. Delivery Structure

`P04/I01/S01` performs the allocation and public-contract cutover.
`P04/I01/S02` completes the harness foundations, behavioral matrices,
failure/runtime coverage, and usability closure.

Task dependency order is explicit in each sequence. Each implementation task
receives immediate fresh task review; each cycle receives fresh holistic
review. No dependent task or cycle begins from unreviewed code.

## 10. Rejected Alternatives

- Caller-selected paths cannot prove continuity or serialize allocation.
- `COUNT(*) + 1` can reuse archived or rejected codes and race.
- Projection-only `MAX` without immutable receipts duplicates lost-response
  creation.
- Agent-authored UUID or idempotency keys leak internal identity.
- Repository basename or truncated hash cannot be workspace authority.
- A second production lifecycle oracle would repeat defects instead of finding
  them.
- Imperative examples alone cannot mechanically prove complete coverage.
- Real-agent verdicts are variable evidence and cannot replace deterministic
  conformance.
- Compatibility aliases preserve the wrong creation contract.

## 11. Initiative Acceptance

Every project-directive acceptance criterion is proven through focused Rust,
production-boundary conformance, Node/UI interaction, accepted role reviews,
deterministic generation, published Git readback, and the installed plugin. The
final source, tool inventory, help, schemas, compact/JSON reads, dashboard,
skills, profiles, documentation, tests, and generated P03/P04 trees describe one
internally consistent no-alias contract.
