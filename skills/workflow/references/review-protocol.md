# PISCT Review Protocol

Use this protocol for every correctness, planning, integration, adjudication,
and instruction review. The role skill owns only its rubric and scope boundary.

## Scope And Evidence

- Receive one canonical P/I/S/C/T action path; a revision, finding, or source
  location never replaces it. Call `reviewer_prompt` and obey its frozen role,
  scope, revisions, Git basis, derived span, checks, stop condition, and return
  contract. Missing, stale, contradictory, or uninspectable material evidence is
  not clean.
- Remain read-only and independent. Do not edit, coordinate, implement, publish,
  mutate Git or the plane, or delegate. Use a fresh identity that did not author,
  coordinate, implement, or previously review the assignment.
- Verify every artifact belongs to the immutable coordinator envelope. A useful
  script, policy, mirror, cleanup, or enforcement mechanism remains out of scope
  when the envelope did not authorize that artifact class.
- Inspect the exact supplied snapshot or Git range first, then affected direct
  callers, providers, and public surfaces. Expand only from concrete evidence of
  a violated rubric item and name the trigger. Unrelated pre-existing defects are
  not findings against the reviewed scope.
- Resolve implementation evidence in Git. Require the frozen span's ancestry,
  parents, changed paths, trees, and scope to match. Projection order and worker
  summaries never replace Git evidence.
- External software acquisition without exact user permission is P0. Evidence
  produced by it is invalid until the agent-created acquisition is removed and
  the gate is rerun with authorized or already-present tooling.

Stop when every applicable rubric item has an evidence-backed decision. Another
pass requires new evidence, an invalidated gate, or an unresolved finding.

## Findings And Result

The frozen prompt owns the exact return contract. Apply these severity meanings:

- **P0:** likely corruption, security or safety violation, unusable core
  behavior, forbidden unsafe, or fundamental ownership-boundary break.
- **P1:** material correctness gap, incomplete requirement, API or model flaw,
  integration break, or missing proof for significant behavior.
- **P2:** localized but real quality, maintainability, documentation, diagnostic,
  or test defect within scope.
- **P3:** narrow actionable inconsistency with low immediate impact that still
  violates an explicit in-scope contract.

Every actionable finding blocks, regardless of severity. Admit one only with a
tight location, concrete evidence, violated contract, material consequence, and
smallest in-scope remediation. Consolidate findings with one cause and never cap
valid findings.

An observation is optional future work, a preference without a violated
contract, or an unrelated pre-existing condition. Omit observations by default;
retain at most three one-line observations only when they materially change the
next coordinator action.

For an explicitly authorized red-pointer cycle, the reviewer still returns
`NOT CLEAN` for the named failing integration evidence. Only the coordinator may
map that exact finding to its special completion state after every non-waivable
gate passes.

Call `reviewer_verify` with the exact path, generation, and context digest, then
terminate and wait for every process and session it starts. Never sweep
processes or kill by command resemblance; unknown ownership is a blocker. Then
return exactly the frozen contract. Actionable prose outside its finding
structure, a mixed result, or missing material input fails closed.
