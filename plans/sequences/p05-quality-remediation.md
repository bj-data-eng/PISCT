# P05 Quality Remediation Implementation Sequence

## 1. Authority and source

- Initiative: `P05`
- Owning repository: `surgeist-agent`
- Reviewed specification: `plans/specs/p05-quality-remediation.md`
- Specification revision:
  `3e3436122a15d792e98d845fcdba736cf1fef26a2074ed48d990b424298499dd`
- Specification commit: `cb9eda18c10bb57ea709d2fd5942fe36d91cb3f9`

This sequence orders the complete quality-remediation initiative. Earlier plans
are not inputs or compatibility authorities.

## 2. Ordered cycles

### P05/C01 Behavioral Test Evidence

- Owning repository: `surgeist-agent`
- Specification sections: QR-1, QR-2, QR-4, QR-8, QR-11, and QR-13.1 through
  QR-13.3 and QR-13.9.
- Bounded outcome: every retained test supplies product behavior or permitted
  non-plan exact-artifact evidence; no test parses plans, TSVs, or raw source or
  asserts cycle/test completion; historical planning identifiers are removed
  from test names; the Node suite is bound to the current workspace binary; and
  ordinary holistic checks execute all conformance tiers.
- Prerequisites: clean reviewed P05 specification; local `main` at or after the
  specification commit; existing offline Rust, Node, and plugin-validation tools.
- Entry state: comprehensive and stress tests are ignored by the ordinary Cargo
  suite, Node tests may use a stale implicit release binary, source-shape tests
  remain, and the Windows lifecycle path lacks platform-owning evidence.
- Exit evidence: the retained test inventory satisfies the testing reference and
  the user's absolute prohibitions; tier and binary provenance are explicit in
  existing checks; all locally applicable test tiers pass; and the implemented,
  reviewed Windows cleanup test is provisionally closed with its exact later
  Windows command and reopening rule recorded, without claiming a local pass.
- Handoff: publish the remediated test foundation so every later cycle starts
  from compliant, hermetic evidence, and retain the provisional Windows
  verification obligation for the final handoff.

### P05/C02 Bounded Runtime Resources

- Owning repository: `surgeist-agent`
- Specification sections: QR-4, QR-5, QR-6, QR-11, and QR-13.1, QR-13.4,
  QR-13.5, and QR-13.9.
- Bounded outcome: Git children have finite deadlines and output capture without
  retaining database write serialization, and dashboard connections, request
  reads, response writes, and headers enforce their specified bounds.
- Prerequisites: P05/C01 published and handed off.
- Entry state: external Git work can retain coordination write capacity and
  dashboard transport admits unbounded or indefinitely progressing clients.
- Exit evidence: timeout, truncation, process-tree termination, bounded terminator
  and pipe cleanup, durable recovery, concurrent writer, connection saturation,
  full-request deadline, write deadline, header edge, and capacity-release
  behavior are observable through the owning boundaries; the Windows executor
  fixture follows the provisional owning-platform handoff.
- Handoff: publish the bounded process and transport substrate before database
  snapshot resource work.

### P05/C03 Consistent Dashboard Projection

- Owning repository: `surgeist-agent`
- Specification sections: QR-4, QR-7, QR-11, and QR-13.1, QR-13.5, QR-13.6,
  and QR-13.9.
- Bounded outcome: one dashboard response uses one deferred read snapshot,
  bounded rows, bounded field bytes, bounded total time, capped serialization,
  and batched dependency loading in its own projection module.
- Prerequisites: P05/C02 published and handed off so transport error mapping and
  response bounds are available.
- Entry state: dashboard projection uses independent unbounded queries in the
  command-mutation module and materializes output before enforcing its size cap.
- Exit evidence: mixed-generation reads are impossible under the tested
  concurrent mutation, every specified row/time/byte limit has a typed failure,
  serialization cannot exceed its buffer cap, and assignment dependency query
  count is independent of assignment count within bounds.
- Handoff: publish the consistent projection boundary for later structural
  decomposition to preserve.

### P05/C04 Intentional Documented Rust Front Door

- Owning repository: `surgeist-agent`
- Specification sections: QR-2, QR-4, QR-9, QR-11, and QR-13.1, QR-13.7,
  QR-13.9, and QR-13.10.
- Bounded outcome: the public Rust surface is limited to the enumerated runtime,
  service, and operation-discovery items; opaque agent-readable errors preserve
  sources; all retained public items have complete rustdoc.
- Prerequisites: P05/C03 published and handed off so the final public surface
  documents the corrected runtime and dashboard behavior.
- Entry state: wire and internal models are broadly reexported, strict missing
  documentation fails, and error conversions discard source chains.
- Exit evidence: only the specified items remain public, public behavior and
  error display/source contracts have focused evidence, and strict documentation
  compilation passes.
- Handoff: publish the breaking leaf API delta and provide its removed/retained
  symbol inventory for separately owned root API-artifact follow-up.

### P05/C05 Responsibility-Aligned Modules

- Owning repository: `surgeist-agent`
- Specification sections: QR-4, QR-10, QR-11, and QR-13.1, QR-13.8, and
  QR-13.9.
- Bounded outcome: lifecycle event families, MCP production routing, MCP test
  contracts, dashboard projection, command mutation, and process execution each
  reside behind one primary module responsibility while exhaustive dispatch and
  observable behavior remain unchanged.
- Prerequisites: P05/C04 published and handed off; all corrected behavior and the
  final public front door are stable refactoring boundaries.
- Entry state: lifecycle reduction and MCP testing remain concentrated in large
  mixed-concern files even after functional remediation.
- Exit evidence: the central event dispatcher remains exhaustive, ledger replay
  and idempotency retain behavioral evidence, MCP tests are organized by owned
  contract without production-visible test surface, and the complete initiative
  verification matrix passes.
- Handoff: publish the maintainable leaf candidate and return its final revision,
  verification evidence, and breaking API inventory to the separately owned root
  follow-up.

### P05/C06 Ownership Recovery And Search Integrity

- Owning repository: `surgeist-agent`
- Specification sections: QR-1, QR-2, QR-3.6, QR-4, QR-8.4, QR-11, QR-12
  decisions 7 through 11, and QR-14 through QR-20.
- Bounded outcome: runtime lease acquisition is non-destructive within its stated
  platform threat boundary; authenticated peers cannot outlive lease ownership;
  ambiguous generated Git commits recover without removing their candidate;
  repository-relative execution stays confined on Windows; incomplete process
  cleanup is durable fail-stop verification evidence; and document search is
  literal, byte-bounded, and numerically canonical before pagination.
- Prerequisites: P05/C05 published and remotely verified; the extended P05
  specification reviewed clean; existing offline Rust, Node, Git, and
  plugin-validation tools.
- Entry state: the seven QR-3.6 defects remain in current source, and Windows path
  and lease evidence is provisional on the non-Windows coordinator host.
- Exit evidence: focused real-boundary regressions prove each Unix/local defect;
  exact provisional Windows commands and reopening rules are carried forward;
  legacy and corrected verification bundles replay deterministically; all search
  row and byte bounds fail explicitly; the complete initiative matrix and
  testing-policy scans pass without unsafe or dependency acquisition.
- Handoff: publish the ownership, recovery, verification, and search candidate
  with both exact Windows verification commands and their named reopening rules,
  then hand the immutable C06 SHA to P05/C07. Root/API handoff remains deferred
  until deterministic dashboard evidence closes the initiative.

### P05/C07 Deterministic Dashboard Projection Evidence

- Owning repository: `surgeist-agent`
- Specification sections: QR-1, QR-2, QR-3.7, QR-4, QR-7, QR-11, QR-20.9,
  and QR-21.
- Bounded outcome: dashboard limit and deadline tests are independent of host
  scheduling speed, selected-project payload loading has fixed bounded query
  count, and the private projection implementation is decomposed by model,
  loading, and behavioral-test responsibility without changing dashboard
  meaning or its production deadline.
- Prerequisites: P05/C06 published and remotely verified; the deterministic
  dashboard specification revision reviewed clean; existing offline Rust tools.
- Entry state: correctness tests inherit the five-second production deadline,
  deadline tests can expire before their controlled checkpoint, and selected
  project payload loading performs about nine queries per project.
- Exit evidence: manual expiry proves the unchanged absolute deadline and
  transaction release; exact-limit and first-excess evidence uses a non-expiring
  correctness budget; query count is independent of one versus the maximum
  selected projects; four concurrent boundary runs agree; and both ordinary
  parallel Cargo suites pass three consecutive runs.
- Handoff: publish the final remediated leaf candidate, return complete P05
  evidence and the C04 Rust API inventory to root, and pair the immutable leaf
  SHA with both exact Windows verification commands and every named reopening
  rule.

## 3. Sequence completion

The initiative is complete when P05/C01 through P05/C07 have each reached their
observable exit state in order and the final handoff contains the complete leaf
evidence and API delta. A later cycle plan is written only after its predecessor
is published and remotely verified.
