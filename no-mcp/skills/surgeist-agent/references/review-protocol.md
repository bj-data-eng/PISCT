# Review Protocol

## Contents

1. Universal review protocol
2. Verdict and finding format
3. Finding resolution and adjudication

## Universal Review Protocol

Every review is read-only and rubric-driven.

Dispatch independent review only for canonical planning artifacts governed by
`planning-gate.md` and implementation/coding ranges governed by
`implementation-gate.md` or `root-integration-gate.md`. Pure guidance,
requirements, workflow, reference, handoff, status-only, README, or `AGENTS.md`
changes use the deterministic checks in `design-and-writing.md` and never enter
this review protocol merely because they are authoritative.

- Give reviewers the scope envelope, repository path, exact scope, exact reviewed planning sources or brief, base/head SHAs when applicable, relevant commands, stop condition, and the applicable rubric.
- Verify that every changed or proposed artifact belongs to the immutable coordinator envelope. A useful enforcement mechanism, mirror, script, policy edit, or cleanup is still out of scope when the user-defined/discussed goal did not authorize that artifact class.
- Spawn every review assignment under a new unique zero-history task identity
  using the v1 or v2 branch in `SKILL.md`. A completed reviewer receives no
  follow-up and performs no later review; re-review and adjudication each use
  another new identity.
- Give reviewers only task-local artifacts. They inspect source, diffs, commits, tests, and generated output rather than trusting worker summaries or prior verdicts.
- A specification reviewer is separate from the specification author/coordinator.
- An implementation-sequence reviewer is separate from the sequence author/coordinator and receives the exact reviewed specification revision.
- A cycle-plan reviewer is separate from the cycle-plan author/coordinator and receives the exact reviewed specification sections and required sequence entry.
- A task reviewer is a separate agent from its implementation worker and coordinator.
- A root-integration reviewer is a new identity separate from the coordinator, every task reviewer, implementation workers, and holistic reviewer, and receives the complete root range and root rubric.
- A holistic reviewer is a clean-context agent that did not coordinate, implement, task-review, adjudicate, or perform root-integration review in that cycle. A planning-only reviewer remains eligible under a new identity when given only the current cycle plan, its exact specification/sequence sources, exact range, command evidence, and canonical verdict artifacts—not narrative worker/reviewer summaries.
- Reviewers inspect the exact range first, then affected direct callers/providers/public surfaces. They expand farther only from concrete evidence of a violated rubric item and name that trigger. Unrelated pre-existing defects never become findings against the cycle.
- Any material inability to inspect required scope produces `NOT CLEAN`.
- Any external software acquisition without explicit user permission is a Critical workflow finding. Evidence produced by that software is invalid until the exact agent-created installation is safely removed and the gate is rerun with authorized or already-present tooling.
- Every actionable Critical, Important, or Minor finding blocks. Severity prioritizes remediation; it never grants permission to defer.
- The default report ends after findings. When a non-blocking fact materially changes the next coordinator action, append an `OBSERVATIONS` section with at most three one-line entries; observations never change the verdict.

An issue is **actionable** when evidence shows the reviewed scope introduced, retains, or fails to satisfy a concrete requirement, correctness property, boundary, test obligation, or quality invariant and a reasonable in-scope remediation exists.

An **observation** is optional future work, a preference with no violated contract, or an unrelated pre-existing condition. Do not disguise a required fix as an observation or inflate a preference into a finding.

Admit a finding only when it has a tight location, concrete evidence, a violated contract, material impact, and the smallest in-scope remediation. Consolidate findings with one cause. Never cap valid actionable findings. Stop review discovery when every rubric item has an evidence-backed decision; another pass requires new evidence, an invalidated gate, or an unresolved finding.

## Verdict And Finding Format

Return exactly one verdict token at the top:

```text
VERDICT: CLEAN
```

or:

```text
VERDICT: NOT CLEAN
```

Then report:

```text
SCOPE: <specification, sequence, cycle plan, task, or exact commit range>
EVIDENCE CHECKED: <diff/source/tests/commands/artifacts>

FINDINGS:
- None.
```

Only when the observable predicate above is true, append:

```text
OBSERVATIONS:
- <one-line fact affecting the next coordinator action>
```

Each finding must use:

```text
[Critical|Important|Minor] <short title>
Location: <file and tight line or item>
Evidence: <specific observed fact and reproduction where relevant>
Impact: <violated requirement or concrete failure mode>
Required remediation: <smallest appropriate outcome, not speculative code>
```

Severity meanings:

- **Critical:** likely corruption, security/safety violation, unusable core behavior, forbidden unsafe, or fundamental boundary break.
- **Important:** material correctness gap, incomplete requirement, API/model flaw, integration break, or missing proof for significant behavior.
- **Minor:** localized but real quality, maintainability, documentation, diagnostic, or test defect within scope.

A `CLEAN` verdict and an actionable finding cannot coexist. Parsers and coordinators fail closed: any nonempty actionable `FINDINGS` entry or actionable review prose makes the effective verdict `NOT CLEAN` regardless of the top token. Redispatch a malformed mixed verdict after preserving its findings.

For an explicitly user-authorized red-pointer cycle, reviewers still return `NOT CLEAN` for the named failing root integration evidence. The coordinator may map only that exact finding to `COMPLETE_WITH_INTENTIONAL_RED_PIN` after all non-waivable gates pass; the review itself never becomes `CLEAN`.

## Finding Resolution And Adjudication

1. Preserve each finding verbatim and keep its gate open.
2. A newly spawned worker in the owning repository makes the smallest complete correction, adds or updates evidence, and commits it.
3. A newly spawned reviewer re-reviews the entire affected ordered task range, not only the newest span.
4. If a coordinator believes a finding is false, irrelevant, or pre-existing, send the evidence and original finding to a newly spawned read-only `surgeist-adjudicator` using the same rubric. The coordinator may not silently waive it.
5. A confirmed finding is fixed. A disproven or out-of-scope finding becomes a documented observation. A genuine requirement conflict becomes a blocker for the user.
6. Any fix after holistic review requires another holistic review of the updated exact cycle range.
7. Any rebase, merge-resolution edit, generator delta, formatter change, or check-driven source change invalidates the affected prior evidence and triggers the required re-review.
