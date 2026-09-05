---
name: debugging
description: Diagnose reported defects, failing checks, intermittent tests, and unexpected results from reproduction and causal evidence. Use before correcting a defect or when a correction fails. Supports read-only diagnosis and already-authorized fixes without granting mutation authority.
---

# Debugging From Evidence

Establish the cause, owning boundary, and violated invariant before implementing
a correction. Apply this method in any language or repository. The caller retains
task scope, lifecycle decisions, and mutation authority; this skill does not
expand them.

## Authority And Execution

Distinguish a request to diagnose from a request to fix before choosing probes:

- Diagnosis alone remains read-only. Do not change source, tests, configuration,
  generated artifacts, or repository state. Use existing non-mutating
  observability and probes. If diagnosis requires a mutation, report the exact
  proposed change and why it is necessary; obtain explicit added authority before
  making it.
- An authorized fix may permit narrow, reversible local instrumentation within
  its existing mutation scope. Confirm that scope covers the proposed change;
  this skill cannot widen it. Keep diagnostic changes distinguishable from the
  correction and remove their residue before handing off the corrected result.
- Use `$pisct:process` for already-authorized commands that reproduce, probe, or
  check the behavior. Retain the exact owned session, await its completion and
  cleanup, and stop only that owned work when needed. Unknown or unrelated
  processes are never cleanup targets. Report cleanup failure separately from
  command or test failure; unfinished cleanup blocks handoff.
- Use available tooling and offline inputs. Preserve locked dependency resolution
  where supported. Do not automatically download or install tools or dependencies;
  report the exact missing prerequisite instead. A command is not read-only merely
  because it is called a probe: its effects must fit the caller's authority.

## Establish The Cause

Complete the evidence chain before planning or implementing a correction:

1. **Reproduce exactly.** Record the smallest command or action sequence, input,
   environment, expected behavior, and observed failure. Retain the original
   failure artifact. For an intermittent failure, choose and record a bounded run
   count and the pass/fail sequence; one passing rerun is not a resolution.
2. **Read the complete diagnostic.** Inspect the full error chain, backtrace,
   logs, exit status, and immediately preceding events. Do not infer the cause from
   the final line alone.
3. **Check relevant history and environment.** Inspect changes to the failing
   path, configuration, feature selection, dependency versions, and platform facts
   that could change the symptom. Follow relevant evidence without expanding into
   unrelated history.
4. **Trace provenance backward.** Follow the first observed incorrect value,
   event, state, ordering, or decision toward its producer. At each component
   boundary, record expected and actual inputs, expected and actual outputs, and
   the owning layer. Find where correctness first becomes uncertain or diverges
   from the contract.
5. **Close evidence gaps at that boundary.** Prefer existing observability or a
   non-mutating probe. Instrumentation must satisfy the authority rules above;
   missing evidence does not grant permission to edit.
6. **Compare the nearest working case.** Find a working path with the same
   contract and list the smallest relevant differences. Treat each unexplained
   difference as evidence to test, not a fix to copy.
7. **State one falsifiable hypothesis.** Use: “Cause X produces symptom Y because
   evidence Z; if true, probe P will observe Q.” Identify what observation would
   disprove it.
8. **Change one variable in an experiment.** Run the smallest experiment that
   can disprove the hypothesis. It must be non-mutating for diagnosis alone, or
   reversible and within existing authority for an authorized fix. Do not combine
   the probe with refactoring, unrelated cleanup, or a proposed correction.
9. **Decide from the result.** Discard a disproven hypothesis and form the next
   one from the new evidence. A confirmed cause names its owning boundary, the
   violated invariant, and the behavior a regression test must expose.

If the failure cannot be reproduced, retain the available artifact and investigate
with existing non-mutating observability at the narrowest owning boundary. State
what remains unconfirmed and what evidence would resolve it. Non-reproduction is
not resolution, and a plausible explanation does not justify a speculative fix.

## Correct And Reassess

For an authorized correction or its regression evidence, use `$pisct:testing`
after confirming the cause, owner, violated invariant, and required regression
behavior. Diagnosis alone does not invoke an implementation or test-writing loop.

If the original symptom or focused failing regression persists after a correction,
remove only your own unsupported corrective changes, and only within the caller's
correction authority. Preserve others' work and do not rewrite history. If those
changes cannot be safely isolated, report the overlap rather than reverting it.
Return to establishing the cause with the new evidence.

A **failed correction** is a committed or otherwise reviewable code change meant
to remove the same reproduced symptom that fails to do so or creates a materially
equivalent failure. Diagnostic probes do not count. After three consecutive failed
corrections of that symptom, re-evaluate the architecture, ownership, public
contract, model phases, state transitions, and applicable specification. Do not
continue from the premise that the defect and boundary are understood. This review
does not itself authorize redesign or broader changes. Ask the user only if it
reveals materially different product outcomes requiring an undelegated choice.

## Return The Evidence

Report the reproduction and intermittent run sequence when applicable, confirmed
cause and owner or unresolved evidence gap, hypothesis and probe results, violated
invariant, required regression behavior, correction-attempt count, and whether
temporary instrumentation and owned processes were cleaned up. Corrective work
also reports the evidence required by `$pisct:testing`.

Distinguish diagnosis from a verified correction. “Could not reproduce” and “seems
fixed” are not proof of resolution.
