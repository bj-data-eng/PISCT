# Surgeist Clippy Policy Maintenance

This reference owns initial baseline creation, per-crate evaluation, retained
evidence, steady-state use, and catalog-diff maintenance. The invoking
`../SKILL.md` owns the trigger and boundary.

## 1 Terms And Authority

Use only these policy classes:

| Class | Meaning | Allowed resolution |
| --- | --- | --- |
| `Required` | Every occurrence violates an invariant in the named scope | Change code |
| `Advisory` | Context determines whether the signal is useful | Change code or add one review marker |
| `Disabled` | The lint is not useful in the named scope | Central policy row with rationale |
| `Pending` | Evidence or decision authority is incomplete | Gather the named evidence; adoption remains blocked |

Scope is an explicit field. The same lint may differ between production and
tests only when the boundaries do not overlap and each rationale is concrete.
There is no `scoped` class, audit class, rejection class, or special historical
class.

The adopted Cargo and Clippy settings own current per-crate values. A future
universal Surgeist baseline may own shared minimum classifications only after
every affected crate has a current comparable evaluation. Local policy may be
stricter but cannot silently weaken a universal row.

`unsafe_code = "forbid"` is absolute and outside this table. No class, scope,
marker, command option, or policy migration can weaken it.

## 2 Initial Baseline

Create a baseline once for one exact clean Git revision and one exact active
toolchain:

1. Record repository path, authority remote, branch, full revision, workspace
   members, manifests, command authority, targets, feature combinations, and
   generated-Rust ownership.
2. Record exact `rustc`, Cargo, and Clippy versions and whether the toolchain
   comes from a checked-in file, environment override, directory override, or
   machine default.
3. Inventory every Cargo lint table, source lint attribute, central Disabled
   row, and review marker. For each Clippy command also inventory its complete
   configuration resolution under section `3`.
4. Run the repository's current Required and Advisory commands when adopted.
5. Probe `all`, `pedantic`, and `restriction` separately as non-denying runs,
   plus every explicitly requested lint outside those groups.
6. Catalog `nursery`, `cargo`, and future groups. Probe one only when the owning
   scope requires it; never adopt a group implicitly.
7. Normalize the active Clippy lint and group catalog, sort by lint name and
   group membership, and record its SHA-256 digest.
8. Classify every catalog lint for the default scope and add only necessary
   non-overlapping scope rows.
9. Retain `Pending` when evidence is incomplete. Do not adopt the baseline until
   no Pending row remains.

Read documentation for the active Clippy version. For each lint, inspect every
unique diagnostic or a mechanically proven equivalent class, known conflicts,
target/feature effects, source markers, and interaction with crate boundaries
and Rust modeling. Diagnostic volume, style preference, migration effort, and
an agent's desire for clean output are not classification authority.

## 3 Probe Discipline

Run probes offline and locked through the repository's complete supported
matrix. Use Cargo structured diagnostics for aggregation. Keep compiler errors,
lint diagnostics, target, features, lint code, normalized message, and primary
source span distinct.

Before accepting a Clippy command, record:

1. the exact command working directory;
2. process-level `CLIPPY_CONF_DIR` or literal `unset`;
3. every distinct `CARGO_MANIFEST_DIR` supplied to affected Clippy
   invocations, or literal `unset`;
4. for each invocation, the first defined search root in Clippy precedence:
   `CLIPPY_CONF_DIR`, otherwise that invocation's `CARGO_MANIFEST_DIR`,
   otherwise the command working directory; and
5. every `clippy.toml` and `.clippy.toml` from each distinct selected root
   through filesystem root, in search order.

Classify each discovered config exactly once:

- `repository-owned`: retained by the exact evaluated Git revision;
- `invocation-owned candidate`: the one disposable file created below for one
  authorized non-denying candidate probe; or
- `unowned`: every other config.

Any unowned config in an effective chain blocks the command as retained
evaluation, Required, adopted Advisory, correctness-review, or sprawl-review
evidence. Do not edit, delete, rename, mask, or override it. The coordinator
must supply the same exact revision in a worktree whose effective chains contain
only repository-owned configuration or none, then rerun the command.

Required, adopted Advisory, correctness-review, and sprawl-review commands use
only repository-owned configuration or none. They never set a candidate
`CLIPPY_CONF_DIR` to manufacture a result.

When a non-denying evaluation must measure alternate candidate values, create
one fresh dedicated temporary directory, write its sole `clippy.toml` inside
that directory, and set `CLIPPY_CONF_DIR` to that exact directory for every
affected command. Install deterministic cleanup before the first command,
record the normalized config digest, and classify only that selected file as
`invocation-owned candidate`. Never create `clippy.toml` or `.clippy.toml`
directly in `${TMPDIR:-/tmp}`, another shared temporary root, a repository or
worktree ancestor, the home directory, or another unowned path. On success,
failure, cancellation, or interruption, reconcile and remove only the exact
dedicated directory, then prove it absent. Another config in any effective
chain remains unowned and blocking.

Deduplicate only identical lint code, normalized message, primary file, line,
column, target, and feature selection. Preserve occurrence count and every
unique site. Run groups and candidate sets separately so one noisy group cannot
hide another.

Read-only probes never use:

- `cargo clippy --fix`;
- source rewriting or formatting;
- `-D warnings`;
- blanket source attributes;
- repository manifest, Clippy, toolchain, or policy edits; or
- downloaded tooling.

Run the adopted Required command separately. A missing required command,
toolchain component, catalog, target, feature, or repository input is a
blocker, not a reason to narrow the matrix.

## 4 Classification Rules

### 4.1 Required

Classify a lint Required only when every legitimate occurrence in the named
scope violates one stable invariant. Its warning-denied command must be clean.
A Required occurrence is fixed; it cannot receive a review marker.

If a valid occurrence exists, refine the scope or classify the applicable row
Advisory. Never leave a contradictory Required row and hide the site.

Lint groups do not inherit one class. A Required command may enable a group only
when every active member has an applicable Required row; otherwise enumerate
the classified Required lints. Broad `pedantic`, `nursery`, `restriction`, and
`cargo` probes remain non-denying evaluation or Advisory inputs.
`clippy::too_many_lines` is Advisory and cannot be promoted by enabling its
containing group in a Required command.

### 4.2 Advisory

Classify a lint Advisory when source context decides whether the signal is
useful. Its command is non-denying, but every new occurrence must be inspected
before applicable work completes.

For a real problem, change the code. For intentional preferable code, add one
narrow review marker:

```rust
#[expect(
    clippy::lint_name,
    reason = "Concrete local invariant or tradeoff that justifies this code"
)]
```

The reason names why the present design is better; it cannot say only that the
lint is noisy, inconvenient, stylistic, or wrong. The marker is modeling
evidence, not permission to stop thinking. Review the marker whenever affected
code changes and during whole-crate sprawl review.

`unfulfilled_lint_expectations` is Required. A stale marker therefore fails.

### 4.3 Disabled

Classify a lint Disabled only when it supplies no useful signal in the named
scope or directly conflicts with a selected rule or required semantics. Record
the lint, scope, and rationale in central policy. Do not scatter source
`#[allow]` attributes.

### 4.4 Pending

Pending is temporary evaluation state. Name the missing evidence or authority
and one resolving action. It cannot appear in adopted policy. A newly discovered
lint is Pending until classified; do not presume it is a source defect.

## 5 Retained Evaluation

Tracked evaluation is one structured coordination-plane document at its owning
canonical project or initiative action path. The coordinator is the sole author.
Start from the frozen accepted Git basis, finish every read-only probe before
editing, apply one typed section batch, validate it, and publish one immutable
revision. Do not write a planning file or dedicated report commit.

Use this exact section order:

1. `## 1 Scope`: `status: COMPLETE|PENDING`, `owner_path`, `repository`,
   `authority_remote`, `branch`, and `evaluated_sha`.
2. `## 2 Toolchain`: exact Rust, Cargo, and Clippy versions,
   `toolchain_provenance`, normalized catalog SHA-256 `catalog_digest`.
3. `## 3 Evaluation Matrix`: members, target/feature rows, every probe command
   and result, one `config_resolution_id` for each command row, and Required
   and Advisory command results or literal `none`.
4. `## 4 Policy Inputs`: each lint table, Clippy config, toolchain declaration,
   command authority, marker inventory, and source-allow inventory as
   `path|none`, normalized digest, and count where applicable.
   Add one row per `config_resolution_id` with command working directory,
   `CLIPPY_CONF_DIR`, every distinct `CARGO_MANIFEST_DIR`,
   precedence-selected roots, ordered config paths and ownership classes,
   selected config or `none`, and for an invocation-owned candidate its
   dedicated directory, normalized digest, and cleanup result `removed`.
5. `## 5 Catalog`: one row per active lint, or the prior/candidate union during
   comparison, with lint, groups, active default or `removed`, documentation
   identity, and comparison state.
6. `## 6 Diagnostics`: lint, scope, target/features, normalized message,
   occurrence count, and every unique primary site.
7. `## 7 Classifications`: one default row per current lint plus
   non-overlapping scope rows, with lint, scope, class, rationale, conflicts,
   and adoption verification.
8. `## 8 Review Markers`: lint, scope, path/line, non-empty reason, and
   current/stale result, or `None.`.
9. `## 9 Migration`: bounded code, configuration, and marker change classes
   required for adoption, or `None.`.
10. `## 10 Pending`: every Pending lint, missing authority, and resolving
    evidence, or `None.`.
11. `## 11 Freshness`: digests for source tree, toolchain/catalog, policy
    inputs, command matrix, target/features, and marker/allow inventory, plus
    one digest of the complete configuration-resolution table and candidate
    cleanup evidence.

Validation requires the exact section order; one value per scalar;
full Git SHAs; lowercase 64-character SHA-256 digests; and complete matrix
coverage. Every current lint has one default classification, scope rows do not
overlap, and every diagnostic maps to one applicable row. Required has no
marker. Advisory markers have a concrete reason. Disabled has no source allow.
Every command maps to one complete configuration-resolution row. Required and
adopted Advisory commands use only repository-owned config or none. A candidate
probe names at most one invocation-owned candidate file and proves cleanup
`removed`. Any unowned config, unresolved environment input, missing selected
root, incomplete chain, missing command mapping, or residual candidate
directory invalidates the report.
`COMPLETE` has no Pending row or stale marker and uses `None.` in section `10`.
`PENDING` has at least one matching row and cannot support adoption. Incomplete
catalog or matrix coverage is `BLOCKED` and produces no published revision.

Never retain raw compiler JSON, build artifacts, target directories, or copied
Clippy documentation.

## 6 Freshness And Comparison

A report is current only for its exact source tree, toolchain and provenance,
Cargo/Clippy configuration, workspace membership and inheritance, target and
feature matrix, command matrix, marker inventory, and source-allow inventory.
It is also exact to every recorded working directory, environment input,
selected root, effective configuration chain and ownership class, resolution
table digest, and candidate cleanup result. Before use, compare every descendant
through the policy-decision base and re-read those inputs. A relevant change
makes the revision stale. Unrelated documentation descendants do not.

Cross-crate comparison requires identical toolchain versions and
`catalog_digest`. Unlike catalogs remain Pending until evaluated against one
chosen candidate toolchain.

## 7 Steady-State Work

After adoption:

- ordinary source changes reuse settled classifications;
- Required diagnostics are fixed;
- new Advisory diagnostics are changed or marked reviewed;
- affected existing markers are reread;
- Disabled lints do not run in their named scope; and
- no ordinary worker or reviewer changes classifications or policy to clear
  output.

Do not recreate the complete baseline for a task, cycle, initiative,
dependency update, or sprawl review.

## 8 Catalog And Scope Changes

A deliberate Rust or Clippy update compares the prior and candidate catalogs.
Reevaluate only added, removed, renamed, regrouped, or behaviorally changed
lints and their affected crate scopes. Newly discovered or changed lints are
Pending until classified. Removed or renamed rows require an explicit policy
change rather than silent deletion.

A new target, feature matrix, crate type, or source scope reevaluates only rows
whose applicability changes. A previously Pending lint is resolved without
reopening unrelated settled rows.

## 9 Policy Transitions

The only adoption path is:

```text
catalog candidate
-> per-crate evaluation
-> cross-crate comparison when universal
-> Required | Advisory | Disabled
-> planned migration
-> clean Required command and fully reviewed Advisory evidence
-> adopted policy
```

Changing an adopted row repeats the affected evaluation and identifies prior
rationale, scope, markers/settings, and replacement evidence.

- Required -> Advisory: valid local occurrences prove context matters.
- Advisory -> Required: all legitimate occurrences can be removed and no
  marker remains.
- Advisory -> Disabled: the lint supplies no useful signal in scope.
- Disabled -> Advisory or Required: fresh documentation and diagnostics support
  the stronger class.

Pending is never adopted. `unsafe_code = "forbid"` has no transition.

## 10 Return And Blockers

Return repository, evaluated SHA, exact toolchain/catalog, matrix, Required and
Advisory results, classification counts, Pending blockers, report
path/digest/commit or `none`, freshness, and next legal transition.

Block on dirty retained-evaluation input, incomplete catalog or matrix,
unavailable required tooling, stale evidence, unlike cross-crate catalogs,
Pending adoption, unauthorized policy mutation, or any attempt to weaken
unsafe prohibition. Do not replace a blocker with a partial baseline.
