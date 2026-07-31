use super::lifecycle_oracle::{
    ActionKind, CursorEffect, FixtureMutation, LifecycleAction, LifecycleOracle, OracleStage, Path,
    PublicResult, ReservationState, Role, StableErrorCode, TaskReadiness, WorkState,
};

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
fn p04_c03_t01_closed_action_matrix_has_exact_results_and_state_effects() {
    let matrix = LifecycleOracle::closed_action_matrix();
    assert_eq!(matrix.len(), 450);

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
    assert!(authorization_denials > 0);
    assert!(stale_generations > 0);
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
