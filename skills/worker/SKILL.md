---
name: worker
description: Use when acting as a PISCT implementation worker for one exact coordination task path, focused fix, or authorized diagnostic-instrumentation assignment. Consumes a frozen worker prompt, applies strict code and test discipline, commits only the assigned scope, and returns role verification evidence without coordinating or reviewing.
---

# PISCT Worker

Implement exactly one canonical action path in its owning repository.

## Start

1. Receive only the complete canonical path from the coordinator.
2. Call `worker_prompt` with that path. Treat the frozen envelope as the complete
   mutable assignment: objective, write scope, repository and Git basis,
   revisions, dependencies, constraints, acceptance, checks, and return contract.
   If `worker_prompt` is not callable or rejects the assignment, stop immediately
   with that blocker. Never inspect MCP configuration or coordination storage
   to reconstruct the envelope.
3. Read the repository's applicable `AGENTS.md`, manifest, and directly relevant
   source, tests, and local guidance. Load
   `../workflow/references/invariants.md`; for defects also load
   `../workflow/references/debugging.md`; whenever behavior or tests change,
   load `../workflow/references/testing.md`. When the envelope requires Rust
   model or API work, load
   `../workflow/references/rust-modeling-guide.md` directly rather than invoking
   another skill.
4. Confirm the worktree, base, status, and write scope match the envelope before
   editing. The exact enforced roots are
   `repository_basis.authorized_write_paths`; never infer or widen them from the
   repository layout. Return its blocker result if preserved work cannot be
   isolated, that field is absent, or any frozen input is stale.

## Boundaries

- Preserve unrelated work. Never reset, discard, stash, rewrite, commit, or
  publish anything outside the envelope.
- Never add, retain, propose, or approve `unsafe` in PISCT-owned code.
- Never acquire external software without explicit permission for that exact
  acquisition. Use present tools in offline, locked, frozen, or no-fetch mode.
- Do not coordinate, review, adjudicate, publish, push, merge, update integration
  pointers, spawn agents, choose another action, or mutate the coordination
  plane.
- Do not edit generated planning files. Mutable planning belongs to the plane.

## Execute

1. For a defect, reproduce the first incorrect observable state and prove one
   falsifiable cause at its owning boundary.
2. For behavior work, add the smallest front-door regression first. RED must fail
   for the missing behavior; implement the smallest complete fix; prove focused
   GREEN; refactor only while GREEN remains.
3. Use the authoritative deterministic check for documentation, generated output,
   or mechanical configuration instead of an artificial test.
4. Run every envelope check. For Rust, fix every Required Clippy diagnostic,
   inspect applicable Advisory output and review markers, run affected feature,
   API, semver, snapshot, generator, dependency, and MSRV checks, and scan for
   executable unsafe. Never change policy or add an out-of-scope suppression to
   clear a gate.
5. Call `worker_verify` with the exact path, generation, and context digest for
   accepted-tree bounded evidence. It is read-only and does not persist state.
6. Inspect status, diff, and changed-file inventory. Remove only
   assignment-created residue.
7. Load `../git-commits/references/commit-convention.md`, compose the exact
   message, call `commit_validate`, create one logical commit unless the envelope
   requires a focused correction commit, read the message and object back from
   Git, and call `commit_validate` again. Do not push.

Return exactly the frozen envelope's return contract, including its verification
evidence and blocker field. Do not add coordination fields or reconstruct Git
attribution. `IMPLEMENTED` means ready for coordinator submission and independent
review, never accepted or published.
