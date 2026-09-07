---
name: plane-coordination
description: Coordinate explicitly selected PISCT-plane work through local CLI inspection, guarded planning, role checkout, attestations, ledgers, repository reconciliation, and authorized purge. Not the default for standalone delivery or execution of an assigned role.
---

# PISCT Coordination Plane

Use the installed `pisct` CLI through PATH. Commands are short-lived and
noninteractive; there is no MCP connection or service to start. Progressive help
and owner-produced addresses, guards, and commands own invocation details.

This skill explains plane use. It does not grant product-code, review-verdict,
publication, installation, purge, or direct-storage authority. Resolve authority
from the user's assignment before a mutation.

## Delivery Boundary And Loading

Establish the authorized objective, repositories, deliverables, mutation scope,
non-goals, checks, publication target, and stop condition from the user and
committed repository policy. Read current ownership and source before repository
work; workspace placement never transfers authority. Preserve unrelated changes.

State that user-derived delivery envelope once. Necessary implementation,
planning refinement, and blocker resolution inside it have standing authority;
do not seek repeated approval for routine in-envelope steps. Reviews grant no
authority, and genuinely outside-envelope actions still require direction.
Standing authority does not waive guarded planning review, confirmation, or
other required plane transitions.

Plane gates govern plane transitions, not independently authorized use of
standalone engineering skills. Such work does not fabricate a plane assignment,
advance lifecycle state, or silently switch a selected workflow.

Use `$pisct:invariants` for engineering work and `$pisct:design-and-writing` for
material planning decisions or authoritative writing. Load only the current
phase: `references/planning-gate.md`, `references/implementation-gate.md`,
`references/publication-gate.md`, or `references/closure-gate.md`. Pure navigation,
ledger, and administrative operations do not preload repository-work gates.
For instruction changes load `../coordination/references/skill-maintenance.md`;
for an authorized integration repository load
`../coordination/references/integration.md`, and for durable cross-repository
transfer load `../coordination/references/handoff-contracts.md` directly.
These references do not require loading the standalone coordinator.

Reuse unchanged static instructions still available in this agent's context.
Never cache away current status, dispositions, guards, or required evidence reads.
Do not load a child role's rubric into the coordinator by default. Select ready
work from returned authority; after dispatch do independent eligible work or use
the available event wait. A wait does not release an assignment or end its gate.

## Authority And Identity

- Core owns accepted planning, immutable revisions, attempts, findings,
  resolutions, and lifecycle state. The typed ledger owns its own tabular data.
  Neither generated files nor conversation notes replace those authorities.
- Git owns source history and identity. Git observation and reconciliation are
  passive. The host can refresh its fixed generated planning file; it never
  runs tests, mutates Git, publishes remotely, cleans processes, or invokes skills.
- Coordinators own planning, role checkout, finding resolution, repository
  reconciliation, purge, attestation, and administration. An assigned role owns
  only `pisct action submit` or `pisct action return` for its own frozen attempt;
  the coordinator cannot submit or return for it. No role accesses storage
  directly or reconstructs a missing operation from implementation code.
- The hierarchy is workspace, project, initiative, sequence, cycle, task.
  Planning uses canonical P/I/S/C/T paths; an exact role address is
  `{workspace, attempt}`, including its immutable revision and W/R attempt.
  Its project is derived from that qualified address. A repository path, Codex
  task name, display label, or revision alone is not a role identity.
  Workspace/repository logical names are canonical lowercase identifiers, not
  display titles or physical directory names: `pisct`, not the display `PISCT`.
- Logical repositories and repository-relative Git scopes describe ownership;
  physical worktrees are replaceable attachments. Separate concurrent physical
  writes externally. Checkout does not create a branch or worktree.

## Discover And Select

Preflight PATH and the supported CLI version under `$pisct:process`, then invoke
ordinary plane commands directly as that skill requires. Use
`pisct --help`, the selected family's `--help`, and its leaf `--help`. Do not
preload an operation catalog or reconstruct internal command envelopes. Ordinary
identities and choices use arguments/flags; Markdown and genuinely structured
evidence use the focused files described by leaf help. Use `--json` when exact
values or continuations are needed. File input `-` means stdin and at most one
input may consume it. Use a real invocation-owned file whenever an input must
survive for unchanged retry. Missing or incompatible commands are blockers, not
permission to build, install, inspect storage, or invent a replacement interface.

Use an explicit `--workspace NAME` for every workspace-scoped command. Choose the
registry from an explicit absolute `--registry`, then absolute `PISCT_REGISTRY`,
then the user-data default. Keep that selection on every subsequent invocation,
including returned commands; never infer workspace or registry from cwd.
`pisct workspace list` discovers registered names and the registration guard
without creating an absent registry. Each workspace has its own database; the
registry contains names and locations, not project state.

Creation, registration, relocation, and unregistration require coordinator
authority and their returned registration guards. Relocation changes the
registered location without moving files; unregistration preserves the database.
A missing registered database is unavailable, not permission to create another.
Do not open database files directly or treat registering another workspace as
recovery from a failed command.

## Scoped Navigation

1. Start with `pisct workspace list` if no workspace is known. Within the
   explicit workspace, `pisct status` lists projects; `pisct status P01` reads
   current project actions. Use `pisct ledger status` for its ledger directory.
2. Planning status defaults to accepted planning and an action page. Select a
   draft explicitly for authoring. Children, actions, live owners, and
   relationships have separate navigation.
3. Follow returned commands and exact addresses. Save a returned continuation
   unchanged for `--continuation`; preserve its owner, source, collection, and
   guard. Do not turn scoped recovery into a global scan or reconstruct cursors.
4. Follow deferred exact reads. A bounded page is not proof of full coverage;
   consume the relevant continuations. Large exact documents and frozen
   packages are complete or fail, never silently clipped. Use the supported
   page-size option or an exact read where appropriate; do not invent a hidden
   budget override after a resource-limit response.
5. Separate workspaces are independent snapshots, not one atomic directory of
   domain state. After CLI-binary or compiled-declaration replacement, read fresh
   status; navigation cursors are not durable cross-binary bookmarks.

Read exact documents or clauses with `pisct read document` using their returned
immutable addresses. Read a candidate package with `pisct read candidate`.
Read roles by their qualified attempt, including completed originating attempts
needed to understand a later lifecycle review. An unversioned document address
means accepted planning; select draft explicitly. If the current candidate is
gone, read fresh project status and follow the accepted review-attempt link for
its historical frozen package instead of repeating the impossible candidate read.

For an explicitly requested dashboard, run `pisct dashboard` directly through
PATH with the same registry selection. The command returns after the validated
companion creates its independent session; that acknowledgement is not evidence
that the window rendered. The native application then owns its lifetime and ends
when its window closes. Direct `pisct-dashboard` remains available as an attached
foreground invocation whose exact session must be retained and awaited. Do not
put an intentionally independent desktop application under the finite-command
wrapper. Missing or incompatible companion binaries are blockers, not permission
to install, build, or search plugin caches.

## Planning Lifecycle

1. Inspect existing names, paths, selected planning, and owners. Coordinators
   choose every P/I/S/C/T code; sparse numbering is valid. Never infer an
   allocation cursor or require contiguous codes.
2. Use `pisct plan create` for a new project or `pisct plan start-draft` for
   an existing project. One project may have one mutable draft and one
   published, unconfirmed candidate.
3. Use granular document, section, subtree, dependency, reference, lineage, and
   scope commands, or one atomic `pisct plan patch` edit-list file, with exact
   epoch/draft guards. Intrinsic validity and issued-prefix restrictions apply
   while editing; incomplete drafts may survive restart and rebase. Publication,
   not each edit, requires complete parents/targets, resolved references,
   acyclic dependencies, and consistent aggregate scopes. Rebase or abandon only
   the intended draft through its guarded command.
4. `pisct plan publish-draft` freezes immutable documents, dependency and lineage
   facts, reference expansions, affected scopes, and a complete bounded review
   package. Its compact acknowledgement supplies an exact candidate read.
   This publishes planning evidence, not Git or the remote repository.
5. Check out the offered planning review and dispatch the exact role as below.
   An accepted review is evidence only; it does not select the candidate.
6. Use `pisct plan preview-candidate` to inspect exact confirmation impact,
   affected source and live owners, then
   use `pisct plan confirm-candidate` for the reviewed candidate. Confirmation
   rechecks its accepted basis and affected owners before atomic promotion.
   Unaffected work may continue; do not impose project-wide quiescence where
   the returned confirmation contract requires only affected-owner exclusion.
7. Establish the initial lifecycle basis with
   `pisct plan establish-lifecycle-basis` when status explicitly identifies
   missing initial setup. Follow its source reads and provide the focused basis
   file; never guess toolchain, check-policy, or source values. Unknown/stale
   existing evidence requires reconciliation, not initial establishment. This
   command does not execute verification or acquire repository authority.

Issued path prefixes retain semantic lineage. Moves of unissued subtrees must
use compatible unused paths and the modeled lineage operation. Numeric order
does not create a dependency. Use `pisct plan resolve-finding` to bind an exact
blocking finding to its permitted retry, confirmed replacement, or remediation
path; prose promises never resolve it. Candidate abandonment and project archive
changes use their own guarded operations and do not imply completion.

## Generated Planning

Use `pisct plan generate` for an accepted project at any lifecycle stage. Supply
its observed epoch and an explicitly named repository in that workspace; obtain the
attachment revision with `pisct read repository`. The application writes
only `plans/<workspace>/Pnn.md` beneath that registered root. It always refreshes
this generator-owned file, including local edits; identical bytes are a no-op.
Drafts and candidates are excluded. Conflicting live assignments block the write;
inspect the returned owners rather than returning them automatically.

Generation does not commit, adopt source, or answer an attestation. Do not hand-edit
the output. Follow `references/closure-gate.md` for final checking, an authorized
commit inside declared Git scopes, and the separate generation attestation.

## Exact Role Handoff

Ready offers reserve nothing. Before copying an offered `pisct action checkout`
request, read `../plane-protocols/references/role-bindings.md` directly and check
the required adapter, matching discipline skill, tools, model, and effort are
available. The reference alone owns bindings and launch settings; do not load
the role adapter or discipline into the coordinator just to launch it. Source
files are not proof of installed/callable capability. Missing capabilities or a
dispatch rejection block progress, not permission to substitute or install.

After checkout, launch under that binding with only the adapter and the exact
qualified identity. Model and effort are spawn parameters, not prompt text:

```text
Use $pisct:plane-protocols.
Workspace: pisct
Attempt: P01/I01/S01/C01/T01/V01/R01
```

The adapter retrieves the frozen assignment, applies only its matching
discipline, and submits or returns its own attempt. Only architectural review
permits the focused skill's bounded read-only evidence helpers; the assigned
reviewer retains its attempt and sole verdict. A role
report does not replace its recorded outcome; inspect that outcome and current
readiness before advancing. Never submit or return on another role's behalf.
If dispatch fails after checkout, preserve the exact live owner and report the
blocker; do not silently release it or pretend it ran.

## External Work And Attestation

The seven attested actions are `cycle_verification`, `cycle_publication`,
`cycle_cleanup`, `initiative_verification`, `project_finalization`,
`plan_generation`, and `project_publication`. A ready action exposes an exact
yes/no prompt and its logical guidance; the host maps that guidance to
`$pisct:plane-coordination` or `$pisct:versioning`.

The coordinator loads the relevant phase gate and performs authorized work under
the matching shared skill, invoking `pisct plan generate` directly for the
planning file and using `$pisct:process` for tests, builds, and other external
commands. Only after evidence supports the entire
proposition may it call `pisct action attest` with `--answer yes`. `--answer no`
persists nothing and returns the pending prompt. Answering is not a request to
execute the work.

The plane records attested completion and applies the prompt's passive Git
observation: unchanged source where required, or descendant reconciliation
inside declared scopes for finalization and generation. It does not establish
remote readback, process cleanup, test success, or generated-byte equality.
External evidence freshness remains the agent's responsibility; do not claim
plane-enforced check-policy or toolchain digests. Coordination commands provide
no managed-effect, check runner, or publication executor. The separate local
utilities retain their own authority boundaries; use `$pisct:git-commits` for
commit validation. If required
repository-owned tooling is missing, leave the action pending and report the
exact blocker.

## Typed Ledgers And Passive Repositories

Inspect the workspace's ledger directory before `pisct ledger create`; a new
ledger has no existing definition to read. Before `pisct ledger apply-batch`,
read its exact definition and current revision. Preserve schema types, row identities,
and revision guards. Large imports use atomic typed batch files within the
reported semantic bounds. Ledger notes and defects are not planning, assignments,
findings, or authorization; accepted implementation intent must enter canonical
planning separately. Do not invent issue CRUD or a script-specific import API.

Use `pisct repository preview` to write the exact bounded preview file for an
attachment, adoption, or reattachment. Inspect its compact impact, affected owners,
and source identity, then use `pisct repository confirm --preview FILE` in a
separate invocation. The file is evidence, not authority or a reservation;
confirmation reobserves the repository and checks its original guards/blockers.
Confirmation changes passive attachment authority, never files, branches,
commits, or remote state. Source divergence requires the returned reconciliation
path; do not relabel it as equivalent attachment or synthesize Git evidence.

## Recovery And Purge

Coordination commands use exit 3 for domain rejection/stale authority, 4 for
retryable contention, and 5 for uncertain outcomes; 1 is operational failure and
2 is invalid input. Process and commit utilities retain their separate statuses.
Read the diagnostic and any returned recovery. Preserve original arguments and
input files until the outcome is known. Proven no-commit contention or snapshot
conflict allows a fresh invocation unchanged; it reevaluates the original domain
guards rather than replacing them. Stale authority requires the exact scope or
assignment read before deciding a new request. Unknown outcomes use existing
durable identities to reconcile where possible; universal exactly-once recovery
is not promised. Never create a retry daemon or silently replay mutations.
For generation write uncertainty, retry the original command unchanged.
Reported cleanup failure blocks handoff: resolve the exact owned temporary,
never sweep similarly named files or repeatedly generate around the failure.

A current epoch alone never restores an obsolete assignment. After a stale
role result, read that same exact attempt and obey its disposition. Never patch
guards, invent a retry, automatically return an owner, confirm a candidate, or
repeat external side effects to compensate for an unknown acknowledgement.
If no safe recovery is supplied, preserve state and report the exact failure.

Purge requires explicit authority for the exact planning path or ledger target,
followed by separate `pisct purge preview` and `pisct purge confirm` commands.
Read the complete impact and workspace-wide live owners; confirmation rechecks
quiescence. A planning purge removes that path and descendants, not implicitly
the whole workspace. Never use purge as routine stale-attempt recovery, direct
storage cleanup, or a substitute for returning an assignment. Report what was
removed and the actual recoverability without promising restoration.
