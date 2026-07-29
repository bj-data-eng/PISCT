# P04 Server-Owned Hierarchy

## 01. Purpose

Make the coordination plane the sole allocator of canonical project,
initiative, sequence, cycle, and task paths, then complete the deterministic
black-box conformance system required to prove that contract and the full
agent-facing coordination lifecycle.

Agents address existing work only by stable P/I/S/C/T paths. No ordinary
creation request selects the new entity's numeric code.

## 02. Defects And Evidence

The current creation boundary validates caller-authored path syntax and parent
shape. It can skip a code, race another writer for a sibling, or repeat a
lost-response create as a different entity. The repository demonstrated the
gap when the completed coordination-core project was authored as `P04` although
`P03` did not exist. That completed project is corrected to `P03`; this project
is canonical `P04`.

Three additional correctness defects were established by source and realistic
use:

1. caller workspace authority is derived from a truncated display key instead
   of canonical repository identity;
2. equal revision paths in different workspaces can collide or be ignored; and
3. replay does not prove that a child's textual parent path and stored internal
   parent identity name the same entity.

`MCP-CONFORMANCE-HARNESS-PLAN.md` is completed external implementation input.
P03 implemented a useful lean harness but explicitly deferred strict scenarios,
an independent oracle, exhaustive coverage catalogs, systematic negative and
recovery matrices, and private transaction interruption coverage. The missing
mechanical coverage allowed the defects above to survive. P04 accepts and
adapts the full remaining intent to the finalized role-oriented API.

## 03. Authority And Identity

1. The target workspace owns project numbering.
2. Each immediate parent owns numbering of its one valid child kind.
3. Internal UUIDs remain durable storage identities and are never an addressing
   surface.
4. Target workspace plus canonical P/I/S/C/T path is the stable agent-facing
   lookup key after allocation.
5. Canonical Git repository and worktree identity resolve the caller workspace;
   a basename, display label, truncated digest, process directory, or project
   code cannot act as authority.
6. Caller workspace and incarnation are command provenance. Target workspace
   and parent own allocation.
7. Turso's append-only ledger and immutable creation receipts own allocation
   history; projections remain rebuildable.
8. Git owns source objects and topology. Planning documents and lifecycle state
   remain coordination-plane authority.

## 04. Creation Cutover

1. Add one ordinary `coordinator_create` operation accepting a normalized
   title, expected target-workspace cursor, and either no parent for a project
   or one existing parent path for a child.
2. Infer kind from the parent: workspace to project, project to initiative,
   initiative to sequence, sequence to cycle, and cycle to task.
3. Allocate the next code within the target workspace or immediate parent,
   create the entity and document, append and apply the event, and persist the
   immutable receipt in one transaction.
4. Return the allocated canonical path and resulting target cursor.
5. An exact normalized retry returns the original path and semantic result even
   after later workspace events.
6. `coordinator_start` requires an existing project and accepts no creation
   title. It registers the accepted Git basis and starts or resumes lifecycle.
7. Remove ordinary creation from `coordinator_edit`; retain only typed document
   and dependency edits.
8. Remove the old request fields, route branches, helpers, schemas, examples,
   and tests. No alias, dual mode, compatibility schema, or migration remains.
9. Explicit P/I/S/C/T codes remain only in guarded atomic `admin_import`.

## 05. Allocation Rules

1. Codes begin at one and use the canonical two-digit minimum display.
2. Allocation is monotonic within its owner and consults all committed
   historical entities, including archived or rejected entities.
3. A committed code is never reused, renumbered, or moved to another parent
   within one workspace incarnation.
4. A confirmed whole-workspace purge ends the incarnation; a newly created
   incarnation begins allocation at one.
5. A failed or rolled-back transaction consumes no code.
6. A visible gap is valid only when immutable history contains that code.
7. Numeric exhaustion returns a typed atomic rejection.
8. Concurrent exact retries converge on one receipt. Distinct intents serialize
   under cursor guards; a stale rejection consumes no code.

## 06. Planning And Provenance

Creating a child during active implementation changes only the candidate
planning tree. Its path is durable immediately, but no implementation action
becomes eligible until the replacement planning snapshot receives clean review
and promotion. Rejection or archival preserves the historical code.

Ordinary same-workspace work records the same actor and target. A uniquely
resolved authorized coordinator assignment may target another workspace;
allocation follows the target parent while the event records the caller
workspace as actor. Ambiguous or unfrozen cross-workspace targeting fails
closed.

Revision identity is scoped by workspace. Replay verifies both the textual
parent path and the stored parent UUID against the exact parent entity in that
workspace; either mismatch is corruption.

## 07. Complete Harness Contract

The production `surgeist-agent-mcp serve` stdio boundary is the black-box system
under test. Scenarios discover the finalized router, use exact Codex workspace
metadata, mutate only through MCP, observe only public reads, and use real
temporary Git repositories and isolated local Turso databases.

The completed harness includes:

1. strict checked-in JSON scenarios with denied unknown fields and deterministic
   discovery;
2. closed control steps with no shell, SQL, arbitrary command, hidden endpoint,
   sleep, or production test backdoor;
3. JSON-pointer captures, whole-value references, explicit assertions,
   normalized restart comparison, and bounded diagnostics;
4. an independent test-owned lifecycle oracle and deterministic generated
   sequences with seed and failing-prefix minimization;
5. an independent operation and coverage registry for every tool, resource,
   schema discriminator, state-dependent branch, transition, outcome, error
   family, path kind, platform, and critical invariant;
6. complete canonical, negative, pairwise, and generated matrices;
7. exhaustive private typed mutation-procedure and interruption catalogs with
   rollback-or-commit and replay predicates;
8. fast, comprehensive, and stress tiers with exact offline locked commands;
9. two-, three-, and seventeen-process shared-runtime and concurrency evidence;
10. public restart, pre-observation interruption, and
    committed-but-unacknowledged recovery for every documented workflow;
11. workspace, repository, worktree, revision, replay, Git, verification,
    administration, document, generation, compact-read, dashboard, and
    publication coverage; and
12. UI interaction evidence plus a separate real-agent usability exercise that
    is informative, not a nondeterministic correctness gate.

Existing overlapping tests remain until replacement parity is proven.

## 08. Review And Delivery

`P04/I01/S01` performs the store-to-MCP cutover in five dependency-ordered
tasks. `P04/I01/S02` completes the conformance system in four ordered cycles.

Every implementation task receives immediate fresh task review before its
dependent can start. Every completed cycle receives fresh holistic review.
Instruction changes also receive the required fresh instruction review.
After the final cycle, complete initiative sprawl review, SemVer, deterministic
plan generation, publication readback, plugin installation, Codex restart when
required, and installed-dashboard verification.

Review and code-writing assignments use only the exact checked-in Surgeist
profiles. Profile-less planning or investigation delegation uses Terra/high.

## 09. Non-Goals

- renumbering any accepted or historical entity after the P03 correction;
- making paths globally unique across workspaces;
- retaining caller-authored ordinary creation;
- schema migration or compatibility machinery;
- changing server-owned revision allocation;
- cloud, authentication, remote telemetry, or a general authorization system;
- changing Git object identity or repository topology;
- root-owned product API artifacts or sibling internals;
- introducing a property-testing dependency or any other acquisition without
  separate exact authorization; or
- making real-agent model behavior a deterministic gate.

## 10. Acceptance

1. A new workspace allocates `P01`; its next project allocates `P02`.
2. Every parent independently allocates consecutive children of the inferred
   kind.
3. Ordinary MCP schemas accept no caller-authored new entity path and expose no
   old creation mode.
4. Exact retries converge on one entity, code, receipt, and semantic event.
5. Failed creation leaves cursor, history, receipt, and projection unchanged.
6. Archived and rejected entities prevent reuse and remain auditable.
7. Candidate-created work is ineligible until planning review is accepted.
8. Canonical repository identity resolves the caller without truncated keys.
9. Cross-workspace creation records actor and target distinctly.
10. Identical revision paths in different workspaces remain isolated and
    independently readable in one shared runtime.
11. Replay rejects any textual-parent/internal-parent mismatch.
12. Guarded import remains atomic and is the sole explicit-path creation
    surface.
13. No production, skill, profile, documentation, configuration, or generated
    behavior privileges one project code; arbitrary codes in test data create
    no default.
14. Every finalized tool has success, applicable rejection, schema, annotation,
    help, compact/JSON, and operation-catalog coverage.
15. Every lifecycle transition and stable error family has positive and
    negative coverage, including immediate task review and accepted dependency
    gating.
16. Required verification cannot be bypassed by partial, failed, stale, or
    mutable-worktree evidence; Advisory checks do not become boolean gates.
17. Direct and recursive Git attribution, document authority, deterministic
    generation, administration, publication, and correction are proven through
    public MCP.
18. Restart and replay preserve normalized public state.
19. Public crash recovery and private transaction interruption coverage each
    cover their complete declared inventory.
20. Two, three, and seventeen processes converge without duplicate effects,
    leaked processes, runtime records, listeners, or database residue.
21. Compact reads are semantically complete, bounded, and materially smaller
    than JSON for representative large state.
22. Fast, comprehensive, stress, Node, plugin, Rust, Clippy, release-build,
    generated-plan, Git-integrity, and no-unsafe evidence is clean.
23. Dashboard selectors, desktop and mobile interaction, and realistic
    path-only agent use are deterministic and usable.
24. P03 and P04 generated planning trees are complete, byte-stable, and
    internally consistent.
