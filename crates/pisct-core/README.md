# pisct-core

`pisct-core` is the domain authority for portable PISCT planning and lifecycle
state. It owns canonical P/I/S/C/T documents, reviewed planning selection,
role attempts, findings and resolutions, lifecycle eligibility and closure,
and passive repository reconciliation.

The mutation front door is [`CoreOwner`](src/actor.rs). `CoreOwner::open` consumes
one `pisct_db::Database`, one `pisct_git::GitRuntime`, and a validated
`CoreConfig`. Callers clone a `CoreHandle` for the closed `Command` and `Query`
interfaces, retain a one-way `CoreShutdown`, and run the non-cloneable owner on
their Tokio runtime. One bounded FIFO mailbox serializes reads and mutations.
Once admitted, a request finishes even if its caller stops waiting; shutdown
closes admission, drains accepted work, and shuts down passive Git observation.
The `run` future owns those resources inline. Cancelling it closes admission
and drops the owner; the crate never detaches an authority-owning task.

Short-lived composition uses `CoreOwner::open_prepared` with an already-captured
`pisct_db::Preparation`. All participating domains share that preparation and its
allocation basis. Domain reconstruction and Git observation happen outside the
database transaction; the short write checks the captured global commit revision
before changing anything. Snapshot conflict is reported, never silently retried
against newer authority. A fresh invocation may use the original domain guards.

`CoreReader::from_snapshot` reconstructs the same read authority from a
`pisct_db::Snapshot` without a database handle, allocator, mailbox, or mutation
capability. It exposes `navigate`, `query`, and `generation_snapshot`; its caller
closes the supplied passive Git runtime through `shutdown`. An absent core family
fails instead of initializing storage. `CoreOwner::reader` borrows its exact
read projection. Both paths use the same domain reconstruction and query methods.
Purge previews use a temporary private encoder, not database identity allocation.

```compile_fail
fn mutate(reader: &pisct_core::CoreReader, command: pisct_core::Command) {
    reader.command(command);
}
```

```compile_fail
let _: pisct_core::DocumentView = serde_json::from_str("{}").unwrap();
```

Mutation calls require a non-serializable `HostExecutionContext`. Coordinators
own planning, repository reconciliation, checkout, finding resolution, purge,
attestation, and administration. A role context binds one workspace-scoped
project to its exact frozen `Wnn`/`Rnn` attempt and may submit or return only
that assignment; coordinators cannot submit on its behalf.

## Dependency and ownership boundaries

| Dependency | Authority used by `pisct-core` |
| --- | --- |
| [`pisct-state-machine`](../pisct-state-machine/) | Binary-compiled rules and deterministic derived facts. Runtime rules and effects are unavailable. |
| [`pisct-db`](../pisct-db/) | Atomic authoritative facts, immutable document revisions, and compare-and-swap storage. SQL stays private; the owner consumes a database handle instead of exposing storage operations through domain commands. |
| [`pisct-git`](../pisct-git/) | Bounded passive worktree observation, committed blobs, file references, and deterministic source-span evidence. Git mutation is unavailable. |

The dependency direction is one way: these crates do not depend on PISCT
workflow types. An application host supplies workspace registration, direct
invocation composition, and validated calls into the closed core API.
Core does not execute target-repository work. A host may write narrowly owned
generated presentation output; external skills perform workflow work before a
coordinator answers the corresponding attestation.

Constructor-backed deserialization remains authoritative for cross-field and
current-workflow invariants. Transport schemas and received-view mirrors are not
part of this direct-call kernel. Inspection views remain output-only.

`CoreHandle::navigate` uses the existing FIFO mailbox for output-only reads.
First reads return their current epoch; continuations retain exact scope,
source, collection and epoch. Status defaults to accepted planning and an
action page, never silently substituting a draft. Children, live owners and
incident relationships are independently paged (32 entries by default, at
most 128). Workspace directories carry explicit sorted revision guards,
bounded to 4,096 projects or names; they add no persisted snapshot authority.
Directory title fallback is explicitly presentation-only and may describe a
draft before a project's first acceptance.
Accepted status distinguishes a never-established lifecycle basis from unknown
reconciliation state. Only the former returns initial preparation: exact
project/epoch, required external inputs, and source-inspection selectors.
`MissingLifecycleBasis` is declaration-derived blocking, not an executable offer
or fabricated check-policy/toolchain/configuration evidence. The existing
establishment command validates the supplied basis and re-observes its sources.
Planning purge navigation joins semantic impact and workspace-wide live owners
in one snapshot. Its guarded pages also freeze sibling project epochs, so an
unrelated project's new owner cannot silently invalidate a quiescence preview.

Ready action offers contain the exact guarded checkout request or attestation
prompt. They reserve nothing. A role can retrieve fresh context using only its
workspace and exact W/R address. Its readable assignment includes complete,
structured planning evidence, including frozen adjudication source evidence,
without exposing private repository-span storage. Published whole documents
and exact clauses remain readable. These views do not implement persistence
deserialization and do not change the v3 codecs or stored records. Routine role
and execution completion views retain implementation status, verification, and
span count without full physical Git payloads. `RoleEvidence` reads the complete
public frozen assignment/submission/basis from its originating role record,
never substituting a current repository observation. The readable assignment
continues to omit storage-only repository-span bases; submitted spans remain
complete. Accepted status separately identifies the actual retained successful
planning review, or withholds its link when an older purge erased the anchor;
an absent current
candidate is a typed `CandidateNotFound`, not historical-candidate storage.

`CoreHandle::generation_snapshot` captures the exact accepted project selection,
selected documents, declared Git scopes, dependencies, named references, and
lineage through that same owner. Only historical documents required by exact
named references accompany the current selection; drafts and unconfirmed
candidates are never exported. Its positive, non-persisted content bound defaults
to 64 MiB independently of the review-package limit. Per-document and structural
limits remain unchanged. `content_bytes` counts the complete JSON planning-and-
scope frame, not generated Markdown or a transport response.
Each logical planning document and each review package retains its independent
1 MiB default. These are not whole-project limits: an aggregate draft can contain
many individually valid documents. Encoded storage records have a separate
operational bound, described below; generation bounds do not change either policy.

The host supplies an explicit workspace-local repository name and its attachment
revision alongside the project epoch. The snapshot returns a non-serializable
attached root and Git identity, the fixed relative destination
`plans/<workspace>/Pnn.md`, and live assignment conflicts from existing source
scope rules. Core compares repository identity only, using the existing bounded
Git observation: dirty generated output and changed HEAD do not become new source
authority. The host owns rendering, safe
file replacement, and rejecting conflicts; this read reserves nothing, persists
nothing, and does not answer the separate generation attestation.

## Planning and lifecycle authority

Coordinators choose every P/I/S/C/T code; sparse numbering is valid. Each
project can have one mutable draft and one published, unconfirmed candidate.
Publication freezes immutable path revisions, documents, dependencies,
lineage, named-reference expansions, affected source scopes, and a bounded
planning-review package. Review acceptance is evidence only. A separate
confirmation rechecks the accepted basis and affected live owners before it
atomically changes selected planning. Issued path prefixes keep their semantic
lineage; unissued subtrees may be moved to compatible unused paths.

Published documents use unnumbered H1 titles and permanent ISO 2145 clause
locators for H2 and deeper sections. Named references resolve at publication
to exact immutable clauses, so a planning reviewer receives their content in
the frozen package rather than performing repository lookups.

Inspection is deliberately bounded: callers page workspace/project names,
planning outlines, and current actions, then request exact documents, clauses,
owners, or purge previews. `PatchDraft` applies document/subtree, dependency,
reference, lineage, and Git-scope edits atomically, validates the complete
result once, and advances the draft revision once.

The lifecycle is one compile-time declaration in
[`workflow.rs`](src/workflow.rs). Generic state-machine rules derive action
authority from its target, executor, outcome, verification profile,
prerequisites, source-transition policy, and finding policy. The declared main
path is:

```text
planning review
  -> task implementation -> task review
  -> cycle verification -> cycle review -> publication -> cleanup
  -> initiative verification -> initiative review -> architectural review
  -> project finalization -> project review -> plan generation -> publication
```

Workers and reviewers receive immutable `Wnn` and `Rnn` attempts. Verification,
publication, cleanup, finalization, and generation are performed outside the
core under the logical guidance named by an exact yes/no prompt. The
coordinator may answer `Yes` only after completing that work; `No` records
nothing and returns the same pending prompt. Acceptance is explicitly
attested, not verified. Depending on its frozen contract, the core then either
requires unchanged source or passively reconciles only descendant changes
inside the declared Git scopes. Findings are immutable and must be bound to an
authorized retry, replacement, or remediation path before a blocked transition
can advance. Adjudication is an optional read-only reviewer action over one
exact disputed finding.

Initiative closure includes a read-only architectural review with no Git span.
Each finding states exactly one remediation direction. **Consolidation** covers
duplicated or drifting semantic ownership, validation, conversion,
serialization, dispatch, adapters, or test infrastructure. **Decomposition**
covers responsibilities with distinct owners, invariants, lifecycles,
dependency directions, or independently changing reasons. The finding's
ordinary kind describes the concern while its architectural change kind
describes direction; only finding severity controls whether finalization is
blocked.

## Persistence and recovery

The database contains authoritative inputs and immutable history: planning
drafts and candidates, selected revisions, documents, dependencies, lineage,
executions, completions, finding resolutions, repository bases, and project or
workspace epochs. Completion payloads retain authoritative review, finding,
adjudication, and attestation meaning. Their secondary indexes, together with
readiness, closure, dashboards, and other projections, are not
persisted separately; `CoreOwner::open` rebuilds them under the compiled rules.

Every project mutation advances a project epoch through compare-and-swap.
Repository attachment changes similarly advance a workspace epoch. A
transition is normalized and checked against a cloned rule state before its
facts, documents, and epoch are committed atomically. Stale or unknown commit
acknowledgements trigger authoritative reload and semantic reconciliation;
equal retries recover the existing result, while divergent meaning fails
closed. The exact `CoreLimits` value is a persisted storage contract, so a
different limit set cannot silently reinterpret an existing database.

`CoreConfig::with_storage_record_limit` independently bounds each encoded
immutable record, including complete drafts, frozen candidates, and epoch records.
Its positive `StorageRecordLimit` defaults to 64 MiB. This operational setting is
not persisted and can change on reopening without changing the storage contract.
Writes exceeding it fail before commit; stored records exceeding it fail with
`ResourceLimit` before decoding. Raising it does not relax per-document,
review-package, or structural validation. It bounds encoded record bytes, not
total database size or peak memory; the database returns each body before core
checks it, and values are encoded before write-size validation.

The standalone core currently uses the fresh `pisct.core.v3` storage family.
It rejects every prior family, including v1 and v2, and provides no migration
or compatibility aliases.
Coordinator-only semantic purge removes one P/I/S/C/T path and its descendants
after an exact bounded preview and workspace-wide quiescence check. It retracts
dangling cross-relations, retains independently replayable pre-target history,
leaves immutable database documents unreachable, and makes only the purged
identities reusable from `V01`. An exact immediate lost-ack retry is retained
in the containing epoch until the next mutation.

Repository-confirmation retry identity uses the canonical worktree root frozen
in its preview file. A missing canonical root can still recover an exact
immutable historical result; aliases used during observation need not survive.

## Portable Git evidence

Planning names repositories logically within a workspace and uses only
repository-relative `GitScope` values. A physical worktree is a replaceable
attachment. Attach, adopt, and reattach operations use preview plus explicit
confirmation, check affected live owners, and retain historical logical
repository revisions. Equivalent reattachment can preserve evidence across
filesystem moves and operating-system path formats; divergent source marks
the affected authority stale.

Public command and query values expose logical repository names, revisions,
scopes, impact, and the minimum head identity needed to bind confirmation.
An explicit `RepositoryPreviewFile` carries the compact summary, exact original
Git observation, and optional span proof between invocations. Its strict wire
contract is bounded to 64 MiB; it grants no authority. `ConfirmRepository::new`
takes that file alone, derives its path, reobserves Git, and compares current
guards, blockers, and complete evidence before committing. Changed evidence
cannot masquerade as a lost-ack retry. The core derives source transitions
through `pisct-git`; callers cannot author post-operation source authority.

## Non-goals

`pisct-core` does not execute agents, tests, commands, process cleanup, Git
mutations, remote publication or readback, plan rendering, MCP transport,
leader/follower election, dashboards, search indexing, or Markdown rendering.
It provides no legacy migration or dual write. Host composition, deterministic
generation, runtime ownership, and native presentation have separate crate owners.
