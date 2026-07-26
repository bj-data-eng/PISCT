# P02/I01 Path-Driven Coordination Plane

## 01. Objective

Replace the current title-oriented telemetry server and file-authored workflow
with a self-hosting coordination plane that owns structured PISCT documents,
execution state, prompt construction, registered verification, Git evidence,
review state, deterministic plan rendering, and initiative closure.

The observable result is a local MCP server and dashboard in which the
coordinator selects a scope, receives the next exact action, supplies only its
path to the required profile, and records one bounded result. Workers and
reviewers do not manually reconstruct plans, commands, commit spans, or return
schemas.

## 02. Ownership And Phases

### 02.01. Domain Owner

`surgeist-agent` owns all types and invariants in this initiative. `gix`, Turso,
rmcp, and the operating system are backend capabilities behind private
boundaries.

### 02.02. Authored Phase

Authored input contains canonical paths, section edits, directives, findings,
repository check declarations, and role outcomes. It preserves caller
provenance and may be rejected.

### 02.03. Normalized Phase

Normalized values contain parsed hierarchy paths, typed IDs, bounded text,
validated section trees, canonical object IDs, normalized check definitions,
and explicit operation identities.

### 02.04. Published Phase

Published document revisions and planning snapshots are immutable. A published
snapshot contains every selected revision and its canonical digest.

### 02.05. Runtime Phase

Assignments, checkouts, verification runs, findings, lifecycle stages,
generation operations, and Git publication operations are dynamic runtime
state applied through explicit transitions.

### 02.06. Projection Phase

Queue, status, prompt, search, review, Git span, dashboard, and generation
views are rebuildable projections. Callers cannot mutate projection fields.

## 03. Canonical Identities

Use private validated newtypes for:

- `WorkspaceId`;
- `EntityId`;
- `SectionId`;
- `DocumentRevisionId`;
- `PlanningSnapshotId`;
- `AssignmentId`;
- `VerificationRunId`;
- `FindingId`;
- `GitOperationId`;
- `CommandId`;
- `ContextDigest`;
- `ContentDigest`; and
- `GitObjectId`.

Hierarchy paths are typed components with kind-aware parents. They are the only
public addressing notation. Numeric components are one-indexed, use at least
two displayed digits, and determine deterministic sibling order.

Entity identity and path are distinct. A path may change within an authorized
same-kind parent transition without changing the entity's internal identity.

Every PISCT entity owns exactly one document. Any PISCT path followed by one
terminal `Vxx` identifies an immutable revision of that document.

## 04. Document Model

### 04.01. Draft

A document draft contains its current section tree and an integer generation.
The draft is editable only by coordinator commands with the expected workspace
cursor and expected document generation.

### 04.02. Section

A section contains:

```text
section_id
document_id
parent_section_id
ordinal
heading
body
section_kind
archived
last_sequence
```

Sibling ordinals are positive and unique. A parent must belong to the same
document and cannot be the section itself or one of its descendants. Archived
sections cannot parent active sections.

### 04.03. Atomic Edit

`coordinator_edit` accepts one ordered batch of typed operations:

```text
insert
replace
move
archive
restore
```

The complete batch is validated against a private in-memory candidate before
one ledger event and one projection transaction are committed. Failure leaves
the draft, numbering, cursor, and ledger unchanged.

### 04.04. Numbering

Displayed ISO section numbers are derived by traversing active sections in
parent and ordinal order. The renderer uses two-digit components. Stored
section identities and review references never contain displayed numbers.

### 04.05. Revision

Publishing a document revision snapshots the complete ordered section graph,
the document title, the entity path at publication, and a canonical digest.
The next revision number is allocated by the store and cannot be caller-chosen
or reused.

### 04.06. Snapshot

A planning snapshot selects one published revision for every required document
in its bounded hierarchy scope. It is valid only when all required parents and
children are present, dependencies resolve, and no selected revision is
superseded by an unresolved finding.

## 05. Review Model

Planning review targets an immutable planning snapshot. A finding contains:

```text
finding_id
snapshot_id
document_revision_id
section_id
severity
summary
detail
disposition
recorded_sequence
```

A clean verdict is valid only for the exact snapshot digest and finding set.
Any revision change invalidates verdicts that depended on the changed document.

Implementation review targets an assignment and derived Git evidence. Task
review sees commits directly attributed to the task assignment. Holistic cycle
review sees the ordered union of direct commits attributed to the cycle and its
active descendant tasks.

Sprawl review sees the complete accepted initiative range and current crate
tree. It may partition evidence gathering, but one parent result owns the
verdict and optional retained report.

## 06. Assignment State Machine

The private runtime state is:

```text
pending
checked_out
blocked
completed
accepted
returned
```

Allowed transitions are:

```text
pending -> checked_out
checked_out -> blocked
checked_out -> completed
checked_out -> returned
blocked -> checked_out
blocked -> returned
completed -> accepted
completed -> checked_out
```

Reopening accepted work creates a new assignment generation against the same
task identity and invalidates dependent review and closure evidence. No timeout
changes state.

Checkout records the coordinating workspace, exact role, action kind, document
revision dependencies, check-set digest, repository basis, and context digest.
No worker or reviewer identity is persisted.

## 07. Stage Selection

`coordinator_next` evaluates, in deterministic order:

1. unresolved planning findings;
2. unpublished required PISCT documents;
3. planning review;
4. dependency-eligible implementation tasks;
5. completed tasks awaiting task review when required;
6. completed cycles awaiting holistic review;
7. initiative sprawl review when required;
8. SemVer classification and synchronization when required;
9. generated-plan drift;
10. authorized publication; and
11. project or initiative completion.

The result is one exact action path, role, profile class, and action kind.
Deterministic ordering uses hierarchy code, action precedence, and assignment
generation. No caller chooses a hidden internal ID.

## 08. Prompt Model

`coordinator_prompt`, `worker_prompt`, and `reviewer_prompt` share one internal
prompt compiler but expose distinct role contracts.

A prompt envelope contains:

```text
path
role
action
context_digest
objective
constraints
acceptance
relevant_sections
dependencies
repository_basis
git_evidence
checks
return_contract
```

Summary output is concise text suitable for direct profile input. JSON output
exposes the complete typed envelope.

The compiler selects sections by explicit semantic kind and recorded dependency
edges. It does not concatenate whole ancestor documents by default.

## 09. Verification Model

A check definition has a stable ID, provider kind, role and stage applicability,
working directory policy, bounded timeout, output limit, and typed arguments.
Definitions are stored at `.surgeist/checks.json` in the registered repository
and loaded as a blob from the assignment's accepted Git tree. The top-level
schema is a version number and a check array. Unknown fields, duplicate IDs,
absolute executable paths, parent traversal, unsupported providers, and
provider-invalid arguments are rejected. The plane records the policy blob ID
and canonical digest as part of the repository basis.

Initial providers are:

```text
cargo
rustfmt
repository_task
generated_plans
git_integrity
```

`repository_task` names a committed repository-relative executable path and
fixed argument vector. No provider accepts a shell program or command string.
Project registration validates the declaration and the initial
`surgeist-agent` declaration is committed with this provider implementation.
A worker cannot make a newly edited check definition govern its own result.

A verification bundle records the exact check definitions, repository basis,
start and finish observations, exit classifications, bounded output digests,
and overall verdict. Verification does not mutate coordination state.

## 10. Git Model

### 10.01. Repository Registration

A project records a repository root but repository roots are not unique within
a workspace. Project identity is the stable entity and canonical project path;
repository identity is an independently validated execution location. Opening
canonicalizes the worktree and Git directory, applies the Gitoxide trust policy,
records the object format, and rejects mismatched or untrusted repository
identity.

### 10.02. Assignment Basis

Checkout captures:

```text
repository root
worktree root
HEAD reference
base commit
base tree
worktree status digest
```

Checkout canonicalizes the Git worktree identity and reserves it in the same
workspace transaction that creates the assignment. A canonical worktree may
have only one active assignment. Projects in the same repository can execute
concurrently only through distinct registered Git worktrees. Completion,
explicit check-in, and coordinator recovery release the reservation
idempotently.

Dirty work is allowed only when every pre-existing path is recorded and remains
outside the assignment's authorized write set.

### 10.03. Submission

Submission reopens the same worktree and derives the current `HEAD`. It rejects:

- missing or non-commit objects;
- a moved or different worktree;
- detached or changed branch state not authorized by the assignment;
- a result not descended from the accepted base;
- uncommitted assignment-owned changes;
- changes outside the authorized write set;
- commits already owned by another active assignment; and
- stale planning or check-set dependencies.

The resulting Git span stores ordered commit IDs, parent relationships, changed
paths, and tree IDs. Attribution is generated by the plane and never copied
from coordinator-authored SHA fields.

### 10.04. Git Mutation

The renderer is pure and produces a candidate tree plus digest without changing
the repository. Generated plans may be applied only after a clean snapshot and
drift preview. T05 stages file replacement in a temporary sibling tree,
validates it, and applies it as one bounded generated-path operation under the
durable Git operation journal.

Hook-sensitive commit, signing, push, and `fsck` operations use canonical Git
through fixed argument construction. `gix` owns inspection and precondition
verification. Per-repository mutation is serialized.

The durable Git operation journal records preparation, expected ref, generated
tree digest, resulting commit, and final Turso attribution. Restart
reconciliation is idempotent.

Publication adds a second fail-closed precondition. The caller supplies a
single-use attestation containing the canonical project path, publication kind,
target, accepted planning snapshot digest, expected `HEAD`, and prepared
operation digest. The journal stores only its digest and consumption state.
Mismatch, cancellation, prior use, or any superseding project, snapshot, Git,
or operation state invalidates the attestation before mutation.

## 11. Persistence

The final database has one schema and no upgrade path from the P01 development
database. Startup either initializes an empty P02 database or opens the exact
P02 schema.

The schema contains bounded tables for:

- workspaces and projects;
- PISCT entities and parent relationships;
- document drafts and sections;
- immutable document revisions and revision sections;
- planning snapshots and selected revisions;
- assignments and dependencies;
- planning and implementation findings;
- verification definitions and recorded evidence;
- Git repositories, bases, spans, commits, and operations;
- lifecycle decisions and version classifications;
- append-only events; and
- projection metadata.

All writes are immediate local Turso transactions. Command idempotency is
workspace-scoped and payload-exact. Projection rebuild replays the ledger and
content-addressed immutable records without consulting Git or the filesystem.

## 12. Generated Planning Tree

For one project, the renderer owns:

```text
plans/Pxx-<project-slug>/
  Pxx-<project-slug>-directive.md
  manifest.json
  initiatives/
  sequences/
  cycles/
  tasks/
```

File names are derived from canonical paths and normalized titles. Each Markdown
file contains one published PISCT document with generated ISO-numbered
headings. Mutable status, runtime identities, cursors, worker names, and command
logs are excluded.

Rendering the same snapshot and renderer version must produce byte-identical
files and manifest. Generation never touches another project folder.

The one-time bootstrap importer consumes the same folder grammar before a
generated manifest exists. Canonical filenames provide PISCT identity; H1
provides path and title; valid ISO 2145 H2 and deeper headings provide section
trees and order. The importer assigns `V01` to every document and publishes one
snapshot selecting the complete packet. It validates all normalized UTF-8 paths
and bytes, rejects unknown files, links, duplicates, missing ancestors,
non-canonical headings, and malformed depth, computes one packet digest, and
writes the complete import in one transaction or writes nothing.

## 13. Dashboard

The dashboard uses one compact initial snapshot and bounded HTTP endpoints for
document, section, search, review, assignment, verification, Git, and generation
views.

The navigation tree supports many workspaces and projects without requiring a
workspace/project mode toggle. The main pane supports section-level editing,
reordering, revision comparison, findings, prompt preview, and generation
diffs.

All mutations call the same normalized command boundary used by MCP. The
dashboard contains no SQL or alternate business rules.

## 14. Public Surface

The crate exports intentional request, result, path, snapshot, prompt,
verification, and error types. Backend modules and `gix` types remain private.

MCP schemas are generated from Rust types, fully inlined, and annotated with
correct read, destructive, and idempotency hints. Compact text is the default
for reads. `format: json` returns complete typed results.

Domain failures expose stable error codes, retryability, hierarchy paths,
expected and observed generations where relevant, and no internal UUID unless
it is itself the requested public identity.

## 15. Safety And Concurrency

Surgeist-owned `unsafe` remains forbidden.

The server uses no process-global mutable repository state. Blocking Git and
filesystem work runs outside async executor threads. Mutating operations acquire
the workspace transaction boundary and, when applicable, one repository lock
in a documented order.

Every result identifies the assignment generation, planning snapshot, context
digest, and Git basis it completes. Stale results cannot update current state.
The worktree reservation is acquired after the workspace boundary and before
repository inspection; release follows the inverse order. This ordering and
the one-active-assignment rule are exercised by concurrent checkout tests.

## 16. Acceptance

The initiative is accepted when focused and end-to-end evidence proves:

1. valid and invalid construction of every domain boundary;
2. atomic section batches and deterministic ISO numbering;
3. immutable document revisions and snapshot digest stability;
4. section search and finding attachment;
5. deterministic next-action and prompt compilation;
6. no worker or reviewer coordination writes;
7. typed check execution and bounded evidence;
8. trusted Git opening, span derivation, ancestry and scope rejection;
9. deterministic generated plans and drift detection;
10. interrupted Git operation reconciliation;
11. dashboard parity with MCP transitions;
12. compact and JSON read contracts;
13. event replay and projection rebuild;
14. multi-project same-repository behavior;
15. same-repository concurrency through isolated worktrees and rejection of a
    second assignment in one worktree;
16. strict atomic P02 bootstrap import and byte-identical regeneration;
17. fail-closed publication attestation consumption and invalidation; and
18. clean repository verification with no owned unsafe.
