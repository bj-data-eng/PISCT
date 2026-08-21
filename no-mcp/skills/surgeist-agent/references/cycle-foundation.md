# Cycle Foundation

## Definitions

- **Implementation change:** any change to Rust source, behavior-bearing tests, manifests, features, build or generator logic, generated outputs, snapshots, fixtures, facade adapters, or integration wiring. A mechanical submodule pointer move is handled by the root integration gate.
- **Specification:** the reviewed initiative-wide desired-state contract: resolved architecture, public API and type model, behavior and error matrices, and code/test outlines.
- **Implementation sequence:** the reviewed ordering contract for a multi-cycle or cross-repository initiative. It names cycle boundaries and dependencies but contains no executable task plans.
- **Cycle plan:** the reviewed, just-in-time executable contract for exactly one current cycle.
- **Planning packet:** the exact reviewed specification sections, required implementation-sequence entries, and current cycle plan supplied to a worker or reviewer. A one-task brief replaces this packet only under the exception in `planning-gate.md`.
- **Reviewed revision:** a planning artifact's path plus the normalized semantic-content SHA-256 inspected by its reviewer and its commit SHA when committed. For a cycle plan, hash normalized content after replacing the one Header status value with the literal `<administrative-status>`; record the actual status separately. Status-only transitions therefore preserve the reviewed semantic revision.
- **Cycle:** one bounded implementation effort in one repository, from its recorded base through any current-cycle planning changes, tasks, review fixes, and integration commits.
- **Cycle base:** the commit immediately before the cycle's changes on the final upstream base.
- **Cycle head:** the final reviewed commit that contains the cycle.
- **Exact cycle range:** `cycle_base..cycle_head`.
- **Task range:** an ordered list of one or more exact, non-overlapping full-SHA commit spans containing only one cycle-plan task's implementation and later fixes. The initial worker contributes one span; each later fix appends another. A task range may therefore be discontiguous and excludes intervening status commits and other tasks.
- **Clean review:** the canonical reviewer returned `CLEAN`, with no actionable finding and no material inspection limitation.
- **Candidate SHA:** the immutable, reviewed `cycle_head` delivered to the next coordinator.
- **Observed remote-main SHA:** the remote `main` tip at a named readback. It normally equals the candidate SHA; if later work landed concurrently, it may be a descendant.
- **Authority remote:** the remote configured by local `main@{upstream}`. Record its name, URL, upstream branch, and local tracking ref. Surgeist publishes to branch `main`; a differently configured upstream branch is a configuration blocker rather than an implicit retargeting.
- **Published:** the candidate was accepted by or is already reachable from the authority remote's `main`; after a fresh readback, local `main`, its authority tracking ref, and the observed remote-main SHA agree, and the candidate is equal to or an ancestor of that SHA.

The lifecycle is:

```text
INTAKE -> SCOPED
       -> SPEC_CLEAN (when persisted planning is required)
       -> SEQUENCE_CLEAN (when multi-cycle or cross-repository)
       -> CYCLE_PLAN_CLEAN
       -> TASK_CLEAN for every task
       -> CYCLE_CLEAN
       -> LANDED_ON_MAIN
       -> MAIN_GATES_GREEN
       -> REMOTE_VERIFIED
       -> HANDOFF or COMPLETE
```

No later state implies or excuses an earlier one.

## Intake And Isolation

1. Resolve every owning repository inside the immutable coordinator envelope. Root coordinates integration; a leaf implements its own code. A parent workspace supplies access but owns neither role merely by containing repositories.
2. Run status in every repository placed in scope. Record current branch, `HEAD`, upstream, and any pre-existing changes.
3. Resolve the authority remote from local `main@{upstream}` and require its upstream branch to be `main`. Record the remote name, URL, and tracking ref, then fetch that exact remote branch. Before a new cycle, require local `main` to equal the authority tracking ref unless differing commits have complete evidence from an unfinished verified cycle. Finish that prior publication first. Never mix unknown local commits into a new push.
4. Prefer the clean current `main` for one sequential cycle. Use an agent-owned `codex/` branch and worktree when the current workspace is dirty, parallel work truly requires isolation, or the user explicitly requested isolation.
5. Never move, discard, stash, commit, or publish unowned changes. If isolation cannot preserve them, report a blocker.
6. Record the canonical repository worktree that is authorized to land `main`; it may be used but is never a cleanup target. Record every temporary worktree, branch, safety ref, and provenance ref in a per-cycle resource ledger with unique resource ID, type, creator/coordinator, exact absolute path or ref, branch/starting SHA when applicable, creation command, expected contents, ownership-transfer state, and type-specific cleanup command.
7. Record the initial cycle base before creating or materially changing this initiative's planning artifacts or implementation commits.
8. Resolve the active planning packet from the explicit user request, reviewed artifact revisions, sequence state, and cycle-plan status. Never infer that unchecked boxes or the newest legacy filename make an artifact active.

Branches and worktrees do not change the completion contract. They are temporary execution mechanisms, never deliverables.

## Allowed Coordinator Edits

Only when the immutable coordinator envelope explicitly authorizes that artifact
class may a coordinator directly edit planning, requirements, workflow
documentation, or other non-code coordination material in its own repository.
Authorization for one document does not authorize another policy file, mirror,
script, tool, CI rule, or enforcement artifact. A coordinator may perform root's
mechanical pointer and configured generator operations only when root integration
is inside the same envelope.

Rust source, manifests, build logic, facade/adapters, behavior tests, and implementation-owned generated logic always use `surgeist-worker`. Independent review applies only to canonical planning artifacts and implementation/coding or root-integration ranges defined by `planning-gate.md`, `implementation-gate.md`, and `root-integration-gate.md`. Pure `AGENTS.md`, README, workflow-policy, reference, handoff, status-only, and other non-code documentation changes use the deterministic checks in `design-and-writing.md` without a reviewer. Direct edits never waive applicable verification, landing, or publication requirements.

## Genuine Blockers

Continue automatically unless one of these remains after safe investigation:

- unowned dirty state or unknown local commits cannot be isolated without risk;
- requirements contradict and materially different product behavior would result;
- a merge or rebase conflict requires an unprovided architecture/product decision;
- the required change would introduce `unsafe`;
- an upstream crate owns the missing contract and no in-scope workaround preserves boundaries;
- credentials, remote availability, or protected-branch policy prevents the required push after safe retry and read-only diagnosis;
- remote contention prevents a stable landing/readback after three full reconciliation attempts;
- pre-existing Surgeist-owned executable unsafe prevents the repository-wide unsafe gate;
- required tooling or platform capability is unavailable, no already-installed equivalent evidence exists, and the user has not explicitly authorized the exact external software installation.

Use the blocker handoff. Routine commit timing, branch disposal, merge method, push, or cleanup is never a blocker and never a user choice.
