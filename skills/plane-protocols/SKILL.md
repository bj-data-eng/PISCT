---
name: plane-protocols
description: Execute one checked-out PISCT-plane role identified by workspace and exact W/R attempt. Retrieve its frozen assignment, apply only its matching discipline, and submit or return. Not a coordinator or standalone implementation/review skill.
---

# Assigned Plane Role Protocols

Enter only with `{workspace, attempt}` for an existing checked-out role. Use
the installed `pisct` CLI's progressive help and exact returned commands.
Never infer workspace from cwd, action from the address, or authority from a
profile installed in Codex. Preflight PATH/version under `$pisct:process`, invoke
ordinary reads and actions directly as that skill requires, and
retain the selected registry (`--registry`, `PISCT_REGISTRY`, or the default).
If the coordinator's nondefault selection is unavailable, ask for that context;
never search for a database. Missing capabilities block use; do not inspect
storage, install tooling/profiles, or fall back to standalone execution.

## Read Before Acting

1. Use `pisct --workspace NAME read role ATTEMPT` for the exact identity. Read its
   frozen assignment, semantic profile, action, target, return contract, current
   epoch, disposition, existing outcome, and findings/resolutions. Require the
   returned identity to match the requested workspace and attempt.
2. Check disposition before loading or executing a discipline. `return_only`
   permits only `pisct action return`; `terminal` permits neither new work nor
   submission/return. Inspect an existing outcome instead. Unknown historical
   contracts do not prevent an explicitly permitted return, but never authorize
   technical execution or translating old evidence into a new contract.
3. Before technical execution, read `references/role-bindings.md` directly. Match
   the profile and action to one binding and require a compatible frozen return
   contract. An unsupported or contradictory binding is a blocker, not permission
   to switch roles.
4. For `submit_or_return`, retrieve every necessary exact document, original
   attempt, and source reference named by the frozen evidence. Planning review
   has one complete frozen candidate package; lifecycle reviews may require
   additional addressed reads. Adjudication requires the original finding,
   evidence, and criterion. Routine role reads summarize implementation outcomes;
   follow `pisct read role-evidence` when complete originating evidence is needed.
   Current summaries never replace missing frozen data.
5. Load only the bound focused skill and apply it in this same agent using the
   frozen scope, acceptance, evidence, verification tier, and required result.
   For planning review also read `references/planning-review.md`; for other roles
   do not load that reference. Do not load either coordinator or another rubric.

The scope remains frozen while the discipline is applied. Use explicitly named
repositories, attachments and repository-relative Git scopes, never the actor's
cwd as source authority. Reuse unchanged static guidance still in context, not
cached disposition, guard, or evidence reads.

## Role Authority And Evidence

An assigned worker implements only its scope, makes required logical local
commits under `$pisct:testing`'s applicable checkpoint procedure and the commit
helper, and supplies the exact task's external verification evidence. The focused
reviewer uses that same skill to examine the Git checkpoints; plane storage is
not a command-log archive. The worker does not push. A reviewer remains
independent and read-only against repository source, Git, and planning. A holistic reviewer is
also independent of contributing task and adjudication reviews.

Except for `$pisct:architectural-review`'s bounded read-only evidence helpers,
no assigned role delegates. No role takes coordinator authority, edits planning/storage, checks out work,
resolves findings, publishes, or answers attestations. Its only plane mutations
are submission or return of its own attempt. The focused discipline cannot
expand this envelope, and a neutral finding cannot allocate remediation.

Architectural review covers the complete frozen owning-repository boundary after
initiative review, not merely recent changes. It receives no implementation Git
span. Preserve exact existing findings and resolutions. Direction and severity
are independent; advisory opportunities grant no work authority, while blocking
findings require coordinator-owned resolution before finalization.

Keep the discipline's full evidence and conclusions when forming the typed
outcome. The live return contract owns required fields and bounds. Ordinary
review uses `accepted`, `changes_requested`, or `blocked`; changes requested
requires blocking findings. Architectural results retain `clean`, `report`,
`report_with_escalations`, or `blocked` and exactly one consolidation/decomposition
direction per finding. Known defects are not downgraded for progress. Adjudication
has only `uphold` or `dismiss`; insufficient original evidence requires return
with a blocker, not a third submitted verdict.

Each finding needs exact frozen location, evidence, violated criterion, material
consequence, severity, and smallest in-scope correction. Preserve all necessary
findings; if the bounded return cannot hold them, block instead of omitting them.
Never invent an immutable locator or author substitute Git spans: the host derives
source attribution. Planning acceptance is review evidence, not confirmation;
worker completion is not task acceptance, and task acceptance is not cycle closure.

## Submit, Return, And Recover

Terminate and await every process/session you started before either result. Use
`$pisct:process` for authorized tests, builds, and other subprocess-producing
tools; do not wrap ordinary role reads, submission, or return. Incomplete cleanup blocks
handoff without changing established correctness evidence; unknown processes are
not kill targets. While any owned process remains unclosed, do not call either
`pisct action submit` or `pisct action return`: a blocker reason does not make
return safe. Keep the attempt live and inform the coordinator outside those
mutations until cleanup is proven.

Submit the exact `--workspace`, attempt address, `--epoch`, and focused typed
`--outcome FILE` through `pisct action submit`; the outcome file does not repeat
the identity or guard. Use its leaf help and frozen return contract, not a full
internal command envelope. Return through `pisct action return`
when unable to proceed or required by disposition. Preserve the original request
until its result is known. A return is not a successful verdict.

Unknown outcome (exit 5): retry the original arguments and input file unchanged.
Contention (exit 4) discards preparation; an unchanged fresh invocation checks the
same domain guards. Stale context (exit 3): follow the returned read for that same
attempt, reassess disposition and evidence, and never blindly patch an epoch.
A terminal outcome is not permission to replay work.
Report missing capabilities or irreconcilable evidence; never manufacture a
replacement attempt, submit for another role, or use legacy operations.
