---
name: coordination
description: Operate the standalone PISCT host for scoped inspection, planning and generated snapshots, exact role completion, attestations, typed ledgers, passive repository attachment, and authorized purge. Does not provide a dashboard or general repository command runner.
---

# PISCT Coordination Plane

Use the already-callable standalone `pisct-host` contract. It exposes exactly six
tools and 23 operations, with requests shaped as `{op, request}` and successful
structured results as `{op, value}`. Live tool schemas and returned addresses
own request details; there is no tool-help operation or alternate command API.

This skill explains plane use. It does not grant product-code, review-verdict,
publication, installation, purge, or direct-storage authority. Resolve authority
from the user's assignment before a mutation.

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
dashboard tool is provided.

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
the output. Follow the workflow closure gate for final checking, an authorized
commit inside declared Git scopes, and the separate generation attestation.

## Exact Role Handoff

Ready actions contain exact guarded checkout parameters. Offers reserve nothing;
the coordinator copies one into `action.checkout_role`. Before checkout, check
availability of the required skill, tools, model and effort. The frozen profile
is a semantic PISCT role label, not a Codex custom-agent registration.

This table is the single owner of role launch settings:

| Frozen profile | Skill | Model |
| --- | --- | --- |
| `pisct-worker` | `$pisct:worker` | `gpt-5.6-sol` |
| `pisct-planning-reviewer` | `$pisct:planning-review` | `gpt-5.6-terra` |
| `pisct-task-reviewer` | `$pisct:task-review` | `gpt-5.6-terra` |
| `pisct-holistic-reviewer` | `$pisct:holistic-review` | `gpt-5.6-terra` |
| `pisct-adjudicator` | `$pisct:adjudication` | `gpt-5.6-terra` |
| `pisct-architectural-reviewer` | `$pisct:architectural-review` | `gpt-5.6-terra` |

For every assignment, spawn a fresh built-in agent with `agent_type: "default"`,
a unique `task_name`, `fork_turns: "none"`, the table's explicit `model`, and
`reasoning_effort: "high"`. Do not substitute an unavailable model, effort,
skill or tool, install profiles, or edit host configuration. Report the missing
capability or actual dispatch rejection; no custom profile is required.

The handoff message contains only the selected skill and `{workspace, attempt}`;
model and effort are spawn parameters, not prompt text. For example:

```text
Use $pisct:task-review.
Workspace: PISCT
Attempt: P01/I01/S01/C01/T01/V01/R01
```

The role begins with the public `inspect.read` selector for that exact identity
and checks its frozen profile, action and return contract against its skill
before doing work. A mismatch is a blocker, not permission to switch roles. The
role view contains the current epoch, disposition, frozen assignment and evidence,
outcome, and findings/resolutions. Planning-review evidence is complete frozen
content. A lifecycle assignment may require exact selected document or
originating-attempt reads; use addresses from its evidence, not reconstructed
mutable context.

The role obeys `submit_or_return`, `return_only`, or `terminal`. It submits its
typed outcome and observed epoch through `action.submit_role`, or returns its
reason through `action.return_role`. A return produces no successful work or
review verdict. A terminal attempt is not reusable. No role delegates. The
coordinator inspects the submitted result and current readiness instead of
submitting a second result.

Review outcomes use `accepted`, `changes_requested`, or `blocked` and typed
`blocking`/`advisory` finding severity. Acceptance may include advisory findings;
advisory text grants no implementation authority. Architectural review uses
`clean`, `report`, `report_with_escalations`, or `blocked`, with one
`consolidation` or `decomposition` direction per finding. Adjudication uses
`uphold` or `dismiss` for its one frozen finding. Follow the matching focused
skill and constructor-valid live schema rather than substituting free-form
`CLEAN` or `completed` for a review verdict.

## External Work And Attestation

The seven attested actions are `cycle_verification`, `cycle_publication`,
`cycle_cleanup`, `initiative_verification`, `project_finalization`,
`plan_generation`, and `project_publication`. A ready action exposes an exact
yes/no prompt and its logical guidance; the host maps that guidance to
`$pisct:workflow` or `$pisct:versioning`.

The coordinator performs the authorized work under that skill, using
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
