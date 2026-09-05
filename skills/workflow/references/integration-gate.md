# PISCT Integration-Repository Gate

Load this reference only when committed repository evidence establishes a
separate integration repository and the current envelope includes its work.

A source repository returns an immutable candidate after its authority-branch
publication is read back and the exact commit is fetchable. Integration work is
separate owning-repository planning and implementation unless the coordinator
envelope already includes it. Workspace membership never transfers ownership.

The integration coordinator validates each candidate against the source
repository, immutable reviewed commit, configured publication target, and
readback evidence. Re-fetch only as authorized and prove reachability; a later
descendant does not silently replace the selected candidate.

Change only artifacts assigned to the integration repository by current policy,
such as adapters, dependency pins, integration tests, or generated output. Keep
each source repository's implementation in its owning repository. Resolve the
actual dependency identity, compatibility contract, generator, and checks from
current source; missing tooling or ownership evidence is a blocker.

Use ordinary fresh worker assignments and task review for integration changes.
Task review checks the exact promotion or adaptation, candidate provenance,
dependency identity, generated-output discipline, and affected behavior. The
containing holistic review assesses the complete composed integration and
cross-repository contracts. There is no separate root-integration role or
subreviewer. Pointer-only work still receives the applicable ordinary review
and evidence checks.

The coordinator performs external cycle verification and publication under the
same phase gates, and records the returned attestations only after required
work succeeds. Return to `publication-gate.md` for landing, remote readback,
and cycle cleanup.

When durable transfer evidence is required, read `handoff-contracts.md`
directly. Live assignments still use only `{workspace, attempt}` followed by
`inspect.read`; a cross-repository transfer packet never substitutes for a
frozen assignment. The plane carries lifecycle state and Git carries source
provenance; do not maintain a second transfer-status ledger.
