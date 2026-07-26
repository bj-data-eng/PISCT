# P02/I01/S01/C01/T05 Git Intelligence

## 01. Objective

Replace authored SHA bookkeeping with trusted repository inspection and
automatic Git evidence.

## 02. Work

- Add a private minimally featured `gix` adapter.
- Canonicalize and trust-check registered repositories and worktrees.
- Reserve one canonical worktree per active assignment; allow concurrent
  same-repository work only through distinct registered Git worktrees.
- Capture assignment branch, base commit, base tree, and pre-existing status.
- Derive submission HEAD, ancestry, ordered commits, trees, and changed paths.
- Reject non-commit, non-descendant, changed-worktree, dirty-result,
  out-of-scope, and duplicate-ownership cases.
- Build direct task and recursive hierarchy review spans.
- Apply T03 generated-tree candidates as bounded journaled mutations through
  restart reconciliation.
- Require and consume one exact single-use publication attestation binding the
  project, kind, target, snapshot, expected `HEAD`, and prepared operation.
- Use canonical Git only for hook-sensitive commit, signing, push, and explicit
  integrity operations.

## 03. Acceptance

1. Coordinators do not submit commit SHAs for ordinary assignment results.
2. Every attributed object exists and is a commit in the registered repository.
3. Derived spans preserve Git ancestry and deterministic order.
4. Pre-existing unrelated work is preserved and cannot enter an assignment
   result.
5. Review scopes contain exactly their direct or recursive attributed commits.
6. Interrupted operations reconcile without duplicate commits or lost
   attribution.
7. Backend types remain private and blocking work stays off async threads.
8. A second checkout in one worktree is rejected atomically while distinct
   worktrees in the same repository remain concurrent.
9. Generated-plan application is journaled and crash-recoverable.
10. Publication fails closed for absent, stale, mismatched, cancelled, or
    already-consumed attestations.

## 04. Evidence

Use real temporary repositories for SHA-1 object decoding, ancestry, branches,
dirty files, merge topology, scope violations, concurrent ref movement, and
operation restart cases.
