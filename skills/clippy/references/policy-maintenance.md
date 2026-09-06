# PISCT Clippy Policy Maintenance

This reference owns baseline creation, evaluation, retained evidence,
steady-state use, catalog comparison, and policy transitions. The invoking skill
owns authorization and execution boundaries.

## Classes And Authority

| Class | Meaning | Legal resolution |
| --- | --- | --- |
| `Required` | Every occurrence violates one invariant in scope. | Fix code; warning-denied command must pass; no marker. |
| `Advisory` | Source context determines usefulness. | Fix code or add one narrow review marker. |
| `Disabled` | No useful signal in scope or conflicts with selected semantics. | Central row with concrete rationale; no source `allow`. |
| `Pending` | Evidence or authority is incomplete. | Name missing evidence and resolving action; adoption blocked. |

Scope is a field, not a class. Non-overlapping scopes may differ with concrete
rationale. History, diagnostic count, group, inconvenience, style preference,
and migration effort are not classification authority. Adopted Cargo/Clippy
settings own local values; a universal minimum requires current comparable
evaluation for every affected package. Local policy may be stricter.

`unsafe_code = "forbid"` has no class or transition and cannot be weakened.

An intentional Advisory site uses exactly one review marker:

```rust
#[expect(
    clippy::lint_name,
    reason = "Concrete local invariant or tradeoff that justifies this code"
)]
```

The reason explains why this design is preferable, not merely noisy or
inconvenient. `unfulfilled_lint_expectations` is Required so stale markers fail.

## Baseline And Probe Evidence

Create a baseline for one clean full Git revision and active toolchain:

1. Record repository, authority remote, branch/SHA, members, manifests, command
   authority, targets/features, and generated-Rust ownership.
2. Record exact Rust, Cargo, and Clippy versions and toolchain provenance.
3. Inventory Cargo lint tables, source attributes/allows, central Disabled rows,
   review markers, and every command's configuration resolution.
4. Run adopted Required and Advisory commands. Probe `all`, `pedantic`, and
   `restriction` separately and non-denying; inventory `nursery`, `cargo`, and
   future groups, probing only required scope. Never adopt a group implicitly.
5. Normalize the active lint/group catalog, sort it, record its SHA-256 digest,
   and classify every default row plus necessary non-overlapping scopes.
6. Retain `Pending` for missing evidence. Adoption requires none.

Use active-version documentation. Inspect every unique diagnostic or proven
equivalent class, conflicts, target/feature effects, markers, crate boundaries,
and modeling impact.

Run probes offline and locked through the supported matrix with structured
diagnostics. Preserve compiler errors separately and deduplicate only identical
lint code, normalized message, primary file/line/column, target, and feature;
retain counts and every unique site.

For every command record:

1. working directory;
2. process `CLIPPY_CONF_DIR` or `unset`;
3. distinct affected `CARGO_MANIFEST_DIR` values or `unset`;
4. the precedence-selected root for each invocation; and
5. every `clippy.toml` and `.clippy.toml` from that root through filesystem root.

Classify each effective config as repository-owned, the one invocation-owned
candidate, or unowned. Unowned config blocks retained evaluation and every
Required, adopted Advisory, correctness, or architectural command; never edit, mask, or
override it. Those commands use repository-owned configuration or none.

For an authorized non-denying candidate probe, create one dedicated disposable
directory containing its sole `clippy.toml`, set `CLIPPY_CONF_DIR` to it, record
the normalized digest, install cleanup before execution, and remove and prove
that exact directory absent on every exit. Never place candidate config at a
shared temp root, repository ancestor, home directory, or unowned path. Any
other config in the chain remains blocking.

Read-only probes never fix, rewrite, format, deny all warnings, add blanket
attributes, edit tracked policy/toolchain inputs, or download tools. Run the
adopted Required command separately. Missing tooling or matrix input is a
blocker, never permission to narrow evidence.

## Classification Rules

- **Required:** every legitimate site in the scope violates one stable
  invariant. If any valid site exists, refine the scope or use Advisory. Groups
  may be warning-denied only when every active member has a Required row;
  otherwise enumerate. `clippy::too_many_lines` remains Advisory.
- **Advisory:** inspect every new site. Fix real defects; mark only intentional
  preferable code. Reinspect affected markers after code changes and during
  whole-repository architectural review.
- **Disabled:** record lint, scope, and rationale centrally only when it supplies
  no signal or conflicts with required semantics.
- **Pending:** name missing evidence/authority and one resolution. Newly
  discovered lints begin Pending; adopted policy contains none.

## Retained Evaluation

Retain an evaluation only at the destination explicitly authorized by the
caller. Finish all read-only probes against the exact selected Git basis before
writing that report. The caller owns its artifact class, location, review,
commit, and publication cadence. If no report destination is authorized, return
the structured evaluation without writing it. Never create a parallel report,
planning file, or report commit merely because the evaluation exists.

Use this section order and content. Author heading names without embedded
numbers; the selected destination may supply numbering and exact locators:

1. `Scope`: status, owner path, repository, remote, branch, evaluated SHA.
2. `Toolchain`: versions, provenance, catalog digest.
3. `Evaluation Matrix`: members, targets/features, commands/results, each
   `config_resolution_id`, Required/Advisory result or `none`.
4. `Policy Inputs`: lint/config/toolchain/command authority and marker/allow
   paths, digests, counts; one complete config-resolution row per ID, including
   environment, selected roots, ordered configs/owners, candidate digest/cleanup.
5. `Catalog`: lint, groups, active/removed state, documentation identity,
   comparison state.
6. `Diagnostics`: lint, scope, target/features, normalized message, count,
   unique primary sites.
7. `Classifications`: default and non-overlapping scope rows with class,
   rationale, conflicts, adoption verification.
8. `Review Markers`: lint, scope, location, reason, current/stale; or `None.`
9. `Migration`: bounded code/config/marker change classes; or `None.`
10. `Pending`: missing authority and resolving evidence; or `None.`
11. `Freshness`: source, toolchain/catalog, policy, command/matrix,
    target/feature, marker/allow, configuration-resolution, and cleanup digests.

Require full SHAs, lowercase SHA-256 digests, one value per scalar, complete
matrix/catalog coverage, one default classification per active lint, no overlap,
and one applicable row per diagnostic. Every command maps to a complete owned
configuration row. Candidate evidence names at most one candidate and proves
cleanup. Unowned/unresolved config, missing roots or mappings, stale markers, or
residual candidate directories invalidate the report. `COMPLETE` has no Pending
and the Pending section is `None.`; `PENDING` has matching rows and cannot support
adoption. Incomplete catalog or matrix is `BLOCKED` and unpublished.

Never retain raw compiler JSON, build output, target directories, or copied
Clippy documentation.

## Freshness, Reuse, And Transitions

A report is current only for its source tree, toolchain/provenance, catalog,
Cargo/Clippy inputs, members, target/feature and command matrices, markers/allows,
configuration chains/owners, resolution digest, and cleanup evidence. Compare
all descendants through the policy-decision base; relevant change stales it.
Cross-package comparison requires identical toolchain and catalog digest.

Ordinary work reuses settled classes: fix Required, inspect new Advisory sites
and affected markers, and omit Disabled lints in their scope. It never recreates
the baseline or changes policy to clear output.

For toolchain/catalog change, reevaluate only added, removed, renamed, regrouped,
or behaviorally changed lints and affected scopes. New source scope reevaluates
only changed applicability. Removed/renamed rows require explicit policy change.

Adoption follows:

```text
catalog -> evaluation -> optional cross-package comparison
-> Required | Advisory | Disabled -> planned migration
-> clean Required and reviewed Advisory evidence -> adopted policy
```

Changing a row reevaluates the affected scope and records prior rationale,
settings/markers, and replacement evidence. Required becomes Advisory only when
valid sites prove context matters; Advisory becomes Required only with no valid
marker; Advisory becomes Disabled only with no useful signal; Disabled becomes
stronger only from fresh documentation and diagnostics. Pending is never adopted.

## Return And Blockers

Return repository/SHA, toolchain/catalog, matrix, Required/Advisory results,
class counts, Pending blockers, report identity or `none`, freshness, and next
caller-authorized action. Block on dirty input, incomplete catalog/matrix,
unavailable tooling, stale evidence, unlike comparison catalogs, Pending
adoption, unauthorized mutation, unowned config, or weakened unsafe policy.
Never replace a blocker with a partial baseline.
