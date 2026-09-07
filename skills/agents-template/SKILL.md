---
name: agents-template
description: Create, normalize, or check a repository AGENTS.md against the project-agnostic PISCT repository-guide template while preserving an explicitly selected workflow and defaulting otherwise to standalone coordination. Does not invent mutable repository facts or silently opt into plane coordination.
---

# PISCT AGENTS.md Template

Create one repository-specific discovery guide whose facts come from the target
repository. The guide records authority, ownership, source-of-truth paths,
boundaries, and verified commands without assuming a language, package manager,
workspace topology, or integration model.

## Scope

- Use this skill only for an `AGENTS.md` in the explicitly scoped repository.
- Do not edit source, manifests, planning, generated artifacts, plugin policy,
  or another repository unless separately authorized.
- Preserve a workflow explicitly selected by the user, higher instructions, or
  committed repository policy. When none is selected, route complete delivery
  to `$pisct:coordination`. Never infer `$pisct:plane-coordination` from the
  presence of PISCT, a registered workspace, planning artifacts, or prior history.
- When the caller authorizes a commit, use `$pisct:git-commits` and follow its
  complete proposal and readback gate.
  This skill does not itself grant commit authority.

## Procedure

1. Resolve the exact Git repository and inspect its current status.
2. Read the nearest applicable instructions, repository manifests or package
   metadata, public entry points, README, tracked tests, task runner, CI, and
   configured check policy when present.
3. Identify any explicit repository workflow selection and preserve it unless
   the caller authorizes a routing change.
4. Load `references/repository-guide-template.md` and resolve every field from
   current source. Omit inapplicable rows instead of inventing placeholders.
5. Name every external repository or integration boundary only when current
   committed evidence establishes it and the guide needs it.
6. Validate every named path and command against the current tree. Preserve LF
   endings, one final newline, and no unresolved fields.

## Required Result

The completed guide must:

- identify one repository and its evidence-backed ownership boundary;
- distinguish committed repository facts from reusable PISCT skill guidance and
  any explicitly selected workflow;
- derive package, workspace, integration, generator, and deployment facts only
  when the current repository proves they apply;
- list only executable or source-supported commands; and
- avoid installation, mutation, commit, publication, or cross-repository
  authority not granted by the caller.

Report changed paths, the source used for every mutable fact class, validation
results, and any unresolved source conflict.
