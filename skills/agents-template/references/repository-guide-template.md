# Surgeist Repository Guide Template

This reference owns the standard `AGENTS.md` layouts. Instantiate one layout;
never combine the root and leaf variants.

## Contents

- [Template Fields](#template-fields)
- [Leaf Layout](#leaf-layout)
- [Root Layout](#root-layout)
- [Specialization Rules](#specialization-rules)

## Template Fields

Fields use the bracketed names below only inside this reference. A completed
repository guide contains none of them.

| Field | Resolution |
| --- | --- |
| `[[repository-name]]` | Exact package and repository name from Git and `Cargo.toml`. |
| `[[leaf-domain-summary]]` | Concrete implementation and public-contract ownership proven by README and source. |
| `[[leaf-exclusions]]` | Nearest responsibilities owned by root, siblings, hosts, or callers. |
| `[[command-lines]]` | Commands supported by manifests or tracked task/CI configuration. |
| `[[command-notes]]` | Optional constraints required to interpret commands safely; remove when absent. |
| `[[crate-role-rows]]` | Current root workspace members and intended roles, reconciled with manifests and committed policy. |
| `[[architecture-boundaries]]` | Root-specific dependency and integration boundaries supported by current source. |
| `[[api-generator-commands]]` | Configured root generator commands, including check mode when present. |
| `[[root-command-lines]]` | Root verification commands supported by current manifests and tracked configuration. |
| `[[root-command-notes]]` | Optional root command constraints; remove when absent. |

Adjust grammar around a resolved field rather than preserving awkward template
syntax. Do not retain a field merely because its source cannot be established.
Report that source conflict instead.

## Leaf Layout

Use this layout for an independent `surgeist-*` repository.

````markdown
# [[repository-name]] Repository Guide

Use the installed standalone `surgeist-agent` skill for every task in this
repository. Select the task-appropriate role defined by that skill.

## Authority Split

This file is the leaf repository's committed discovery entry point. It owns the
mapping from mutable leaf facts to authoritative sources, the intended crate and
architecture boundary, and the configured local command inventory. The sources
named below own their current values.

The installed standalone `surgeist-agent` skill is the sole Surgeist workflow
authority. It owns scope control, planning, debugging and TDD,
worker/reviewer gates, external-software permission, the absolute unsafe
prohibition, Git landing and publication, and cross-repository handoffs. This
file does not redefine those workflows or grant authority to mutate, install,
commit, or publish.

Resolve an apparent conflict by domain: use this file and the sources below for
mutable repository facts; use the installed standalone skill for workflow.
Higher-priority user and system instructions still apply. Do not import another
general development workflow.

## Repository Identity And Ownership

`[[repository-name]]` is an independent leaf repository. It owns its manifest,
[[leaf-domain-summary]], public front door, focused tests and docs, commits, and
published `main` candidate.

Root `surgeist` owns the facade and public composition, cross-crate adapters,
root integration tests and tools, the gitlink, and the API generator and
artifacts. A parent workspace, Codex project, task, branch, or worktree does not
change repository ownership.

## Discover The Current Structure

Read these sources for current facts; do not substitute a cached root roster or
descriptive crate list for them.

| Fact | Authoritative source |
| --- | --- |
| Package identity, edition, MSRV, dependencies, features, and targets | `Cargo.toml` |
| Public front door | `src/lib.rs` and its reexports |
| Implemented behavior and crate boundary | `README.md` and `src/` |
| Focused verification | Tracked `#[cfg(test)]` modules and, when present, `tests/` and fixtures |
| Additional local commands | Cargo targets and features in `Cargo.toml` and `README.md`; task runner and CI when present |
| Root integration MSRV, repository URL, and compatible pin | Root `Cargo.toml`, root `.gitmodules`, and root's committed gitlink for `crates/[[repository-name]]`, when root integration is in scope |

When these sources disagree, report the exact paths and revisions. Do not guess,
silently update another document, or widen the task to reconcile them.

## Crate Boundary

`[[repository-name]]` owns [[leaf-domain-summary]]. It does not own
[[leaf-exclusions]].

Surgeist-to-Surgeist lowering and adapters belong to root. Sibling internals are
not this repository's surface.

## API Artifacts

Source in this repository is authoritative. Root `surgeist` owns the only API
generator and all generated API audit artifacts. This leaf carries no copies.

## Command Inventory

These commands describe local verification capability; the installed standalone
skill determines their exact gate, order, feature matrix, and whether
already-present tooling can run without unauthorized acquisition.

```sh
[[command-lines]]
```

[[command-notes]]

Discovery is complete when the owning repository, public front door, dependency
and feature facts, verification sources, API-artifact owner, and applicable
command inventory are identified from the sources above.
````

## Root Layout

Use this layout for the root `surgeist` facade and integration repository.

````markdown
# Surgeist Root Repository Guide

Use the installed standalone `surgeist-agent` skill for every task in this
repository. Select the task-appropriate role defined by that skill.

## Authority Split

This file is the root repository's committed discovery entry point. It owns the
mapping from facts to authoritative sources, the intended ownership and
architecture boundaries, and the configured root command inventory. The sources
named below own their current values.

The installed standalone `surgeist-agent` skill is the sole Surgeist workflow
authority. It owns scope control, planning, debugging and TDD,
worker/reviewer gates, external-software permission, the absolute unsafe
prohibition, Git landing and publication, handoffs, and submodule promotion.
This file does not redefine those procedures or grant authority to mutate,
install, commit, or publish.

Resolve an apparent conflict by domain: use this file and the sources below for
mutable repository facts; use the installed standalone skill for workflow.
Higher-priority user and system instructions still apply. Do not import another
general development workflow.

## Repository Identity And Ownership

This repository has two roles:

- the root `surgeist` facade crate in `src/`;
- the integration workspace that pins independent `surgeist-*` repositories as
  Git submodules under `crates/`.

Root owns the facade and public composition surface, Surgeist-to-Surgeist
adapters, workspace wiring, gitlinks, cross-crate plans, root integration tests
and tools, source-derived API artifacts, and whole-workspace verification.

Each leaf repository owns its domain implementation, manifest, public front
door, focused tests, docs, commits, and published candidate. A parent workspace,
Codex project, task, branch, or worktree does not change repository ownership.
Root may inspect leaf source for integration but does not implement leaf code.

## Discover The Current Structure

Read these sources in order. Do not substitute a cached roster or a descriptive
README list for them. In this file, `<crate>` means the exact leaf package name
from a `crates/<crate>` workspace member in root `Cargo.toml`.

| Fact | Authoritative source |
| --- | --- |
| Root package, MSRV, facade dependencies, features, workspace members | root `Cargo.toml` |
| Leaf repository paths and authoritative URLs | `.gitmodules` |
| Compatible leaf revisions currently selected by root | committed gitlinks; inspect with `git submodule status --recursive` |
| Leaf package identity, actual dependencies, and features | pinned `crates/<crate>/Cargo.toml` |
| Leaf role, front door, and crate-specific commands | pinned leaf `AGENTS.md`, `src/lib.rs`, README/task runner, and CI |
| Root public facade | `src/lib.rs` and its reexports |
| Root API generator and generated audit artifacts | `api/generator/`, `api/public-api.txt`, and `api/crates/` |
| Root-owned integration helpers | `dev/` and `tools/` manifests and source |

When these sources disagree, report the exact paths and pinned revisions. Do not
guess, silently update another document, or widen the task to reconcile them.

## Crate Roles

These are the intended ownership boundaries; manifests and source at the pinned
revisions provide the current implementation facts.

| Crate | Owns |
| --- | --- |
[[crate-role-rows]]

Add or repurpose a crate only for a durable API and ownership boundary. Update
this table in the same authorized architecture change.

## Architecture Boundaries

[[architecture-boundaries]]

## API Artifacts

Source is authoritative; files under `api/` are generated audit artifacts. The
root owns the only API generator and all generated API artifacts. Leaf
repositories must not carry copies.

Configured root commands are:

```sh
[[api-generator-commands]]
```

Refresh artifacts only after the owning leaf source is committed, published,
and visible at the root gitlink. Commit generated deltas in root with the
integration change that exposed their source. Never hand-edit generated
artifacts.

## Root Command Inventory

These commands describe root verification capability; the installed standalone
skill decides their exact gate, order, feature matrix, and whether
already-present tooling can run without unauthorized acquisition.

```sh
[[root-command-lines]]
```

[[root-command-notes]]

Derive package-specific and feature-specific checks from the pinned owning
manifest and policy. Discovery is complete when the owning repository, pinned
revision, public entry point, dependency and feature facts, generated-artifact
owner, and applicable command inventory are identified without inventing policy.
````

## Specialization Rules

- Keep the headings and order. Add detail inside the nearest owning section.
- A specialized leaf may expand `Crate Boundary`, command variants, portability,
  trust, or generated-input constraints when current source requires them.
- Do not add plan status, task checklists, reviewer procedure, coordination-plane
  state, branch policy, or copied workflow gates.
- Do not copy a root crate roster into a leaf guide.
- Adapt source-table rows when a listed fact is genuinely absent or another
  tracked source is authoritative; never claim a source provides a fact it does
  not contain.
- Do not name a command, path, feature, target, or artifact that is absent from
  the repository's current authoritative sources.
