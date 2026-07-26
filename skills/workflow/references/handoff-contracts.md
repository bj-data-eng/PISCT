# Surgeist Handoff Contracts

## Contents

1. Handoff rules
2. Root-to-crate work directive
3. Worker result inside one repository
4. Crate candidate report
5. Blocker report
6. Root promotion report
7. Validation rules

## 1. Handoff Rules

- A handoff transfers a bounded contract and evidence, not conversational history.
- Use stable repository identities, full Git SHAs, exact commands, and stable handoff IDs. Include an absolute repository path when sender and receiver share a filesystem; otherwise include the authoritative remote URL.
- Root sends leaf implementation to a coordinator or worker whose assignment names that leaf as its owning repository and grants it write scope inside the immutable coordinator envelope. The execution surface may be a standalone Codex project, another task, or an authorized parent workspace; merely naming a leaf directory never transfers repository ownership.
- A leaf returns a published candidate; it never changes root pointers or sibling code.
- Root may coordinate independent leaf directives concurrently. Each leaf still runs its own complete task, review, landing, and publication gate; task-level concurrency is allowed only under the checkout, isolation, and dependency rules in `canonical-gate.md` and `$surgeist-agent:coordination`.
- Root chooses compatibility pins deliberately. A pointer need not follow every later leaf commit, but the selected SHA must remain fetchable and reviewed.
- If cross-project messaging is unavailable, produce the complete directive/report for the receiving coordinator. Do not cross the repository boundary as a workaround.

### Coordination Plane Recording

Use a coordination run only when work crosses project boundaries. Any participating
project may own the run; ownership records responsibility for the run and grants no
root authority over ordinary project work. The owner and every participant must be
registered in the run's workspace. Root/intercrate coordination therefore
registers root and all participating leaves as separate projects in one shared
coordination workspace. Do not create a run for crate-local task scheduling.

The exact directive, candidate, blocker, or promotion contract below remains the
durable semantic payload. The plane indexes its stable handoff ID, issuer,
recipient, lifecycle, blocker, report artifact reference, and immutable candidate
SHA; it does not replace the contract text.

1. Create and activate the run with explicitly ordered participants only after the
   cross-project scope and ownership are known.
2. Record a directive with `issue_handoff`, using its stable handoff ID and durable
   artifact reference. The recipient independently validates the contract before
   beginning its own project cycle.
3. Use `set_handoff_blocked` for a genuine reversible blocker without rewriting the
   handoff lifecycle. Clear it only after the recorded resolution is verified.
4. After the recipient has published and remotely verified its candidate, record
   the full commit ID and report artifact with `publish_candidate`.
5. The receiving coordinator validates the candidate under clause `7` before using
   `set_handoff_state` to accept, reject, integrate, or supersede it. A projection
   state never substitutes for candidate fetchability, Git ancestry, review, or
   command evidence.
6. Complete the coordination run only when every required handoff has reached its
   contractually final state. Root integration remains a separate root-owned cycle
   unless it was already inside the immutable coordinator envelope.

## 2. Root-To-Crate Work Directive

Use this exact shape:

```text
SURGEIST_HANDOFF: WORK_DIRECTIVE
handoff_id: <stable-id>
status: READY_TO_START

issuer_repository: <root repository identity and absolute path when shared>
issuer_base_sha: <full root SHA>
owning_repository: <leaf repository identity and absolute path when shared>
owning_crate: <crate name>
target_branch: main
authority_remote: <remote configured by local main upstream>
authority_remote_url: <recorded URL>
publication_required: true
coordinator_envelope: <fixed user-defined/discussed goal, repositories, deliverables, and allowed mutation classes>

objective: <observable outcome>
source_specification: <absolute path, reviewed revision, and exact clause numbers; or none only for an eligible one-task brief>
source_sequence: <absolute path, reviewed revision, and exact cycle entry; or none only for an eligible one-task brief>
requested_cycle_path: <complete canonical hierarchy cycle path>
crate_cycle_plan_required: <yes, or no only for an eligible one-task brief>
expected_leaf_base: <full SHA or current remote main>
root_compatibility_pins: <relevant crate=SHA entries>

owned_scope:
- <leaf-owned API/module/behavior>

excluded_scope:
- <root/sibling work the leaf must not perform>

required_contract:
- <public front-door types/functions/events/errors>

acceptance_criteria:
- <observable criterion>

required_evidence:
- <focused RED/GREEN behavior evidence>
- <exact crate commands and feature matrix>
- cycle-plan review CLEAN | not required for one-task brief
- task review CLEAN
- holistic review CLEAN for exact cycle range
- whole-crate sprawl review `CLEAN` or published valid `REPORT` when this closes
  the initiative
- clean local main == authority tracking ref == observed remote main

api_classification_expected: <additive|breaking|internal-only|to-determine>
dependency_feature_constraints: <constraints>
generated_artifact_rule: <owner and command, or none>
unsafe_policy: prohibited without exception

root_follow_up_expected:
- <pointer, adapter, API artifact, docs, integration tests>

return_contract: CRATE_CANDIDATE or BLOCKER
```

The directive must contain enough domain detail for the crate coordinator to write the current leaf cycle plan without rediscovering root's compatibility intent. Do not copy the root specification into the leaf. The crate coordinator still verifies assumptions against its source.

## 3. Worker Result Inside One Repository

Workers return this to their own coordinator:

```text
SURGEIST_TASK_RESULT
task_path: <complete canonical hierarchy task path, or brief id>
brief_sha256: <digest when using a one-task brief; otherwise not applicable>
status: IMPLEMENTED | BLOCKED
repository: <absolute path>
assignment_base_sha: <full SHA>
assignment_head_sha: <full SHA>
assignment_span: <full base SHA>..<full head SHA>
commits:
- <SHA subject>

red_evidence:
- <command, failing assertion/reason, exit status>
green_evidence:
- <command, result, exit status>
additional_checks:
- <command, result, exit status>

api_effect: <classification and entry points>
dependency_feature_effect: <none or details>
generated_artifact_effect: <none or details>
unsafe_check: none introduced or retained
diff_scope: <files and intent>
git_status: <exact short status>
blocker: <none or BLOCKER id>
```

`IMPLEMENTED` means ready for task review, not complete. The coordinator verifies evidence, appends the assignment span to the task's ordered range, and sends that exact ordered range to a separate reviewer.

## 4. Crate Candidate Report

Return this only after automated landing, push, remote readback, and cleanup:

```text
SURGEIST_HANDOFF: CRATE_CANDIDATE
handoff_id: <matching work directive id>
status: READY_FOR_ROOT

repository: <leaf repository identity and absolute path when shared>
crate: <crate name>
authority_remote: <remote configured by local main upstream>
authority_remote_url: <recorded URL>
branch: main
cycle_base_sha: <full final-base SHA>
cycle_head_sha: <full reviewed implementation-cycle head SHA>
candidate_sha: <cycle head, or initiative version-closure SHA when final>
remote_main_at_push_sha: <full remote tip accepted or observed by push>
remote_main_at_readback_sha: <full read-back tip; candidate or later descendant>
commits:
- <SHA subject>

objective_result: <what now works>
specification: <absolute path, reviewed revision, and exact clause numbers; or not applicable for a one-task brief>
implementation_sequence: <absolute path, reviewed revision, and cycle entry; or not applicable for a one-cycle single-repository initiative or one-task brief>
cycle_plan: <absolute path and reviewed revision, or one-task brief id and SHA-256 digest>
one_task_brief_text: <full normalized brief when used; otherwise not applicable>
task_ranges:
- <task id: [<full base>..<full head>, <optional later-fix base>..<full head>]>

behavior_evidence:
- <RED command and expected failure>
- <GREEN command and success>
final_checks:
- <exact command: PASS, exit 0>

reviews:
- specification: CLEAN | not required for one-task brief
- implementation sequence: CLEAN | not required for one-cycle single-repository initiative or one-task brief
- cycle plan: CLEAN | not required for one-task brief
- task <id>: CLEAN
- holistic <cycle_base..cycle_head>: CLEAN

public_api_effect: <additive|breaking|internal-only plus entry points>
dependency_feature_effect: <none or exact delta/matrix>
generated_artifact_effect: <none or root-owned follow-up>
docs_examples_effect: <none or details>
unsafe_check: no Surgeist-owned unsafe
initiative_sprawl_review:
  status: <not-final | CLEAN | REPORT>
  reviewed_sha: <full final-cycle candidate SHA or not applicable>
  parent_reviewer_id: <fresh parent ID or not applicable>
  leaf_reviewer_ids: <ordered fresh leaf IDs, none, or not applicable>
  report_path: <none for CLEAN, canonical committed path for REPORT, or not applicable>
  report_digest: <none for CLEAN, normalized SHA-256 for REPORT, or not applicable>
  report_commit: <none for CLEAN, full published SHA for REPORT, or not applicable>
  report_attribution: <none for CLEAN, initiative path for REPORT, or not applicable>
  report_publication_readback: <none for CLEAN, exact authority-main evidence for REPORT, or not applicable>
  escalations: <none or not applicable>
initiative_version:
  status: <not-final or versioned>
  previous: <version or not applicable>
  next: <version or not applicable>
  classification: <major|minor|patch|pre-1.0-incompatible|pre-1.0-compatible or not applicable>
  reason: <actual package impact or not applicable>
  closure_commit: <full SHA or not applicable>

publication_proof:
- working tree clean
- exact candidate SHA was pushed to or already present on remote main
- local main == authority tracking ref == observed remote main == <read-back SHA>
- candidate == or is an ancestor of <read-back SHA>
- every per-cycle temporary-resource-ledger entry safely removed

root_actions_required:
- <pointer update>
- <adapter/API artifact/docs/test work>

known_nonblocking_observations:
- <none or explicitly out-of-scope notes>
```

The cycle goal is complete at this point. The initiative is complete only when
its final candidate includes a valid whole-crate sprawl result and version
closure. `CLEAN` carries literal `none` report fields; `REPORT` carries its
published report evidence. A later descendant on leaf `main` does not replace
the immutable candidate. Root integration is a new root-owned cycle unless the
user's top-level request explicitly includes both and the root coordinator
remains active.

## 5. Blocker Report

Use a blocker instead of editing the wrong repo, introducing unsafe, guessing product behavior, or claiming partial completion:

```text
SURGEIST_HANDOFF: BLOCKER
handoff_id: <related id>
status: BLOCKED
reporting_repository: <absolute path>
owning_repository: <absolute path or external owner>
blocked_objective: <objective/task>

blocker_type: <boundary|scope-authority|requirements|git-state|merge-conflict|remote|remote-contention|tooling|unsafe-prohibition>
summary: <one sentence>
reproduction:
1. <step>
expected: <behavior>
observed: <behavior/error>
evidence:
- <file/API/command/output/SHA>
impact: <why safe progress cannot continue>
attempted_safe_resolution:
- <what was checked or retried>
required_resolution: <specific missing decision, contract, access, or upstream fix>
preserved_state: <branch/SHA/status and confirmation no unrelated work changed>
```

Do not present routine Git disposition choices as blockers. If the blocker belongs to a sibling crate, its report must be actionable without rediscovery.

## 6. Root Promotion Report

After root lands and publishes the integration cycle, emit:

```text
SURGEIST_HANDOFF: ROOT_PROMOTION
handoff_id: <root integration id>
status: COMPLETE

root_repository: <root repository identity and absolute path when shared>
root_cycle_base_sha: <full SHA>
root_cycle_head_sha: <full immutable root candidate SHA>
root_remote_main_at_readback_sha: <candidate or later descendant>
specification: <absolute path, reviewed revision, and exact clause numbers>
implementation_sequence: <absolute path, reviewed revision, and root cycle entry>
cycle_plan: <absolute reviewed root cycle-plan path and reviewed revision>
logical_commits:
- <SHA subject>
task_ranges:
- <task id: [<full base>..<full head>, <optional later-fix base>..<full head>]; or mechanical-root-integration range>
behavior_evidence:
- <RED/GREEN command and result, or not applicable for pointer-only work>

promoted_candidates:
- <crate>: <old pointer> -> <new exact candidate>; leaf main observed at <possibly later SHA>; candidate handoff <id>

root_owned_changes:
- <facade/adapter/artifact/docs/tests or pointer-only>
api_artifacts:
- <generator command and expected delta>
public_api_effect: <additive|breaking|internal-only plus entry points>
dependency_feature_effect: <none or exact delta/matrix>
docs_examples_effect: <none or details>
unsafe_check: no Surgeist-owned unsafe; <scan/compiler evidence>

root_checks:
- cargo check --workspace: PASS
- cargo test --workspace: PASS
- <configured warning-denied Required Clippy command>: PASS
- <configured non-denying Advisory Clippy command>: REVIEWED | none before adoption
- cargo fmt --check: PASS
- <configured full root API-artifact check from committed root policy>: PASS | NOT APPLICABLE with reason
- <additional configured checks>

reviews:
- specification: CLEAN
- implementation sequence: CLEAN
- cycle plan: CLEAN
- task <id>: CLEAN | not applicable for pointer-only work
- root integration: CLEAN | NOT CLEAN (authorized red: <finding-id>)
- holistic <root range>: CLEAN | NOT CLEAN (authorized red: <same finding-id>)

authorized_red: <not applicable, or user authorization + single finding id + exact waived command/failure>

publication_proof:
- root working tree clean
- root candidate <SHA> pushed to or reachable from remote main
- local main == authority tracking ref == observed remote main == <SHA or descendant>
- immutable root candidate gitlink for <crate> == <exact leaf candidate SHA>
- observed root-main gitlink for <crate> == <exact leaf candidate SHA>
- leaf candidate remains reachable after root readback
- every per-cycle temporary-resource-ledger entry safely removed

compatibility_result: <known-good set now pinned>
nonblocking_observations: <none or explicit list>
```

If a command is not applicable, replace `PASS` with `NOT APPLICABLE` and an evidence-based reason. A failure is never rendered as not applicable. For an explicit red pointer, use `status: COMPLETE_WITH_INTENTIONAL_RED_PIN`; set each affected review to `NOT CLEAN (authorized red: <finding-id>)`, keep exactly that finding in `authorized_red`, and record the coordinator's mapping from the user's authorization to the special state. Every other review/gate remains clean. Red authorization cannot waive unsafe, provenance, ownership, review execution, or publication.

## 7. Validation Rules

Reject a handoff as incomplete when any applies:

- a SHA is abbreviated, local-only, or not fetchable;
- the candidate is only on a feature branch;
- local/remote `main` equality was asserted without readback, or candidate ancestry was omitted when remote main later advanced;
- command names or results are summarized rather than listed;
- a required planning artifact path, reviewed revision, exact specification clauses, or sequence cycle entry is omitted;
- review says “approved with” an actionable issue, or actionable content appears under a `CLEAN` token;
- holistic review lacks the exact cycle range;
- a final-initiative candidate omits sprawl status, parent or leaf reviewer IDs,
  reviewed SHA, no-escalation result, or the status-valid report fields;
- a `CLEAN` candidate uses anything except literal `none` for report path,
  digest, commit, attribution, or publication readback;
- a `REPORT` candidate lacks the canonical path, normalized digest, published
  report commit, direct initiative attribution, or authority-main readback;
- public API, dependencies/features, generated artifacts, or unsafe status is omitted;
- required root follow-up or owning boundary is unclear;
- a per-cycle temporary-resource-ledger entry remains without a blocker;
- an intentional-red report lacks the exact `NOT CLEAN` review, single authorized finding, user authorization, and special-state mapping;
- an observation is actually an unresolved in-scope defect.

The receiving coordinator independently verifies high-impact claims before mutating its own repository.
