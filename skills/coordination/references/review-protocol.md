# Neutral Review Protocol

Use this protocol for every planning, implementation, holistic, architectural,
or finding-adjudication review. The focused review skill owns its substantive
rubric. This protocol owns the shared judgment, evidence, finding, result, and
cleanup discipline.

## Brief, Scope, And Independence

The caller supplies the review objective, exact scope and basis, applicable
criteria, available evidence, and any authorized commands. Review that material
as one read-only assignment. Do not infer a repository, revision, document
hierarchy, review cadence, prerequisite review, or lifecycle from the current
directory or from conventions not present in the brief.

Remain independent from authorship, implementation, coordination, or a prior
judgment of the same result. Do not delegate the judgment. Holistic review has
the additional independence rule stated by its focused skill. Stay read-only
against source, planning, Git state, and external systems: do not implement,
edit, stage, commit, publish, allocate follow-up work, or change the reviewed
artifact. Running an already-authorized noninteractive verification command is
permitted when it does not mutate reviewed source or external state.
For test-evidence review, `pisct:testing` owns reproducible Git checkpoints and
the isolated-checkout exception; neither a read-only brief nor that exception
authorizes changing the active checkout or Git history.

Inspect the complete supplied scope first, then affected direct callers,
providers, public surfaces, and owned generated sources needed to decide its
criteria. Broaden only from a concrete requirement or ownership boundary.
Unrelated pre-existing defects do not expand a bounded review; report an
owning-boundary observation as a finding only when it materially affects the
reviewed result, and otherwise list it as set aside.
Do not invent another review level or require a cadence the caller did not choose.

## Verify Sources And Evidence

Treat source, committed repository policy, manifests, public contracts, tests,
and directly observed behavior as primary evidence. Summaries, checklists, and
prior verdicts are leads, not substitutes. When a diff, commit, revision, or
generated artifact is part of the basis, verify its identity, ancestry or base,
changed paths, repository ownership, and authoritative generator as applicable.
Make sure the evidence actually covers the stated scope and criteria.

Judge the product outcome against actual requirements and applicable current
policy. Plan acceptance does not make its implementation approach immutable.
Departing from the plan's issue decomposition, grouping, dependency
order, sequencing, delegation, or command choices is not a blocking finding when
requirement coverage and equivalent sufficient evidence are preserved. Preserve
prerequisites, explicit human execution constraints, and required
engineering checks.

Reuse check evidence only when its source, relevant inputs, configuration,
features, dependencies, and toolchain still match. Run only narrow commands the
caller authorized and the focused rubric needs; do not repeat broad suites merely
because they exist. Use `pisct:process` for noninteractive commands and report
the command outcome separately from cleanup. Review authority alone does not
authorize software acquisition. Honor explicit setup permission, including an
approved plan, without asking again; setup must preserve the frozen review basis
and read-only boundaries. Otherwise missing evidence or tooling is a limitation,
not new authority. Task-relevant non-executable reference downloads need no separate
approval unless restricted; they do not authorize editing the reviewed artifact.

Inspect applicable scope, ownership, generated-source authority, safety, and
adopted diagnostic policy rather than trusting a passing command. If review
concerns PISCT-governed Rust, executable unsafe is prohibited; Required Clippy must
pass and applicable Advisory diagnostics/markers must be inspected. If review
evidence depends on software acquired without the authority that governed its
run, identify the exact acquisition, treat every dependent check as invalid, and
require caller-authorized cleanup plus an authorized rerun. Do not remove the
software yourself unless the caller separately grants that authority.

## Findings And Severity

Each actionable finding must identify:

- an exact source or document location;
- the observed evidence;
- the violated requirement or contract for a blocking finding, or the applicable
  improvement criterion for an advisory finding;
- the material consequence; and
- the smallest in-scope correction or ownership boundary.

Consolidate findings with one cause. Do not cap, split, or downgrade findings for
presentation convenience. If a caller's bounded output cannot hold necessary
evidence, apply the evidence-insufficiency rule below instead of omitting a valid
finding. Use only these severities:

- **blocking** — a demonstrated in-scope defect or violated requirement that
  prevents acceptance of the reviewed result;
- **advisory** — an optional improvement or maintainability opportunity without
  a demonstrated violated requirement; it grants no implementation authority and
  does not prevent acceptance.

Insufficient evidence and a known defect are different states. Use `blocked`
only when material evidence is unavailable, stale, contradictory, or outside the
authorized inspection boundary such that judgment cannot be completed. A known
blocking defect remains a blocking finding even when other evidence is missing;
record the separate limitation but do not convert the defect to `blocked` or
downgrade it to advisory. A plausible concern without enough proof is a stated
limitation, not an asserted defect.

## Neutral Result

For planning, focused implementation, and holistic reviews, return one result:

| Result | Meaning |
| --- | --- |
| `accepted` | Evidence is sufficient and there are no blocking findings; advisory findings may remain. |
| `changes_requested` | At least one blocking finding is established. |
| `blocked` | Evidence is materially insufficient to complete judgment and no already-proven blocking finding determines the result. |

Architectural review and adjudication use the narrower result vocabularies in
their focused skills while retaining this protocol's evidence, severity,
limitation, and cleanup rules. A wrapper may translate a result into its own
status, but must not discard or rewrite scope, source identity, findings,
severity, evidence, limitations, command outcomes, or cleanup status.

Return a self-contained report containing the review objective and complete
scope, source or revision basis, result, findings ordered by severity, evidence
inspected, commands and outcomes, limitations or residual risk, and cleanup
status. List each behavior or defect you noticed and set aside as outside the
supplied scope or criteria, one line each with the reason, so the caller decides
it; an empty list means you set nothing aside. A set-aside line is not a finding
and does not expand the review. Stop when every applicable criterion has
sufficient evidence; another pass needs new evidence, a changed scope, or an
unresolved finding.

## Cleanup

Terminate and await every process or session you started, including background
commands, monitors, and waits, before returning, and send the report once.
Remove only review-owned temporary residue when that removal is within the
caller's authority. Cleanup failure is an operational blocker, not a failed
assertion. Never kill or remove unknown processes, files, installations, or
another contributor's work.
