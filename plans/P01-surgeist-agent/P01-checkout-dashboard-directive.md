# P01 Checkout And Dashboard Directive

## 1 Authority

This project directive records the user-authorized requirement that
`surgeist-agent` use checkout terminology for occupied work and present the
coordination hierarchy through a denser workspace-first dashboard.
Initiative `P01/I07` owns the detailed design and implementation contract.

Plans and immutable specification revisions remain semantic authority. The
coordination ledger remains audit evidence, the projection remains
current-state authority, and Git remains commit authority.

## 2 Required Outcome

The server and plugin must use the ordinary resource meaning of check-out and
check-in:

1. checking out work reserves the first eligible pending task for execution;
2. checked-out work is unavailable to another assignment;
3. checking work in returns a checked-out or blocked task to pending;
4. blocking retains the coordinating workspace domain;
5. completion clears the coordinating workspace domain; and
6. no timer, lease, worker identity, or recovery owner is introduced.

The final Rust API, MCP API, serialized state, event ledger, projection,
compact output, tests, documentation, skills, and profiles must use one
internally consistent checkout model. The existing P01 ledger must be upgraded
atomically so its historical meaning and current projection are preserved.

## 3 Dashboard Requirements

The dashboard must:

- display a current specification revision only as its canonical label, such
  as `V01`, with no revision count, `revision` text, or `Spec` prefix;
- display a checked-out task's human-facing status as `In Progress`;
- remove the complete `Next Eligible Work` surface;
- remove the top `Workspace | Project` scope toggle;
- make the left workspace rail an accordion whose projects collapse beneath
  their owning workspace;
- retain direct workspace and project scope selection in that rail;
- provide a dynamic `Collapse All` / `Expand All` control at the top of the
  rail, matching the main hierarchy control; and
- preserve unambiguous workspace-qualified project URLs and responsive,
  keyboard-accessible navigation.

## 4 Planning Document Convention

The canonical initiative document directory is:

```text
plans/Pnn-<project-slug>/initiatives/
```

Every Markdown planning document owned by a project, initiative, sequence,
cycle, or task uses ISO 2145 division numbering. The document title remains an
unnumbered H1 carrying its canonical hierarchy identity. Body divisions use
Arabic clause numbers (`1`, `2`, `3`), subdivisions append decimal components
(`3.1`, `3.2`, `3.2.1`), each level starts at `1` and advances
consecutively, and no designation has a leading zero or terminal full stop.

Clause numbers are document structure and citation anchors only. They do not
create telemetry entities, replace `P/I/S/C/T/V` paths, or permit mnemonic
section identifiers such as `I07-M1` or `I07-S1`.

## 5 Boundaries

- Do not add a lease, timeout, expiration, transient worker ID, reclaim
  command, or ownership-recovery protocol.
- Do not retain old check-in/check-out MCP tools, Rust aliases, serialized
  variants, status values, field names, documentation, or dual behavior.
- Do not delete, truncate, or replace the installed P01 workspace.
- Do not change hierarchy paths, deterministic eligibility, dependency rules,
  Git attribution, revision publication, workspace purge, history import
  semantics, coordination runs, handoffs, candidates, or dashboard routing.
- Do not remove `WorkQueue.next` or change its deterministic API meaning; only
  remove the dedicated dashboard surface.
- Do not add a runtime, Cargo, or committed npm dependency, cloud path,
  authentication, authorization, CI workflow, Git hook, generator, or
  root-repository change. Real-browser verification uses only the
  already-installed Browser plugin's Playwright control and must not acquire a
  package or browser.

## 6 Evidence And Stop Condition

The requirement is satisfied only when focused tests prove:

- exact check-out and check-in transitions, ownership, event meanings,
  idempotent replay, dependency eligibility, compact output, and MCP schemas;
- an atomic, rollback-safe installed-ledger upgrade with stable event identity,
  ordering, timestamps, command IDs, and semantic replay;
- the absence of old public and serialized task-coordination vocabulary;
- exact dashboard revision labels, status text, removed surfaces and controls,
  workspace accordion behavior, collapse-all behavior, routing, keyboard
  semantics, responsive layout, and non-overlapping rendering; and
- one consistent instruction set across README, skills, and agent profiles.
- exact `initiatives/` path guidance and ISO 2145 clause numbering across the
  workflow, review, and handoff instructions that create or cite planning
  documents.

The reviewed implementation must then pass the complete repository gate,
holistic review, post-initiative sprawl review, SemVer closure, publication,
plugin installation, installed MCP readback, and live dashboard verification.
