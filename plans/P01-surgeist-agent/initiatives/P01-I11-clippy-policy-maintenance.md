# P01-I11 Clippy Policy Maintenance

## 1 Outcome

Add one focused `clippy` skill that governs how Surgeist evaluates, adopts,
maintains, and revises Rust lint policy without making every Clippy diagnostic
a boolean correctness gate.

The skill separates four phases:

1. initial per-crate baseline creation, which discovers and classifies the
   active Clippy catalog;
2. the Required check, whose diagnostics are invariant violations and must be
   completely clean;
3. Advisory review and initiative sprawl exploration, whose diagnostics require
   a code change or a durable review marker but are not automatic defects; and
4. toolchain and lint-catalog audit, which exposes additions, removals, renames,
   conflicts, and changed behavior before incremental baseline maintenance.

Every lint and explicit scope has one settled class:

- **Required:** the rule is an invariant and every diagnostic must be fixed;
- **Advisory:** each occurrence is inspected and either changed or marked
  reviewed with `#[expect(..., reason = "...")]`;
- **Disabled:** the lint is not run in that scope and central policy records
  why; or
- **Pending:** the lint is temporarily unclassified during baseline creation or
  catalog change and cannot remain when policy is adopted.

Each Surgeist Rust workspace can be evaluated independently at an exact Git
revision and toolchain. A cross-crate baseline may be selected only after every
affected crate has a retained evaluation. Ordinary workers, reviewers, and
crate-local changes cannot weaken or silently expand the canonical baseline.
After initial adoption, complete baseline creation is not repeated during
ordinary work. Source changes use the settled Required, Advisory, and Disabled
classes. A deliberate Rust or Clippy update performs a catalog diff and
classifies only added, removed, renamed, or behaviorally changed lints; a new
scope or previously Pending lint triggers only the affected evaluation.

Clippy command evidence is valid only when the complete configuration
resolution chain is known. Record the command working directory, exact
process-level `CLIPPY_CONF_DIR` or literal `unset`, and every distinct
`CARGO_MANIFEST_DIR` supplied to affected Clippy invocations or literal
`unset`. For each invocation, select the search root by precedence:
`CLIPPY_CONF_DIR`, otherwise its `CARGO_MANIFEST_DIR`, otherwise the working
directory. Inventory every `clippy.toml` or `.clippy.toml` from each distinct
selected directory through its filesystem ancestors and classify each as
`repository-owned`, `invocation-owned candidate`, or `unowned`. The candidate
class applies only to the exact disposable file selected for one authorized
non-denying probe. An unowned configuration in any effective chain blocks the
command until the coordinator supplies a clean worktree location. A
candidate probe configuration may exist only in one dedicated disposable
directory, selected explicitly through `CLIPPY_CONF_DIR`, and must be removed
and proven absent before the probe completes. No agent places Clippy
configuration at a shared temporary root or another unowned path.

The initiative sprawl reviewer may partition a large whole-crate review across
multiple fresh read-only `surgeist-sprawl-sub-reviewer` agents. The parent
reviewer remains the sole owner of coverage reconciliation, escalations, and
the final result. It may iteratively author the one canonical project-root
report in its isolated review worktree when evidence must be retained, then
commit exactly that report and return its path and commit SHA. A completely
clean review with no prior evidence to reconcile returns `CLEAN` and creates no
report.

## 2 Non-Goals

- No decision in this initiative about the final universal lint roster,
  per-lint classification, category enablement in an adopted crate baseline,
  lint levels, central Disabled list, or `clippy.toml` values.
- No repository `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `.clippy.toml`,
  `rust-toolchain`, or `rust-toolchain.toml` change.
- No Clippy-warning remediation, source lint attribute, refactor, formatting,
  source-code, test, fixture, snapshot, generated-output, MCP, dashboard,
  persistence, or public Rust API change.
- No sibling-crate or root-repository mutation and no claim that one crate's
  evaluation establishes a cross-crate policy.
- No retroactive rewrite of completed specifications, cycle plans, or retained
  sprawl reports; they remain evidence of the policy in force when authored.
- No coordination-plane sprawl-review event, projection, verdict, opportunity,
  identity, or artifact state.
- No CI, Git hook, automatic fixer, policy propagation engine, evaluator binary,
  downloaded tool, dependency, or external service.
- No replacement for Rust modeling, task review, holistic correctness review,
  initiative sprawl review, or the complete delivery workflow.
- No automatic conversion of an Advisory diagnostic into a defect, task,
  refactor, review marker, or policy decision.
- No generic sub-reviewer, recursive leaf delegation, independently retained
  leaf report, leaf coordination-plane write, or delegated final verdict.
- No coordinator rewrite of reviewer evidence, coordinator action field
  inside the reviewer-owned report, or mandatory empty report for a clean
  review.

## 3 Ownership And Authority

The `clippy` skill owns the stable maintenance procedure, phase definitions,
the exact Required, Advisory, Disabled, and Pending vocabulary, per-crate
evaluation contract, classification transitions, review-marker rules, and
evidence required before changing policy. It also owns configuration-resolution
evidence and disposable candidate-configuration isolation.

The eventual canonical lint-policy asset will own current universal lint
classifications and exact Cargo and Clippy values. It does not exist in this
initiative. Each Rust workspace owns its adopted local manifests, Clippy
configuration, toolchain declaration, configured command matrix, and
crate-specific stricter additions. Those local facts cannot weaken the future
canonical baseline.

The complete workflow continues to own planning, implementation, worker and
reviewer gates, Git publication, and cross-repository coordination. Rust
modeling continues to own semantic API and invariant decisions. Sprawl review
continues to own the whole-crate mechanical-opportunity result and, when
retention is required, its file-backed project-root report at
`plans/Pnn-<project-slug>/Pnn-Inn-sprawl-review.md`. Opportunity identifiers
remain local report structure and are not coordination-plane entities. The
`clippy` skill supplies lint evidence to those owners without replacing their
judgment. The sprawl-review skill may consult the Clippy maintenance reference
for phase semantics while remaining governed solely by its own skill. The
parent `surgeist-sprawl-reviewer` owns review partitioning, synthesis,
iterative report authorship, and the final report-only Git commit;
`surgeist-sprawl-sub-reviewer` owns one assigned read-only leaf partition and
cannot delegate, persist, assign opportunity outcomes, or issue the final
result.

The coordinator owns exact-SHA dispatch into an isolated reviewer worktree,
verification that a returned report commit has the reviewed SHA as its parent
and changes only the canonical report path, integration, publication,
coordination-plane attribution directly to the initiative, and cleanup. It
does not edit or recreate the reviewer-owned report.

No root authority is assumed. The coordinator that owns an explicitly scoped
cross-crate policy initiative may aggregate exact per-crate reports. Until such
an initiative exists, each crate evaluation remains independent evidence.

## 4 Phase Model

### 4.1 Required Check

The Required check is the exact Required lint policy already adopted by one
workspace. It runs through that repository's authoritative command and feature
matrix with warnings denied. Every diagnostic is blocking and the check passes
only with zero diagnostics.

An ordinary implementation assignment may fix code to satisfy the check. It may
not edit lint levels, category membership, Clippy configuration, toolchain
selection, workspace inheritance, review-marker rules, or the central Disabled
policy merely to obtain a clean result. Such a change requires an explicit
lint-policy maintenance scope.

A Required lint has no source review marker. If legitimate occurrences exist
in a named scope, that lint is not Required for that scope and must be
reclassified through policy maintenance. `unsafe_code = "forbid"` remains an
absolute independent invariant outside the Clippy classes and is never
downgraded or marked reviewed.

### 4.2 Initial Baseline And Per-Crate Evaluation

Per-crate evaluation is read-only with respect to source, manifests, lint
configuration, toolchain selection, and generated behavior. It measures a
proposed lint or category against one exact workspace revision, active
toolchain, package topology, target and feature matrix, current lint
inheritance, Clippy configuration, and existing review-marker and source-allow
inventory. A
retained report is the sole permitted output mutation and follows clause `5.3`.

Evaluation diagnostics are neither pass nor fail. The evaluator groups
duplicate diagnostics structurally, preserves every unique source site, tests
known lint conflicts, and classifies the observed effect. It never applies
suggestions, edits source, changes policy, or treats warning count as a decision.

Initial baseline creation enables `all`, `pedantic`, and `restriction` as
separate non-denying probes, plus every explicitly requested lint outside those
groups. It inventories the active toolchain's lint catalog and every diagnostic
under the repository's complete target and feature matrix. Every lint and
explicit scope receives exactly one class:

| Class | Meaning |
| --- | --- |
| `Required` | Every occurrence violates an invariant and must be changed |
| `Advisory` | Every occurrence requires inspection, then a code change or review marker |
| `Disabled` | The lint is not useful in that scope and central policy records why |
| `Pending` | Evidence or authority is incomplete; adoption is blocked |

Scope is a field, not another class. The same lint may be Required in production
and Advisory or Disabled in tests only when the named boundary and rationale
are explicit. Initial adoption rejects every remaining Pending lint.

### 4.3 Advisory Review And Initiative Sprawl Exploration

Advisory review runs as a separate non-denying command during Rust
implementation and correctness review and again as supporting evidence during
the mandatory post-initiative whole-crate review. Its lint set targets
structural complexity, duplication proxies, navigation cost, coupling,
oversized responsibilities, or other mechanical-refactor signals that require
source inspection.

An Advisory diagnostic does not establish a defect. Each new occurrence must be
inspected before the applicable work completes. If the warning identifies a
real problem, change the code. If the current code is intentional and
preferable, add the narrowly scoped review marker
`#[expect(clippy::lint_name, reason = "...")]`. The reason states the concrete
local invariant or tradeoff, not that Clippy is wrong or inconvenient. Call
this a review marker in Surgeist prose; do not call it an exception, exemption,
suppression, or allowance.

Review markers are source-owned modeling evidence. Advisory review inventories
new diagnostics and existing markers in the affected scope.
`unfulfilled_lint_expectations` is Required so a marker whose diagnostic
disappears cannot remain silently. Source `allow` attributes are never a
substitute. A lint that should never run belongs in the central Disabled policy
with its scope and reason.

Advisory diagnostics do not fail the Required check and do not automatically
become sprawl findings. The sprawl reviewer inspects the complete relevant
source and every repository-wide Advisory marker, rejects false or
counterproductive suggestions, and retains only evidence-backed opportunities
under the sprawl-review contract. A clean Advisory scan does not prove that the
crate has no sprawl.

A sprawl review that requires retained evidence uses only
`plans/Pnn-<project-slug>/Pnn-Inn-sprawl-review.md`. A fully covered review with
no opportunity, escalation, limitation, or prior report to reconcile returns
`CLEAN` without creating an empty report. Clippy exploration neither writes the
coordination plane nor creates another report, verdict, or opportunity store.

No lint receives a special classification from this initiative.
`clippy::too_many_lines` enters initial baseline creation like every other lint.
Its current or historical configuration creates no presumption about its final
class. If an evaluation classifies it as Advisory, a reviewer may recommend a
split only when concrete source evidence identifies separable responsibilities
or another reportable maintenance risk; line count alone is never evidence.

#### 4.3.1 Parent Review

The coordinator dispatches the parent `surgeist-sprawl-reviewer` in a clean,
isolated reviewer-owned worktree and branch whose `HEAD` is the exact reviewed
SHA. The parent first inventories the complete owned crate and determines the
smallest set of coherent review partitions needed for complete coverage. It may
spawn multiple fresh `surgeist-sprawl-sub-reviewer` agents in bounded waves
when module count, responsibility boundaries, lint families, or reconciliation
volume exceed one coherent pass. There is no fixed low child count; every
dispatched partition must be necessary, explicit, and collectively complete.

Each leaf assignment contains:

- the exact repository, initiative, reviewed SHA, and prior-report baseline;
- one primary owned-file or responsibility partition;
- exact exploratory lint families or structural questions;
- surrounding read-only context allowed for callers, providers, and duplicate
  detection;
- exclusions, required command evidence, and the standard opportunity fields;
  and
- the prohibition on final verdicts, persistence, opportunity decisions,
  telemetry writes, implementation, and further delegation.

The parent consumes every leaf result, verifies union coverage against its
inventory, consolidates duplicate opportunities, resolves contradictory
recommendations against source and the Clippy phase contract, inspects
cross-partition boundaries, and dispatches a fresh bounded leaf only when a
specific coverage or reconciliation gap remains. It alone chooses one final
status:

| Status | Required condition and artifact |
| --- | --- |
| `CLEAN` | Coverage is complete; there is no current opportunity, escalation, limitation, or prior report to reconcile; no report or commit exists |
| `REPORT` | Coverage is complete and an opportunity, prior-report reconciliation, or explicitly non-material limitation must be retained; one report-only commit exists |
| `REPORT_WITH_ESCALATIONS` | Coverage is complete and at least one correctness escalation must be retained; one report-only commit exists and initiative closure is blocked |
| `BLOCKED` | Coverage or required evidence is incomplete; no completion claim is legal and no draft is published as a completed report |

When a report is required, the parent may iteratively create or edit exactly
`plans/Pnn-<project-slug>/Pnn-Inn-sprawl-review.md` while review and
reconciliation progress. It may not edit source, manifests, configuration,
another planning artifact, or any other path. It keeps those iterations
uncommitted until coverage and synthesis are final, validates the exact report
schema, loads `$surgeist-agent:git-commits`, validates the commit message before
creation, creates exactly one final commit that changes only the report, and
validates the message and diff after Git readback. That commit's sole parent is
the assigned reviewed SHA.

The report title is `# Pnn/Inn Sprawl Review`. It has these exact ISO
2145-numbered top-level headings and retained fields:

1. `## 1 Scope`: status, initiative path, repository, reviewed SHA, parent
   reviewer ID, every leaf reviewer ID, and prior-report paths;
2. `## 2 Inventory`: owned surfaces and complete partition coverage;
3. `## 3 Commands`: exact commands and outcomes;
4. `## 4 Prior Reconciliation`: every assigned earlier opportunity classified
   as resolved, carried, changed, or superseded with current evidence;
5. `## 5 Opportunities`: every current opportunity with the standard category,
   impact, confidence, location, evidence, risk, mechanical boundary, preserved
   behavior, characterization evidence, scope, grouping, and prior relation;
6. `## 6 Escalations`: exact correctness or gate violations, or `None.`;
7. `## 7 Limitations`: every non-material limitation, or `None.`.

The report contains no coordinator action field and cannot contain its own
commit SHA. Every parent return contains these exact fields:
`status`, `initiative_path`, `repository`, `reviewed_sha`,
`parent_reviewer_id`, `leaf_reviewer_ids`, `inventory`, `commands`,
`report_path`, `report_digest`, and `report_commit`. A blocked return also
contains `blocker` and `required_action`.

The four status transitions are:

| Status | Report fields | Coordinator transition | Versioning and handoff |
| --- | --- | --- | --- |
| `CLEAN` | `report_path: none`, `report_digest: none`, `report_commit: none` | Verify exact reviewed SHA, complete coverage, no opportunity, escalation, limitation, prior report, worktree change, or commit; enter `SPRAWL_REVIEWED` without Git or telemetry mutation | Version from `reviewed_sha`; final handoff repeats all three literal `none` fields plus reviewer IDs and reviewed SHA |
| `REPORT` | Canonical path, normalized SHA-256 digest, and full report commit SHA are all required | Verify one-file commit whose parent is `reviewed_sha`, integrate unchanged, publish/read back, attribute directly to initiative, then enter `SPRAWL_REVIEWED` | Version from the published report commit; final handoff carries path, digest, commit, reviewer IDs, and reviewed SHA |
| `REPORT_WITH_ESCALATIONS` | Canonical path, normalized SHA-256 digest, and full report commit SHA are all required | Verify, publish, read back, and attribute the report, but do not enter `SPRAWL_REVIEWED` | Versioning and final handoff are forbidden; plan and close a corrective cycle, then repeat sprawl review |
| `BLOCKED` | `report_path: none`, `report_digest: none`, `report_commit: none` | Discard any isolated draft, preserve blocker return, and do not enter `SPRAWL_REVIEWED` | Versioning and final handoff are forbidden |

No leaf payload is written or cited as an independent report.

The coordinator verifies the returned status. For a report status it also
verifies the commit parent, exact one-file path, report schema, commit message,
and source scope before integrating and publishing the reviewer commit and
recording it directly against the initiative. The coordinator never rewrites
the report. Mechanical opportunities remain intake evidence and confer no
automatic implementation authority. `REPORT_WITH_ESCALATIONS` and `BLOCKED`
block initiative versioning; `CLEAN` and a published valid `REPORT` satisfy the
sprawl gate.

#### 4.3.2 Leaf Review

Every `surgeist-sprawl-sub-reviewer` is a zero-history Terra/high custom agent.
It remains read-only, inspects its complete assigned partition at the exact SHA,
and returns bounded evidence in the parent-defined schema. It may inspect
surrounding source needed to establish a finding but may not claim whole-crate
coverage.

A leaf cannot spawn an agent, write or modify a report, mutate the coordination
plane, assign opportunity outcomes, implement an opportunity, or issue a
sprawl-review status. Its output is ephemeral input to the parent. A leaf
limitation is reported exactly; it is never silently omitted or converted into
a clean partition.

### 4.4 Toolchain And Catalog Audit

Catalog audit runs when evaluating an initial policy or a deliberate Rust or
Clippy toolchain change. It inventories available lint groups and individual
lints, compares the prior and candidate catalogs, and identifies additions,
removals, renames, group changes, contradictory rules, configuration changes,
and altered diagnostics.

Initial creation probes `all`, `pedantic`, and `restriction` separately.
`nursery`, `cargo`, and future groups are cataloged and may be probed when the
owning scope requires them, but they are not adopted implicitly. Their
diagnostics do not enter the Required check until classification and policy
adoption are complete. The audit never suppresses or caps the absolute unsafe
prohibition.

After adoption, ordinary source and dependency changes do not recreate the
baseline. A deliberate Rust or Clippy update compares catalogs and reruns only
the evaluations affected by added, removed, renamed, regrouped, or behaviorally
changed lints. A new target, feature matrix, crate type, or source scope
reevaluates only the affected classifications. A newly encountered Pending
lint is classified immediately without reopening unrelated settled rows.

## 5 Per-Crate Evaluation Contract

### 5.1 Entry Evidence

Before running a probe, record:

1. repository path, authority remote, branch, and full Git revision;
2. `AGENTS.md`, workspace and package manifests, local command inventory, and
   supported target and feature combinations;
3. active `rustc`, Cargo, and Clippy versions plus whether the active toolchain
   comes from a checked-in toolchain file, environment override, directory
   override, or machine default;
4. workspace members and whether every package inherits workspace lints;
5. all Cargo lint tables, `clippy.toml` or `.clippy.toml`, relevant environment
   configuration, source `allow`, `expect`, `warn`, `deny`, and `forbid`
   attributes, the exact command working directory, exact process-level
   `CLIPPY_CONF_DIR` or literal `unset`, every distinct
   `CARGO_MANIFEST_DIR` supplied to affected Clippy invocations or literal
   `unset`, each precedence-selected search root, and every `clippy.toml` or
   `.clippy.toml` discoverable from those roots through their filesystem
   ancestors, each classified as `repository-owned`, `invocation-owned
   candidate`, or `unowned`; and
6. a fresh result from the repository's existing Required check and Advisory
   review commands.

A retained evaluation requires a completely clean tracked and untracked
worktree at the recorded revision. A dirty worktree may receive a provisional
local probe only; its result cannot be retained, compared across crates, or
support policy adoption. Do not stash, discard, commit, or otherwise alter
unowned changes to make an evaluation eligible.

Any unowned Clippy configuration in the command's precedence-selected
resolution chain blocks retained evaluation, correctness review, sprawl review,
and Required-command evidence. Do not rename, edit, mask, or delete an unowned
file. The coordinator must supply another exact-revision worktree whose
effective search root and ancestors are free of unowned Clippy configuration,
then repeat the command there.

`Repository-owned` means a configuration retained by the exact evaluated
repository revision. `Invocation-owned candidate` means the one disposable
configuration created under clause `5.2` for one authorized non-denying
candidate probe. It is the sole permitted non-repository configuration class
and is invalid for Required, Advisory, correctness-review, or sprawl-review
commands. Every other configuration is `unowned`.

If required configured tooling is unavailable, do not install it. Return the
workflow's exact missing-tooling blocker.

### 5.2 Probe Discipline

Run probes offline and locked through the repository's supported command matrix.
Use Cargo's structured JSON diagnostics when aggregating results. Keep compiler
errors, Clippy diagnostics, target identity, feature selection, lint code,
message, and primary source span distinct.

Deduplicate only diagnostics with the same lint code, normalized message,
primary file, line, column, target, and feature selection. Preserve the count
and every unique site. Do not paste an unbounded raw diagnostic stream into
agent context or a retained report.

Run categories and candidate lint sets separately so one noisy group cannot
hide another. Do not use `cargo clippy --fix`, source rewriting, blanket source
attributes, or a probe command containing `-D warnings`. The existing
Required check is run separately and remains boolean.

The Required check and ordinary repository commands use only the repository's
owned configuration resolution. Before running, derive the effective search
root for each affected invocation by Clippy's exact precedence:
`CLIPPY_CONF_DIR`, then that invocation's `CARGO_MANIFEST_DIR`, then command
working directory. They never use a candidate configuration or an environment
override to manufacture a clean result.

When a non-denying evaluation must measure alternate candidate Clippy values,
create one fresh dedicated temporary directory, write its sole
`clippy.toml` inside that directory, set `CLIPPY_CONF_DIR` to the exact
directory for every affected command, record the normalized configuration
digest, and install deterministic cleanup before the first command. Never
create `clippy.toml` or `.clippy.toml` directly in `${TMPDIR:-/tmp}`, another
shared temporary root, a repository or worktree ancestor, the home directory,
or any other unowned location. After the final command and after any failure,
remove only the exact dedicated directory and prove it no longer exists. An
interrupted probe remains incomplete until the coordinator reconciles and
removes its exact owned directory. A retained report never includes or depends
on the deleted file; it records the command, digest, and cleanup result.
Classify only that exact selected file as `invocation-owned candidate`;
another configuration in any effective chain remains `unowned` and blocking.

For each candidate lint:

1. read its documentation for the active Clippy version;
2. inspect every unique diagnostic or a mechanically proven equivalent class;
3. identify false positives, contradictory lints, target and feature effects,
   and interaction with Rust modeling and crate boundaries;
4. distinguish a universal invariant from context-dependent advice and a rule
   that should not run in the named scope;
5. record one proposed Required, Advisory, Disabled, or Pending class, explicit
   scope, and rationale; and
6. name the exact verification that would prove adoption safe.

An evaluator may not implement the recommendation in the same read-only scope.

### 5.3 Retained Report

When evaluation belongs to tracked work, retain one Markdown report at the
owning project packet root using the narrowest active hierarchy path, for
example
`plans/Pnn-<project-slug>/Pnn-Inn-clippy-evaluation.md`. The report is project
evidence, not a specification, sequence, cycle plan, or review verdict.

The owning coordinator is the sole report author. It begins from the clean
evaluated revision in an isolated worktree, runs every read-only probe before
editing, writes only the one canonical evaluation report, validates it, commits
that file alone through `$surgeist-agent:git-commits`, publishes it, and records
the commit directly against the owning project or initiative path. The report
commit's sole parent is the evaluated revision. No evaluator child, worker,
reviewer, sibling coordinator, or automatic tool writes or amends that report.

The title is `# <Pnn[/Inn]> Clippy Evaluation`. The report uses these exact ISO
2145-numbered headings and field order:

1. `## 1 Scope`: `status: COMPLETE|PENDING`, `owner_path`, `repository`,
   `authority_remote`, `branch`, `evaluated_sha`, and
   `author_workspace_id`;
2. `## 2 Toolchain`: exact `rustc`, Cargo, and Clippy versions,
   `toolchain_provenance`, and the SHA-256 `catalog_digest` of the normalized
   active Clippy lint and group catalog;
3. `## 3 Evaluation Matrix`: workspace members, target and feature rows, every
   exact probe command and result, one `config_resolution_id` for each command
   row, and the current Required and Advisory command results or literal `none`
   when no adopted command exists;
4. `## 4 Policy Inputs`: each Cargo lint table, Clippy configuration,
   toolchain declaration, command authority, review-marker inventory, and
   source-allow inventory as `path|none`, normalized SHA-256 digest, and count
   where applicable; plus one row for every `config_resolution_id` containing
   the command working directory, `CLIPPY_CONF_DIR`, every distinct
   `CARGO_MANIFEST_DIR`, precedence-selected roots, ordered root-to-filesystem
   configuration paths and ownership classes, selected config or `none`, and
   for an invocation-owned candidate its dedicated directory, normalized
   config digest, and cleanup result `removed`;
5. `## 5 Catalog`: one row for every active Clippy lint, or the union of prior
   and candidate lints during comparison, containing lint name, group
   membership, active default level or `removed`, documentation identity, and
   added/unchanged/changed/renamed/removed comparison state when applicable;
6. `## 6 Diagnostics`: one row per deduplicated diagnostic class containing
   lint, scope, target/features, normalized message, occurrence count, and every
   unique primary site;
7. `## 7 Classifications`: one default-scope row for every current catalog lint
   and additional non-overlapping scope rows where needed, containing lint,
   scope, `Required|Advisory|Disabled|Pending`, rationale, conflicts, and
   adoption verification;
8. `## 8 Review Markers`: lint, scope, path and line, non-empty reason, and
   current or stale result for every `#[expect]`, or `None.`;
9. `## 9 Migration`: bounded code, configuration, and marker change classes
   required for adoption, without implementation detail, or `None.`;
10. `## 10 Pending`: every Pending lint, missing decision authority, and
    required resolving evidence, or `None.`;
11. `## 11 Freshness`: normalized digests for the evaluated source tree,
    toolchain/catalog, policy inputs, command matrix, target/feature matrix, and
    marker/allow inventory, plus one normalized digest of the complete
    configuration-resolution table and candidate-cleanup evidence.

Validation requires the exact title and heading order, one value for every
scalar field, full Git SHAs, lowercase 64-character SHA-256 digests, and
successful coverage of every declared matrix row. Every current catalog lint
has exactly one default-scope classification; scope overrides are explicit and
non-overlapping. Every diagnostic maps to one applicable classification.
Every command row maps to exactly one complete configuration-resolution row.
Required-check and adopted-Advisory command rows use only repository-owned
configuration or `none`; candidate-probe command rows may name exactly one
invocation-owned candidate file. Any unowned configuration, missing selected
root, unresolved environment input, non-`removed` candidate cleanup, or
resolution row absent from the command matrix makes validation fail.
Required rows have no review marker. Advisory markers map to an Advisory row
and have a non-empty concrete reason. Disabled rows exist only in central
policy and have no source `allow`. `COMPLETE` requires zero Pending rows, no
stale marker, and `None.` in section `10`; `PENDING` requires at least one
matching Pending row and cannot support adoption. Incomplete catalog or matrix
coverage is `BLOCKED` and produces no retained report.

Cross-crate comparison requires matching toolchain versions and
`catalog_digest`. A mismatch is Pending evidence requiring evaluation against
one chosen candidate toolchain; reports from unlike catalogs are never merged
as though their rows were equivalent.

Never retain raw compiler JSON, build artifacts, target directories, or copied
Clippy documentation as planning evidence.

A retained report is current only for the exact recorded source tree,
toolchain and Clippy versions and provenance, Cargo and Clippy configuration,
workspace membership and lint inheritance, target and feature matrix, command
matrix, configuration-resolution table and selected-config ownership, candidate
cleanup evidence, and review-marker and source-allow inventory. Before a report
supports a policy decision, compare every commit from its evaluated revision
through the decision base and re-read those inputs. Any relevant source,
toolchain, configuration, working directory, environment input, selected
search root, ancestor chain, workspace topology, target or feature,
command-matrix, review-marker, or source-allow change makes the report stale
and requires a fresh per-crate evaluation. The report's own one-file commit and
unrelated documentation-only descendants do not make it stale.

## 6 Policy Maintenance Transitions

The only valid policy progression is:

```text
catalog candidate
-> per-crate evaluation
-> cross-crate comparison when universal
-> Required | Advisory | Disabled classification
-> planned migration
-> clean Required check and fully reviewed Advisory evidence
-> adopted policy
```

A lint cannot move directly from catalog audit or sprawl exploration into the
Required check. A universal baseline change requires current reports from
every affected active Rust workspace. Current means the freshness comparison
in clause `5.3` succeeded at the policy-decision base. A crate-local stricter
rule requires only that crate's report but cannot weaken a universal rule.

Changing an adopted class follows the same evaluation path and identifies the
scope, prior rationale, affected review markers or central settings, and
replacement evidence. An ordinary warning, difficult migration, large
diagnostic count, or agent preference is not authority to weaken policy.
`unsafe_code = "forbid"` cannot enter a weakening or removal transition.

Required may move to Advisory only when valid local occurrences prove the rule
is context-dependent. Advisory may move to Required only when every legitimate
occurrence can be eliminated and no review marker remains. Advisory may move to
Disabled only when the lint provides no useful signal in the named scope.
Disabled may move to Advisory or Required only after fresh diagnostics and
documentation are evaluated. Pending is never an adopted class.

A deliberate toolchain upgrade reruns catalog comparison and only every
affected crate evaluation before policy migration. Newly discovered or changed
lints are Pending until classified. Removed or renamed lints require an
explicit policy update rather than silent deletion.

## 7 Skill Surface

Create:

- `skills/clippy/SKILL.md` as the concise trigger, authority, and procedure
  router;
- `skills/clippy/references/policy-maintenance.md` as the complete phase,
  evaluation, report, and transition contract; and
- `skills/clippy/agents/openai.yaml` with a default prompt invoking
  `$surgeist-agent:clippy`; and
- `.codex/agents/surgeist-sprawl-sub-reviewer.toml` as the non-recursive
  Terra/high leaf profile.

Update only the minimum routing and state-transition clauses in
`skills/workflow/SKILL.md`,
`skills/workflow/references/skill-maintenance.md`,
`skills/workflow/references/canonical-gate.md`,
`skills/workflow/references/invariants.md`,
`skills/workflow/references/review-rubrics.md`,
`skills/workflow/references/handoff-contracts.md`, `skills/worker/SKILL.md`,
`skills/review/SKILL.md`, `skills/sprawl-review/SKILL.md`, and
`skills/versioning/SKILL.md`, plus the command inventories in `AGENTS.md` and
`README.md` and the focused-skill inventory in `README.md`. The workflow routes
Clippy policy work to the focused skill.
Skill maintenance recognizes it as one canonical owner. Worker, correctness
review, repository command inventory, and canonical gate use the adopted
Required and Advisory classes, treat `#[expect(..., reason = "...")]` only as
an Advisory review marker, and contain no special function-length rule. Sprawl
review remains governed only by
`$surgeist-agent:sprawl-review`; that skill consults the Clippy maintenance
reference only when gathering Clippy-based exploratory evidence. Its parent
either returns `CLEAN` without a report or authors and commits the one
project-root report without a coordination-plane write. Canonical gate and
versioning accept those two exact successful paths and reject unverified report
commits, escalation results, and incomplete coverage. Update
`.codex/agents/surgeist-sprawl-reviewer.toml` so only the parent profile may
spawn exact `surgeist-sprawl-sub-reviewer` leaves and may write and commit only
its canonical report. Revise the workflow's no-recursion rule only for this
named one-level review exception.

Configuration resolution remains defined once in the Clippy maintenance
reference. `skills/sprawl-review/SKILL.md` and
`skills/workflow/references/invariants.md` consume that rule by requiring a
clean ancestor chain before accepting Clippy command evidence; neither
duplicates candidate-configuration procedure or lint classification.

The skill contains no evaluator script in this initiative. Standard Cargo and
Clippy structured output are sufficient to establish the procedure before the
canonical lint policy and its automation needs are known.

## 8 Acceptance Matrix

| Missing or deficient behavior | Required observable decision | Preserved invariant | Canonical owner | Pass evidence |
| --- | --- | --- | --- | --- |
| Similar lint states use ambiguous vocabulary | Policy uses only Required, Advisory, Disabled, and temporary Pending | Scope remains explicit without multiplying classes | `skills/clippy/references/policy-maintenance.md` | Every traced lint and scope has exactly one class |
| Every Clippy warning is treated as a defect | Only Required diagnostics establish invariant violations | Required checks remain completely clean | Required-check contract | A Required diagnostic must be fixed and cannot receive a review marker |
| Context-dependent advice forces harmful refactors | Advisory occurrences are inspected, then changed or marked reviewed | Metrics and style do not override coherent design | Advisory-review contract | A justified occurrence carries `#[expect(..., reason = "...")]`; an unjustified occurrence is changed |
| A source marker hides unreviewed code forever | Review markers are inventoried, locally reasoned, and checked by Required `unfulfilled_lint_expectations` | Accepted Advisory code remains reviewable evidence | Advisory and sprawl contracts | A stale marker fails Required checks and every current marker enters sprawl inspection |
| A lint is scattered as source `allow` attributes | Disabled is a central scoped classification with rationale | Source cannot silently erase diagnostics | Disabled-policy contract | An unsuitable lint is disabled centrally and no source `allow` is added |
| Incomplete policy is mistaken for adoption | Pending blocks baseline adoption and cannot appear in settled policy | Missing evidence remains explicit | Baseline-creation contract | An unclassified lint prevents adoption without failing unrelated source as a presumed defect |
| Ordinary work recreates the lint baseline | Settled classifications are reused until an affected scope or catalog change | Maintenance cost stays proportional to change | Catalog-audit contract | Source changes inspect occurrences; a toolchain update diffs and reevaluates only affected lints |
| One historical hardcoded lint escapes normal evaluation | No lint, including `clippy::too_many_lines`, receives a special class | Every lint follows the same evidence path | Baseline and active policy surfaces | Repository-wide active-policy search finds no forced function-length rule |
| One crate can accidentally define universal policy | Universal adoption requires current reports from every affected crate | Crates retain local ownership and may only be stricter | Clippy policy transition contract | A single-crate report stops before universal adoption |
| Dirty local state is represented as an exact revision | Only a clean worktree can produce retained evidence | User work is never discarded or silently incorporated | Per-crate evaluation contract | A dirty worktree yields only a provisional result |
| Evaluation reports cannot be compared deterministically | The report has one exact schema, catalog coverage rule, class table, and digest set | Files remain semantic evidence rather than a second runtime database | Per-crate retained-report contract | Schema validation rejects missing rows, overlapping scopes, bad digests, stale markers, and catalog mismatches |
| A retained evaluation silently outlives its evidence | The coordinator owns a one-file report commit and rechecks every freshness input before policy use | Source and policy probes remain read-only and revision-exact | Per-crate retained-report contract | A source, toolchain, config, matrix, marker, or source-allow change forces re-evaluation |
| Broad category output overwhelms agent context | Evaluation requires structured aggregation and bounded retained evidence | Every unique source site remains accounted for | Per-crate evaluation contract | A broad restriction probe yields counts and unique-site coverage without raw output retention |
| An unrelated ancestor config silently changes a review command | Entry evidence records working directory and both environment inputs, selects the Clippy search root by precedence, and blocks on an unowned config in that chain | Command results describe the assigned repository, not ambient machine state | Per-crate entry and review intake contracts | A command whose effective root reaches an unowned `/tmp/clippy.toml` is rejected before Clippy runs and is replaced with a clean-location worktree |
| A disposable candidate config contaminates later work | The sole invocation-owned candidate config lives in one dedicated directory selected by `CLIPPY_CONF_DIR` and is removed on success or failure | Shared temporary and repository ancestors remain untouched; every other non-repository config is unowned and blocking | Probe-discipline contract | The mapped resolution row includes the config digest, exact directory, ownership class, and `removed` result |
| Exploratory structural lints become automatic defects | Only the sprawl reviewer can retain an evidence-backed opportunity | Clippy does not replace correctness or sprawl judgment | Sprawl exploration phase | A `single_call_fn` warning remains non-blocking unless source evidence supports an opportunity |
| One reviewer cannot reconcile the initial exploratory surface | The parent partitions complete coverage across necessary leaf reviewers and synthesizes one result | The parent remains accountable for whole-crate coverage and judgment | Sprawl exploration phase | Leaf partitions cover the inventory union and only the parent issues the final status |
| A sub-reviewer recursively broadens work | The dedicated leaf profile cannot spawn, persist, assign opportunity outcomes, or issue a verdict | All other custom agents remain non-recursive | Sprawl leaf contract | A leaf assignment stops at bounded evidence and reports limitations |
| Reviewer evidence is copied or rewritten by the coordinator | The parent iteratively authors and commits the one canonical report itself | The coordinator alone mutates telemetry and owns publication | Parent review and coordinator-consumption contracts | The returned commit has the reviewed SHA as parent, changes only the canonical report, and is integrated without content edits |
| A clean review creates an empty artifact | `CLEAN` returns bounded evidence with `report: none` and creates no commit | Complete whole-crate coverage remains mandatory | Sprawl result contract | A clean no-prior-report trace leaves the Git tree unchanged |
| No-report completion cannot satisfy versioning or handoff | `CLEAN` enters `SPRAWL_REVIEWED` with literal `none` path, digest, and commit fields | Report-bearing results retain full publication proof | Canonical gate, versioning, and handoff contracts | CLEAN versions from reviewed SHA; REPORT versions from published report commit; escalation and blocker states cannot proceed |
| Reviewer iteration contaminates source or planning state | The parent writes only the exact report path in an isolated worktree and commits once after final synthesis | Source, manifests, and all other planning artifacts remain unchanged | Parent review contract | Post-readback diff contains exactly one report file and one final commit |
| Earlier evidence disappears when no current opportunity remains | Any assigned prior report forces a retained reconciliation report | Resolved, carried, changed, and superseded evidence remains traceable | Sprawl report schema | A prior-opportunity trace returns `REPORT` even when current opportunities are empty |
| Agents weaken settings to make Clippy pass | Ordinary work cannot reclassify lints or edit policy merely to clear output | Every Required diagnostic remains blocking | Required-check contract | A Required diagnostic must be fixed or return a policy-scope blocker |
| Toolchain changes silently alter policy | Catalog diff and affected per-crate evaluations precede migration | No installation occurs without exact permission | Catalog-audit phase | Added, removed, renamed, and changed lints are Pending until classified |
| Review markers are treated as invisible cleanliness | Markers and reasons remain reviewable modeling evidence | Unsafe stays forbidden and source allows remain prohibited | Advisory-review contract | Every marker is inventoried and reviewed in affected and sprawl scopes |
| Focused skill adds prompt bloat to unrelated work | Main skill routes; detailed procedure stays one reference hop away | Existing focused skills retain authority | `skills/clippy/SKILL.md` | Unrelated worker and coordination tasks do not load the Clippy reference |

## 9 Deterministic Validation

Acceptance requires:

1. every skill frontmatter contains only `name` and `description`;
2. `clippy` matches its directory and has a mutually exclusive trigger from
   ordinary worker fixes, Rust modeling, and sprawl review;
3. its interface prompt invokes `$surgeist-agent:clippy`;
4. every relative skill and reference path resolves in source and installed
   plugin layouts;
5. workflow and skill-maintenance route policy work to the focused owner while
   sprawl review remains governed solely by its own skill and consults only the
   Clippy maintenance reference;
6. the parent sprawl profile may spawn only the dedicated leaf profile, the
   leaf profile cannot spawn, the parent can write only its canonical report,
   and every other custom profile remains non-recursive;
7. all skills pass the installed `skill-creator` validator;
8. all skills contain no unresolved placeholders, stale skill names, or
   contradictory authority;
9. classification traces prove Required diagnostics must be fixed, Advisory
   occurrences are changed or marked reviewed, Disabled lints live only in
   central policy, and Pending blocks adoption;
10. an initial-baseline trace inventories `all`, `pedantic`, `restriction`, and
    every explicitly requested out-of-group lint across the exact matrix and
    rejects adoption while any lint or scope remains Pending;
11. a steady-state trace reuses settled classifications for ordinary source
    work, while a toolchain catalog diff reevaluates only added, removed,
    renamed, regrouped, or behaviorally changed lints;
12. repository-wide search confirms every active command and decision surface,
    including worker, review, sprawl, canonical gate, invariants, rubrics,
    handoff contract, `AGENTS.md`, and README, uses the same classes and
    review-marker semantics, contains no hardcoded function-length rule, and
    leaves historical retained evidence unchanged;
13. the `CLEAN`, `REPORT`, `REPORT_WITH_ESCALATIONS`, and `BLOCKED` traces in
    clause `8` produce their exact path, digest, commit, `SPRAWL_REVIEWED`,
    versioning-base, and handoff decisions;
14. a synthetic report commit readback proves the reviewed-SHA parent and
    one-file diff checks without publishing or retaining that synthetic commit;
15. retained-evaluation schema validation proves exact heading order, complete
    catalog and classification coverage, non-overlapping scopes, reconciled
    diagnostics, command-to-resolution mappings, valid configuration ownership
    and candidate cleanup, class-valid markers and source allows, valid
    digests, and status-consistent Pending evidence;
16. retained-evaluation traces prove sole coordinator authorship, one-file
    parentage, and staleness after every named relevant input change;
17. a configuration-resolution trace records the command working directory,
    process-level `CLIPPY_CONF_DIR`, and every distinct
    `CARGO_MANIFEST_DIR` used by affected invocations, selects each search root
    in Clippy precedence order, inventories every distinct root and filesystem
    ancestor, and rejects command evidence when an unowned configuration is
    present in any chain;
18. a candidate-configuration trace uses one dedicated temporary directory,
    explicit `CLIPPY_CONF_DIR`, a normalized config digest, cleanup on success
    and failure, a final absence check, and exactly one invocation-owned
    candidate classification without creating a shared-root config;
19. the phase and parent/leaf traces in clause `8` produce their required
    decisions; and
20. a read-only evaluation trace against `surgeist-agent` records bounded
   structured evidence without changing source, manifests, lint settings, or
   the paused canonical lint strategy.

## 10 Anticipated SemVer

Adding a focused plugin skill is additive plugin guidance. It does not change
the Rust crate API or runtime behavior. Initiative completion is expected to
require a plugin and crate minor release under the existing synchronized
versioning policy, but the versioning skill owns the final classification after
the required whole-crate sprawl review.
