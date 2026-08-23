# PISCT Integration-Repository Gate

Load this reference only when committed repository evidence establishes a
separate integration repository and the current envelope includes its work.

A source repository returns a candidate only after authority `main` publication
is read back and the commit is fetchable. Integration work is a separate
owning-repository project and cycle unless the coordinator envelope already
includes it.

The integration coordinator validates each immutable candidate and changes only
artifacts assigned to that repository by current policy, such as adapters,
dependency pins, integration tests, or generated output. Normal worker and task
review gates apply to behavior changes. A fresh
`pisct-root-integration-reviewer` applies `$pisct:root-integration-review` to the
exact integration span, followed by a fresh holistic reviewer for the complete
owning cycle. When publication begins, return to the workflow entry point so it
loads only `publication-gate.md` for that transition.

When a durable cross-repository payload is required, return to the workflow
entry point so it adds `handoff-contracts.md` directly. The plane's prompt and
submission paths carry current lifecycle state; agents never maintain a second
transfer ledger.
