# pisct-core

`pisct-core` is the domain authority for portable PISCT planning and lifecycle
state. It owns canonical P/I/S/C/T documents, reviewed planning selection,
role attempts, findings and resolutions, lifecycle eligibility and closure,
and passive repository reconciliation.

The public front door is [`CoreOwner`](src/actor.rs). `CoreOwner::open` consumes
one `pisct_db::Database`, one `pisct_git::GitRuntime`, and a validated
`CoreConfig`. Callers clone a `CoreHandle` for the closed `Command` and `Query`
interfaces, retain a one-way `CoreShutdown`, and run the non-cloneable owner on
their Tokio runtime. One bounded FIFO mailbox serializes reads and mutations.
Once admitted, a request finishes even if its caller stops waiting; shutdown
closes admission, drains accepted work, and shuts down passive Git observation.

## Dependency and ownership boundaries

| Dependency | Authority used by `pisct-core` |
| --- | --- |
| [`pisct-state-machine`](../pisct-state-machine/) | Binary-compiled rules and deterministic derived facts. Runtime rules and effects are unavailable. |
| [`pisct-db`](../pisct-db/) | Atomic authoritative facts, immutable document revisions, and compare-and-swap storage. SQL stays private; the owner consumes a database handle instead of exposing storage operations through domain commands. |
| [`pisct-git`](../pisct-git/) | Bounded passive worktree observation, committed blobs, file references, and deterministic source-span evidence. Git mutation is unavailable. |

The dependency direction is one way: these crates do not depend on PISCT
workflow types. `pisct-core` has no dependency on the root `pisct` application,
`pisct-mcp`, or `pisct-runtime`. An application host supplies transport,
single-owner process routing, and execution effects.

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

Workers and reviewers receive immutable `Wnn` and `Rnn` attempts. Operations
such as verification, publication, cleanup, finalization, and generation are
explicit external-effect checkouts. Findings are immutable and must be bound
to an authorized retry, replacement, or remediation path before a blocked
transition can advance. Adjudication is an optional read-only reviewer action
over one exact disputed finding.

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
attempts, outcomes, findings and resolutions, repository bases, and project or
workspace epochs. Readiness, closure, prompts, dashboards, and other derived
projections are not persisted; `CoreOwner::open` rebuilds them under the
compiled rules.

Every project mutation advances a project epoch through compare-and-swap.
Repository attachment changes similarly advance a workspace epoch. A
transition is normalized and checked against a cloned rule state before its
facts, documents, and epoch are committed atomically. Stale or unknown commit
acknowledgements trigger authoritative reload and semantic reconciliation;
equal retries recover the existing result, while divergent meaning fails
closed. The exact `CoreLimits` value is a persisted storage contract, so a
different limit set cannot silently reinterpret an existing database.

Repository-confirmation retry identity uses the canonical worktree root. A
missing canonical root can still recover its immutable historical result. If
the original request used a symlink or other alias, that alias must remain
resolvable so the core can prove which canonical worktree it named.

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
Physical administration paths, status identities, and complete commit-DAG span
proofs remain private persisted evidence. The core derives source transitions
through `pisct-git`; callers cannot author post-operation source authority.

## Non-goals

`pisct-core` does not execute agents, tests, commands, process cleanup, Git
mutations, remote publication or readback, plan rendering, MCP transport,
leader/follower election, dashboards, search indexing, or Markdown rendering.
It does not migrate or dual-write the existing root coordination plane. Those
capabilities require separately owned host adapters and a later integration
decision.
