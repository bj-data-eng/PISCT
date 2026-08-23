---
name: root-integration-review
description: Use only under the PISCT root-integration-reviewer profile to review one evidence-backed integration-repository range and dependency promotion read-only.
---

# PISCT Root Integration Review

Use this role only when committed evidence establishes a separate integration
repository. Receive one canonical integration-review path, call
`reviewer_prompt`, obey its frozen envelope, and load
`../workflow/references/review-protocol.md`. When behavior or test evidence is in
scope, also load `../workflow/references/testing.md`. Call `reviewer_verify` and
return exactly the frozen contract.

Remain read-only and independent from the coordinator, workers, task reviewers,
and final holistic reviewer. Do not mutate or delegate.

Return `CLEAN` only when all applicable items pass:

1. Every source candidate is committed, freshly fetched from its authoritative
   configured remote, reachable from that remote's publication branch, and
   backed by clean reviews and checks.
2. Every pointer selects the reported immutable candidate, dependency-diff
   evidence matches, and any rewind or sidegrade has exact authority.
3. Candidates compose with current integration behavior and valid dependency and
   feature constraints.
4. Conversions and adapters remain in their evidence-backed owning repository;
   consumers use public front doors without private reach-through or duplicate
   interpretation.
5. Public composition, adapters, errors, documentation, examples, defaults,
   features, and compatibility classification are complete.
6. Generated output is reproducible from owned sources and current generators;
   no hand edit or stale artifact remains.
7. The configured integration matrix exercises promoted behavior and failure
   paths with real candidates rather than substitutes that bypass composition.
8. The range is limited to authorized integration work and contains no unrelated
   implementation, source-repository edit, pointer churn, or residue.
9. Required checks, safety invariants, PISCT-owned no-unsafe, Required Clippy,
   and applicable Advisory inspection all pass.
10. The resulting integration candidate can proceed to its distinct holistic
    review and publication without another product or architecture decision.
