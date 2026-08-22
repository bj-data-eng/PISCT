# Canonical PISCT Delivery Gate

## Contents

1. Authority and scope
2. Planning and generation
3. Action selection and isolation
4. Implementation and task review
5. Boundary review and correction
6. Landing and publication
7. Initiative closure
8. Integration-root work
9. Recovery and completion

## 1. Authority And Scope

The coordinator owns one immutable envelope derived from the user's authorized
goal. The coordination plane owns current lifecycle and supplies frozen action prompts.
Turso documents and immutable revisions own semantic planning; the event ledger
owns accepted command history; projections own current views; Git owns source
objects and topology; generated `plans/Pxx-*` is one deterministic reviewed
snapshot projection.

Use canonical `Pxx/Ixx/Sxx/Cxx/Txx` paths as the sole addressing surface.
Internal record keys, generated filenames, repository roots, branches, worktrees,
and agent identities never substitute for a path.

A logical project is independent from repository and worktree identity. Multiple
projects may target one repository. One canonical worktree may have only one
active assignment; concurrent work in that repository requires distinct
registered worktrees, independent dependencies, and disjoint write scopes.
The MCP process directory is infrastructure, never the target repository;
normal operations resolve the caller's canonical worktree from per-request
workspace context and derive its full workspace provenance key.

The coordinator is the sole plane writer. Workers and reviewers read frozen
prompts and run read-only role verification. No role edits Turso or generated
planning files.

Read-only discovery may follow concrete evidence outside the initial file list,
but it never expands mutation authority. Only the coordinator may revise a child
assignment, and only inside the envelope's existing repositories, deliverables,
mutation classes, and publication boundary. A useful tool, policy, script,
mirror, cleanup, or enforcement mechanism remains out of scope when the envelope
did not authorize that artifact class.

## 2. Planning And Generation

Author project, initiative, sequence, cycle, and task semantics through typed
`coordinator_edit` operations against the current document generation. Publish
immutable document revisions and a complete planning snapshot with
`coordinator_publish`. Planning review targets the exact snapshot and stable
section identities. An edit creates a new revision and invalidates only dependent
prompts and findings.

Specifications settle desired behavior, boundaries, ownership, public API,
models, compatibility, non-goals, and acceptance. Sequences order cycle-sized
outcomes and dependencies without executable task choreography. Cycles and tasks
contain the just-in-time implementation contract. The prompt compiler selects
the smallest relevant section set; do not copy ancestor documents into child
instructions.

The reviewed sequence graph is the authority for cycle dependencies and
materialization readiness. Author a dependent cycle and its tasks only after all
declared predecessors are accepted, published, and remotely verified. Independent
ready declarations may materialize in parallel worktrees. Never pre-author later
detailed cycle or task bodies merely because their sequence entries exist.

Generated plans are applied only from a clean reviewed snapshot through
`coordinator_generate`. Preview drift first, then apply the exact journaled
candidate. Verify the manifest, selected revisions, section identities, renderer
version, paths, file digests, and byte identity. Reject hand edits, missing or
extra files, path drift, stale manifests, or generation from an unreviewed
snapshot.

`admin_import` is only strict atomic canonical bootstrap for one project packet.
It is not ordinary authoring, migration, or an alternate planning path.

## 3. Action Selection And Isolation

1. Call `coordinator_next` at the smallest complete intended scope. It returns an
   existing assignment or atomically selects and reserves the next eligible
   action by lifecycle precedence and numeric path order.
2. Inspect the returned role and action. Call `coordinator_prompt` for coordinator
   work. Dispatch worker or reviewer work to the exact checked-in profile with
   only the canonical action path.
3. The role calls its prompt operation and retains the exact assignment
   generation, planning revisions, context digest, check-set digest, repository
   root, canonical worktree, branch, base commit/tree, preserved-status digest,
   constraints, acceptance, checks, and return contract.
4. A fresh profile identity is mandatory for every implementation, fix, planning
   review, task review, holistic review, adjudication, instruction review, sprawl
   review, sprawl partition, and root-integration review. Completed identities
   receive no follow-up work.
5. Stale planning, check policy, Git basis, assignment generation, or context
   fails closed. The coordinator resolves or returns the action and requests a
   fresh one; children never repair coordination state.

Checked-in profiles own model, reasoning effort, sandbox, delegation, and stable
role instructions. Do not override them or fall back to a generic profile.
Reviewer sandboxes may execute checks but review behavior remains read-only.

## 4. Implementation And Task Review

Every implementation, focused correction, or authorized diagnostic change uses a
fresh `pisct-worker` governed by `$pisct:worker`.

1. The worker calls `worker_prompt`, verifies the frozen Git basis and scope, and
   reads only task-local repository guidance.
2. Behavior work proves focused RED for the missing behavior, then smallest
   complete GREEN. Documentation, mechanical configuration, and generated output
   use their authoritative deterministic check.
3. The worker runs every envelope check with already-present tooling in offline,
   locked, frozen, or no-fetch mode. For Rust repositories with configured
   Clippy policy, Required diagnostics are fixed and Advisory output and review
   markers are inspected. No role changes lint policy merely to pass.
4. The worker calls `worker_verify`, inspects the complete diff and status,
   validates one logical authored commit through `$pisct:git-commits`,
   and returns the envelope's result. It never pushes or mutates the plane.
5. The coordinator validates the returned context and invokes
   `coordinator_verify` when persisted coordinator-gate evidence is required.
   `coordinator_submit` reopens the reserved worktree, validates ancestry and
   exact write scope, and derives changed paths, commits, parents, trees, and
   attribution. Agents do not supply those facts.
6. A fresh `pisct-task-reviewer` receives only the canonical task-review path,
   calls `reviewer_prompt`, verifies the plane-derived task span in Git, applies
   the task rubric, calls `reviewer_verify`, and returns its frozen contract.
7. Any actionable finding returns to a fresh worker for the smallest complete
   correction. A fresh task reviewer then reviews the complete updated derived
   task span, not only the correction.

Task acceptance is a coordinator transition after clean review and required
evidence. It does not close the cycle. Any task that depends directly or
transitively on that implementation remains ineligible until this task-review
transition is accepted.

## 5. Boundary Review And Correction

Each implementation level closes only after all reviews immediately below it are
accepted:

```text
task implementation -> task review
all task reviews in a cycle -> cycle review
all cycle reviews in an initiative -> initiative review
all initiative closures in a project -> project review
project review -> generation -> publication
```

The plane selects the exact boundary action and supplies its frozen direct or
recursive Git evidence. A sequence receives planning review of its frozen graph
candidate but is never an additional boundary/code-review level.

For each cycle, initiative, or project boundary, dispatch a fresh
`pisct-holistic-reviewer` with only the canonical review path. The reviewer
calls `reviewer_prompt`, verifies the supplied Git evidence, reviews the exact
composed result against that boundary contract, reruns required checks, and calls
`reviewer_verify`.

Any actionable finding is not clean:

1. preserve the finding and keep the gate open;
2. select the smallest owning task for a fresh correction assignment, or create
   bounded coordinator-authored integration work when the finding is not owned by
   an existing task;
3. repeat every invalidated task review; and
4. repeat each invalidated containing boundary review with a fresh holistic
   reviewer over its updated complete evidence.

A disputed finding goes to a fresh `pisct-adjudicator` at its canonical
review-action path. The adjudicator decides only that finding against the
original evidence and rubric; it does not implement or replace the complete
review.

## 6. Landing And Publication

A clean cycle is not published until all of these hold:

1. the accepted Git span is valid from the frozen base and contains only
   authorized paths;
2. required checks pass at the exact landing candidate;
3. local authority `main` is reconciled without dropping, squashing, reordering,
   or rewriting reviewed work;
4. any landing conflict or source change is treated as new implementation and
   receives every invalidated review;
5. `coordinator_publish` receives a caller-supplied single-use attestation for the
   exact project path, publication kind and target, reviewed snapshot, expected
   `HEAD`, and prepared operation digest;
6. publication uses fixed canonical Git operations, never an agent-authored shell
   or arbitrary Git command;
7. the push is not history-rewriting; and
8. remote `main` is read back and proves the expected candidate is published and
   fetchable.

Implementation and coordinator authority never imply publication authority.
Missing, mismatched, used, cancelled, or superseded attestation fails closed.
Interrupted Git operations remain journaled and must reconcile idempotently
before another mutation.

Temporary branches, worktrees, safety refs, and provenance refs are resources,
not semantic identity. Remove only coordinator-created resources after proving
they are no longer needed and contain no unique work.

## 7. Initiative Closure

After the initiative boundary review is accepted and its final cycle evidence is
published and read back:

1. Dispatch the fresh `pisct-sprawl-reviewer` at the initiative's canonical
   sprawl action. It reviews the complete owning repository read-only, may delegate
   only bounded evidence partitions to fresh `pisct-sprawl-sub-reviewer`
   profiles, and returns one reconciled result through the frozen reviewer
   contract. Opportunities are intake evidence; correctness escalations return to
   a newly planned and reviewed cycle.
2. Use `$pisct:versioning` for the plane-selected SemVer action. Resolve version
   authority and coupled lockfiles or plugin manifests from current repository
   policy. Any non-version change returns to the implementation gate.
3. Run the complete final checks and use the externally attested publication
   transition for the version commit.
4. Generate the final reviewed planning snapshot deterministically and verify
   byte identity.
5. Mark initiative/project completion only through the next plane-selected
   lifecycle action after publication readback and all dependent evidence remain
   current.

## 8. Integration-Root Work

When current committed evidence establishes an integration repository, a source
repository returns a candidate only after its authority `main` publication is
read back and the commit is fetchable. Integration-root work is a separate
owning-repository project/cycle unless already in the coordinator envelope.

The integration coordinator validates each immutable candidate and changes only
artifacts that current policy assigns to the integration repository, such as
adapters, dependency pins, integration tests, or generated outputs. Normal
worker/task-review gates apply to behavior changes. A fresh
`pisct-root-integration-reviewer` reviews the exact integration-root span,
followed by a fresh holistic reviewer for the complete owning cycle. Publication
then follows the same attestation and readback requirements.

Use `handoff-contracts.md` for durable cross-repository payloads. The plane's
prompt and submission paths carry their current lifecycle; agents do not maintain
a second transfer ledger.

## 9. Recovery And Completion

Use `admin_correct` only for a modeled, guard-checked recovery transition and
`admin_purge` only under exact explicit destructive authority. Never edit the
database, event ledger, projections, or generated plans directly.

Return a blocker when a required tool/profile is absent, acquisition would be
required, unsafe exists, repository ownership is wrong, unrelated work cannot be
isolated, a worktree is already reserved, Git evidence is invalid, publication
authority is absent, or a frozen dependency is stale.

Completion requires current evidence for the exact canonical path, reviewed
planning snapshot, accepted Git basis, required checks, role verdicts,
deterministic generation, publication attestation, and remote readback. Chat
history, a generated status line, or a local commit alone is never completion.
