# Surgeist Debugging Evidence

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

## 2. Failed-Correction Gate

When the original symptom or focused RED persists after a corrective implementation,
remove unsupported corrective changes from the candidate range and return to the
root-cause gate with the new evidence.

A **failed correction** is one committed or reviewable code change intended to
remove the same reproduced symptom that does not do so or creates a materially
equivalent failure. Diagnostic probes do not count. After three consecutive failed
corrections, invalidate the premise that the defect and boundary are understood:
recheck ownership, the public contract, model phases, state transitions, and the
applicable specification. This is an architecture/specification review, not an
automatic user question. Ask the user only if that review exposes materially
different product outcomes requiring undelegated authority.

## 3. Debugging Completion Evidence

Report the reproduction, confirmed cause and owner, hypothesis/probe evidence,
required regression behavior, correction-attempt count, and whether temporary
instrumentation was removed. “Could not reproduce” or “seems fixed” is not
completion. Corrective implementation additionally requires the evidence owned by
`testing.md`.
