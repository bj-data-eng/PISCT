---
name: testing
description: Design, implement, and evaluate behavior-revealing tests with independent expectations, focused RED/GREEN evidence, faithful test doubles, and deterministic asynchronous waits. Use when adding or changing behavior or tests, or assessing regression evidence; defect diagnosis belongs to debugging.
---

# Testing Evidence

Use this skill in any language. It defines test quality and evidence; the caller
retains authority over mutations, command scope, reviews, commits, and publication.

Tests assert product contracts, never plan, task, review, or publication state.
Their results may support delivery decisions; test code does not encode completion.
For a defect, use `pisct:debugging` when the cause, owning boundary, violated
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

For a new API, or a new part of an existing one, with no existing callable
boundary that can express its required behavior, implement it in functional form
alongside tests derived from independent requirements. Do not manufacture RED
with stubs, compilation failures, or unrelated failing tests. Disclose the
absence of executable preimplementation RED; these tests establish behavior, not
a prior regression.

Otherwise, within the caller's authorized implementation scope, before changing
production behavior:

1. Create the smallest behavior-revealing test for the contract defined above.
2. Run it and prove RED for the expected missing behavior or confirmed cause,
   rather than setup, timing noise, or a different failure. Where a case the
   brief names passes before the change, report that, find the case that
   fails, and keep both tests.
3. In an authorized commit-based workflow, atomically commit the applicable
   tests and necessary fixtures or test-only support before changing production
   behavior. Use `pisct:git-commits` for validation. Inspect the staged diff:
   the RED checkpoint must compile, execute the intended failing test, and contain
   no production correction or unrelated changes. A planned commit or uncommitted
   test is not this checkpoint; wait for its confirmed creation before code work.
4. Implement the smallest complete behavior or correction.
5. Prove focused GREEN with the same test and command, run the affected regression
   evidence within the caller's command scope, and, in commit-based delivery,
   commit the complete correction.
   Preserve the RED checkpoint in its ancestry; do not squash it into GREEN or
   rewrite existing history to manufacture test-first evidence. When rewriting
   an unlanded branch, as `pisct:pull-requests` allows, keep each fix-round RED and
   its fix as their own pair after the GREEN commit they correct; squash only
   commits that have no RED of their own. Refactor while the focused behavior
   remains green.
6. If a defect's original symptom or focused RED persists, follow the
   failed-correction procedure in `pisct:debugging` with the new evidence.
   Do not widen the correction by guessing.

The caller retains commit authority. If the delivery requires a RED checkpoint
but commit authority or validated tooling is missing, stop before production
changes and report that blocker. Outside commit-based delivery, retain the
test-first sequence without claiming a committed checkpoint or inferring commit
authority from an ordinary implementation request.

For mechanical, documentation, generated-artifact, or other changes where a
behavioral RED is inapplicable, state the reason and use the real deterministic
artifact or characterization checks. Do not create a failing proxy test merely
to produce a RED commit.

## Review Reproducible Checkpoints

For applicable commit-based work, identify the test-only RED commit and GREEN
descendant inside the supplied implementation range. Inspect their ancestry,
diff, test expectations, coverage, and supplied execution evidence, including
the exact commands, source states, configuration, and failure reasons.

Reviewer replay is conditional. Run narrow, already-authorized checks when
evidence is missing, stale, or contradictory, behavior is environment-sensitive,
or investigation identifies a concrete uncovered case. State the question the
check will resolve and select the relevant state: replay RED when its claimed
failure or the test's ability to detect the original defect is in doubt; replay
GREEN when the corrected behavior needs verification. Honor an explicit
requirement for independent execution. Sufficient matching evidence may be reused
without replay; source inspection alone does not establish that a command ran.

When replaying historical checkpoints, use their exact Git states in
invocation-owned temporary checkouts. This permits temporary extraction and build
artifacts, not changes to the active worktree, its Git administration, or reviewed
history. Use existing offline tooling and close/remove only owned temporary
resources.

For Cargo archive comparisons, use a separate target directory for each revision.
Preserved archive timestamps can let a shared target reuse stale artifacts. If
reuse contaminates an attempt, discard its results and rerun the affected checks
with fresh targets before claiming evidence.

Require evidence of the expected behavioral failure at RED and the same test
passing at GREEN. Do not require committed command logs or a coordination service
to store diagnostics. If historical work combines tests and implementation,
preserve it: an explicitly authorized isolated backtest may supply regression
evidence but must not be described as a historical RED commit. Unavailable proof
is an evidence limitation; a finding requires a demonstrated violated criterion.

## Test-Double Discipline

- Never add a production-visible API solely for tests; use observable behavior or
  a private harness inside the owning module.
- Before replacing a dependency, enumerate the side effects and semantics relevant
  to the behavior: normalized commands, validation, mutation, ordering, lifecycle,
  state transitions, events, errors, cancellation, capabilities, and cleanup.
  Use the narrowest typed fake or recorder preserving those production semantics;
  a double that bypasses the behavior is not evidence. Name any deliberate
  difference in the test contract.
- Assert an interaction only when it is the owned observable contract; otherwise
  assert the resulting state, event, error, or externally visible effect.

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

Use `pisct:process` for test, build, and other noninteractive local commands;
it owns the wrapper, session, and bounded cleanup procedure. Missing or incompatible
wrapper tooling blocks execution; never bypass it. Use already-present tooling
offline. Missing software grants no acquisition authority; an approved plan or
earlier explicit permission is sufficient for its scoped setup without asking
again. Complete that setup before testing; do not acquire unapproved replacements
or dependencies to clear a gate. Report command and cleanup outcomes separately:
cleanup failure blocks handoff, not a test assertion.

## Report Test Evidence

Confirm the intended test actually executed under the repository's real target,
features, dependencies, toolchain, and parallel configuration. Changes to tests
also require verification of those targets: library-only Clippy
does not cover test targets; select the affected targets and feature combinations,
not an automatic repository-wide suite. A behavior-preserving
rename, reformat, or internal reorganization must not invalidate the test unless
that structure is the declared contract.

If the intended test did not execute or RED cannot be demonstrated, do not
report regression evidence. Classify the supported result as verified new API
behavior, including a new part of an existing API, without preimplementation
RED, characterization for observed existing behavior, structural-contract for a
declared artifact check, or unsupported when the intended test did not run or
the evidence does not establish the claim.

Report the claim and authority, focused RED and GREEN commands and outcomes,
their exact commits when applicable, affected command matrix, any exact-artifact
exception, and remaining coverage gap.
A passing broad suite without focused evidence does not complete the claimed
regression proof.
