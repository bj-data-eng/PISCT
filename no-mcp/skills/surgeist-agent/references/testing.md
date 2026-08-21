# Surgeist Test Evidence

Use this reference whenever implementation adds or changes behavior or tests.
Tests assert product contracts, never plan, task, review, or publication state.
Workflow may use their results as evidence; test code does not encode completion.
For a defect, enter corrective implementation only after `debugging.md` confirms
the cause, owning boundary, violated invariant, and required regression behavior.

## 1. Define The Test Contract

Before writing a test:

1. state one triggering condition and one observable outcome;
2. name the independent authority for the expected result: a requirement, public
   contract, invariant, protocol, or independently derived value; never derive the
   oracle from the implementation under test;
3. exercise the smallest real owning boundary; in Rust, keep crate-private unit
   tests in the owning module and make integration tests use only the public API
   available to an external crate;
4. name the test for its condition and outcome, not a function or plan step.

## 2. Reject Proxy Evidence

Reject a behavioral test whose only evidence is:

- source text, tokens, AST shape, symbols, call sites, or the existence, count, or
  placement of code, files, registrations, scenarios, or tests;
- a plan, checkbox, task state, completion marker, review verdict, report, or other
  coordination record;
- private layout, an incidental call sequence, a tautology, an unconstrained panic,
  or an expected value copied from the implementation's current output.

Apply a real stimulus and assert the resulting value, error, state, event,
persisted record, protocol response, or externally visible effect.

Inspect structure only when the exact artifact is a declared product contract,
such as a generated artifact, manifest, or schema. Name that authority and prefer
exercising the artifact with its consumer over substring matching. Structural
evidence never substitutes for required behavioral evidence.

## 3. Test-First Implementation Loop

Before changing production behavior:

1. create the smallest behavior-revealing regression or behavior test through the
   owning public or crate API;
2. run it and prove RED for the expected missing behavior or confirmed cause rather
   than setup, timing noise, or a different failure;
3. implement the smallest complete behavior or correction;
4. prove focused GREEN, run affected regression evidence, then refactor while the
   focused behavior remains green;
5. for a defect whose original symptom or focused RED persists, remove unsupported
   corrective changes from the candidate range and return to the failed-correction
   gate in `debugging.md` with the new evidence.

## 4. Test-Double Discipline

- Exercise real implementation through its public or crate API. Never add a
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

## 5. Determinism And Timing Evidence

Under normal parallel execution, isolate files, ports, environment variables,
clocks, randomness, processes, and shared state.

For asynchronous work, subscribe to the owned completion signal before triggering
it. Otherwise await fresh state, using bounded polling only when no signal exists.
Do not treat elapsed time as evidence that asynchronous work completed.

Every wait has a deadline derived from the test environment and reports the last
observed state, relevant events, and elapsed time on timeout. Do not cache the
predicate before polling. An arbitrary sleep is allowed only when elapsed timing is
the behavior under test; place it after the triggering condition and document the
interval, tolerance, and reason.

## 6. Test Completion Evidence

If the intended test did not execute or RED cannot be demonstrated, do not report
regression evidence. Classify it as characterization, structural-contract, or
unsupported evidence.

Confirm the intended test ran under the repository's real target, features,
dependencies, toolchain, and parallel configuration. A behavior-preserving rename,
reformat, or internal reorganization must not invalidate it unless that structure
is the declared contract.

Report the claim and authority, focused RED and GREEN commands and outcomes,
affected command matrix, exact-artifact exception, and remaining coverage gap. A
passing broad suite without focused evidence is not completion.
