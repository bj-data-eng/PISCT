# PISCT Landing And Publication Gate

Load this reference when preparing, executing, reconciling, or proving an
authorized cycle or project publication, and for the ensuing cycle cleanup.
These are external coordinator actions; the host only records attestations and
observes the declared source basis.

## Publication

Before publishing, establish all of the following:

1. The accepted source span is valid from its frozen basis and contains only
   authorized changes, with required task and containing reviews current.
2. The user's authority covers the exact repository, remote, branch, and
   publication operation. A ready action or yes/no prompt grants no authority
   to push, merge, tag, or publish elsewhere.
3. Applicable checks pass on the exact landing candidate, or existing evidence
   remains valid for that candidate, selected planning, check definition, and
   toolchain/environment. Source or conflict changes receive every invalidated
   check and review before publication.
4. Reconcile the repository's authority branch from current policy, ordinarily
   `main`, without dropping, squashing, reordering, or rewriting reviewed work.
   Use explicit, authorized Git operations through `$pisct:process`; the plane
   neither selects a Git command nor creates a branch or worktree.
5. Validate every coordinator-authored commit through `$pisct:git-commits`
   before creation and after actual Git readback. Preserve logical commits,
   hooks, signing requirements, and published history.
6. Push without rewriting remote history, then read the configured remote back
   and prove the exact candidate is published and fetchable. A local object or
   successful push exit alone is insufficient.

Retain the exact commands, target, reviewed candidate, resulting local state,
and remote readback. Only then answer the returned `cycle_publication` or
`project_publication` prompt using `action.answer_attestation` with `yes`.
A `no` answer leaves it pending. The receipt records attested completion;
passive Git observation does not independently verify the remote.

These publication prompts require unchanged source under their declared
observation contract. Any necessary landing change must be reconciled through
the current planning/repository and review paths before an unchanged-source
attestation can succeed. Never patch a guard or treat a newly observed epoch as
permission to attest stale review evidence.

After an interrupted command or uncertain acknowledgement, inspect the exact
local and remote state before another external mutation. Follow returned plane
recovery independently: `retry_original_unchanged` repeats only that original
plane request. It does not instruct the coordinator to repeat a push, merge, or
other external effect. Report an unresolved outcome rather than claiming a
journaled or automatically recoverable Git executor exists.

## Cycle Cleanup

After successful cycle publication and remote readback, account for all
coordinator- and role-owned processes. Await each owned `$pisct:process`
wrapper and its cleanup. Resolve the affected Rust authority root from current
repository evidence, run applicable `cargo clean` there through the process
skill, and retain the result. For non-Rust repositories, use an equivalent
artifact-cleanup command only when repository policy defines one; otherwise
record process closure and that Cargo cleanup is inapplicable.

Only the completed cleanup proposition permits `yes` for `cycle_cleanup`.
A cleanup failure preserves publication evidence but blocks the next transition;
retry the exact authorized cleanup or report its blocker without rewriting
published history. Cleanup is not correctness evidence.

Temporary branches, worktrees, and safety refs remain externally owned
resources, not semantic identity. Remove only coordinator-created resources
whose identity, ownership, lack of unique work, and lack of further need are
established. Unknown process or resource ownership is a blocker; never kill or
delete by resemblance. Report any material removal and its recoverability.
