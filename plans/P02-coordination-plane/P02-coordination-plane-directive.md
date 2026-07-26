# P02 Coordination Plane Directive

## 01. Authority And Purpose

This project records the user-authorized replacement of manual Surgeist
planning and coordination bookkeeping with one local, path-driven coordination
plane.

The final system must let coordinators, workers, and reviewers concentrate on
correct engineering. It must construct current prompts, select exact work,
track review and verification evidence, derive Git spans, manage planning
revisions, and generate the canonical repository planning tree without asking
agents to reconcile competing files, database rows, and instruction prose.

This is a final-state replacement. The implementation must remain internally
consistent and must not preserve the current MCP, persistence, or planning
contracts through compatibility aliases, duplicate representations, migration
adapters, or fallback behavior.

## 02. Required Authority Model

The final system has these owners:

1. Local Turso owns mutable coordination state and authored planning content.
2. The append-only ledger owns the history of accepted coordination commands.
3. Rebuildable projections own current query and dashboard state.
4. Git owns source objects, commit topology, and durable repository history.
5. The generated `plans/` tree is a deterministic Git projection of one
   reviewed planning snapshot.
6. Repository policy owns mutable repository facts and registered verification
   capability.
7. Focused skills own stable role discipline only.

Generated planning files are never an independent editing surface. Semantic
changes are entered, reviewed, and versioned in the coordination plane and then
rendered into Git.

## 03. Canonical Hierarchy

The sole work hierarchy is:

```text
Workspace
└── Project
    └── Initiative
        └── Sequence
            └── Cycle
                └── Task
```

Canonical paths are `Pxx/Ixx/Sxx/Cxx/Txx`. Numeric codes determine
deterministic order. Internal UUIDv7 identities remain stable when titles,
section numbering, or sibling order changes.

A workspace is a local coordination and concurrency partition. A project is a
semantic planning and review scope. Multiple projects may intentionally target
the same Git repository; repository identity must not be a project uniqueness
constraint. Treating a repository path as project identity is a core modeling
defect because it prevents one crate from carrying more than one independently
ordered project.

## 04. Structured Planning Documents

Every project, initiative, sequence, cycle, and task owns one structured
document at its hierarchy path. A terminal `Vxx` addresses an immutable
published revision of that exact document at every hierarchy level.

```text
P02/I01/S01/C01/T01
P02/I01/S01/C01/T01/V01
```

A document is composed of independently addressable sections. Each section has
a stable identity, optional parent, deterministic sibling ordinal, heading,
body, and semantic kind where the owning document requires one.

Section numbers are derived from the section tree according to the project's
ISO 2145 presentation rules. They are never stored as identities. Creating,
moving, replacing, or archiving sections and recalculating their displayed
numbers is one atomic document edit.

The plane must support reading one section, reading one complete document,
searching headings and bodies, and reviewing findings against an immutable
document revision and stable section identity.

## 05. Review And Generation

Publishing a document creates an immutable revision. Publishing a planning
snapshot binds the exact revisions selected across a PISCT subtree and computes
one canonical digest.

Planning review targets that snapshot. Findings identify the target revision
and section identity. Any edit creates a new revision and invalidates only
reviews and prompts whose recorded dependency set includes the changed
revision.

A clean reviewed snapshot can be rendered into the canonical project folder
under `plans/`. Rendering is deterministic and all-or-nothing. One generated
manifest records the snapshot digest, selected document revisions, section
identities, renderer version, generated paths, and file digests.

Repository verification must reject hand edits, missing files, extra generated
files, path drift, stale manifests, and byte differences from the selected
snapshot.

## 06. Role-Oriented Operation

The normal MCP surface is grouped by role and purpose:

```text
coordinator_start
coordinator_next
coordinator_prompt
coordinator_edit
coordinator_publish
coordinator_verify
coordinator_submit
coordinator_status
coordinator_generate

worker_prompt
worker_verify

reviewer_prompt
reviewer_verify

document_read
document_search
commit_validate
dashboard_open
```

Administrative correction, import, and purge remain visibly separate:

```text
admin_correct
admin_import
admin_purge
```

The coordinator is the only coordination-plane writer. Workers and reviewers
read frozen prompts, execute registered checks, and return evidence. They never
acquire durable identities or mutate coordination state.

`coordinator_next` atomically selects and checks out the next role-compatible
action within the requested scope. There is no expiration timer. Checkout is
owned by the coordinating workspace and remains until the coordinator submits
an outcome or explicitly returns the action.

## 07. Prompt Construction

A profile receives only the current canonical path. The corresponding prompt
operation resolves:

- the exact action and lifecycle stage;
- the required role and focused skills;
- the selected PISCT document revisions and relevant sections;
- dependencies, acceptance criteria, and return contract;
- registered repository checks;
- repository, worktree, branch, base commit, and current Git evidence; and
- one context digest covering every mutable input.

The prompt must be the smallest sufficient prompt for the action. The server
rejects results whose context digest, planning revisions, assignment
generation, or Git basis is stale.

## 08. Verification

Verification uses typed check providers. Standard Rust workspace checks are
available without per-task command prose. Repository-specific harnesses are
registered in `.surgeist/checks.json`. Project registration requires this file
to exist as a regular UTF-8 blob in the accepted base tree. The plane reads the
blob from Git rather than from the mutable worktree, validates it with unknown
fields denied, records its blob identity and canonical content digest, and
binds that digest to every prompt and verification result.

The versioned declaration contains `schema`, `checks`, and no other top-level
fields. Each check has a unique stable `id`, one typed `provider`, applicable
roles and lifecycle stages, required or advisory disposition, working
directory policy, timeout, output limit, and provider-specific arguments.
Provider arguments are validated by the plane:

```text
cargo            operation and Cargo target selectors
rustfmt          edition and check mode
repository_task  repository-relative executable and fixed argument vector
generated_plans  project path and drift mode
git_integrity    fixed integrity operation
```

The initial `surgeist-agent` declaration is added with the provider
implementation and becomes mandatory when P02 registers this repository.
Changing the declaration requires a new accepted Git basis; a worker's
worktree edit cannot redefine checks for its own assignment.

Agents cannot submit shell strings. Check definitions select a reviewed
provider and allowlisted arguments. Processes execute without a shell, return
bounded output, and produce a digestible evidence bundle.

The same system distinguishes required correctness gates, advisory exploration,
and checks that are not selected for the current stage. Clippy policy remains
owned by the focused Clippy guidance and repository configuration.

## 09. Git Integration

The plane uses a private `gix` adapter for trusted repository discovery, typed
object identities, commit decoding, status, tree and blob diffs, ancestry, and
reference inspection.

Checkout captures the exact repository, worktree, branch, base `HEAD`, and base
tree. Checkout also reserves the canonical worktree identity atomically. One
worktree may have only one active assignment. Concurrent assignments in the
same repository require distinct registered Git worktrees; project identity
does not weaken this isolation. Submission reads the reserved worktree
directly, verifies that the result is a valid descendant of the accepted base,
derives the exact commit span and changed paths, and attributes commits without
coordinator-authored SHA input. Completion, explicit check-in, or coordinator
recovery releases the reservation.

Task review receives the task's direct derived span. Cycle and higher review
receive recursively aggregated attributed commits, with Git topology retained
as the authority for ordering and ancestry.

Canonical Git remains responsible for hook execution, signing, push, explicit
integrity checks, and unsupported porcelain operations. The plane invokes only
typed, fixed Git operations and never exposes arbitrary Git command execution.

Git and Turso cannot share one transaction. Every mutating Git integration uses
a durable operation state equivalent to:

```text
prepared -> git_committed -> recorded
```

Restart reconciliation must complete or safely report an interrupted operation
without duplicating a commit or losing attribution.

## 10. Lifecycle And Versioning

The plane owns the complete stage progression:

```text
directive
-> authored planning
-> planning review
-> implementation
-> task review
-> holistic cycle review
-> initiative sprawl review
-> SemVer classification
-> generated planning snapshot
-> authorized publication
```

The required stages are selected from the accepted project contract and actual
composition risk. The plane must not infer remote publication authority from
implementation authority.

`coordinator_publish` requires a caller-supplied publication attestation for
the exact operation. The attestation identifies the project path, publication
kind, target, accepted planning snapshot, expected `HEAD`, and prepared
operation digest. It is single-use and stored by digest. Any change to those
inputs, prior use, cancellation, or superseding project state invalidates it.
The plane fails closed when the attestation is absent or does not exactly match;
coordinator or implementation authority alone never creates one.

When initiative closure requires a version transition, the Cargo package
version is authoritative. The lockfile and Codex plugin manifest are
synchronized when applicable. Versioning and sprawl prompts are constructed
like every other action rather than copied into initiative documents.

## 11. Dashboard

The loopback dashboard becomes the visual front end for:

- workspace and project navigation;
- PISCT document and section authoring;
- ISO-numbered section organization;
- revision and snapshot publication;
- section search;
- planning and correctness findings;
- current assignments and dependencies;
- registered checks and evidence;
- Git basis, spans, and generation state; and
- deterministic plan generation.

The interface must remain dense, readable, keyboard-accessible, and suitable
for large workspaces. It must not expose raw database editing.

## 12. Bootstrap

The installed P01 plane contains the core identity defect described above and
cannot represent P02 honestly because it treats a repository as unique within a
workspace. These P02 source documents therefore form the one-time Git bootstrap
packet.

The bootstrap import accepts exactly one canonical project folder. It derives
entity identity from the canonical PISCT filename and directory grammar, and
requires each H1 to repeat that path and one title. H2 and deeper headings must
use valid ISO 2145 numbers with no gaps, duplicates, or skipped depth. Each
heading becomes one stable section in document order; its body is the content
before its first child or next peer. Text outside the H1 document and section
grammar is rejected.

The importer sorts normalized UTF-8 relative paths bytewise, rejects symlinks,
unknown files, duplicate paths, missing ancestors, non-canonical names, and
content outside the project folder, then computes one packet digest over path
and file bytes. It creates the complete PISCT hierarchy, section trees, and
initial immutable `V01` revision for every document, and publishes one snapshot
that selects exactly those revisions. Parsing and validation finish before one
Turso transaction writes anything; any error rolls back the whole import.

After the new schema and document model are operational, the coordinator must
import this packet into workspace `surgeist-agent`, publish the corresponding
document revisions and clean planning snapshot, regenerate this project folder,
and prove that the generated bytes match the reviewed bootstrap content. T02
owns the typed `admin_import` bootstrap command and validation. T07 owns its
one-time execution, rollback evidence, and byte-identical regeneration proof.

The bootstrap path is not retained as an alternate authoring workflow.

## 13. Boundaries

- No cloud database, synchronization, remote telemetry, or non-loopback UI.
- No arbitrary shell or Git command supplied by an agent.
- No direct Turso editing.
- No second planning hierarchy.
- No section number used as identity.
- No mutable execution status in generated planning documents.
- No hand-maintained duplicate MCP schemas.
- No compatibility layer for P01 server contracts or schema.
- No weakening of repository ownership, unrelated-work preservation,
  verification evidence, or the absolute prohibition on owned `unsafe`.

## 14. Acceptance

P02 is complete only when:

1. all PISCT content is authored, versioned, searched, and reviewed in Turso;
2. the Git planning tree is generated deterministically from one clean snapshot;
3. role prompts require only a canonical path and contain current minimal data;
4. checkout, submission, correction, and stale-result rejection are exact;
5. verification runs typed registered checks without agent-authored shell;
6. Git spans and attribution are derived rather than manually entered;
7. task, cycle, sprawl, and versioning stages receive their correct scopes;
8. the dashboard supports the complete document and coordination workflow;
9. compact reads remain the default and typed JSON remains explicitly available;
10. replay, restart reconciliation, concurrent coordination, and interrupted Git
    publication are covered by focused evidence;
11. all Rust, Node, plugin, and generated-plan verification is clean; and
12. same-repository assignments are isolated by canonical worktree reservation;
13. publication fails closed without an exact unused external attestation; and
14. the bootstrap packet has been imported and reproduced by the completed
    plane.
