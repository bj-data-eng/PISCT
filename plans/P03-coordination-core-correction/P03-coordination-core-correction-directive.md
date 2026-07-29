# P03 Coordination Core Correction

## 01. Purpose

Correct and generalize the coordination plane for every participating Surgeist
crate, then prove its agent-facing behavior through the production MCP boundary.
The final system must make correct work ordering automatic, expose the smallest
sufficient typed reads, describe its own operations, and leave agents focused
on engineering rather than server archaeology or coordination bookkeeping.

## 02. Defects

The current implementation and contract have these coupled defects:

1. it completes every task implementation before making task reviews eligible;
2. a new planning snapshot can stale active work but cannot return the project
   to an eligible planning-review action; and
3. a newly started project cannot compile its initial author prompt because the
   unpublished planning basis contains no document revision;
4. a proposed planning snapshot can affect accepted execution before its review
   decides whether it becomes the current snapshot;
5. one historical project code is embedded in runtime, schema, source, UI,
   documentation, skills, profiles, and filenames as though it names the plane;
6. agents cannot obtain complete operation help from the MCP surface;
7. bounded status omits reviewer Git spans, persisted verification state,
   findings, reservations, and recovery state needed for deterministic action;
8. dashboard opening silently selects the first project when one repository
   contains several projects; and
9. correctness is concentrated in internal tests rather than proven through the
   same stdio MCP boundary used by agents.

These are state-machine defects. They must be corrected in the owning lifecycle
and contract models rather than hidden with coordinator choreography.

## 03. Authority

Turso remains the planning, ledger, and projection authority. Git remains the
source and topology authority. The coordinator remains the sole plane writer.
Workers and reviewers receive only frozen path-driven assignments.

No compatibility path, schema migration, legacy phase, duplicate lifecycle, or
manual database operation is required. The final state is internally
consistent.

## 04. Delivery Shape

1. `P03/I01` corrects task review, accepted dependency gating, active
   replanning, correction cascades, and initial authoring.
2. `P03/I02` removes permanent project-code names, makes planning proposals
   review-before-promotion, completes bounded agent reads, makes MCP operations
   self-describing, and reserves plugin installation and restart for the
   coordinator.
3. `P03/I03` implements a lean Rust black-box conformance harness over the
   production stdio MCP boundary.

## 05. Harness Review Decision

`MCP-CONFORMANCE-HARNESS-PLAN.md`, at the repository root, is completed external
review input, not coordination authority. P03 accepts its production-binary
boundary, raw JSON-RPC driver, isolated Git and Turso fixtures, critical
workflow matrix, lost-response recovery, cross-workspace cases, deterministic
diagnostics, and retention of existing tests until parity.

P03 does not initially implement its JSON scenario language, duplicate
lifecycle oracle, compile-enforced operation catalog, universal transaction
wrapper, exhaustive failpoint catalog, property dependency, or premature test
consolidation. Those mechanisms add source and maintenance complexity before
the concrete scenario count establishes a need. The first harness uses typed
Rust cases and existing dependencies. Later evidence may authorize a separate
initiative for a data language or generated model.

Stale clauses involving coordinator-authored SHAs are rejected because the
plane derives Git identity and attribution. Harness coverage must test that
derived contract rather than restore authored SHA input.

## 06. Acceptance

1. A completed task immediately yields its own review as the next eligible
   action.
2. A dependent task remains ineligible until its dependency's implementation
   and review are accepted.
3. The project advances to holistic cycle review only after every task review
   is accepted.
4. Publishing revised planning during an active lifecycle creates one eligible
   planning review and invalidates only actions whose frozen planning inputs
   changed.
5. Accepting revised planning resumes the interrupted lifecycle with fresh
   actions only where invalidation requires them.
6. A new project can obtain an author prompt before its first immutable
   planning snapshot exists.
7. Replay reconstructs identical lifecycle and invalidation projections.
8. A candidate planning snapshot changes execution only after its review is
   accepted; a returned proposal leaves the accepted snapshot and work intact.
9. Runtime, schema, public Rust, UI, documentation, skills, profiles, and
   non-fixture filenames contain no permanent project-code namespace.
10. Every MCP operation has concise discovery text and complete on-demand help
    generated from its finalized typed registration.
11. Review prompts and bounded reads expose typed direct and recursive Git
    evidence without authored SHAs.
12. Status supports non-creating workspace discovery and deterministic recovery
    after a lost response.
13. Dashboard opening accepts an exact optional focus and never silently chooses
    among multiple projects.
14. Plugin installation, update, and Codex restart are coordinator-only
    operations performed after reviewed publication.
15. A Rust black-box harness proves the critical lifecycle, replanning,
    isolation, recovery, and transport contracts through production stdio.
