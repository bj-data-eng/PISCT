---
name: plane-coordination
description: Coordinate explicitly selected PISCT-plane work through scoped inspection, guarded planning, role checkout, attestations, ledgers, repository reconciliation, and authorized purge. Not the default for standalone delivery or execution of an assigned role.
---

# PISCT Coordination Plane

Use the already-callable standalone `pisct-host` contract. It exposes exactly six
tools and 23 operations, with requests shaped as `{op, request}` and successful
structured results as `{op, value}`. Live tool schemas and returned addresses
own request details; there is no tool-help operation or alternate command API.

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
  only `action.submit_role` or `action.return_role` for its own frozen attempt;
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

## Choose The Operation

| Tool | Operations |
| --- | --- |
| `inspect` | `status`, `read`, `preview` |
| `plan` | `create_project_draft`, `start_draft`, `patch_draft`, `rebase_draft`, `abandon_draft`, `publish_draft`, `establish_lifecycle_basis`, `resolve_finding`, `confirm_candidate`, `abandon_candidate`, `set_project_archived`, `generate` |
| `action` | `checkout_role`, `submit_role`, `return_role`, `answer_attestation` |
| `ledger` | `create`, `apply_batch` |
| `repository` | `confirm` |
| `purge` | `confirm` |

All passive reads and previews use `inspect`. Mutating-tool annotations apply
to the whole tool, so do not infer a hidden read or preview variant. Removed
operation names and envelopes have no compatibility route. Missing required
tools are blockers; do not configure another server, transport, database, or
host registration to work around them.

## Scoped Navigation

1. Start with `inspect.status` for the smallest known scope. If no workspace is
   known, use the `workspaces` selector; use `workspace` to find projects or
   ledgers, then `planning` for the relevant project or path.
2. Planning status defaults to accepted planning and an action page. Select a
   draft explicitly for authoring. Children, actions, live owners, and
   relationships have separate navigation.
3. Copy returned `read`, `select`, and `next` requests into `inspect`. Preserve
   each continuation's owner, source, collection, and guard; do not turn a
   scoped recovery into a global scan or reconstruct cursor fields.
4. Follow deferred exact reads. A bounded page is not proof of full coverage;
   consume the relevant continuations. Large exact documents and frozen
   packages are complete or fail, never silently clipped. Increase a supported
   navigation budget after a resource-limit response when appropriate.
5. Core and ledger workspace cursors are independent, not one atomic snapshot.
   After server-binary or compiled-declaration replacement, start fresh status;
   navigation cursors are not durable cross-binary bookmarks.

Read exact documents or clauses with `inspect.read` using their returned
immutable addresses. Read a candidate package by its exact candidate identity.
Read roles by their qualified attempt, including completed originating attempts
needed to understand a later lifecycle review. No separate document search or
dashboard tool is provided. For an explicitly requested native dashboard, resolve
the installed plugin root from this skill's location and run its
`bin/pisct-dashboard` with an owned process handle. It uses the host's state
selection; supply the same explicit `--state` when using a nondefault host.
It only attaches, never starts a host. Missing/incompatible binaries or failed
attachment are blockers, not permission to install, build, or change registration.

## Planning Lifecycle

1. Inspect existing names, paths, selected planning, and owners. Coordinators
   choose every P/I/S/C/T code; sparse numbering is valid. Never infer an
   allocation cursor or require contiguous codes.
2. Use `plan.create_project_draft` for a new project or `plan.start_draft` for
   an existing project. One project may have one mutable draft and one
   published, unconfirmed candidate.
3. Apply coherent atomic `plan.patch_draft` changes using the current epoch and
   draft guards. Documents, subtrees, dependencies, named references, lineage,
   and Git scopes are modeled edits. Rebase or abandon only the exact intended
   draft through its typed operation.
4. `plan.publish_draft` freezes immutable documents, dependency and lineage
   facts, reference expansions, affected scopes, and a complete bounded review
   package. Its compact acknowledgement supplies an exact candidate read.
   This publishes planning evidence, not Git or the remote repository.
5. Check out the offered planning review and dispatch the exact role as below.
   An accepted review is evidence only; it does not select the candidate.
6. Inspect the exact confirmation preview, affected source and live owners, then
   use `plan.confirm_candidate` for the reviewed candidate. Confirmation
   rechecks its accepted basis and affected owners before atomic promotion.
   Unaffected work may continue; do not impose project-wide quiescence where
   the returned confirmation contract requires only affected-owner exclusion.
7. Establish the initial lifecycle basis with
   `plan.establish_lifecycle_basis` when accepted planning and current source
   evidence call for it. Supply only the typed basis supported by the contract.
   This does not execute verification or acquire repository authority.

Issued path prefixes retain semantic lineage. Moves of unissued subtrees must
use compatible unused paths and the modeled lineage operation. Numeric order
does not create a dependency. Use `plan.resolve_finding` to bind an exact
blocking finding to its permitted retry, confirmed replacement, or remediation
path; prose promises never resolve it. Candidate abandonment and project archive
changes use their own guarded operations and do not imply completion.

## Generated Planning

Use `plan.generate` for an accepted project at any lifecycle stage. Supply its
observed epoch and an explicitly named repository in that workspace; obtain the
attachment revision with `inspect.read`'s `repository` selector. The host writes
only `plans/<workspace>/Pnn.md` beneath that registered root. It always refreshes
this generator-owned file, including local edits; identical bytes are a no-op.
Drafts and candidates are excluded. Conflicting live assignments block the write;
inspect the returned owners rather than returning them automatically.

Generation does not commit, adopt source, or answer an attestation. Do not hand-edit
the output. Follow `references/closure-gate.md` for final checking, an authorized
commit inside declared Git scopes, and the separate generation attestation.

## Exact Role Handoff

Ready offers reserve nothing. Before copying an offered `action.checkout_role`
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
the matching shared skill, using
`plan.generate` for the planning file and `$pisct:process` for external commands. Only
after evidence supports the entire proposition may it call
`action.answer_attestation` with `yes`. `no` persists nothing and returns the
pending prompt. Answering is not a request to execute the work.

The plane records attested completion and applies the prompt's passive Git
observation: unchanged source where required, or descendant reconciliation
inside declared scopes for finalization and generation. It does not establish
remote readback, process cleanup, test success, or generated-byte equality.
External evidence freshness remains the agent's responsibility; do not claim
plane-enforced check-policy or toolchain digests. No managed-effect, check
runner, publication executor, commit validator, or dashboard is
exposed. Use `$pisct:git-commits` for local commit validation. If required
repository-owned tooling is missing, leave the action pending and report the
exact blocker.

## Typed Ledgers And Passive Repositories

Inspect the workspace's ledger directory before `ledger.create`; a new ledger
has no existing definition to read. Before `ledger.apply_batch`, read its exact
definition and current revision. Preserve schema types, returned row identities,
and revision guards. Large imports use successive guarded batches within the
transport bounds. Ledger notes and defects are not planning, assignments,
findings, or authorization; accepted implementation intent must enter canonical
planning separately. Do not invent issue CRUD or a script-specific import API.

Preview attach, adopt, or reattach through `inspect.preview`, inspect the
affected owners and source identity, then confirm through `repository.confirm`.
Confirmation changes passive attachment authority, never files, branches,
commits, or remote state. Source divergence requires the returned reconciliation
path; do not relabel it as equivalent attachment or synthesize Git evidence.

## Recovery And Purge

Failures retain `domain`, `kind`, `message`, and `retryable`, and may include a
typed recovery. Preserve the complete original mutation until its outcome is
known. `retry_original_unchanged` requires exactly that request, including its
original epoch and payload. An `inspect` recovery supplies the read-only next
request for current scope, assignment disposition, or a blocking preview.
`inspect_all` supplies every required read when independent project/repository
guards or multiple blocking owners must be inspected; it is not a mutation batch.
For generation `write_outcome_unknown`, retry the original request unchanged.
`cleanup_failed` blocks handoff: resolve the exact reported owned temporary,
never sweep similarly named files or repeatedly generate around the failure.

A current epoch alone never restores an obsolete assignment. After a stale
role result, read that same exact attempt and obey its disposition. Never patch
guards, invent a retry, automatically return an owner, confirm a candidate, or
repeat external side effects to compensate for an unknown acknowledgement.
If no safe recovery is supplied, preserve state and report the exact failure.

Purge requires explicit authority for the exact planning path or ledger target,
followed by its separate `inspect.preview` and `purge.confirm` contract. Read the
complete impact and workspace-wide live owners; confirmation rechecks
quiescence. A planning purge removes that path and descendants, not implicitly
the whole workspace. Never use purge as routine stale-attempt recovery, direct
storage cleanup, or a substitute for returning an assignment. Report what was
removed and the actual recoverability without promising restoration.
