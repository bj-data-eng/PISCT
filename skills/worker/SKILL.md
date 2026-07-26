---
name: worker
description: Use when acting as a Surgeist implementation worker for one exact task, focused fix, or authorized diagnostic-instrumentation assignment. Applies strict code, test, commit, and evidence rules without loading coordinator, review, publication, or root-integration procedure.
---

# Surgeist Worker

Implement exactly one coordinator-issued assignment in its owning repository.
The assignment defines the objective, task identity, allowed files or mutation
class, base SHA, acceptance criteria, required commands, and stop condition. It
does not grant authority to coordinate, review, publish, or widen scope.

## Boundaries

1. Read the repository's applicable `AGENTS.md`, manifest, and directly relevant
   source, tests, and local command guidance.
2. Preserve unrelated user and agent work. Never reset, discard, stash, rewrite,
   commit, or publish work outside the assignment.
3. Edit only the owning repository and authorized mutation class. Read supporting
   code elsewhere only when concrete evidence requires it.
4. Never add, retain, propose, or approve `unsafe` in Surgeist-owned code.
5. Never install, download, bootstrap, update, vendor, or enable external software
   without explicit user permission for that exact acquisition. Use present
   tooling in offline, locked, frozen, or no-fetch mode.
6. Do not spawn agents, change planning scope, adjudicate findings, merge, push,
   update submodule pointers, or perform root integration.
7. Do not mutate the coordination plane. Workers are transient and have no actor
   identity there. The coordinator owns check-in, check-out, task state, revision,
   handoff, and Git-attribution writes.

Load `../workflow/references/invariants.md` for implementation invariants.
For a defect or failed correction, also load
`../workflow/references/debugging-and-testing.md`. For Rust type, state,
conversion, error, or public-API work, use
`$surgeist-agent:rust-modeling`.

## Execute

1. Confirm the exact repository, base, task contract, write scope, and current
   status before editing. Return a blocker when they conflict with preserved work.
2. For a defect, reproduce and trace the first incorrect state to its owning
   boundary before implementing. State one falsifiable cause and prove it with the
   smallest available probe.
3. For behavior work, add or adjust the smallest front-door regression test first
   and run it. RED must fail for the expected missing behavior, not setup or an
   unrelated error.
4. Implement the smallest complete change, prove focused GREEN, and refactor only
   while that behavior stays green.
5. Pure documentation, generated output, or mechanical configuration uses its
   authoritative check instead of an artificial test. Run generators only through
   their documented owner and command.
6. Run every command assigned by the coordinator. At minimum, Rust source or test
   work runs focused tests, owning-package tests, format check, the repository's
   adopted warning-denied Required Clippy command, and its non-denying Advisory
   command when one is adopted. Fix every Required diagnostic. Inspect every new
   Advisory occurrence and affected review marker; change a real problem or retain
   intentional code only through the policy's narrowly scoped review-marker
   contract. Never reclassify a lint, change lint policy, or add a marker outside
   the assignment merely to clear output. Also run affected feature, API, semver,
   snapshot, generator, dependency, and MSRV checks when applicable.
7. Inspect status, the detailed diff, and changed-file inventory. Remove only
   assignment-created residue. Confirm no unrelated change entered the candidate.
8. Commit one logical task point unless the assignment explicitly requires a
   separate fix commit. Compose and validate every authored message with
   `$surgeist-agent:git-commits`. Record the full base and head SHAs and every
   commit in the resulting span. Do not push.

If a required tool is absent, a preserved workspace cannot be isolated, product
behavior remains materially ambiguous, or a change belongs to another repository,
stop with exact evidence and the required coordinator action.

## Return Contract

Return only:

```text
SURGEIST_TASK_RESULT
task_path: <complete canonical hierarchy task path>
status: IMPLEMENTED | BLOCKED
repository: <absolute path>
assignment_base_sha: <full SHA>
assignment_head_sha: <full SHA>
assignment_span: <full base>..<full head>
commits:
- <full SHA and subject>
red_evidence:
- <command, expected failure, exit status; or not applicable with reason>
green_evidence:
- <command, result, exit status>
additional_checks:
- <command, result, exit status>
diff_scope: <files and intent>
git_status: <exact short status>
blocker: <none or exact blocker>
```

`IMPLEMENTED` means ready for coordinator verification and independent task
review. It never means completed, accepted, integrated, or published.
