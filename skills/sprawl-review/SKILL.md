---
name: sprawl-review
description: Use after the final published and closed cycle of a Surgeist initiative to review the entire owning crate for evidence-backed mechanical refactor opportunities. The parent may partition coverage across dedicated read-only leaf reviewers and conditionally retain one reviewer-authored report. Does not implement fixes or replace correctness review.
---

# Surgeist Sprawl Review

Review one completed initiative's resulting crate for behavior-preserving
mechanical simplifications. Cover the whole owned crate, reconcile prior review
evidence, and retain a report only when current evidence must survive the review.

## Fix The Roles

- `surgeist-sprawl-reviewer` is the parent. It owns inventory, partitioning,
  coverage reconciliation, cross-partition inspection, prior-report
  reconciliation, opportunity decisions, escalations, the final status, and any
  canonical report commit.
- `surgeist-sprawl-sub-reviewer` is a leaf. It inspects one exact partition
  read-only and returns bounded evidence to its parent. It never decides the
  whole-crate status, persists evidence, writes telemetry, implements work, or
  spawns another agent.
- The parent may spawn only fresh zero-history
  `surgeist-sprawl-sub-reviewer` profiles, only when one coherent parent pass
  cannot cover or reconcile the crate. It cannot delegate synthesis or its final
  decision.
- Neither role writes the coordination plane. The coordinator owns dispatch,
  status validation, report integration, publication, Git attribution,
  versioning transition, and cleanup.
- Neither role edits source, manifests, configuration, tests, generated output,
  or another planning artifact. A parent may edit only the canonical report path
  defined below and may create its one final report-only commit.
- Use only already-installed tools, offline and locked where supported. Never
  acquire a dependency or run an automatic fixer.
- Never recommend executable `unsafe`, speculative abstraction, behavior change,
  compatibility machinery without a current contract, or dependency
  acquisition.

## Require Exact Intake

The coordinator gives the parent:

- repository identity and absolute path;
- canonical initiative path and project packet root;
- full published final-cycle `reviewed_sha`;
- an isolated clean worktree and branch whose `HEAD` is exactly that SHA;
- applicable planning references, repository policy, command inventory, and
  owned-surface exclusions;
- adopted Required and Advisory Clippy commands and policy inputs for Rust, or
  explicit `none` values before adoption;
- for every Clippy command, the exact working directory, process-level
  `CLIPPY_CONF_DIR`, affected invocations' `CARGO_MANIFEST_DIR` values,
  precedence-selected search roots, and complete config paths and ownership
  classes under the Clippy maintenance reference;
- the latest ancestral sprawl report and every still-current report it
  references, or literal `none`; and
- the parent reviewer ID to place in the report and return.

Before inspection, require exact `HEAD`, a clean worktree, and no untracked
residue. Independently resolve each Clippy command's effective configuration
chain under `../clippy/references/policy-maintenance.md`. Required and Advisory
commands permit only repository-owned config or none. Any unowned config,
candidate config, unresolved input, or packet mismatch is `BLOCKED`; do not
delete, mask, override, or run through it. Require the coordinator to supply
another clean-location worktree at the same SHA. A Git or config mismatch is
`BLOCKED`; do not switch, reset, or review another revision. A leaf receives
the same repository, initiative, SHA, and prior-report baseline plus one
explicit primary partition, allowed surrounding context, questions or lint
families, exclusions, and return schema.

## Establish Complete Coverage

The parent inventories every tracked Surgeist-owned source and behavior-bearing
support file: production code, tests, fixtures, examples, benches, build
scripts, generators, local UI code, and repository-specific tooling. Generated,
vendored, dependency, and build-cache roots are not refactor targets; inspect an
owned generator instead.

Use existing read-only tools to establish:

1. owned file inventory and physical line counts;
2. module, type, trait, function, state, and test-support boundaries;
3. initiative-touched surfaces and their direct callers or providers;
4. repeated validation, conversion, error, transition, query, serialization,
   fixture, setup, and dispatch behavior;
5. large or mixed-responsibility files and functions as inspection leads; and
6. prior opportunities that remain, changed, were resolved, or were superseded.

The parent chooses the smallest coherent partition set. A partition names
primary files or responsibilities, surrounding read-only context, exact
structural questions, applicable lint families, exclusions, and required
evidence. Partitions may overlap only for an explicit boundary or duplicate
check. Their union must cover the complete inventory.

Dispatch bounded leaves in waves as needed. Every leaf uses the mandatory
`surgeist-sprawl-sub-reviewer` profile with a fresh clean context and receives no
parent conversation history. After each wave, the parent verifies inventory
union, resolves duplicate or contradictory candidate evidence against source,
inspects cross-partition boundaries, and dispatches another fresh leaf only for
one named coverage or reconciliation gap.

## Use Clippy As Evidence

Read `../clippy/references/policy-maintenance.md` only for Required, Advisory,
Disabled, Pending, and review-marker meaning.

For Rust, rerun the repository's adopted warning-denied Required command. Any
Required diagnostic is a correctness escalation, not a mechanical opportunity.
Run the adopted non-denying Advisory command when present. Inspect every
repository-wide Advisory diagnostic and review marker, but retain an opportunity
only when source evidence proves a behavior-preserving boundary and maintenance
risk. Clippy output, physical size, or a marker alone is never a finding.
Record each command's validated configuration-resolution identity and result in
the report's Commands section when a report is retained.

A stale marker, unsupported marker reason, source `allow` used as policy,
executable unsafe, failed Required command, or other correctness, safety,
persistence, concurrency, security, or public-contract defect is an escalation.
Missing required evidence or incomplete coverage is `BLOCKED`. A missing
Advisory command before policy adoption is recorded as `none`, not invented.

## Identify Mechanical Opportunities

Inspect these categories in order:

1. **Functional duplication:** multiple implementations enforce the same
   behavior or contract and can drift.
2. **Function boundary:** one function has separable phases, responsibilities,
   or error domains with a clear extraction boundary.
3. **Module boundary:** one module has independently changing responsibility
   clusters with a coherent ownership split.
4. **Repeated plumbing:** validation, conversion, error, transition, query,
   serialization, or dispatch logic repeats without one authority.
5. **Test support:** fixtures, setup, assertions, or scenario construction repeat
   behavior that one focused helper or table can preserve.
6. **Coupling hotspot:** one surface creates demonstrated ripple edits,
   excessive cross-module knowledge, or avoidable structural allocation or
   cloning.
7. **Obsolete structure:** dead indirection, stale compatibility paths, or
   superseded scaffolding can be removed without changing supported behavior.

A reportable opportunity requires exact source evidence, a plausible
behavior-preserving boundary, and a maintenance risk. Do not report style,
line count, lint output, tiny repetition, hypothetical reuse, broad rewrites,
unsupported performance claims, generated repetition, or unresolved product
choices by themselves.

Each candidate records category, maintenance impact and confidence, exact
locations, concrete evidence, maintenance risk, mechanical boundary, preserved
behavior, characterization evidence, estimated scope, potential grouping, and
prior-report evidence. The parent sorts final opportunities by impact
(`high`, `medium`, `low`), category order, then first path and line, and numbers
them `1..N`. Those numbers are local report structure, never hierarchy or
coordination-plane identifiers.

## Reconcile Prior Evidence

Use the latest assigned ancestral report as the baseline and follow only its
references for still-current opportunities. For every assigned prior
opportunity, the parent records one result:

- `resolved`, with current source evidence;
- `carried`, when the same boundary and risk remain;
- `changed`, when current source changes the boundary or risk; or
- `superseded`, when a better current opportunity fully replaces it.

Carried and changed opportunities require current evidence. A prior report
always requires retained reconciliation, even when every opportunity is now
resolved.

## Select One Status

| Status | Exact condition |
| --- | --- |
| `CLEAN` | Coverage is complete and there is no opportunity, escalation, limitation, or prior report to reconcile. |
| `REPORT` | Coverage is complete and an opportunity, prior-report reconciliation, or explicitly non-material limitation must be retained. |
| `REPORT_WITH_ESCALATIONS` | Coverage is complete and at least one correctness escalation must be retained. |
| `BLOCKED` | Coverage or required evidence is incomplete, so no completion claim is legal. |

`CLEAN` creates no file and no commit. `REPORT` and
`REPORT_WITH_ESCALATIONS` require one final report-only commit. `BLOCKED`
publishes no draft; remove only parent-created uncommitted report content before
returning and require the isolated worktree to be clean.

## Author The Canonical Report

When status requires retention, the parent may iteratively create or edit only:

```text
plans/Pnn-<project-slug>/Pnn-Inn-sprawl-review.md
```

Keep every iteration uncommitted until coverage and reconciliation are final.
Use this exact title and ISO 2145 top-level heading order:

```markdown
# Pnn/Inn Sprawl Review

## 1 Scope
- status: `REPORT|REPORT_WITH_ESCALATIONS`
- initiative_path: `Pnn/Inn`
- repository: `<absolute path>`
- reviewed_sha: `<full SHA>`
- parent_reviewer_id: `<fresh parent ID>`
- leaf_reviewer_ids: `<ordered IDs or none>`
- prior_report_paths: `<ordered paths or none>`

## 2 Inventory
<owned surfaces and complete partition coverage>

## 3 Commands
- `<exact command>`: `<result>`

## 4 Prior Reconciliation
<one result per assigned prior opportunity, or None.>

## 5 Opportunities
<ordered opportunities with every required field, or None.>

## 6 Escalations
<exact correctness or gate violations, or None.>

## 7 Limitations
<every non-material limitation, or None.>
```

The report has no coordinator action or disposition field and cannot contain its
own commit SHA. Normalize UTF-8 content to LF line endings with exactly one
terminal LF, then compute the lowercase SHA-256 `report_digest`.

Validate the path, title, heading order, status, full SHA, reviewer IDs,
inventory union, commands, prior reconciliation, opportunity fields,
escalations, limitations, and digest. Then load
`$surgeist-agent:git-commits`, validate the message, and create exactly one
`docs(review): record initiative sprawl review` commit. Validate its message and
diff after Git readback. Its sole parent is `reviewed_sha`, and its complete diff
changes only the canonical report path. Do not push.

## Leaf Return

A leaf returns only:

```text
SURGEIST_SPRAWL_PARTITION
initiative_path: <canonical path>
repository: <absolute path>
reviewed_sha: <full SHA>
leaf_reviewer_id: <fresh leaf ID>
partition: <exact assigned files or responsibilities>
coverage: <every inspected primary surface and allowed context>
commands:
- <exact command and result>
candidate_opportunities:
- <all candidate fields, or none>
candidate_escalations:
- <location, violated contract, consequence, and required route, or none>
limitations: <none or exact gap>
```

The payload is ephemeral parent input. It is not a report, verdict, opportunity
decision, or permission to skip parent source verification.

## Parent Return

The parent returns exactly:

```text
SURGEIST_SPRAWL_REVIEW
status: CLEAN | REPORT | REPORT_WITH_ESCALATIONS | BLOCKED
initiative_path: <canonical path>
repository: <absolute path>
reviewed_sha: <full SHA>
parent_reviewer_id: <fresh parent ID>
leaf_reviewer_ids: <ordered IDs or none>
inventory: <complete owned-surface and partition coverage>
commands:
- <exact command and result>
report_path: <canonical path or none>
report_digest: <lowercase SHA-256 or none>
report_commit: <full SHA or none>
blocker: <BLOCKED only>
required_action: <BLOCKED only>
```

For `CLEAN` and `BLOCKED`, all three report fields are literal `none`, and the
worktree has no parent-created change or commit. For a report status, all three
fields are nonempty and Git readback proves exact parentage and one-file scope.

The coordinator verifies the return. It integrates and publishes a valid report
commit unchanged and attributes it directly to the initiative. It never edits
or recreates reviewer evidence. `CLEAN` and a published valid `REPORT` enter
`SPRAWL_REVIEWED`; `REPORT_WITH_ESCALATIONS` requires a corrective cycle;
`BLOCKED` requires restored reviewability. Mechanical opportunities are intake
evidence and confer no implementation authority.
