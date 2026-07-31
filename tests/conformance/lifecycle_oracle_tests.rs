use super::lifecycle_oracle::{
    ActionKind, CursorEffect, EligibleAction, FixtureMutation, IntentBranch, IntentRejectionCode,
    LifecycleAction, LifecycleOracle, McpSemanticAction, OracleStage, Path, PublicResult,
    ReservationState, Role, StableErrorCode, TaskReadiness, WorkState, intent_branch_inventory,
    lower_mcp_intent,
};
use serde_json::json;

fn assignment_envelope(action: &LifecycleAction) -> Option<&EligibleAction> {
    match action {
        LifecycleAction::Reserve(action)
        | LifecycleAction::Complete(action)
        | LifecycleAction::AcceptReview(action)
        | LifecycleAction::RequestCorrection(action)
        | LifecycleAction::ReturnAssignment(action) => Some(action),
        LifecycleAction::StartFresh
        | LifecycleAction::StartImportedCandidate
        | LifecycleAction::InvalidateFrom(_)
        | LifecycleAction::Publish => None,
    }
}

fn assignment_operation(action: &LifecycleAction) -> Option<&'static str> {
    match action {
        LifecycleAction::Reserve(_) => Some("reserve"),
        LifecycleAction::Complete(_) => Some("complete"),
        LifecycleAction::AcceptReview(_) => Some("accept_review"),
        LifecycleAction::RequestCorrection(_) => Some("request_correction"),
        LifecycleAction::ReturnAssignment(_) => Some("return_assignment"),
        LifecycleAction::StartFresh
        | LifecycleAction::StartImportedCandidate
        | LifecycleAction::InvalidateFrom(_)
        | LifecycleAction::Publish => None,
    }
}

fn accept(oracle: LifecycleOracle, action: LifecycleAction) -> LifecycleOracle {
    oracle
        .transition(action)
        .expect_accepted("fixture action should be admitted")
}

fn reserve(oracle: LifecycleOracle) -> LifecycleOracle {
    let action = oracle
        .observation()
        .eligible_action()
        .expect("fixture should expose eligible work")
        .clone();
    accept(oracle, LifecycleAction::reserve(action))
}

fn reserve_and_complete(oracle: LifecycleOracle) -> LifecycleOracle {
    let oracle = reserve(oracle);
    let action = oracle
        .observation()
        .eligible_action()
        .expect("reserved fixture work should remain observable")
        .clone();
    accept(oracle, LifecycleAction::complete(action))
}

fn canonical_through_planning() -> LifecycleOracle {
    let oracle = accept(LifecycleOracle::initial(), LifecycleAction::start_fresh());
    let oracle = reserve_and_complete(oracle);
    let oracle = reserve(oracle);
    let review = oracle.observation().eligible_action().unwrap().clone();
    accept(oracle, LifecycleAction::accept_review(review))
}

fn canonical_through_task_one_review() -> LifecycleOracle {
    let oracle = canonical_through_planning();
    let oracle = reserve_and_complete(oracle);
    let oracle = reserve(oracle);
    let review = oracle.observation().eligible_action().unwrap().clone();
    accept(oracle, LifecycleAction::accept_review(review))
}

fn canonical_through_task_two_review() -> LifecycleOracle {
    let oracle = canonical_through_task_one_review();
    let oracle = reserve_and_complete(oracle);
    let oracle = reserve(oracle);
    let review = oracle.observation().eligible_action().unwrap().clone();
    accept(oracle, LifecycleAction::accept_review(review))
}

fn request_correction_with_exact_target(
    oracle: LifecycleOracle,
    expected_stage: OracleStage,
    expected_role: Role,
    expected_kind: ActionKind,
    expected_path: Path,
) -> LifecycleOracle {
    let generation = oracle.observation().generation();
    let review = oracle.observation().eligible_action().unwrap().clone();
    let transition = oracle.transition(LifecycleAction::request_correction(review));
    assert_eq!(transition.result(), Some(PublicResult::CorrectionRequested));
    let next = transition.expect_accepted("reserved review must admit correction request");
    let observation = next.observation();
    assert_eq!(observation.stage(), expected_stage);
    assert_eq!(observation.generation(), generation + 1);
    assert_eq!(observation.reservation(), ReservationState::Available);
    let action = observation.eligible_action().unwrap();
    assert_eq!(action.role(), expected_role);
    assert_eq!(action.kind(), expected_kind);
    assert_eq!(action.path(), expected_path);
    assert_eq!(action.generation(), generation + 1);
    assert_eq!(action.state(), WorkState::Eligible);
    next
}

#[test]
fn p04_c03_t01_worker_prompt_during_planning_review_is_request_derived_rejection() {
    let planning_review = reserve(reserve_and_complete(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    )));

    let rejection = lower_mcp_intent(
        "worker_prompt",
        &json!({"path": "P01", "format": "json"}),
        &planning_review,
    )
    .expect_rejected("a worker cannot consume a planning-review assignment");

    assert_eq!(rejection.code(), IntentRejectionCode::CoordinationRejected);
}

#[test]
fn p04_c03_t01_coordinator_next_before_review_acceptance_is_request_derived_rejection() {
    let reserved_task_review = reserve(reserve_and_complete(canonical_through_planning()));

    let rejection = lower_mcp_intent(
        "coordinator_next",
        &json!({"path": "P01"}),
        &reserved_task_review,
    )
    .expect_rejected("checked-out review must be accepted or returned before another selection");

    assert_eq!(rejection.code(), IntentRejectionCode::CoordinationRejected);
}

#[test]
fn p04_c03_t01_request_discriminators_select_distinct_semantic_branches() {
    let oracle = canonical_through_task_two_review();
    let preview = lower_mcp_intent(
        "coordinator_generate",
        &json!({"path": "P01", "mode": "preview"}),
        &oracle,
    )
    .expect_action("preview is a normalized generation intent");
    let apply = lower_mcp_intent(
        "coordinator_generate",
        &json!({"path": "P01", "mode": "apply"}),
        &oracle,
    )
    .expect_action("apply is a normalized generation intent");

    assert_eq!(preview.branch(), IntentBranch::CoordinatorGeneratePreview);
    assert_eq!(apply.branch(), IntentBranch::CoordinatorGenerateApply);
    assert_ne!(preview, apply);
    assert!(matches!(preview, McpSemanticAction::Inspect { .. }));
    assert!(matches!(apply, McpSemanticAction::Mutate { .. }));
}

#[test]
fn p04_c03_t01_closed_intent_inventory_has_all_34_request_branches_for_every_pre_state() {
    let inventory = intent_branch_inventory();
    assert_eq!(inventory.len(), 34);
    assert_eq!(
        inventory
            .iter()
            .map(|entry| entry.branch())
            .collect::<Vec<_>>(),
        IntentBranch::ALL
    );

    let states = LifecycleOracle::fixtures_for_each_stage();
    assert_eq!(states.len(), 30);
    let mut cells = 0;
    for entry in inventory {
        let mut admitted = false;
        for state in &states {
            let lowering = lower_mcp_intent(entry.tool(), entry.normalized_arguments(), state);
            assert!(
                lowering.is_action() || lowering.is_rejected(),
                "every inventory/pre-state cell must lower: {entry:?} / {:?}",
                state.observation()
            );
            match lowering {
                super::lifecycle_oracle::IntentLowering::Action(action) => {
                    assert_eq!(action.branch(), entry.branch());
                    admitted = true;
                }
                super::lifecycle_oracle::IntentLowering::Rejected(rejection) => {
                    assert!(!matches!(
                        rejection.code(),
                        IntentRejectionCode::UnknownTool
                            | IntentRejectionCode::UnknownDiscriminator
                            | IntentRejectionCode::MalformedArguments
                    ));
                }
            }
            cells += 1;
        }
        assert!(
            admitted,
            "inventory branch has no reachable admitted state: {entry:?}"
        );
    }
    assert_eq!(cells, 34 * 30);
}

#[test]
fn p04_c03_t01_tool_discriminator_arguments_and_pre_state_mutations_are_detected() {
    let worker = reserve(canonical_through_planning());
    let worker_path = json!({"path": "P01/I01/S01/C01/T01", "format": "json"});
    assert_eq!(
        lower_mcp_intent("worker_prompt", &worker_path, &worker)
            .expect_action("worker prompt must match worker state")
            .branch(),
        IntentBranch::WorkerPrompt
    );

    assert_eq!(
        lower_mcp_intent("reviewer_prompt", &worker_path, &worker)
            .expect_rejected("tool mutation changes the role intent")
            .code(),
        IntentRejectionCode::CoordinationRejected
    );
    assert_eq!(
        lower_mcp_intent("future_prompt", &worker_path, &worker)
            .expect_rejected("unknown tools are closed")
            .code(),
        IntentRejectionCode::UnknownTool
    );
    assert_eq!(
        lower_mcp_intent(
            "coordinator_generate",
            &json!({"path": "P01", "mode": "future"}),
            &worker,
        )
        .expect_rejected("unknown discriminators are closed")
        .code(),
        IntentRejectionCode::UnknownDiscriminator
    );
    assert_eq!(
        lower_mcp_intent(
            "worker_prompt",
            &json!({"path": "P01/I01/S01/C01/T01", "format": "json", "step": "x"}),
            &worker,
        )
        .expect_rejected("extra arguments are not expectation inputs")
        .code(),
        IntentRejectionCode::MalformedArguments
    );
    assert_eq!(
        lower_mcp_intent(
            "worker_verify",
            &json!({
                "path": "P01/I01/S01/C01/T01",
                "generation": "7",
                "context_digest": "sha256:fixture-context"
            }),
            &worker,
        )
        .expect_rejected("malformed relevant arguments are closed")
        .code(),
        IntentRejectionCode::MalformedArguments
    );
    assert_eq!(
        lower_mcp_intent(
            "worker_prompt",
            &json!({"path": "P01/I01/S01/C01/T02", "format": "json"}),
            &worker,
        )
        .expect_rejected("path mutation changes the normalized intent")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );

    let planning_review = reserve(reserve_and_complete(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    )));
    assert_eq!(
        lower_mcp_intent("worker_prompt", &worker_path, &planning_review)
            .expect_rejected("pre-state mutation changes role validity")
            .code(),
        IntentRejectionCode::CoordinationRejected
    );
}

#[test]
fn p04_c03_t01_normalized_intent_is_independent_of_arbitrary_scenario_and_step_ids() {
    let worker = reserve(canonical_through_planning());
    let arguments = json!({
        "path": "P01/I01/S01/C01/T01",
        "generation": worker.observation().generation(),
        "context_digest": "sha256:fixture-context",
        "format": "json"
    });
    let expected = lower_mcp_intent("worker_verify", &arguments, &worker);
    assert!(
        expected
            .clone()
            .expect_action("matching worker verify intent")
            .lifecycle_action()
            .is_none()
    );

    for (_scenario_id, _step_id) in [
        ("canonical-lifecycle-oracle", "worker-verify"),
        ("renamed", "renamed"),
        ("arbitrary-💥", "0000"),
    ] {
        assert_eq!(
            lower_mcp_intent("worker_verify", &arguments, &worker),
            expected
        );
    }

    let source = include_str!("lifecycle_oracle.rs");
    assert!(!source.contains("scenario_id"));
    assert!(!source.contains("step_id"));
}

#[test]
fn p04_c03_t01_initial_and_terminal_states_are_closed_public_observations() {
    let initial = LifecycleOracle::initial();
    let observation = initial.observation();
    assert_eq!(observation.stage(), OracleStage::NotStarted);
    assert_eq!(observation.eligible_action(), None);
    assert_eq!(observation.cursor_effect(), CursorEffect::Unchanged);

    let oracle = canonical_through_task_two_review();
    let oracle = reserve(oracle);
    let holistic = oracle.observation().eligible_action().unwrap().clone();
    let oracle = accept(oracle, LifecycleAction::accept_review(holistic));
    assert_eq!(
        oracle.observation().stage(),
        OracleStage::PublicationEligible
    );
    let oracle = accept(oracle, LifecycleAction::publish());
    assert_eq!(oracle.observation().stage(), OracleStage::Published);
    assert_eq!(oracle.observation().eligible_action(), None);
    assert!(oracle.observation().is_terminal());
}

#[test]
fn p04_c03_t01_fresh_and_imported_starts_admit_exact_initial_actions() {
    let transition = LifecycleOracle::initial().transition(LifecycleAction::start_fresh());
    assert_eq!(transition.result(), Some(PublicResult::LifecycleStarted));
    let fresh = transition.expect_accepted("fresh lifecycle start should be admitted");
    let action = fresh.observation().eligible_action().unwrap().clone();
    assert_eq!(action.role(), Role::Coordinator);
    assert_eq!(action.kind(), ActionKind::Author);
    assert_eq!(action.path(), Path::Project);
    assert_eq!(action.generation(), fresh.observation().generation());
    assert_eq!(action.state(), WorkState::Eligible);

    let transition =
        LifecycleOracle::initial().transition(LifecycleAction::start_imported_candidate());
    assert_eq!(
        transition.result(),
        Some(PublicResult::ImportedReviewSeeded)
    );
    let imported = transition.expect_accepted("imported candidate start should be admitted");
    let action = imported.observation().eligible_action().unwrap().clone();
    assert_eq!(action.role(), Role::Reviewer);
    assert_eq!(action.kind(), ActionKind::PlanningReview);
    assert_eq!(action.state(), WorkState::Eligible);
}

#[test]
fn p04_c03_t01_immediate_task_review_blocks_the_dependent_task() {
    let oracle = canonical_through_planning();
    assert_eq!(
        oracle.observation().task_two_readiness(),
        TaskReadiness::Blocked
    );

    let oracle = reserve_and_complete(oracle);
    assert!(oracle.observation().task_one().implementation_accepted());
    assert!(!oracle.observation().task_one().review_accepted());
    assert!(!oracle.observation().task_two().implementation_accepted());
    let action = oracle.observation().eligible_action().unwrap().clone();
    assert_eq!(action.kind(), ActionKind::TaskReview);
    assert_eq!(action.path(), Path::TaskOne);
    assert_eq!(
        oracle.observation().task_two_readiness(),
        TaskReadiness::Blocked
    );

    let oracle = reserve(oracle);
    let review = oracle.observation().eligible_action().unwrap().clone();
    let oracle = accept(oracle, LifecycleAction::accept_review(review));
    assert_eq!(
        oracle.observation().task_two_readiness(),
        TaskReadiness::Ready
    );
    assert_eq!(
        oracle.observation().eligible_action().unwrap().path(),
        Path::TaskTwo
    );
}

#[test]
fn p04_c03_t01_worker_and_reviewer_returns_are_retryable_reservations() {
    let worker = reserve(canonical_through_planning());
    let assignment = worker.observation().eligible_action().unwrap().clone();
    let worker = accept(worker, LifecycleAction::return_assignment(assignment));
    assert_eq!(
        worker.observation().reservation(),
        ReservationState::Returned
    );
    assert_eq!(
        worker.observation().eligible_action().unwrap().role(),
        Role::Worker
    );
    let worker = reserve(worker);
    assert_eq!(
        worker.observation().reservation(),
        ReservationState::Reserved
    );

    let assignment = worker.observation().eligible_action().unwrap().clone();
    let reviewer = accept(worker, LifecycleAction::complete(assignment));
    let reviewer = reserve(reviewer);
    let assignment = reviewer.observation().eligible_action().unwrap().clone();
    let reviewer = accept(reviewer, LifecycleAction::return_assignment(assignment));
    assert_eq!(
        reviewer.observation().reservation(),
        ReservationState::Returned
    );
    assert_eq!(
        reviewer.observation().eligible_action().unwrap().role(),
        Role::Reviewer
    );
}

#[test]
fn p04_c03_t01_review_findings_insert_correction_before_review_retry() {
    let planning = accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_imported_candidate(),
    );
    let planning = reserve(planning);
    request_correction_with_exact_target(
        planning,
        OracleStage::AuthoredPlanning,
        Role::Coordinator,
        ActionKind::Author,
        Path::Project,
    );

    let oracle = reserve_and_complete(canonical_through_planning());
    let oracle = reserve(oracle);
    request_correction_with_exact_target(
        oracle,
        OracleStage::Implementation,
        Role::Worker,
        ActionKind::Correct,
        Path::TaskOne,
    );

    let oracle = reserve_and_complete(canonical_through_task_one_review());
    let oracle = reserve(oracle);
    request_correction_with_exact_target(
        oracle,
        OracleStage::Implementation,
        Role::Worker,
        ActionKind::Correct,
        Path::TaskTwo,
    );

    let oracle = reserve(canonical_through_task_two_review());
    request_correction_with_exact_target(
        oracle,
        OracleStage::Implementation,
        Role::Worker,
        ActionKind::Correct,
        Path::TaskTwo,
    );
}

#[test]
fn p04_c03_t01_correction_assignment_returns_preserve_exact_retry_target() {
    let task_one_review = reserve(reserve_and_complete(canonical_through_planning()));
    let task_one_correction = request_correction_with_exact_target(
        task_one_review,
        OracleStage::Implementation,
        Role::Worker,
        ActionKind::Correct,
        Path::TaskOne,
    );
    let task_one_correction = reserve(task_one_correction);
    let assignment = task_one_correction
        .observation()
        .eligible_action()
        .unwrap()
        .clone();
    let transition = task_one_correction.transition(LifecycleAction::return_assignment(assignment));
    assert_eq!(transition.result(), Some(PublicResult::AssignmentReturned));
    let returned = transition.expect_accepted("task-one correction return must be admitted");
    let observation = returned.observation();
    assert_eq!(observation.stage(), OracleStage::Implementation);
    assert_eq!(observation.reservation(), ReservationState::Returned);
    let action = observation.eligible_action().unwrap();
    assert_eq!(action.role(), Role::Worker);
    assert_eq!(action.kind(), ActionKind::Correct);
    assert_eq!(action.path(), Path::TaskOne);
    assert_eq!(action.state(), WorkState::Returned);

    let holistic_review = reserve(canonical_through_task_two_review());
    let task_two_correction = request_correction_with_exact_target(
        holistic_review,
        OracleStage::Implementation,
        Role::Worker,
        ActionKind::Correct,
        Path::TaskTwo,
    );
    let task_two_correction = reserve(task_two_correction);
    let assignment = task_two_correction
        .observation()
        .eligible_action()
        .unwrap()
        .clone();
    let transition = task_two_correction.transition(LifecycleAction::return_assignment(assignment));
    assert_eq!(transition.result(), Some(PublicResult::AssignmentReturned));
    let returned = transition.expect_accepted("task-two correction return must be admitted");
    let observation = returned.observation();
    assert_eq!(observation.stage(), OracleStage::Implementation);
    assert_eq!(observation.reservation(), ReservationState::Returned);
    let action = observation.eligible_action().unwrap();
    assert_eq!(action.role(), Role::Worker);
    assert_eq!(action.kind(), ActionKind::Correct);
    assert_eq!(action.path(), Path::TaskTwo);
    assert_eq!(action.state(), WorkState::Returned);
}

#[test]
fn p04_c03_t01_invalidation_closes_changed_task_dependency_transitively() {
    let oracle = canonical_through_task_two_review();
    let oracle = accept(oracle, LifecycleAction::invalidate_from(Path::TaskOne));
    assert_eq!(
        oracle.observation().invalidated_paths(),
        &[Path::TaskOne, Path::TaskTwo]
    );
    assert_eq!(
        oracle.observation().task_two_readiness(),
        TaskReadiness::Blocked
    );
    assert_eq!(
        oracle.observation().eligible_action().unwrap().path(),
        Path::TaskOne
    );

    let oracle = canonical_through_task_one_review();
    let oracle = accept(oracle, LifecycleAction::invalidate_from(Path::TaskTwo));
    assert_eq!(oracle.observation().invalidated_paths(), &[Path::TaskTwo]);
    assert_eq!(
        oracle.observation().task_two_readiness(),
        TaskReadiness::Ready
    );
}

#[test]
fn p04_c03_t01_duplicate_out_of_order_and_stale_actions_have_stable_rejections() {
    let initial = LifecycleOracle::initial();
    let rejection = initial
        .clone()
        .transition(LifecycleAction::publish())
        .expect_rejected("publication before lifecycle must fail");
    assert_eq!(
        rejection.error().code(),
        StableErrorCode::CoordinationRejected
    );
    assert_eq!(
        rejection.observation().last_error(),
        Some(StableErrorCode::CoordinationRejected)
    );
    assert_eq!(rejection.next_state(), &initial);

    let oracle = accept(initial, LifecycleAction::start_fresh());
    let eligible = oracle.observation().eligible_action().unwrap().clone();
    let reserved = accept(oracle, LifecycleAction::reserve(eligible.clone()));
    let duplicate_reservation = reserved
        .clone()
        .transition(LifecycleAction::reserve(eligible.clone()))
        .expect_accepted("duplicate reservation should return the current assignment");
    assert_eq!(duplicate_reservation, reserved);

    let stale = reserved
        .clone()
        .transition(LifecycleAction::complete(eligible.clone().stale()))
        .expect_rejected("stale generation must fail");
    assert_eq!(stale.error().code(), StableErrorCode::StaleGeneration);
    assert!(stale.error().retryable());
    assert_eq!(stale.next_state(), &reserved);

    let completed = accept(reserved, LifecycleAction::complete(eligible.clone()));
    let duplicate_submission = completed
        .clone()
        .transition(LifecycleAction::complete(eligible))
        .expect_rejected("duplicate submission must be stale");
    assert_eq!(
        duplicate_submission.error().code(),
        StableErrorCode::StaleGeneration
    );
    assert_eq!(duplicate_submission.next_state(), &completed);
}

#[test]
fn p04_c03_t01_matrix_covers_same_generation_retained_envelopes() {
    let matrix = LifecycleOracle::closed_action_matrix();

    let reserved_with_retained_eligible = matrix
        .iter()
        .find(|case| {
            let before = case.before().observation();
            before.reservation() == ReservationState::Reserved
                && matches!(
                    case.action(),
                    LifecycleAction::Reserve(action)
                        if action.generation() == before.generation()
                            && action.state() == WorkState::Eligible
                )
        })
        .expect("reserved work must retain its same-generation eligible envelope");
    assert_eq!(
        reserved_with_retained_eligible.expected_result(),
        Some(PublicResult::AssignmentReserved)
    );
    assert_eq!(
        reserved_with_retained_eligible
            .expected_next()
            .observation()
            .reservation(),
        ReservationState::Reserved
    );
    assert_eq!(
        reserved_with_retained_eligible
            .expected_observation()
            .eligible_action()
            .unwrap()
            .state(),
        WorkState::Reserved
    );

    for retained_state in [WorkState::Eligible, WorkState::Reserved] {
        let returned_with_retained_envelope = matrix
            .iter()
            .find(|case| {
                let before = case.before().observation();
                before.reservation() == ReservationState::Returned
                    && matches!(
                        case.action(),
                        LifecycleAction::Complete(action)
                            if action.generation() == before.generation()
                                && action.state() == retained_state
                    )
            })
            .expect("returned work must retain every prior same-generation envelope");
        assert_eq!(returned_with_retained_envelope.expected_result(), None);
        assert_eq!(
            returned_with_retained_envelope
                .expected_rejection()
                .unwrap()
                .code(),
            StableErrorCode::AuthorizationDenied
        );
        assert_eq!(
            returned_with_retained_envelope.expected_next(),
            returned_with_retained_envelope.before()
        );
        assert_eq!(
            returned_with_retained_envelope
                .expected_observation()
                .last_error(),
            Some(StableErrorCode::AuthorizationDenied)
        );
    }
}

#[test]
fn p04_c03_t01_reservation_histories_prove_retained_envelope_reachability() {
    assert_eq!(
        LifecycleOracle::reachable_reservation_histories(),
        vec![
            (ReservationState::Available, vec![WorkState::Eligible]),
            (
                ReservationState::Reserved,
                vec![WorkState::Eligible, WorkState::Reserved],
            ),
            (
                ReservationState::Returned,
                vec![
                    WorkState::Eligible,
                    WorkState::Reserved,
                    WorkState::Returned,
                ],
            ),
            (
                ReservationState::Reserved,
                vec![
                    WorkState::Eligible,
                    WorkState::Reserved,
                    WorkState::Returned,
                ],
            ),
        ]
    );
}

#[test]
fn p04_c03_t01_closed_action_matrix_has_exact_results_and_state_effects() {
    let matrix = LifecycleOracle::closed_action_matrix();
    let same_generation_assignment_cells = matrix
        .iter()
        .filter(|case| {
            assignment_envelope(case.action()).is_some_and(|action| {
                action.generation() == case.before().observation().generation()
            })
        })
        .count();
    let stale_generation_assignment_cells = matrix
        .iter()
        .filter(|case| {
            assignment_envelope(case.action()).is_some_and(|action| {
                action.generation() != case.before().observation().generation()
            })
        })
        .count();
    let non_assignment_cells =
        matrix.len() - same_generation_assignment_cells - stale_generation_assignment_cells;

    assert_eq!(same_generation_assignment_cells, 315);
    assert_eq!(stale_generation_assignment_cells, 135);
    assert_eq!(non_assignment_cells, 180);
    assert_eq!(matrix.len(), 630);

    let reachable_pairs = [
        (ReservationState::Available, WorkState::Eligible),
        (ReservationState::Reserved, WorkState::Eligible),
        (ReservationState::Reserved, WorkState::Reserved),
        (ReservationState::Reserved, WorkState::Returned),
        (ReservationState::Returned, WorkState::Eligible),
        (ReservationState::Returned, WorkState::Reserved),
        (ReservationState::Returned, WorkState::Returned),
    ];
    for (reservation, envelope_state) in reachable_pairs {
        for operation in [
            "reserve",
            "complete",
            "accept_review",
            "request_correction",
            "return_assignment",
        ] {
            let count = matrix
                .iter()
                .filter(|case| {
                    let before = case.before().observation();
                    before.reservation() == reservation
                        && assignment_operation(case.action()) == Some(operation)
                        && assignment_envelope(case.action()).is_some_and(|action| {
                            action.generation() == before.generation()
                                && action.state() == envelope_state
                        })
                })
                .count();
            assert_eq!(
                count, 9,
                "each work stage must cover {reservation:?} x {envelope_state:?} x {operation}"
            );
        }
    }
    assert!(matrix.iter().all(|case| {
        let before = case.before().observation();
        assignment_envelope(case.action()).is_none_or(|action| {
            action.generation() != before.generation()
                || reachable_pairs.contains(&(before.reservation(), action.state()))
        })
    }));

    let mut admitted_results = Vec::new();
    let mut authorization_denials = 0;
    let mut stale_generations = 0;
    for case in matrix {
        let transition = case.before().clone().transition(case.action().clone());
        let observed_result = transition.result();
        assert_eq!(observed_result, case.expected_result());

        if let Some(expected_result) = case.expected_result() {
            admitted_results.push(expected_result);
            assert_ne!(
                observed_result,
                Some(expected_result.mutated()),
                "result mutation must be detected for {:?}",
                case.action()
            );
            let next = transition.expect_accepted("matrix-declared action must be admitted");
            assert_eq!(&next, case.expected_next());
            assert_eq!(&next.observation(), case.expected_observation());
        } else {
            let rejection = transition.expect_rejected("matrix-declared action must reject");
            let expected = case
                .expected_rejection()
                .expect("rejected matrix cell must name its stable rejection");
            assert_eq!(rejection.error(), expected);
            assert_eq!(rejection.next_state(), case.before());
            assert_eq!(rejection.next_state(), case.expected_next());
            assert_eq!(&rejection.observation(), case.expected_observation());
            match expected.code() {
                StableErrorCode::AuthorizationDenied => authorization_denials += 1,
                StableErrorCode::StaleGeneration => stale_generations += 1,
                StableErrorCode::CoordinationRejected => {}
            }
        }
    }

    for result in [
        PublicResult::LifecycleStarted,
        PublicResult::ImportedReviewSeeded,
        PublicResult::AssignmentReserved,
        PublicResult::AssignmentReturned,
        PublicResult::SubmissionAccepted,
        PublicResult::ReviewAccepted,
        PublicResult::CorrectionRequested,
        PublicResult::AssignmentsInvalidated,
        PublicResult::Published,
    ] {
        assert!(
            admitted_results.contains(&result),
            "closed matrix omitted public result {result:?}"
        );
    }
    assert_eq!(authorization_denials, 144);
    assert_eq!(stale_generations, stale_generation_assignment_cells);
}

#[test]
fn p04_c03_t01_unreserved_author_matrix_includes_every_assignment_only_rejection() {
    let author = accept(LifecycleOracle::initial(), LifecycleAction::start_fresh());
    let assignment = author.observation().eligible_action().unwrap().clone();
    let illegal = author.illegal_adjacent_actions();

    for action in [
        LifecycleAction::accept_review(assignment.clone()),
        LifecycleAction::request_correction(assignment.clone()),
        LifecycleAction::return_assignment(assignment),
    ] {
        assert!(
            illegal.contains(&action),
            "closed matrix omitted constructible unreserved action {action:?}"
        );
        let rejection = author
            .clone()
            .transition(action)
            .expect_rejected("unreserved assignment-only action must reject");
        assert_eq!(
            rejection.error().code(),
            StableErrorCode::AuthorizationDenied
        );
        assert!(!rejection.error().retryable());
        assert_eq!(rejection.next_state(), &author);
    }
}

#[test]
fn p04_c03_t01_oracle_mutations_are_detected_for_each_observable_axis() {
    let oracle = canonical_through_task_one_review();
    let expected = oracle.observation().clone();
    for mutation in [
        FixtureMutation::Stage,
        FixtureMutation::Generation,
        FixtureMutation::Action,
        FixtureMutation::TaskOneImplementation,
        FixtureMutation::TaskOneReview,
        FixtureMutation::TaskTwoImplementation,
        FixtureMutation::TaskTwoReview,
        FixtureMutation::DependencyReadiness,
        FixtureMutation::Reservation,
        FixtureMutation::Invalidation,
        FixtureMutation::StableError,
        FixtureMutation::CursorEffect,
    ] {
        assert_ne!(
            expected,
            expected.clone().mutated(mutation),
            "fixture mutation {mutation:?} must be observable"
        );
    }
}

#[test]
fn p04_c03_t01_lifecycle_oracle_source_has_no_production_semantic_imports() {
    let source = include_str!("lifecycle_oracle.rs");
    for forbidden in [
        "surgeist_agent::",
        "src::lifecycle",
        "crate::lifecycle",
        "super::lifecycle::",
        "operation_catalog",
        "coverage_registry",
        "stateful-decisions.json",
    ] {
        assert!(
            !source.contains(forbidden),
            "fixture oracle must not name production/catalog semantic source {forbidden:?}"
        );
    }
}
