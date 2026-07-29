# P04/I01/S02/C03/T02 Mutation And Interruption Catalog

## 01. Outcome

Route every store-owned write transaction through a finite typed procedure
inventory and prove every private interruption point resolves to rollback or one
complete replayable commit.

## 02. Dependency

Accepted `P04/I01/S02/C03/T01`, including its immediate task review.

## 03. RED Evidence

Add source-contract and catalog meta-tests that fail for direct unclassified
write-transaction creation, an unlisted normalized command, lifecycle/planning/
Git variant, missing interruption point, absent focused test, missing
rollback/commit predicate, or missing replay-equivalence assertion.

## 04. Work

Own private transaction construction and normalized procedure classification in
`store.rs`, `git_store.rs`, `git_journal.rs`, `git_operation.rs`,
`git_publication.rs`, and directly related domain/command modules, plus focused
`#[cfg(test)]` failpoints and catalog tests.

Define finite `MutationProcedure` and `InterruptionPoint` models, one private
write-transaction wrapper, exhaustive test-only catalogs for coordination and
Git commands, and focused failure injection. Multi-transaction service
orchestration remains public recovery work for T03, not falsely atomic.

## 05. Acceptance

1. Every store-owned write transaction names one finite procedure.
2. Every normalized state-writing command and Git operation maps exhaustively to
   a procedure.
3. Every procedure exposes all owned transaction boundaries as private
   interruption points.
4. Every catalog row names a focused test, rollback-or-complete-commit
   predicate, and replay-equivalence assertion.
5. An unclassified variant fails compilation or deterministic meta-test.
6. Failpoint activation and catalog inspection are absent from public crate,
   MCP, dashboard, configuration, and production environment surfaces.
7. Existing success and rejection semantics remain unchanged.

## 06. Evidence

Run source-contract, exhaustive catalog, focused interruption, rollback,
committed replay, Git journal/publication, and full Rust tests, then formatting,
Required Clippy, Git integrity, and no-unsafe scan.

## 07. Commit

Commit only typed transaction classification, private test failpoints/catalogs,
focused evidence, and necessary mechanical call-site routing.
