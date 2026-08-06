# P06 Failure-Ownership Remediation Implementation Sequence

## Authority

- Owning repository: `surgeist-agent`
- Reviewed specification:
  `plans/specs/p06-failure-ownership-remediation.md`
- Reviewed specification commit:
  `a826336f6d7b85ab06eb50cfca51128c0e8aab69`
- Reviewed specification normalized SHA-256:
  `059494abdf5b3202aa9cc3fe70f09e223c37fef8fd53831f153b479b088023f8`
- Initiative boundary: internal-only remediation; no root integration or product
  API artifact.

## Ordering rationale

The initiative has one independent data-selection and test-evidence cycle followed
by one ownership dependency chain. Canonical search/dashboard selection and
conformance cleanup can land without the process model. Process supervision must
land before Git can distinguish and retain unproven cleanup. Git's runtime-family
admission registry must land before shared-runtime shutdown can retain the leader
lease for a fail-closed repository mutation. All cycles remain in one repository
and publish sequentially from `main`.

## P06-C01. Canonical bounded selection and behavioral evidence

- Owning repository: `surgeist-agent`
- Specification sections: P06-S01, P06-S02, P06-S03 rows for search, dashboard,
  and conformance, P06-S04.5 through P06-S04.7, P06-S09 through P06-S11,
  applicable P06-S12 dashboard boundaries, P06-S13 search/dashboard/conformance
  rows, P06-S14 selection/dashboard/conformance evidence, P06-S15 through
  P06-S17.
- Prerequisites: clean reviewed P06 specification; repository `main` equals the
  authority tracking ref at cycle start.
- Entry state: search charges an omitted sentinel candidate; dashboard output and
  field-byte preflight use lexical hierarchy selection and noncanonical fixtures;
  conformance retains a completion-inventory oracle.
- Bounded outcome: returned search pages alone consume payload budget; dashboard
  loading and field-byte accounting share parser-backed numeric selection with
  canonical fixtures and corrupt-path rejection; conformance retains behavioral
  assertions without suite-completion tokens.
- Exit evidence: focused behavior demonstrates included/omitted search budget
  boundaries, canonical width-crossing dashboard order and byte accounting,
  corrupt stored-path rejection, and direct conformance scenarios without an
  inventory gate; applicable repository checks pass.
- Handoff: publish the clean C01 candidate and provide its verified remote SHA as
  the C02 base.

## P06-C02. Cancellation-owned process execution

- Owning repository: `surgeist-agent`
- Specification sections: P06-S01, P06-S02, P06-S03 process row, P06-S04.1,
  P06-S05, applicable process decomposition in P06-S12, process rows in P06-S13,
  process and Windows evidence in P06-S14 and P06-S15, P06-S16, P06-S17.
- Prerequisites: P06-C01 is published and remotely verified.
- Entry state: the awaiting future directly owns the child and drain join handles;
  caller cancellation can bypass group termination, reap, and drain closure.
- Bounded outcome: a private cancellation-neutral supervisor owns child-tree and
  stream cleanup through a terminal disposition, and the process module is split
  into the reviewed execution, platform, capture, and test boundaries.
- Exit evidence: focused cancellation, descendant, drain, timeout, failed
  terminator, and owner-loss behavior passes locally; Windows caller-cancellation
  and tree-cleanup evidence is packaged for the required Windows handoff;
  applicable repository checks pass.
- Handoff: publish the clean C02 candidate and provide its verified remote SHA and
  typed cleanup dispositions as the C03 entry state.

## P06-C03. Fail-closed Git mutation admission and ambiguity

- Owning repository: `surgeist-agent`
- Specification sections: P06-S01, P06-S02, P06-S03 repository/Git rows,
  P06-S04.2, P06-S06, applicable store and Git decomposition in P06-S12, Git and
  admission rows in P06-S13, Git/admission evidence in P06-S14, P06-S15 through
  P06-S17.
- Prerequisites: P06-C02 is published and remotely verified; its process owner
  supplies complete, incomplete, and owner-lost cleanup dispositions.
- Entry state: Git adapters flatten cleanup disposition; one external observation
  can authorize restoration or known-state classification; the store has only an
  ordinary per-repository mutex.
- Bounded outcome: one runtime-family admission registry provides prompt
  fail-closed mutation exclusion; generated operations preserve candidate and
  backup ambiguity without restoration; publication preserves unknown external
  outcome; Git command/recovery responsibilities use the reviewed private module
  boundaries.
- Exit evidence: injected incomplete cleanup and owner loss preserve generated and
  publication evidence, durable state, and prompt repeat-attempt rejection across
  store/service handles in one runtime family; complete cleanup recovery remains
  exact; applicable repository checks pass.
- Handoff: publish the clean C03 candidate and provide its verified remote SHA and
  fail-closed admission state to C04.

## P06-C04. Descriptor-bound runtime authority and reaped leader ownership

- Owning repository: `surgeist-agent`
- Specification sections: P06-S01, P06-S02, P06-S03 runtime rows, P06-S04.3 and
  P06-S04.4, P06-S07, P06-S08, applicable shared-runtime decomposition in
  P06-S12, runtime rows in P06-S13, runtime/leader evidence in P06-S14 and
  P06-S15, documentation impacts in P06-S16, P06-S17.
- Prerequisites: P06-C03 is published and remotely verified; runtime construction
  owns the admission registry and can observe fail-closed mutation state.
- Entry state: runtime-record validation and reading use separate path opens;
  Windows accepts authority paths outside the user-local boundary; leader drop
  permanently leaks even after successful shutdown and does not account for
  fail-closed repository mutation.
- Bounded outcome: lease and record authority are descriptor-bound; Windows
  validates the user-local boundary before discovery; leader cancellation uses a
  reaper that releases only after proven shutdown and retains lease/runtime for
  peer, reaper, or repository-admission ambiguity; shared-runtime source and tests
  use the reviewed private module boundaries; affected documentation is accurate.
- Exit evidence: record read/publication replacement and bound violations fail
  closed, successful cancellation permits reacquisition, every unproven reaper or
  admission path excludes reacquisition, platform-independent checks pass, and
  the exact Windows runtime/process/leader command set is ready for execution on
  Windows.
- Handoff: publish and remotely verify the clean C04 candidate; report the exact
  Windows commands and explicitly leave Windows runtime status unclaimed until
  that machine supplies results.

## Completion boundary

P06 sequence completion requires the four published cycle candidates in order.
The final source satisfies P06-S17, remains internal-only and unsafe-free, and has
no root-repository follow-up. Windows-specific behavior remains a named external
verification handoff rather than inferred local evidence.
