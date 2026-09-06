---
name: clippy
description: Use only for a Rust repository when creating, evaluating, adopting, comparing, or revising its Clippy baseline; classifying lints; retaining a per-package evaluation; or auditing a Rust/Clippy toolchain change. Do not use for general PISCT coordination, an ordinary warning fix, Rust modeling decision, correctness review, or architectural verdict.
---

# PISCT Clippy Policy

Maintain one explicit lint policy without confusing contextual advice with
invariant violations. Load
[references/policy-maintenance.md](references/policy-maintenance.md) and follow
the procedure matching the authorized scope:

- initial catalog and baseline;
- revision-exact package evaluation and retained report;
- steady-state Required and Advisory handling;
- toolchain, catalog, or source-scope comparison; or
- separately planned policy migration.

## Boundary

- Only explicit caller authority for lint-policy work may classify lints, change
  settings, or add review markers. Ordinary implementation, correctness review,
  and architectural review remain with their focused skills and reuse adopted
  policy.
- `unsafe_code = "forbid"` is outside lint classes. Executable owned unsafe
  always blocks and cannot be reviewed, disabled, or migrated.
- Use installed tools offline and locked. Never run `cargo clippy --fix` or
  acquire a toolchain, component, dependency, or parser without exact permission.
- Run authorized commands through `$pisct:process`; prove owned cleanup before
  returning.
- Read-only evaluation changes no tracked source, manifest, configuration,
  toolchain, generated artifact, or policy. Only the reference's disposable
  candidate config is implicit; retaining a report or changing policy requires
  separate caller authority for that exact destination or mutation.
- Accept no evidence until configuration ownership and precedence resolve. An
  unowned effective config blocks; Required, adopted Advisory, correctness, and
  architectural commands never use a candidate config.
- One package cannot establish a workspace baseline. Lint groups are inventory,
  never classes; no unclassified group member enters a warning-denied gate.

## Return

Return repository and evaluated SHA, toolchain/catalog identity, matrix,
Required and Advisory results, classification counts, Pending blockers,
configuration-resolution digest, candidate cleanup evidence, retained report
identity or `none`, freshness, and next caller-authorized action. Probe output
alone never proves adoption.
