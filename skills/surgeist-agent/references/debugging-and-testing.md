# Surgeist Debugging And Test Evidence

Use this reference for every reported defect, failing check, intermittent test,
unexpected integration result, or corrective implementation that did not remove
the reproduced symptom. A diagnosis-only assignment remains read-only throughout.
A bug-fix envelope may authorize bounded diagnostic mutation only through the
coordinator transition defined below.

## 1. Root-Cause Gate

Complete these steps before planning or implementing a correction:

1. **Reproduce:** record the smallest exact command, input, environment, and
   observed failure. For an intermittent failure, record a bounded run count and
   the pass/fail sequence; do not call one passing rerun a resolution.
2. **Read complete evidence:** inspect the full diagnostic, error chain, backtrace,
   logs, exit status, and immediately preceding events. Do not reason from the
   final line alone.
3. **Check relevant change and environment:** inspect recent changes to the failing
   path, configuration, feature selection, dependency versions, and platform facts
   that can alter the symptom. Do not broaden into unrelated history.
4. **Trace provenance backward:** follow the first incorrect value, event, state,
   ordering, or decision from the failure toward its producer. At each component
   boundary, record expected input, actual input, output, and owning layer.
5. **Instrument boundaries when evidence is missing:** use existing non-mutating
   observability or a read-only probe at the boundary where correctness becomes
   unknown. In a diagnosis-only assignment, do not edit source, tests,
   configuration, generated artifacts, or repository state. If mutation is
   necessary, return a `scope-authority` blocker naming the exact proposed
   mutation. When the existing coordinator envelope already authorizes a bug fix
   and that mutation class, only the coordinator may issue a newly spawned
   `surgeist-worker` a bounded diagnostic-instrumentation assignment in the
   owning repository. That worker adds only reversible local diagnostics and
   removes all residue before implementation review.
6. **Compare a working path:** identify the nearest working case with the same
   contract and list the smallest relevant differences. Treat each unexplained
   difference as evidence to test, not a fix to copy.
7. **State one falsifiable hypothesis:** use the form “Cause X produces symptom Y
   because evidence Z; if true, probe P will observe Q.”
8. **Test one variable:** run the smallest reversible experiment that can disprove
   the hypothesis. A diagnosis-only experiment must be non-mutating; any
   diagnostic mutation follows step 5. Do not combine a probe with cleanup,
   refactoring, or a proposed correction.
9. **Decide:** discard a disproven hypothesis completely and form a new one from
   the new evidence. A confirmed cause names the owning boundary, violated
   invariant, and the behavior a regression test must expose.

If the failure cannot be reproduced, retain the exact available artifact and use
existing non-mutating observability at the narrowest owning boundary. If new
instrumentation is necessary, follow step 5; do not silently widen a diagnosis or
ship a speculative correction merely because it is plausible.

## 2. Corrective-Implementation Loop

Only a confirmed cause enters implementation:

1. create the smallest behavior-revealing regression test through the owning
   front door;
2. run it and prove RED for the confirmed cause rather than setup, timing noise, or
   a different failure;
3. implement the smallest complete correction;
4. prove focused GREEN, run affected regression evidence, then refactor while the
   focused behavior remains green;
5. if the original symptom or RED persists, remove unsupported corrective changes
   from the candidate range and return to the root-cause gate with the new evidence.

A **failed correction** is one committed or reviewable code change intended to
remove the same reproduced symptom that does not do so or creates a materially
equivalent failure. Diagnostic probes do not count. After three consecutive failed
corrections, invalidate the premise that the defect and boundary are understood:
recheck ownership, the public contract, model phases, state transitions, and the
applicable specification. This is an architecture/specification review, not an
automatic user question. Ask the user only if that review exposes materially
different product outcomes requiring undelegated authority.

## 3. Test-Double Discipline

- Exercise real implementation and public or crate front-door behavior by default.
- Never add a public, feature-gated, or otherwise production-visible API solely to
  let a test inspect internals. Move the assertion to observable behavior or use a
  private test harness inside the owning module.
- Before replacing a dependency, enumerate the side effects and semantics relevant
  to the behavior: validation, mutation, ordering, lifecycle, events, errors,
  cancellation, capability checks, and cleanup.
- Use the narrowest typed fake or recorder that preserves those relevant semantics.
  A mock that returns convenient values while bypassing the behavior under test is
  not evidence.
- Assert a call, count, or command only when that interaction is itself the owned
  observable contract. Otherwise assert the resulting state, event, error, or
  externally visible effect.
- Keep fake and production paths aligned on normalized commands, validation, state
  transitions, events, failures, and capabilities. A deliberate difference must be
  named in the test contract.
- Name tests for the triggering condition and observable outcome, not the function
  or mock method they happen to exercise.

## 4. Asynchronous And Timing Evidence

Wait for an observable condition, not elapsed hope.

Preferred order:

1. subscribe to the owned event or completion notification before triggering work;
2. await a state transition or count through the owning test harness;
3. use bounded polling only when no notification exists, re-reading fresh state on
   every attempt.

Every wait has a deadline derived from the test environment and reports the last
observed state, relevant events, and elapsed time on timeout. Do not cache the
predicate before polling. An arbitrary sleep is allowed only when elapsed timing is
the behavior under test; place it after the triggering condition and document the
interval, tolerance, and reason.

## 5. Debugging Completion Evidence

Report the reproduction, confirmed cause and owner, hypothesis/probe evidence,
regression RED and GREEN, affected command matrix, correction-attempt count, and
whether temporary instrumentation was removed. “Could not reproduce,” “seems
fixed,” or a passing broad suite without focused evidence is not completion.
