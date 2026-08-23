---
name: clippy
description: Use only for a Rust repository when creating, evaluating, adopting, comparing, or revising its Clippy baseline; classifying lints; retaining a per-package evaluation; or auditing a Rust/Clippy toolchain change. Do not use for general PISCT coordination, an ordinary warning fix, Rust modeling decision, correctness review, or sprawl verdict.
---

# PISCT Clippy Policy

Maintain one explicit lint policy without confusing context-dependent advice
with invariant violations.

## Hold The Boundary

- Act only inside an explicitly authorized lint-policy scope. An ordinary
  worker or reviewer cannot reclassify a lint, change settings, or add a review
  marker merely to make output clean.
- Keep `unsafe_code = "forbid"` outside the Clippy classes. Executable unsafe
  always blocks and can never be marked reviewed or disabled.
- Use only already-installed tools, offline and locked where supported. Never
  run `cargo clippy --fix` or install a toolchain, component, dependency, or
  parser without exact permission.
- A read-only evaluation changes no repository source, manifest, configuration,
  toolchain, generated artifact, or policy. Its only permitted ephemeral input
  and optional retained mutation are the invocation-owned candidate config and
  coordinator-authored report defined by the reference.
- Accept no Clippy result until the reference's complete configuration
  resolution succeeds. An unowned effective configuration blocks. Required,
  adopted Advisory, correctness-review, and sprawl-review commands never use a
  candidate configuration.
- One package's evaluation cannot establish a workspace-wide baseline.
- A lint group is an inventory convenience, not a policy class. Never place
  unclassified `pedantic`, `nursery`, `restriction`, or `cargo` members behind
  a warning-denied Required gate. `clippy::too_many_lines` is Advisory and must
  not become Required through group-level configuration.

## Use Four Classes

| Class | Exact decision |
| --- | --- |
| **Required** | Every diagnostic violates an invariant and must be fixed. A review marker is illegal. |
| **Advisory** | Inspect every occurrence, then change code or mark the intentional occurrence reviewed. |
| **Disabled** | Do not run the lint in the named scope; central policy records why. |
| **Pending** | Evidence or authority is incomplete; baseline adoption is blocked. |

Scope is a field, not another class. No lint receives a special class from its
history, diagnostic count, category, or inconvenience.

For Advisory code that is intentional and preferable, use one narrowly scoped
review marker:

```rust
#[expect(
    clippy::lint_name,
    reason = "Concrete local invariant or tradeoff that justifies this code"
)]
```

Call this a **review marker**. Do not call it an exception, exemption,
suppression, or allowance. Source `allow` is not a policy substitute.
`unfulfilled_lint_expectations` is Required so stale markers fail.

## Select The Procedure

Load [references/policy-maintenance.md](references/policy-maintenance.md) for
the complete applicable procedure:

- **Initial baseline:** inventory and classify the exact active catalog once.
- **Per-package evaluation:** gather revision-exact evidence and, when tracked,
  retain the canonical report.
- **Steady-state work:** reuse settled classes; inspect new Advisory diagnostics
  and affected existing markers.
- **Toolchain or scope change:** diff catalogs or reevaluate only affected rows.
- **Policy migration:** use current reports and a separately planned
  implementation; never combine read-only evaluation and migration.

Ordinary implementation remains governed by `$pisct:worker`.
Correctness review remains governed by the exact role-specific PISCT review
skill. Whole-repository mechanical judgment remains governed by
`$pisct:sprawl-review`, which owns the small lint vocabulary it needs and does
not load this skill or its maintenance procedure.

## Require Exact Evidence

Begin with the repository, clean full Git revision, authority remote, manifests,
command and target/feature matrix, active Rust/Cargo/Clippy versions and
provenance, lint configuration, central Disabled rows, and source marker/allow
inventory. For every Clippy command also record its working directory,
process-level `CLIPPY_CONF_DIR`, affected invocations'
`CARGO_MANIFEST_DIR` values, precedence-selected roots, and complete
configuration chains and ownership classes. Use structured diagnostics and
preserve every unique primary site without placing raw unbounded output in
agent context.

Initial adoption rejects every Pending row. Ordinary source work does not
recreate the catalog. A deliberate toolchain update compares catalogs and
reevaluates only added, removed, renamed, regrouped, or behaviorally changed
lints. A new scope reevaluates only affected rows.

## Return

Return the repository and evaluated SHA, toolchain/catalog identity, applicable
matrix, Required and Advisory results, classification counts, Pending blockers,
configuration-resolution identities and digest, candidate cleanup evidence or
`none`, retained report path/digest/commit or `none`, freshness decision, and
the next legal transition. Do not claim adoption from probe output alone.
