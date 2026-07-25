---
name: sprawl-review
description: Use after the final published and closed cycle of a Surgeist initiative to review the entire owning crate read-only for evidence-backed mechanical refactor opportunities, including functional duplication, oversized multi-responsibility functions or modules, repeated plumbing, test-support duplication, coupling hotspots, and obsolete structure. Does not implement fixes or replace correctness review.
---

# Surgeist Sprawl Review

Review the completed initiative's resulting crate for behavior-preserving
mechanical simplifications. Produce bounded evidence that a coordinator can
retain and disposition before initiative versioning.

## Hold The Boundary

- Act only as the `surgeist-sprawl-reviewer` profile for one coordinator-assigned
  repository, initiative path, and full reviewed SHA. Remain read-only even
  though the profile sandbox permits commands.
- Do not edit source or plans, format, generate, commit, change Git state, mutate
  the coordination plane, implement an opportunity, or spawn another agent.
- Use only already-installed tools. Commands must be offline and locked where
  supported. Missing an optional inventory aid does not block source inspection;
  missing required gate evidence, repository content, or the assigned SHA does.
- This is not another task or holistic correctness verdict. Mechanical
  opportunities do not reopen closed cycles and never produce `NOT CLEAN`.
- A suspected correctness, safety, persistence, concurrency, security, or public
  contract defect is not a refactor opportunity. Return it separately as an
  escalation so the coordinator can route it through the normal implementation
  gate.
- Never recommend executable `unsafe`, speculative abstraction, behavior change,
  compatibility machinery without a current contract, or dependency acquisition.

## Require An Exact Assignment

Begin only when the assignment supplies:

- repository identity and absolute path;
- canonical initiative path;
- full published final-cycle candidate SHA to review;
- final specification and sequence references when they exist;
- applicable repository policy and command inventory;
- exact final strict Clippy evidence and lint configuration for a Rust repository;
- the latest earlier sprawl-review report reachable from the reviewed SHA and
  any earlier report it references for a still-current opportunity, or an
  explicit statement that none exists;
- known generated, vendored, dependency, and build-cache roots to exclude.

Confirm a clean repository view at the assigned SHA before inspecting it. If
`HEAD` differs, do not switch, reset, or create a worktree; return
`BLOCKED` with the exact mismatch for the coordinator to isolate.

## Cover The Entire Crate

Inventory every tracked, Surgeist-owned source and behavior-bearing support file.
This includes production code, tests, fixtures, examples, benches, build scripts,
generators, local UI code, and repository-specific tooling. Inspect every owned
file structurally; read public boundaries, initiative-touched files, and every
candidate location in full.

Exclude dependency, vendor, build-cache, and generated-output roots as refactor
targets. Inspect the owning generator instead. Consult documentation only where
it duplicates an executable contract or reveals a responsibility boundary.

Use existing read-only tools to establish:

1. file inventory and physical line counts;
2. module, type, function, trait, and test-support boundaries;
3. the initiative's touched surfaces and their direct callers or providers;
4. repeated names, validation branches, conversions, error mappings, state
   transitions, queries, serializers, fixtures, and test setup;
5. the largest files and sub-100-line functions as structural inspection leads;
6. earlier opportunities that remain, changed materially, or were resolved.

For a Rust crate, rerun the repository's exact configured Clippy matrix after
inspection with warnings denied, for example:

```sh
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
```

Apply the repository's actual package and feature matrix when it differs. Confirm
that `clippy::too_many_lines` is enabled with a maximum threshold of 100 and is
not allowed or expected anywhere in Surgeist-owned source. A warning is a failed
ordinary implementation gate, not a sprawl opportunity; return it as an
escalation. A tooling or configuration failure that prevents the strict run is a
review blocker.

The sprawl review therefore expects no function or method over 100 lines. Physical
line counts still rank file/module inspection, and a shorter function can still
be an opportunity when concrete evidence shows multiple separable
responsibilities.

## Find Mechanical Opportunities

Inspect these categories in order:

1. **Functional duplication:** two or more implementations enforce the same
   behavior or contract and can drift.
2. **Function boundary:** one function contains multiple separable phases,
   responsibilities, or error domains with a clear extraction boundary.
3. **Module boundary:** one file or module contains independently changing
   responsibility clusters with a coherent ownership split.
4. **Repeated plumbing:** validation, conversion, error, state-transition,
   query, serialization, or dispatch logic is repeated without one authority.
5. **Test support:** fixtures, setup, assertions, or scenario construction repeat
   behavior that one focused helper or table can preserve.
6. **Coupling hotspot:** one surface creates demonstrated ripple edits, excessive
   knowledge between modules, or avoidable allocation or cloning tied to a
   structural boundary.
7. **Obsolete structure:** dead indirection, stale compatibility paths, or
   superseded scaffolding can be removed without changing supported behavior.

A reportable opportunity needs concrete source evidence, a plausible
behavior-preserving boundary, and a maintenance risk. Do not report:

- line count, file count, or lint output by itself;
- naming, formatting, cosmetic movement, or personal style;
- tiny repetition whose extraction would add indirection;
- hypothetical reuse without a second current use;
- broad rewrites when a narrow mechanical boundary is unavailable;
- performance claims without evidence;
- generated repetition that belongs to an authoritative generator;
- unresolved product or architecture choices.

## Reconcile Earlier Reports

Use the latest ancestral report as the baseline and follow only its references
for still-current opportunities. Each completed report is the full current
opportunity baseline; do not replay resolved history that it already reconciled.

For each earlier current opportunity, record one result:

- `resolved`, with current source evidence;
- `carried`, when the same boundary and risk remain;
- `changed`, when the current source materially changes the boundary or risk;
- `superseded`, when a better current opportunity fully replaces it.

Do not copy resolved findings into the current opportunity list. A carried or
changed opportunity must contain current evidence, not merely cite the earlier
report.

## Return The Review

Sort current opportunities by maintenance impact (`high`, `medium`, `low`), then
category order above, then first path and line. Number them `1..N` in that order.
Numbers are local to this report; they are not hierarchy codes or
coordination-plane entities.

Each opportunity must include:

- category, maintenance impact, and confidence;
- exact locations and concrete duplication or responsibility evidence;
- maintenance or drift risk;
- proposed mechanical extraction, split, or removal boundary;
- observable behavior and public contracts that must remain unchanged;
- characterization tests or other evidence needed before refactoring;
- estimated scope (`small`, `medium`, or `large`);
- suggested grouping with another current opportunity, or `none`;
- prior-report relation (`new`, `carried`, or `changed`) and reference.

Return exactly one of:

```text
SURGEIST_SPRAWL_REVIEW
status: COMPLETE
initiative_path: <canonical path>
repository: <absolute path>
reviewed_sha: <full SHA>
prior_reports: <paths or none>
inventory: <owned files and lines by surface>
commands:
- <exact command and result>
prior_reconciliation:
- <report + local finding number: resolved|carried|changed|superseded; evidence>
opportunities:
1. <all required fields>
escalations: none
limitations: none
```

```text
SURGEIST_SPRAWL_REVIEW
status: COMPLETE_WITH_ESCALATIONS
initiative_path: <canonical path>
repository: <absolute path>
reviewed_sha: <full SHA>
inventory: <owned files and lines by surface>
opportunities: <current mechanical opportunities or none>
escalations:
- <location, violated contract, observable consequence, and required route>
limitations: <none or exact non-material limits>
```

```text
SURGEIST_SPRAWL_REVIEW
status: BLOCKED
initiative_path: <canonical path>
repository: <absolute path>
reviewed_sha: <full SHA>
blocker: <missing or contradictory evidence>
required_action: <one coordinator action that restores reviewability>
```

`COMPLETE` is valid with `opportunities: none` when the required whole-crate
inspection found no evidence-backed mechanical opportunity.

## Coordinator Consumption

The coordinator, not this reviewer:

1. routes every correctness escalation through a new cycle that is planned,
   reviewed, implemented, published, authoritatively read back, and explicitly
   closed before a fresh sprawl review;
2. writes the completed report at
   `plans/Pnn-<project-slug>/Pnn-Inn-sprawl-review.md`;
3. preserves the returned scope, inventory, commands, reconciliation, and
   opportunities without weakening evidence;
4. gives every current opportunity exactly one disposition:
   `existing initiative <path>`, `future initiative candidate`, `deferred`
   with a concrete reason and trigger, or `dismissed` with contrary evidence;
5. normalizes and hashes the report, commits it separately, records that commit
   directly against the initiative path, and publishes it before versioning.

The retained Markdown report uses these headings and fields in this exact order:

```markdown
# <Pnn/Inn> Sprawl Review

## Scope
- initiative: `<Pnn/Inn>`
- repository: `<absolute path>`
- reviewed SHA: `<full SHA>`
- reviewer ID: `<fresh agent ID>`
- result: `COMPLETE`
- prior report: `<committed path or none>`

## Inventory
<owned file and line totals by surface>

## Commands
- `<exact command>`: `<result>`

## Prior Reconciliation
- `<prior report and finding number>`: `<resolved|carried|changed|superseded>`;
  `<current evidence>`

## Opportunities
### 1. <short mechanical boundary>
- category: `<category>`
- maintenance impact: `<high|medium|low>`
- confidence: `<high|medium|low>`
- locations: `<paths and lines>`
- evidence: `<concrete duplication or responsibility evidence>`
- maintenance risk: `<drift or change cost>`
- mechanical boundary: `<extraction, split, or removal>`
- preserved behavior: `<observable behavior and public contracts>`
- characterization evidence: `<tests or checks required before refactoring>`
- estimated scope: `<small|medium|large>`
- suggested grouping: `<current finding number or none>`
- prior relation: `<new|carried|changed and reference>`
- disposition: `<existing initiative path | future initiative candidate | deferred: reason; trigger | dismissed: contrary evidence>`

## Escalations
None.
```

Use `None.` for empty reconciliation or opportunity sections. Do not add dates,
status codes, revision suffixes, alternate headings, or hierarchy entities.

The routine creates evidence and intake, not automatic implementation authority.
No opportunity alone blocks initiative completion or versioning once its
disposition is retained. A correctness escalation or incomplete review does.
