---
name: testing
description: Design, implement, and evaluate behavior-revealing tests with independent expectations, focused RED/GREEN evidence, faithful test doubles, and deterministic asynchronous waits. Use when adding or changing behavior or tests, or assessing regression evidence; defect diagnosis belongs to debugging.
---

# Testing Evidence

Use this skill directly for technical testing work in any language. No PISCT
assignment or coordination context is required. The caller owns mutation
authority, command scope, lifecycle gates, reviews, commits, and publication.
This skill defines test quality and evidence; it does not authorize those actions.

Tests assert product contracts, never plan, task, review, or publication state.
Their results may support delivery decisions; test code does not encode completion.
For a defect, use `../workflow/references/debugging.md` when the cause, owning boundary, violated
invariant, or required regression behavior still needs confirmation. Once that
evidence exists, continue here without reloading unchanged guidance or repeating
diagnosis merely to cross a skill boundary.

## Define The Test Contract

Before writing a test:

1. State one triggering condition and one observable outcome.
2. Name the independent authority for the expected result: a requirement, public
   contract, invariant, protocol, or independently derived value. Never derive the
   oracle from the implementation under test.
3. Exercise the smallest real owning boundary. Keep private unit tests inside the
   owning module or its language-equivalent private harness. Integration tests
   use only the public interface available to an external caller.
4. Name the test for its condition and outcome, not a function or plan step.

## Reject Proxy Evidence

Reject a behavioral test whose only evidence is:

- source text, tokens, AST shape, symbols, call sites, or the existence, count, or
  placement of code, files, registrations, scenarios, or tests;
- a plan, checkbox, task state, completion marker, review verdict, report, or other
  coordination record;
- private layout, an incidental call sequence, a tautology, an unconstrained panic
  or exception, or an expected value copied from the implementation's current output.

Apply a real stimulus through the owning interface and assert the resulting
value, error, state, event, persisted record, protocol response, or externally
visible effect.

Inspect structure only when the exact artifact is a declared product contract,
such as a generated artifact, manifest, or schema. Name that authority and prefer
exercising the artifact with its consumer over substring matching. Structural
evidence never substitutes for required behavioral evidence.

## Test-First Implementation Loop

Within the caller's authorized implementation scope, before changing production
behavior:

1. Create the smallest behavior-revealing regression or behavior test through the
   real owning public or private module interface.
2. Run it and prove RED for the expected missing behavior or confirmed cause,
   rather than setup, timing noise, or a different failure.
3. Implement the smallest complete behavior or correction.
4. Prove focused GREEN, run the affected regression evidence within the caller's
   command scope, then refactor while the focused behavior remains green.
5. If a defect's original symptom or focused RED persists, remove your unsupported
   corrective changes from the candidate range within existing authority and
   return to the failed-correction gate in `../workflow/references/debugging.md` with the new evidence.
   Preserve unrelated changes and do not widen the correction by guessing.

## Test-Double Discipline

- Exercise the real implementation through its owning interface. Never add a
  production-visible API solely for tests; use observable behavior or a private
  harness inside the owning module.
- Before replacing a dependency, enumerate the side effects and semantics relevant
  to the behavior: validation, mutation, ordering, lifecycle, events, errors,
  cancellation, capabilities, and cleanup. Use the narrowest typed fake or recorder
  that preserves them; a double that bypasses the behavior is not evidence.
- Assert an interaction only when it is the owned observable contract; otherwise
  assert the resulting state, event, error, or externally visible effect.
- Keep fake and production paths aligned on normalized commands, validation, state
  transitions, events, failures, and capabilities. A deliberate difference must be
  named in the test contract.

## Determinism And Timing Evidence

Under normal parallel execution, isolate files, ports, environment variables,
clocks, randomness, processes, and shared state.

For asynchronous work, subscribe to the owned completion signal before triggering
it. Otherwise await fresh state, using bounded polling only when no signal exists.
Do not treat elapsed time as evidence that asynchronous work completed.

Every wait has a deadline derived from the test environment and reports the last
observed state, relevant events, and elapsed time on timeout. Evaluate the predicate
afresh on every poll. An arbitrary sleep is allowed only when elapsed timing is
the behavior under test; place it after the triggering condition and document the
interval, tolerance, and reason.

## Execute Authorized Commands

Use the existing `$pisct:process` skill for test, build, and other noninteractive
local commands. Resolve its installed native wrapper, retain the exact owned
session, await its final result, and follow its bounded cleanup procedure. A missing
or incompatible wrapper is a packaging blocker, not permission to bypass it.
Use already-present tooling and offline execution; do not download, install,
compile replacement tooling, or otherwise acquire missing dependencies.

Keep command results separate from process ownership and cleanup results. Cleanup
must target only the exact owned command or process group; unknown interfering
processes are blockers, never global cleanup targets. A cleanup failure blocks
handoff, not a test assertion. The caller still selects verification gates and
required command scope.

## Report Test Evidence

Confirm the intended test actually executed under the repository's real target,
features, dependencies, toolchain, and parallel configuration. A behavior-preserving
rename, reformat, or internal reorganization must not invalidate the test unless
that structure is the declared contract.

If the intended test did not execute or RED cannot be demonstrated, do not report
regression evidence. Classify the supported result as characterization for observed
existing behavior, structural-contract for a declared artifact check, or unsupported
when the intended test did not run or the evidence does not establish the claim.

Report the claim and authority, focused RED and GREEN commands and outcomes,
affected command matrix, any exact-artifact exception, and remaining coverage gap.
A passing broad suite without focused evidence does not complete the claimed
regression proof. Report command execution or cleanup blockers separately so the
caller can apply its own lifecycle and handoff rules.
