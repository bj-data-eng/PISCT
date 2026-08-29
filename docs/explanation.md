# Explanation

## Why PISCT exists

PISCT separates delivery coordination from product implementation. A target
repository continues to own its architecture, source, commands, and policies;
PISCT owns the local record of what has been planned, assigned, reviewed,
verified, and closed. This lets agents receive narrow, reproducible authority
without turning chat history or generated Markdown into state.

The hierarchy is Project, Initiative, Sequence, Cycle, and Task. Projects bound
the planning outcome. Initiatives group independently closable outcomes.
Sequences declare cycle order and dependencies. Cycles create reviewable and
publishable delivery boundaries. Tasks are the smallest implementation and task
review units.

## Authority model

The coordinator is the sole writer to the plane. Workers and reviewers consume
frozen prompts, operate within exact repository and Git boundaries, and return
evidence. They do not edit the coordination database. Stateful calls derive
authority from the request's trusted Codex workspace and retain generation,
context, repository, and evidence guards. Stale or mismatched context fails
closed.

Git remains authoritative for source objects, history, ancestry, and changed
paths. The target repository's accepted policy owns concrete checks. PISCT
records guarded evidence about both but does not replace either authority.

## Planning and lifecycle

Planning is a standing project capability rather than a special implementation
role. A coordinator can draft replacement planning while delivery continues,
but publication waits for project-wide assignment quiescence. Accepted
replacement planning creates immutable generations, preserves completed work
and unaffected evidence, and may reallocate remaining work without rewriting
materialized history.

The declarative workflow definition maps stage identifiers, prerequisites,
roles, engine primitives, and verification profiles. Reusable engine code
executes those declarations, so lifecycle order is not duplicated across a
parallel tree of stage-specific consumers.

Tasks receive immediate task review. A completed cycle receives a composed
review, publication, remote readback, role-owned process cleanup, and Rust
workspace cleanup when applicable. An initiative then receives the complete
repository gate and a no-Git-span sprawl review. Unresolved sprawl escalations
must link to accepted remediation planning. Project finalization owns the single
SemVer decision and publication consistency before project review and final
publication.

## Persistence and replay

The local Turso database contains an append-only event ledger plus immutable
specialized evidence. Rebuildable projections provide current workspace,
lifecycle, assignment, planning, issue, review, and dashboard views. Receipts
and digests make retries deterministic and allow current views to be rebuilt
without treating those views as historical authority.

PISCT is fresh-only at version 0.9.0. Runtime startup accepts an absent database
or the exact v12 family. An older, malformed, or structurally different family
is rejected with an explicit diagnostic rather than migrated in place.

## Verification and process ownership

Verification commands come only from the accepted Git tree's registered check
policy. Task gates prove exact behavior, cycle gates cover affected unit and
necessary integration boundaries, initiative gates provide the complete
repository backstop, and project finalization checks release and publication
consistency. Evidence can be reused only while its Git tree, planning, policy,
and toolchain basis remain current.

Conformance coverage is provider-qualified. A proof closes only when current-run
receipts satisfy every declared axis and semantic oracle. MCP stdio, dashboard
HTTP, dashboard JavaScript under Node, a real browser, an installed Codex host,
and a real agent are distinct providers; source inspection, bundle validation,
and synthetic DOM execution cannot substitute for a required live provider.

The generated proof currently closes 56 MCP-stdio rows: compact help and one
bounded behavior for each of 28 live-discovered public operations. Those rows
use sealed transport receipts from one byte-verified executable basis. A
separate UX/profile claim remains open at 14 gap-only rows: dashboard HTTP (1),
dashboard JavaScript under Node (1), real browser (1), installed Codex (2), and
exact real-agent profile dispatch (9). These gaps make the domain-wide claim
fail closed until each provider has its own sealed recorder.

Each role owns and reaps the processes it starts. Unknown processes are blockers,
not kill targets. The runtime bounds subprocess execution and captures cleanup
state, but it does not assume that every target repository has a process
supervisor.

Server recovery and host transport recovery are separate. A new PISCT process
can reopen valid durable state; it cannot rebind a closed Codex stdio channel.
Codex owns same-session MCP reload, and PISCT does not add a supervisor around
that host boundary.

## Local presentation

The dashboard is deliberately loopback-only and read-only. It renders bounded
current projections and diagnostic reads while leaving selection, planning,
review decisions, administration, and publication in the MCP command boundary.
This makes the UI useful for observation without creating a second authority
surface.

## Limitations and non-goals

PISCT provides no cloud service, remote telemetry, authentication system, target
repository architecture, CI policy, hosting integration, or automatic plugin
installation. It does not infer shell commands, kill unowned processes, migrate
older database families, or grant implementation authority from a review or
issue. These boundaries keep a local coordination plane auditable and keep
repository decisions with the repository that owns them.
