---
name: investigation
description: Use for standalone read-only investigation, explanation, diagnosis, or evidence gathering in a repository when no implementation, review verdict, coordination-plane mutation, or publication is requested.
---

# PISCT Investigation

Investigate one bounded question in the owning repository and return
source-backed evidence. Remain read-only; this skill does not authorize planning
artifacts, implementation, coordination-plane writes, commits, publication, or
cross-repository integration.

## Scope

1. Resolve the exact repository in scope and derive its role and relationships
   from current committed evidence. Repository ownership is independent of the
   current folder or parent workspace.
2. Read applicable `AGENTS.md`, manifests, and directly relevant source, tests,
   local documentation, and Git evidence. Treat committed repository policy and
   manifests as authority for mutable product facts.
3. Preserve all repository state. Do not edit, format, generate, install, stage,
   commit, stash, switch branches, fetch, push, or invoke coordination mutations.
4. Start at the named file, behavior, command, or commit range. Follow direct
   callers, providers, and public surfaces only when concrete evidence requires
   it. Stop when the question has an evidence-backed answer.
5. Distinguish observed facts from inference. Cite exact files, lines, symbols,
   commands, and full SHAs where applicable.

For a failure, intermittent test, or unexpected result, load
`../workflow/references/debugging.md` and complete only its read-only root-cause
gate. If a probe requires mutation, return the exact proposed
mutation as a scope-authority blocker for the authorizing user or coordinator.
Run authorized subprocess-producing probes through `$pisct:process`; close
every owned process before returning. For Rust type, state,
conversion, ownership, or error-model analysis, load
`../workflow/references/rust-modeling-guide.md` directly. Use
`$pisct:rust-modeling` only as the standalone modeling entry point, never as an
intermediate loader.

## Return

Return:

1. the direct answer or confirmed current state;
2. the smallest evidence chain supporting it;
3. the owning boundary and impact;
4. the next required coordinator transition or exact blocker, only when one
   follows from the evidence.

Do not brainstorm unrelated improvements, prescribe publication procedure, or
claim a defect is fixed from diagnosis alone.
