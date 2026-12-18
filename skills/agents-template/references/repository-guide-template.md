# PISCT Repository Guide Template

This reference owns one project-agnostic `AGENTS.md` layout. Resolve its fields
from the current repository; never infer a package family, workspace topology,
integration repository, generator, deployment target, or language.

## Template Fields

Fields use the bracketed names below only inside this reference. A completed
repository guide contains none of them.

| Field | Resolution |
| --- | --- |
| `[[repository-name]]` | Exact repository or package name from current Git and manifest evidence. |
| `[[domain-summary]]` | Concrete implementation and public-contract ownership proven by README and source. |
| `[[boundary-exclusions]]` | Nearest responsibilities owned by callers, hosts, services, or separately scoped repositories. |
| `[[compatibility-policy]]` | Project decision established under `pisct:invariants`, Dependencies And Compatibility; supported contracts and versions, or explicitly none. |
| `[[administration-conventions]]` | Optional conventions `pisct:administration` reads: the tracker and its label dimensions, branch naming, merge and update method, required checks, readiness rule, scratch location, and recovery procedures the repository has adopted; omit the section when none is established. |
| `[[fact-rows]]` | Current authoritative source paths for identity, entry points, dependencies, checks, and generated artifacts when present. |
| `[[command-lines]]` | Commands supported by manifests or tracked task, check, or CI configuration. |
| `[[command-notes]]` | Optional constraints required to interpret commands safely; remove when absent. |
| `[[process-commands]]` | Optional source-backed long-running commands and their exact start, stop, and audit commands; omit the section when absent. |

Adjust grammar around a resolved field rather than preserving awkward template
syntax. Omit an inapplicable field. Report a source conflict instead of guessing.
An unknown compatibility decision is unresolved, not inapplicable.

## Repository Layout

````markdown
# [[repository-name]] Repository Guide

Use `pisct:coordination` for delivery coordination and the smallest focused
`pisct:<skill>` for focused work. Follow user instructions and repository policy.
This guide supplies current repository facts; it does not grant mutation,
installation, commit, publication, or cross-repository authority.

## Authority Split

This file is the repository's committed discovery entry point. It owns the
mapping from mutable repository facts to their authoritative sources, the
evidence-backed product boundary, configured command inventory, and
repository-specific requirements. PISCT skills supply reusable coordination and
engineering guidance. Higher-priority user and system instructions still apply.

## Repository Identity And Ownership

`[[repository-name]]` owns [[domain-summary]]. Repository placement in a parent
workspace, project, task, branch, or worktree does not transfer ownership.

## Discover The Current Structure

Read the sources below for current facts. Do not substitute cached assumptions
about language, packages, workspace members, repository relationships,
generators, deployment, or hosting.

| Fact | Authoritative source |
| --- | --- |
[[fact-rows]]

When sources disagree, report exact paths and revisions. Do not guess, silently
rewrite another authority, or widen the task to reconcile them.

## Product Boundary

`[[repository-name]]` owns [[domain-summary]]. It does not own
[[boundary-exclusions]].

For work involving another repository, resolve each repository's ownership from
its current committed policy and source. Inspecting another repository never
grants write authority there.

## Backward Compatibility

[[compatibility-policy]]

## Administration

[[administration-conventions]]

Include this section only when current repository evidence or the user
establishes the conventions. Record what the repository has adopted; never
import another repository's labels, branch rules, or merge method.

## Generated Artifacts

Identify generated artifacts, their source, owner, and authoritative refresh and
check commands only when current repository evidence proves they exist. Source
remains authoritative unless committed policy explicitly says otherwise. Never
hand-edit a generated artifact.

## Command Inventory

These commands describe current local verification capability. The assigned
scope and PISCT skill guidance select the verification tier. Agents run commands
externally with caller-authorized, already-present tooling.

```sh
[[command-lines]]
```

[[command-notes]]

## Long-Running Processes

[[process-commands]]

Include this section only when committed repository sources define the complete
start, stop, and audit commands. Never invent process-management commands or
infer them from command names.

Discovery is complete when ownership, product boundary, public entry points,
dependency facts, generated-artifact policy, verification sources, and the
applicable command inventory are established from current source.
````

## Specialization Rules

- Add a manifest, package, module, workspace, service, deployment, database, or
  generator row only when the repository contains authoritative evidence for it.
- Name another repository only when the current guide must express a proven
  ownership boundary; do not copy its mutable inventory.
- Preserve stricter local rules and configured checks without paraphrasing them
  into a competing workflow.
- Route delivery coordination to `pisct:coordination`; preserve repository
  requirements without inventing delivery machinery.
- Keep commands copyable and exact. Explain platform or feature constraints next
  to the command that requires them.
- Optional source-backed long-running commands must document start, stop, and
  audit commands together. Omit the section when any member is not established.
- For authorized noninteractive checks, use `pisct:process`; it owns its command
  group only. Never invent a supervisor or sweep unknown processes. Record a
  missing service shutdown procedure as a blocker rather than guessing one.
