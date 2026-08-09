# P08-C03 Parent Completion And Reauthoring Session State

## Header

- Cycle ID: P08-C03
- Owning repository: `surgeist-agent`
- Status: draft
- Cycle base: `8cb77c9b9e4143b75fe6d0a56fe723d88c12e6a1`
- Reviewed specification:
  `plans/specs/p08-extensible-hierarchy-and-issue-tracking.md`
- Specification revision: commit
  `d7661766bf0406561a9fcac8bba68e4504e31303`, normalized SHA-256
  `6d5306547a7de47185e1daa48c26b3f433895f99400b11309186a514759dbf04`
- Specification sections: P08-S01 parent outcome; lifecycle non-goals in
  P08-S02; P08-S03 through P08-S06; P08-S10; reauthoring rows in P08-S14;
  applicable P08-S17.3, P08-S18, P08-S19.1, and P08-S20; and P08-S21 clauses
  1 through 3.
- Reviewed sequence:
  `plans/sequences/p08-extensible-hierarchy-and-issue-tracking.md`
- Sequence revision: commit
  `2122eb794d6a129e97c56da083fb9823eb03f9fb`, normalized SHA-256
  `3536c270de9495ded9244493e803755cb4b8fe9bf42fed0c04f47e06c2f80764`
- Sequence entry: P08-C03, Parent completion and reauthoring session state.
- Bounded outcome: current accepted evidence determines whether each P/I/S/C
  parent is complete; one project-exclusive parent reauthoring session can be
  opened internally, checked out, used for strictly parent-scoped additive
  creation, read back, returned, replayed, rebuilt, and restored to its exact
  interrupted stage without exposing the incomplete public reopen tool.

## Boundary

### Current evidence

- Published C02 is remotely verified at
  `8cb77c9b9e4143b75fe6d0a56fe723d88c12e6a1`. Canonical v7 remains
  `sha256:7063e729b54fe0b53e255872e944299ecee145b40117b37f7fb1a26dd14d3124`
  and already contains the three parent-reauthoring relations plus reserved
  `candidate_origin` and `resume_stage` planning columns.
- The reauthoring relations are maintained only by bootstrap/rebuild/purge
  helpers. No semantic session identity, completion evaluator, open/return role
  event, reducer, receipt lookup, readback, or creation binding exists.
- `LifecycleStage::Complete` is terminal. Action selection recognizes no
  `reauthoring` stage, and accepted-action reopening is the narrower historical
  task-review recovery rather than structural parent extension.
- Completion is currently observable only at project scope. The accepted
  planning snapshot and non-invalidated action projection already contain the
  entity/action evidence needed to derive P/I/S/C completion without adding a
  mutable entity `complete` flag.
- `coordinator_create` validates one checked-out coordinator author action and
  allows general descendant authority. It does not distinguish an existing
  descendant from one created by a parent session, and entity-created events do
  not carry a reauthoring-session origin.
- C02 issues are independent, cursor-pinned, and accepted on archived entities.
  C03 lifecycle transitions must leave issue metadata/current/history/receipts
  byte-equivalent. Exact-v7 startup now validates strict global/workspace role
  sequences and deterministic issue replay before store publication.
- The compiled router has exactly 25 tools. `coordinator_reopen`, the required
  `reopen` status object, candidate publication/review reconciliation, dashboard
  reopen presentation, final 26-tool guidance, and raw final transport remain
  later-cycle work.

### Resolved decisions, constraints, and non-goals

- Add private `parent_reauthoring` for semantic session/completion/command/result
  types and private `lifecycle::reducer::parent_reauthoring` for strict replay.
  Keep low-level SQL in `parent_reauthoring_storage`; lifecycle remains an
  orchestration boundary rather than absorbing completion, scope, and reducer
  rules.
- `ParentReauthoringSessionId` is server-generated UUIDv7. Reopen generation is
  a positive signed-64-safe integer, begins at zero in readback when no session
  exists, and advances exactly once per successfully opened session on the exact
  parent. A normalized reason is nonempty, control-free UTF-8 up to 2,048 bytes.
- A private normalized open command binds actor workspace/incarnation, exact
  P/I/S/C parent path, expected reopen generation, reason, and deterministic
  request key. The stored receipt owns the original serialized result. Exact
  receipt lookup precedes mutable completion, generation, assignment, and active-
  session guards; a changed old request has no effect.
- Completion is derived in the same transaction from the current accepted
  snapshot and current non-invalidated action graph. Project requires stage
  `complete` and its current authorized-publication action accepted. Initiative
  requires all current descendant task implementation/review and cycle holistic
  actions plus that initiative's sprawl and SemVer actions accepted. Sequence
  requires at least one current task-bearing cycle and all descendant task and
  cycle-holistic actions accepted. Cycle requires at least one current task, all
  task implementation/review actions accepted, and its holistic action accepted.
  Archived, unknown, wrong-workspace, snapshot-absent, invalidated, empty, and
  task inputs are ineligible. Issue state is never consulted.
- Add the internal lifecycle stage `reauthoring` for the session author action
  and stage transition. Because existing action/status/prompt schemas carry the
  closed lifecycle-stage enum, add `LifecycleStageInput::Reauthoring` and update
  only directly coupled descriptors/oracles in C03. The 25-tool inventory is
  unchanged. The new `coordinator_reopen` method and required scoped `reopen`
  status object remain C04.
- Opening freezes the accepted snapshot identity/digest and observed project
  stage, creates one pending coordinator author action targeted at the exact
  parent, appends `parent_reauthoring_opened`, applies session/action/lifecycle
  projections, inserts the immutable receipt, and advances role metadata in one
  named immediate transaction. Replay validates recorded completion basis rather
  than re-evaluating later mutable evidence.
- At most one `authoring` or `candidate_review` session exists per project.
  Opening rejects any checked-out or blocked action in that project. Existing
  assignment/action/snapshot/Git evidence is paused only by stage selection and
  is never released, rewritten, or invalidated.
- Existing `coordinator_next` and `coordinator_prompt` may select/check out the
  internally opened session action. Reauthoring creation permits the reopened
  parent itself as a parent, or a descendant parent created by that same session.
  It rejects siblings, ancestors, tasks as parents, and every pre-existing
  descendant other than the reopened parent. Each successful create stores its
  session identity in the canonical entity-created event and reauthoring-entity
  projection in the same create transaction.
- A checked-out or blocked reauthoring author may use the existing return/release
  operation. One dedicated `parent_reauthoring_returned` role event returns the
  action, releases only its reservation, archives every session-created entity,
  retains their paths/codes as immutable retired history, marks the session
  returned, and restores the exact recorded interrupted stage atomically.
  Completed author, candidate-review, candidate acceptance, planning-review
  return, and resumed reconciliation remain C04.
- Rebuild and exact-v7 startup validate/decode/replay reauthoring events and
  compare projection/entity/receipt/action/lifecycle facts before publishing a
  store. Unknown variants, generation/stage/action/session/entity/receipt
  mismatches, cross-workspace links, noncontiguous sequences, or invalid return
  ordering fail `corrupt_ledger` without mutation.
- Returned history and receipts remain immutable. A later session on the same
  parent uses the next generation and a fresh session/action identity. Retired
  hierarchy codes are not reused because canonical allocation remains monotonic.
- Candidate snapshot publication/review/acceptance, replacement reconciliation,
  public reopen request/result, public reopen-status readback, dashboard work,
  final guidance, dependencies/features, root artifacts, and unsafe are out of
  scope. Preserve ignored user-owned `tmp/`; do not inspect, edit, stage, or
  publish it.

## Impacts

- Public MCP: no new method; exact tool inventory remains 25. The shared closed
  lifecycle-stage enum gains `reauthoring`, with directly coupled descriptor/help
  updates only. `coordinator_reopen` and scoped reopen status remain C04.
- Public Rust API: unchanged; session/completion/open/readback types remain
  private to coordination.
- Persistence: canonical v7 identity, digest, DDL, and v5/v6 migrations remain
  unchanged. Role and entity-created event vocabularies gain strict additive
  reauthoring data consumed by replay/startup admission.
- Existing evidence: accepted snapshots/actions, assignments, Git records,
  findings/reviews, issues, allocation history, and paused sibling work remain
  intact across open and return.
- Dependencies/features/MSRV/root/generated artifacts/dashboard/guidance:
  unchanged.
- Unsafe: prohibited in every Surgeist-owned Rust surface.

## Tasks

### P08-C03-T01. Derive closed parent completion and session contracts

- Files/area: new private `src/coordination/parent_reauthoring.rs`, minimal
  module wiring, lifecycle-stage domain/protocol conversion, focused completion
  and model tests, and directly coupled lifecycle-stage schema assertions.
- Intended outcome: one focused model owns session identity/state, reopen
  generation/reason/command/result/request key, completion reasons, readback,
  exact parent scope, and the evidence-backed P/I/S/C completion evaluator.
- RED evidence:
  - `completion_predicates_use_current_accepted_actions_for_each_parent_kind`
    fails because only project lifecycle completion exists;
  - `completion_rejects_empty_archived_invalidated_snapshot_absent_and_task`
    fails because no closed parent evaluator exists;
  - `parent_reauthoring_model_normalizes_reason_generation_and_request_keys`
    fails because no session model exists;
  - `reauthoring_stage_is_closed_without_adding_a_tool` fails because stage
    schemas omit `reauthoring` and the inventory remains pinned without it.
- Acceptance criteria:
  - actual accepted lifecycle fixtures prove P/I/S/C positive predicates and
    each missing current task/review/holistic/sprawl/SemVer/publication boundary;
  - snapshot membership and parsed hierarchy select current descendants without
    lexical prefix leakage; invalidated/historical actions never satisfy closure;
  - project/initiative/sequence/cycle with no required task-bearing branch is
    incomplete as specified; task, archived, foreign, unknown, and snapshot-
    absent inputs reject without mutation;
  - reason normalization covers ASCII/multibyte exact 2,048-byte bounds, CRLF,
    trimming, empty, first excess, and controls; generation rejects zero result
    and signed-64 overflow;
  - request-key framing distinguishes actor incarnation, path, generation, and
    normalized reason without JSON/key ambiguity;
  - `reauthoring` round-trips internal/persisted/protocol stage parsing while
    `resume_stage` still rejects it; tool inventory remains exactly 25;
  - no event, mutation, route, status field, schema, dependency, dashboard,
    root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring::tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::completion -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: published and remotely verified P08-C02.
- Intended commit: `feat(reopening): model parent completion and sessions`

### P08-C03-T02. Open and replay one parent session atomically

- Files/area: focused reauthoring mutation/orchestration service,
  `parent_reauthoring_storage.rs`, new
  `lifecycle/reducer/parent_reauthoring.rs`, minimal lifecycle/event/transaction
  dispatch, and focused opening/replay tests.
- Intended outcome: a private open boundary commits one frozen session, author
  action, lifecycle transition, exact receipt, and role event; it recovers exact
  retries and replays/restarts/rebuilds without re-evaluating mutable evidence.
- RED evidence:
  - `open_commits_session_action_stage_receipt_and_role_sequence_atomically`;
  - `open_retry_is_byte_equal_and_changed_or_stale_intent_has_no_effect`;
  - `open_rejects_active_session_and_checked_out_or_blocked_project_action`;
  - `child_completion_can_pause_a_later_sibling_stage_without_rewriting_it`;
  - `open_interruption_lost_ack_restart_and_rebuild_are_deterministic`;
  - `open_replay_rejects_identity_completion_stage_action_and_receipt_drift`
    each fails for absent production behavior.
- Acceptance criteria:
  - receipt lookup precedes current generation/completion/session/assignment
    guards and returns the original serialized result after checkout or later
    state progress; changed old intent writes nothing;
  - open rechecks exact active entity, accepted snapshot/digest, completion,
    generation, project stage, and exclusion guards inside one writer/immediate
    transaction;
  - success advances the exact parent generation once, creates fresh UUIDv7
    session/action identities, stores state `authoring`, records opened/last
    sequences, moves observed stage to `reauthoring`, and changes no allocation
    or issue cursor;
  - a completed C/S/I may pause a project at a later sibling-driven lifecycle
    stage; all unrelated actions/assignments/Git/review/finding/issue evidence is
    byte-equivalent and becomes merely non-current by stage selection;
  - second active session, checked-out/blocked project action, incomplete parent,
    archived/task/wrong-workspace path, stale generation, overflow, or backend
    interruption has no partial effect;
  - before-commit failure rolls back all facts; commit-before-response exact
    retry returns the receipt; restart and full rebuild reproduce session/action/
    lifecycle/receipt state exactly;
  - startup/replay validates strict role sequence, event/command digest, actor and
    workspace binding, parent/project identity/path/kind, frozen completion basis,
    generation, stage, action, state, and receipt before applying;
  - existing issue/startup/migration/rebuild suites remain green; no create/
    return/public route/status/dashboard/dependency/root/unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::opening -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::issue_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::database_family::tests -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C03-T01.
- Intended commit: `feat(reopening): persist atomic parent sessions`

### P08-C03-T03. Enforce checked-out parent scope and creation provenance

- Files/area: action selection/context/prompt boundaries, coordinator-create
  authorization, canonical entity-created event/store replay, reauthoring entity
  storage helpers, direct MCP/store tests, and only directly coupled descriptor
  fingerprints caused by the new lifecycle stage.
- Intended outcome: an internally opened author action can be selected and
  checked out normally, but creation authority is limited to the reopened parent
  and parents created by the same session; every created entity retains session
  provenance for replay and later retirement.
- RED evidence:
  - `reauthoring_action_is_the_only_current_checkout_and_prompt_scope`;
  - `reauthoring_create_allows_exact_parent_and_same_session_descendants`;
  - `reauthoring_create_rejects_preexisting_descendant_sibling_ancestor_and_task_parent`;
  - `created_entities_persist_session_provenance_across_retry_restart_and_rebuild`;
  - `reauthoring_create_interruption_never_splits_entity_and_session_projection`
    each fails because selection and creation know no session.
- Acceptance criteria:
  - `coordinator_next` at project or reopened parent selects only the session
    author; prompt/assignment stage is `reauthoring`, target is the exact parent,
    and context digest freezes session/generation/base snapshot/stage/scope;
  - checkout is one existing atomic assignment transition and makes another open
    attempt fail the checked-out exclusion without disturbing the assignment;
  - P/I/S/C sessions may allocate only valid child kinds beneath the exact parent
    or a same-session-created non-task descendant; pre-existing descendants other
    than the reopened parent never become authority merely by ancestry;
  - the canonical entity-created event carries an optional strict session origin;
    initial authoring events remain byte-compatible and session-origin replay
    validates workspace/path/entity/kind and active author authority;
  - entity allocation, planning event, document/revision bootstrap, allocation
    cursor/receipt, and reauthoring-entity row commit or roll back together;
    exact coordinator-create retry does not duplicate provenance;
  - restart/rebuild reproduce session-created identities in creation order;
    corruption or cross-session/cross-workspace binding fails closed;
  - issue state/cursor and all unrelated accepted actions/evidence remain
    unchanged; tool inventory remains 25 and no `coordinator_reopen` exists;
  - no candidate/review/return/dashboard/guidance/dependency/root/unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::authority -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::creation -- --nocapture`
  - `cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture`
  - `cargo test --offline --locked --test coordination_runtime_contract -- --nocapture`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C03-T02.
- Intended commit: `feat(reopening): bind parent-scoped creation`

### P08-C03-T04. Return sessions and restore exact interrupted state

- Files/area: dedicated return service/event/reducer branch, assignment-submit
  integration for reauthoring author return/release, entity retirement and
  parent-session storage, startup/rebuild admission, and focused return/corruption
  tests.
- Intended outcome: a checked-out or blocked session author can return the whole
  unpublished session atomically; its entities retire permanently, its author
  reservation releases, and the exact frozen project stage and paused actions
  become current again without losing session history.
- RED evidence:
  - `author_return_restores_exact_stage_and_releases_only_session_assignment`;
  - `return_archives_session_entities_without_reusing_paths_or_codes`;
  - `return_rejects_pending_completed_candidate_review_and_foreign_actions`;
  - `returned_parent_can_open_next_generation_with_immutable_prior_history`;
  - `return_interruption_lost_ack_restart_and_rebuild_are_deterministic`;
  - `return_replay_rejects_stage_action_entity_session_and_receipt_corruption`
    each fails for absent return behavior.
- Acceptance criteria:
  - ordinary return/release dispatches to the dedicated branch only for a
    reauthoring author in checked-out or blocked state; pending, completed,
    accepted, candidate-review, wrong action/session/workspace, and unrelated
    stages reject without effect;
  - one transaction appends `parent_reauthoring_returned`, returns the action,
    releases only its reservation/context, archives exactly same-session-created
    entities, marks session `returned`, records last sequence, and restores the
    event-recorded interrupted stage;
  - paused sibling actions preserve identity/state/generation/snapshot/Git and
    become selectable solely because their exact stage is restored;
  - retired paths/codes/entities remain immutable historical provenance and
    cannot execute, enter snapshots, or be reused by later allocation; a new
    valid session on the same parent uses generation +1 and fresh identities;
  - exact retry/recovery has no duplicate return or release; before-commit failure
    rolls back all effects; restart/rebuild is byte-equivalent;
  - replay validates session/action state, full ordered entity set, interrupted
    stage, receipt/role sequence, archive transition, and workspace binding;
    mismatches fail startup/rebuild as `corrupt_ledger`;
  - open/checkout/create/return leave issue metadata/current/history/receipts and
    accepted planning/review/Git evidence unchanged; purge/reincarnation removes
    all session authority under the existing guard;
  - no candidate snapshot/review/acceptance, public reopen tool/status, dashboard,
    guidance, dependency, root, or unsafe change.
- Exact commands:
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::returning -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests::replay -- --nocapture`
  - `cargo test --offline --locked --lib coordination::parent_reauthoring_tests -- --nocapture`
  - `cargo test --offline --locked --lib coordination::issue_tests -- --nocapture`
  - `cargo test --offline --locked --all-targets`
  - `cargo fmt --check`
  - `cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings`
- Dependencies: P08-C03-T03.
- Intended commit: `feat(reopening): return parent sessions atomically`

## Completion

### Observable cycle acceptance

- Current accepted evidence derives exact P/I/S/C completion; incomplete,
  archived, task, foreign, snapshot-absent, invalidated, and empty parents reject.
- One project-exclusive session opens with exact generation/receipt semantics,
  pauses any observed later stage without rewriting its work, and survives
  interruption, restart, rebuild, and strict corruption admission.
- The parent author checks out through normal selection/prompt boundaries.
  Creation is confined to the exact reopened parent and same-session descendants,
  with atomic persistent provenance and no pre-existing descendant escalation.
- Full checked-out/blocked author return retires created entities, preserves their
  codes/history, releases only session authority, and restores the exact frozen
  stage; later generations remain possible.
- Issue state and all accepted snapshot/action/assignment/Git/review/finding
  evidence remain unchanged except for the explicit session action and stage.
- Tool inventory stays 25; only the shared lifecycle-stage enum gains
  `reauthoring`. Public reopen tool/status, candidate/review reconciliation,
  dashboard, final transport/guidance, schema/dependencies/root, and unsafe remain
  unchanged.

### Final command list

```text
cargo fmt --check
cargo test --offline --locked --lib coordination::parent_reauthoring::tests -- --nocapture
cargo test --offline --locked --lib coordination::parent_reauthoring_tests -- --nocapture
cargo test --offline --locked --lib coordination::issue_tests -- --nocapture
cargo test --offline --locked --lib coordination::mcp::tests::router_schema -- --nocapture
cargo test --offline --locked --test coordination_runtime_contract -- --nocapture
cargo test --offline --locked --all-targets
checks/conformance-comprehensive
checks/conformance-stress
checks/node-tests
cargo clippy --offline --locked --all-targets -- -F unsafe-code -D warnings
cargo build --offline --locked --release --bin surgeist-agent-mcp
checks/plugin-validation
checks/guidance-validation 8cb77c9b9e4143b75fe6d0a56fe723d88c12e6a1
git fsck --full --strict
cargo run --offline --locked --bin surgeist-agent-mcp -- --help
cargo run --offline --locked --bin surgeist-agent-mcp -- print-path
cargo doc --offline --locked --no-deps
sh -c 'pattern='\''#\s*!?\s*\[\s*(?:(?:allow|expect)\s*\([^)]*\bunsafe_code\b|unsafe\s*\(|no_mangle\b|export_name\b)|\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)|\bstatic\s+mut\b|\bextern\s*(?:"[^\"]*")?\s*\{'\''; export pattern; { git ls-files -z -- "*.rs"; git ls-files -z --others --exclude-standard -- "*.rs"; } | xargs -0 -n 1 sh -c '\''rg -n --pcre2 "$pattern" "$1"; status=$?; test "$status" -eq 1'\'' sh'
```

The configured generated-plans provider remains publication-stage-only. Final
evidence also includes the exact cycle diff, tracked inventory excluding ignored
`tmp/`, stage/tool descriptor readback, task reviews, one clean holistic review,
and exact remote SHA readback after publication.

### Handoff

Publish and remotely verify the clean C03 candidate from authority `main`.
Report candidate/remote SHA, completion predicate and ineligibility vocabulary,
session/open/return event and receipt vocabulary, exact parent-author scope,
retirement/non-reuse semantics, preserved issue/evidence state, unchanged v7
digest and 25-tool inventory, and C04's clean public-reopen entry state.

### Genuine blockers

- A required change would introduce Surgeist-owned `unsafe`.
- Required locked/offline tooling or cached dependencies are unavailable and no
  installed equivalent supplies the evidence.
- User-owned state overlaps an owned C03 path and cannot be isolated safely.
- Existing canonical v7 relations cannot represent current/last parent
  generation, one active project session, immutable receipts, or created-entity
  provenance without changing canonical v7.
- Existing planning/action evidence cannot distinguish current accepted closure
  from historical/invalidated work without weakening fail-closed completion.
- Atomic coordinator-create cannot persist session provenance without splitting
  the entity event/projection/receipt transaction.
