use super::lifecycle_oracle::{
    ActionKind, CursorEffect, EligibleAction, FixtureMutation, ImportFixtureAuthority,
    IntentBranch, IntentRejectionCode, LifecycleAction, LifecycleOracle, McpSemanticAction,
    MutationEffect, OracleStage, Path, PublicResult, PublicationAssignment, ReservationState, Role,
    StableErrorCode, TaskReadiness, WorkState, intent_branch_inventory, lower_mcp_intent,
};
use serde_json::json;

#[test]
fn p04_c03_t01_import_expectation_has_no_project_folder_selector() {
    let source = include_str!("lifecycle_oracle.rs");

    assert!(
        !source.contains("fn fixture_import_receipt"),
        "import expectation still comes from a project-folder selector"
    );
    assert!(
        !source.contains("fixture_import_receipt(project_folder)"),
        "normalized import lowering still selects authority from the request path"
    );
}

#[test]
fn p04_c03_t01_renamed_import_uses_typed_fixture_authority() {
    let authority = ImportFixtureAuthority::new(
        "plans/P01-renamed-equivalent",
        "P01",
        "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        3,
        2,
    )
    .expect("typed fixture authority");
    assert_eq!(authority.project_folder(), "plans/P01-renamed-equivalent");
    let oracle = LifecycleOracle::initial_for_fixture_authority(
        "fixture-workspace/renamed-import",
        Some(authority),
    );
    let action = lower_mcp_intent(
        "admin_import",
        &json!({
            "project_folder": "plans/P01-renamed-equivalent",
            "expected_workspace_cursor": 0
        }),
        &oracle,
    )
    .expect_action("renamed equivalent fixture remains admitted by typed authority");
    let MutationEffect::Import(effect) = action.mutation_effect().expect("import effect") else {
        panic!("typed fixture authority must produce an import effect")
    };
    assert_eq!(
        effect.packet_digest(),
        "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    );
    assert_eq!(effect.document_count(), 3);
    assert_eq!(effect.retired_allocation_count(), 2);
}

fn assignment_envelope(action: &LifecycleAction) -> Option<&EligibleAction> {
    match action {
        LifecycleAction::Reserve(action)
        | LifecycleAction::Reseed(action)
        | LifecycleAction::RecordCompletion(action)
        | LifecycleAction::Complete(action)
        | LifecycleAction::AcceptReview(action)
        | LifecycleAction::RequestCorrection(action)
        | LifecycleAction::ReturnAssignment(action) => Some(action),
        LifecycleAction::StartFresh
        | LifecycleAction::StartImportedCandidate
        | LifecycleAction::InvalidateFrom(_)
        | LifecycleAction::AttestPublication
        | LifecycleAction::Publish => None,
    }
}

fn assignment_operation(action: &LifecycleAction) -> Option<&'static str> {
    match action {
        LifecycleAction::Reserve(_) => Some("reserve"),
        LifecycleAction::Reseed(_) => Some("reseed"),
        LifecycleAction::RecordCompletion(_) => Some("record_completion"),
        LifecycleAction::Complete(_) => Some("complete"),
        LifecycleAction::AcceptReview(_) => Some("accept_review"),
        LifecycleAction::RequestCorrection(_) => Some("request_correction"),
        LifecycleAction::ReturnAssignment(_) => Some("return_assignment"),
        LifecycleAction::StartFresh
        | LifecycleAction::StartImportedCandidate
        | LifecycleAction::InvalidateFrom(_)
        | LifecycleAction::AttestPublication
        | LifecycleAction::Publish => None,
    }
}

fn accept(oracle: LifecycleOracle, action: LifecycleAction) -> LifecycleOracle {
    oracle
        .transition(action)
        .expect_accepted("fixture action should be admitted")
}

fn current_assignment_generation(observation: &super::lifecycle_oracle::PublicObservation) -> u64 {
    observation
        .eligible_action()
        .expect("matrix work state has a current assignment")
        .generation()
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

fn imported_candidate() -> LifecycleOracle {
    let initial = LifecycleOracle::initial();
    let import = lower_mcp_intent(
        "admin_import",
        &json!({
            "project_folder": "plans/P01-fixture",
            "expected_workspace_cursor": 0
        }),
        &initial,
    )
    .expect_action("valid import must lower to a typed effect");
    assert_eq!(import.branch(), IntentBranch::AdminImport);
    let effect = import.mutation_effect().expect("typed import effect");
    assert!(matches!(effect, MutationEffect::Import(_)));
    initial
        .apply_mutation_effect(effect)
        .expect("import effect successor")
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

fn submit_arguments(action: &EligibleAction, outcome: &str) -> serde_json::Value {
    json!({
        "path": action.path().normalized(),
        "generation": action.generation(),
        "context_digest": "sha256:fixture-context",
        "outcome": outcome
    })
}

fn canonical_through_holistic_acceptance() -> LifecycleOracle {
    let oracle = reserve(canonical_through_task_two_review());
    let review = oracle.observation().eligible_action().unwrap().clone();
    accept(oracle, LifecycleAction::accept_review(review))
}

fn accept_current_post_holistic_assignment(oracle: LifecycleOracle) -> LifecycleOracle {
    let oracle = reserve(oracle);
    let assignment = oracle.observation().eligible_action().unwrap().clone();
    let oracle = if assignment.publication_assignment()
        == Some(PublicationAssignment::AuthorizedPublication)
    {
        accept(oracle, LifecycleAction::attest_publication())
    } else {
        oracle
    };
    let action = if assignment.role() == Role::Reviewer {
        LifecycleAction::accept_review(assignment)
    } else {
        LifecycleAction::complete(assignment)
    };
    accept(oracle, action)
}

fn canonical_authorized_publication() -> LifecycleOracle {
    let mut oracle = canonical_through_holistic_acceptance();
    for _ in 0..3 {
        oracle = accept_current_post_holistic_assignment(oracle);
    }
    reserve(oracle)
}

#[test]
fn p04_c03_t01_lifecycle_revision_and_assignment_generation_are_independent() {
    let started = accept(LifecycleOracle::initial(), LifecycleAction::start_fresh());
    let author = started.observation().eligible_action().unwrap().clone();
    let planning = accept(
        accept(started, LifecycleAction::reserve(author.clone())),
        LifecycleAction::complete(author),
    );
    assert_eq!(planning.observation().lifecycle_revision(), 2);
    assert_eq!(
        planning
            .observation()
            .eligible_action()
            .expect("planning review")
            .generation(),
        1
    );

    let holistic = canonical_through_task_two_review();
    assert_eq!(holistic.observation().lifecycle_revision(), 7);
    assert_eq!(
        holistic
            .observation()
            .eligible_action()
            .expect("holistic review")
            .generation(),
        1
    );
    assert_eq!(
        holistic
            .observation()
            .eligible_action()
            .expect("holistic review")
            .path(),
        Path::Cycle
    );
}

#[test]
fn p04_c03_t01_same_key_retry_retains_and_new_or_reseed_advances_generation() {
    let started = accept(LifecycleOracle::initial(), LifecycleAction::start_fresh());
    let author = started.observation().eligible_action().unwrap().clone();
    let reserved = accept(started, LifecycleAction::reserve(author.clone()));
    let returned = accept(reserved, LifecycleAction::return_assignment(author.clone()));
    assert_eq!(
        returned
            .observation()
            .eligible_action()
            .unwrap()
            .generation(),
        1
    );
    let reseeded = lower_mcp_intent("coordinator_next", &json!({"path":"P01"}), &returned)
        .expect_action("selecting returned work creates a reseeded assignment");
    let reseeded = accept(
        returned.clone(),
        reseeded
            .lifecycle_action()
            .expect("reseed transition")
            .clone(),
    );
    assert_eq!(
        reseeded
            .observation()
            .eligible_action()
            .unwrap()
            .generation(),
        2
    );

    let rereserved = accept(returned, LifecycleAction::reserve(author.clone()));
    assert_eq!(
        rereserved
            .observation()
            .eligible_action()
            .unwrap()
            .generation(),
        1
    );

    let planning = accept(rereserved, LifecycleAction::complete(author));
    let planning_review = planning.observation().eligible_action().unwrap().clone();
    let planning = accept(planning, LifecycleAction::reserve(planning_review.clone()));
    let corrected_author = accept(
        planning,
        LifecycleAction::request_correction(planning_review),
    );
    assert_eq!(
        corrected_author
            .observation()
            .eligible_action()
            .unwrap()
            .generation(),
        2,
        "a new author assignment at the same workspace/path/action key advances"
    );
    let corrected = corrected_author
        .observation()
        .eligible_action()
        .unwrap()
        .clone();
    let reseeded_review = accept(
        accept(
            corrected_author,
            LifecycleAction::reserve(corrected.clone()),
        ),
        LifecycleAction::complete(corrected),
    );
    assert_eq!(
        reseeded_review
            .observation()
            .eligible_action()
            .unwrap()
            .generation(),
        2,
        "reseeded planning review advances only its own ledger key"
    );
}

#[test]
fn p04_c03_t01_same_path_action_in_two_fixture_workspaces_both_allocate_one() {
    let first = accept(
        LifecycleOracle::initial_for_fixture("fixture-workspace/one"),
        LifecycleAction::start_fresh(),
    );
    let second = accept(
        LifecycleOracle::initial_for_fixture("fixture-workspace/two"),
        LifecycleAction::start_fresh(),
    );

    assert_eq!(
        first.observation().eligible_action().unwrap().generation(),
        1
    );
    assert_eq!(
        second.observation().eligible_action().unwrap().generation(),
        1
    );
    assert_eq!(first.assignment_ledger_len(), 1);
    assert_eq!(second.assignment_ledger_len(), 1);
}

#[test]
fn p04_c03_t01_reachable_matrix_and_ledger_cardinalities_are_frozen() {
    let states = LifecycleOracle::fixtures_for_each_stage();
    let requests = intent_branch_inventory();
    assert_eq!(states.len(), 44);
    assert_eq!(requests.len(), 34);
    assert_eq!(states.len() * requests.len(), 1_496);
    assert_eq!(LifecycleOracle::closed_action_matrix().len(), 1_406);

    let mut complete = canonical_through_holistic_acceptance();
    for _ in 0..4 {
        complete = accept_current_post_holistic_assignment(complete);
    }
    assert_eq!(complete.assignment_ledger_len(), 11);
    assert!(complete.observation().is_terminal());
}

#[test]
fn p04_c03_t01_create_import_and_purge_have_closed_typed_cursor_effects() {
    let initial = LifecycleOracle::initial();
    let create = lower_mcp_intent(
        "coordinator_create",
        &json!({
            "parent": null,
            "title": "Fixture Project",
            "expected_workspace_cursor": 0,
            "authorization": null
        }),
        &initial,
    )
    .expect_action("fresh create");
    let MutationEffect::Create(create_effect) =
        create.mutation_effect().expect("typed create effect")
    else {
        panic!("create must not lower to a generic mutation")
    };
    assert_eq!(create_effect.expected_cursor(), 0);
    assert_eq!(create_effect.resulting_cursor(), 1);
    assert_eq!(create_effect.path(), Path::Project);
    let created = initial
        .clone()
        .apply_mutation_effect(create.mutation_effect().unwrap())
        .expect("create successor");
    assert_eq!(created.allocation_cursor(), Some(1));
    assert_eq!(created.observation().lifecycle_revision(), 0);
    assert_eq!(created.assignment_ledger_len(), 0);

    let import = lower_mcp_intent(
        "admin_import",
        &json!({
            "project_folder": "plans/P01-fixture",
            "expected_workspace_cursor": 0
        }),
        &initial,
    )
    .expect_action("fresh import");
    let MutationEffect::Import(import_effect) =
        import.mutation_effect().expect("typed import effect")
    else {
        panic!("import must not lower to a generic mutation")
    };
    assert_eq!(import_effect.expected_cursor(), 0);
    assert_eq!(import_effect.resulting_cursor(), 1);
    let imported = initial
        .apply_mutation_effect(import.mutation_effect().unwrap())
        .expect("import successor");
    assert_eq!(imported.allocation_cursor(), Some(1));
    assert_eq!(imported.observation().lifecycle_revision(), 0);
    assert_eq!(imported.assignment_ledger_len(), 0);
    assert!(imported.is_imported_candidate());

    let preview = lower_mcp_intent(
        "admin_purge",
        &json!({"path":"P01", "confirmation":null}),
        &created,
    )
    .expect_action("purge preview");
    assert!(matches!(
        preview.mutation_effect(),
        Some(MutationEffect::Purge(
            super::lifecycle_oracle::PurgeEffect::Preview { cursor: 1, .. }
        ))
    ));
    assert_eq!(
        created
            .clone()
            .apply_mutation_effect(preview.mutation_effect().unwrap()),
        Some(created.clone()),
        "purge preview is a typed no-effect control"
    );

    let execute = lower_mcp_intent(
        "admin_purge",
        &json!({
            "path":"P01",
            "confirmation":"purge:repo-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa#fixture@1"
        }),
        &created,
    )
    .expect_action("confirmed purge");
    let purged = created
        .apply_mutation_effect(execute.mutation_effect().unwrap())
        .expect("purge successor");
    assert_eq!(purged.allocation_cursor(), None);
    assert_eq!(purged.observation().stage(), OracleStage::NotStarted);
    assert_eq!(purged.observation().lifecycle_revision(), 0);
    assert_eq!(purged.assignment_ledger_len(), 0);
}

#[test]
fn p04_c03_t01_rejected_allocation_requests_have_no_typed_effect() {
    let initial = LifecycleOracle::initial();
    for (tool, arguments, expected) in [
        (
            "coordinator_create",
            json!({
                "parent": null,
                "title": "Fixture Project",
                "expected_workspace_cursor": 1,
                "authorization": null
            }),
            IntentRejectionCode::StaleGeneration,
        ),
        (
            "admin_import",
            json!({
                "project_folder": "plans/P02-wrong-target",
                "expected_workspace_cursor": 0
            }),
            IntentRejectionCode::MalformedArguments,
        ),
        (
            "admin_purge",
            json!({"path":"P01", "confirmation":null}),
            IntentRejectionCode::CoordinationRejected,
        ),
    ] {
        let rejection = lower_mcp_intent(tool, &arguments, &initial)
            .expect_rejected("rejected administrative control");
        assert_eq!(rejection.code(), expected);
        assert_eq!(initial.allocation_cursor(), None);
        assert_eq!(initial.observation().lifecycle_revision(), 0);
        assert_eq!(initial.assignment_ledger_len(), 0);
    }
}

fn request_correction_with_exact_target(
    oracle: LifecycleOracle,
    expected_stage: OracleStage,
    expected_role: Role,
    expected_kind: ActionKind,
    expected_path: Path,
) -> LifecycleOracle {
    let lifecycle_revision = oracle.observation().lifecycle_revision();
    let assignment_generation = oracle
        .observation()
        .eligible_action()
        .expect("review assignment")
        .generation();
    let review = oracle.observation().eligible_action().unwrap().clone();
    let transition = oracle.transition(LifecycleAction::request_correction(review));
    assert_eq!(transition.result(), Some(PublicResult::CorrectionRequested));
    let next = transition.expect_accepted("reserved review must admit correction request");
    let observation = next.observation();
    assert_eq!(observation.stage(), expected_stage);
    assert_eq!(observation.lifecycle_revision(), lifecycle_revision + 1);
    assert_eq!(observation.reservation(), ReservationState::Available);
    let action = observation.eligible_action().unwrap();
    assert_eq!(action.role(), expected_role);
    assert_eq!(action.kind(), expected_kind);
    assert_eq!(action.path(), expected_path);
    assert_eq!(action.generation(), assignment_generation);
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
fn p04_c03_t01_author_completed_retains_assignment_until_accepted_submission() {
    let author = reserve(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    ));
    let assignment = author.observation().eligible_action().unwrap().clone();
    let completed_arguments = submit_arguments(&assignment, "completed");
    let completed = lower_mcp_intent("coordinator_submit", &completed_arguments, &author)
        .expect_action("completed author submission is admitted without advancing");
    assert_eq!(completed.branch(), IntentBranch::CoordinatorSubmitCompleted);
    let completed = accept(
        author,
        completed
            .lifecycle_action()
            .expect("completed author submission records its retained state")
            .clone(),
    );
    assert_eq!(
        completed.observation().stage(),
        OracleStage::AuthoredPlanning
    );
    assert_eq!(
        completed.observation().reservation(),
        ReservationState::Reserved
    );
    let duplicate = lower_mcp_intent("coordinator_submit", &completed_arguments, &completed)
        .expect_action("duplicate completion remains a request-derived semantic intent")
        .lifecycle_action()
        .expect("duplicate completion carries its retained-state transition")
        .clone();
    let rejection = completed
        .clone()
        .transition(duplicate)
        .expect_rejected("an already-completed assignment cannot complete twice");
    assert_eq!(
        rejection.error().code(),
        StableErrorCode::CoordinationRejected
    );
    assert_eq!(rejection.next_state(), &completed);

    let accepted_arguments = submit_arguments(&assignment, "accepted");
    let accepted = lower_mcp_intent("coordinator_submit", &accepted_arguments, &completed)
        .expect_action("accepted author submission advances planning");
    let next = accept(
        completed,
        accepted
            .lifecycle_action()
            .expect("accepted author submission must carry its lifecycle action")
            .clone(),
    );
    assert_eq!(next.observation().stage(), OracleStage::PlanningReview);

    assert_eq!(
        lower_mcp_intent("coordinator_submit", &accepted_arguments, &next)
            .expect_rejected("the superseded author envelope cannot be accepted twice")
            .code(),
        IntentRejectionCode::AuthorizationDenied
    );
}

#[test]
fn p04_c03_t01_stale_coordinator_prompt_during_planning_review_is_authorization_denied() {
    let planning_review = reserve(reserve_and_complete(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    )));

    assert_eq!(
        lower_mcp_intent(
            "coordinator_prompt",
            &json!({"path": "P01", "format": "json"}),
            &planning_review,
        )
        .expect_rejected("the superseded coordinator prompt is no longer authorized")
        .code(),
        IntentRejectionCode::AuthorizationDenied
    );
    assert!(
        lower_mcp_intent(
            "reviewer_prompt",
            &json!({"path": "P01", "format": "json"}),
            &planning_review,
        )
        .is_action(),
        "the current planning reviewer remains authorized"
    );
    assert_eq!(
        lower_mcp_intent(
            "worker_prompt",
            &json!({"path": "P01", "format": "json"}),
            &planning_review,
        )
        .expect_rejected("a different non-current role remains a coordination rejection")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );
}

#[test]
fn p04_c03_t01_returned_reviewer_prompt_is_request_derived_coordination_rejection() {
    let planning_review = reserve(reserve_and_complete(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    )));
    let reviewer = planning_review
        .observation()
        .eligible_action()
        .cloned()
        .expect("planning reviewer");
    let returned = accept(
        planning_review,
        LifecycleAction::return_assignment(reviewer),
    );

    assert_eq!(
        lower_mcp_intent(
            "reviewer_prompt",
            &json!({"path": "P01", "format": "json"}),
            &returned,
        )
        .expect_rejected("returned reviewer prompt requires a fresh reservation")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );
}

#[test]
fn p04_c03_t01_post_holistic_lifecycle_selects_four_ordered_assignments() {
    let mut oracle = canonical_through_holistic_acceptance();
    let expected_assignments = [
        (
            Role::Reviewer,
            PublicationAssignment::InitiativeSprawlReview,
            Path::Initiative,
        ),
        (
            Role::Coordinator,
            PublicationAssignment::SemverClassification,
            Path::Initiative,
        ),
        (
            Role::Coordinator,
            PublicationAssignment::GeneratedPlanningSnapshot,
            Path::Project,
        ),
        (
            Role::Coordinator,
            PublicationAssignment::AuthorizedPublication,
            Path::Project,
        ),
    ];

    for (expected_role, expected_assignment, expected_path) in expected_assignments {
        assert_eq!(
            oracle.observation().stage(),
            OracleStage::PublicationEligible
        );
        let next = lower_mcp_intent("coordinator_next", &json!({"path": "P01"}), &oracle)
            .expect_action("each post-holistic stage must expose its next assignment");
        let reserve_action = next
            .lifecycle_action()
            .expect("coordinator_next must reserve the selected assignment")
            .clone();
        oracle = accept(oracle, reserve_action);
        let assignment = oracle.observation().eligible_action().unwrap().clone();
        assert_eq!(assignment.role(), expected_role);
        assert_eq!(assignment.path(), expected_path);
        assert_eq!(
            assignment.publication_assignment(),
            Some(expected_assignment)
        );

        let completed = lower_mcp_intent(
            "coordinator_submit",
            &submit_arguments(&assignment, "completed"),
            &oracle,
        )
        .expect_action("post-holistic completion is retained until acceptance");
        oracle = accept(
            oracle,
            completed
                .lifecycle_action()
                .expect("completion records the retained assignment state")
                .clone(),
        );
        assert_eq!(
            oracle.observation().reservation(),
            ReservationState::Reserved
        );

        if expected_assignment == PublicationAssignment::AuthorizedPublication {
            assert_eq!(
                lower_mcp_intent(
                    "coordinator_submit",
                    &submit_arguments(&assignment, "accepted"),
                    &oracle,
                )
                .expect_rejected("publication cannot be accepted before its attestation")
                .code(),
                IntentRejectionCode::CoordinationRejected
            );
            oracle = accept(oracle, LifecycleAction::attest_publication());
        }

        let accepted = lower_mcp_intent(
            "coordinator_submit",
            &submit_arguments(&assignment, "accepted"),
            &oracle,
        )
        .expect_action("post-holistic acceptance advances to its successor");
        oracle = accept(
            oracle,
            accepted
                .lifecycle_action()
                .expect("accepted post-holistic assignment must advance")
                .clone(),
        );
    }

    assert!(oracle.observation().is_terminal());
    assert_eq!(oracle.observation().stage(), OracleStage::Published);
    assert_eq!(
        lower_mcp_intent("coordinator_next", &json!({"path": "P01"}), &oracle)
            .expect_rejected("terminal publication has no duplicate next assignment")
            .code(),
        IntentRejectionCode::CoordinationRejected
    );
}

#[test]
fn p04_c03_t01_publication_attestation_retains_authorized_assignment_until_acceptance() {
    let attestation_arguments = json!({"command": {
        "operation": "publication_attestation",
        "path": "P01",
        "target": {"target": "fsck"},
        "snapshot_digest": "sha256:fixture-snapshot",
        "expected_head": "0123456789abcdef",
        "prepared_operation_digest": "sha256:fixture-operation",
        "one_use_proof": "fixture-proof"
    }});
    let authorized = canonical_authorized_publication();
    assert_eq!(
        lower_mcp_intent(
            "coordinator_publish",
            &attestation_arguments,
            &canonical_through_holistic_acceptance(),
        )
        .expect_rejected("attestation is premature before authorized publication")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );
    let assignment = authorized
        .observation()
        .eligible_action()
        .expect("authorized publication remains an assignment")
        .clone();
    let attestation = lower_mcp_intent("coordinator_publish", &attestation_arguments, &authorized)
        .expect_action("publication attestation is admitted in authorized publication");
    let attested = accept(
        authorized,
        attestation
            .lifecycle_action()
            .expect("attestation must record its nonterminal lifecycle effect")
            .clone(),
    );
    assert!(!attested.observation().is_terminal());
    assert!(attested.observation().publication_attested());
    assert_eq!(
        attested.observation().stage(),
        OracleStage::PublicationEligible
    );
    assert_eq!(
        lower_mcp_intent("coordinator_publish", &attestation_arguments, &attested)
            .expect_rejected("the one-use attestation cannot be consumed twice")
            .code(),
        IntentRejectionCode::CoordinationRejected
    );

    let accepted_arguments = submit_arguments(&assignment, "accepted");
    let accepted = lower_mcp_intent("coordinator_submit", &accepted_arguments, &attested)
        .expect_action("accepted publication assignment reaches terminal completion");
    let published = accept(
        attested,
        accepted
            .lifecycle_action()
            .expect("final acceptance carries the terminal transition")
            .clone(),
    );
    assert!(published.observation().is_terminal());
    assert_eq!(published.observation().stage(), OracleStage::Published);
    assert_eq!(
        lower_mcp_intent("coordinator_submit", &accepted_arguments, &published)
            .expect_rejected("terminal publication rejects duplicate acceptance")
            .code(),
        IntentRejectionCode::CoordinationRejected
    );
}

#[test]
fn p04_c03_t01_coordinator_next_exact_reserved_retry_retains_the_assignment() {
    let reserved = reserve(reserve_and_complete(canonical_through_planning()));
    let before = reserved.observation();
    let retained = before
        .eligible_action()
        .expect("checked-out review must remain observable")
        .clone();
    let ledger_len = reserved.assignment_ledger_len();

    for attempt in 1..=2 {
        let retry = lower_mcp_intent("coordinator_next", &json!({"path": "P01"}), &reserved)
            .expect_action("the exact checked-out assignment must be returned idempotently");
        let lifecycle = retry
            .lifecycle_action()
            .expect("same-key retry must retain a reservation transition")
            .clone();
        assert!(
            matches!(&lifecycle, LifecycleAction::Reserve(action) if action == &retained),
            "retry {attempt} changed the current assignment envelope: {lifecycle:?}"
        );

        let transition = reserved.clone().transition(lifecycle);
        assert_eq!(transition.result(), Some(PublicResult::AssignmentReserved));
        let retried = transition.expect_accepted("same-key retry must remain admitted");
        assert_eq!(retried, reserved);
        assert_eq!(
            retried.observation().lifecycle_revision(),
            before.lifecycle_revision()
        );
        assert_eq!(
            retried
                .observation()
                .eligible_action()
                .expect("retry must retain the assignment")
                .generation(),
            retained.generation()
        );
        assert_eq!(retried.assignment_ledger_len(), ledger_len);
        assert_eq!(
            retried.observation().task_two_readiness(),
            before.task_two_readiness(),
            "same-key retry must not release a successor"
        );
    }
}

#[test]
fn p04_c03_t01_reserved_retry_rejects_wrong_key_and_non_assignment_controls() {
    let foreign = accept(
        LifecycleOracle::initial_for_fixture("fixture-workspace/foreign"),
        LifecycleAction::start_fresh(),
    )
    .observation()
    .eligible_action()
    .expect("foreign author assignment")
    .clone();
    let local = reserve(accept(
        LifecycleOracle::initial_for_fixture("fixture-workspace/local"),
        LifecycleAction::start_fresh(),
    ));
    let foreign_retry = local
        .clone()
        .transition(LifecycleAction::reserve(foreign))
        .expect_rejected("a foreign-workspace envelope must not select local reserved work");
    assert_eq!(
        foreign_retry.error().code(),
        StableErrorCode::CoordinationRejected
    );
    assert_eq!(foreign_retry.next_state(), &local);

    let reserved_review = reserve(reserve_and_complete(canonical_through_planning()));
    assert_eq!(
        lower_mcp_intent(
            "coordinator_next",
            &json!({"path": "P01/I01/S01/C01/T01"}),
            &reserved_review,
        )
        .expect_rejected("coordinator_next accepts only the exact project selection path")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );
    let current = reserved_review
        .observation()
        .eligible_action()
        .expect("reserved task review")
        .clone();
    let stale = reserved_review
        .clone()
        .transition(LifecycleAction::reserve(current.clone().stale()))
        .expect_rejected("stale-generation retry must remain rejected");
    assert_eq!(stale.error().code(), StableErrorCode::StaleGeneration);
    assert_eq!(stale.next_state(), &reserved_review);

    let completed_review = accept(reserved_review, LifecycleAction::record_completion(current));
    assert_eq!(
        lower_mcp_intent(
            "coordinator_next",
            &json!({"path": "P01"}),
            &completed_review,
        )
        .expect_rejected("completed review is not a checked-out same-key retry")
        .code(),
        IntentRejectionCode::CoordinationRejected
    );

    let old_task_two = canonical_through_task_one_review()
        .observation()
        .eligible_action()
        .expect("task-two implementation before invalidation")
        .clone();
    let invalidated = accept(
        canonical_through_task_one_review(),
        LifecycleAction::invalidate_from(Path::TaskOne),
    );
    let invalidated_retry = invalidated
        .clone()
        .transition(LifecycleAction::reserve(old_task_two))
        .expect_rejected("an invalidated assignment cannot be recovered as the current key");
    assert_eq!(
        invalidated_retry.error().code(),
        StableErrorCode::CoordinationRejected
    );
    assert_eq!(invalidated_retry.next_state(), &invalidated);

    for non_assignment in [LifecycleOracle::initial(), {
        let mut terminal = canonical_through_holistic_acceptance();
        for _ in 0..4 {
            terminal = accept_current_post_holistic_assignment(terminal);
        }
        terminal
    }] {
        assert_eq!(
            lower_mcp_intent("coordinator_next", &json!({"path": "P01"}), &non_assignment,)
                .expect_rejected("non-assignment state must not admit coordinator_next")
                .code(),
            IntentRejectionCode::CoordinationRejected
        );
    }
}

#[test]
fn p04_c03_t01_returned_next_remains_a_distinct_reseed_intent() {
    let reserved = reserve(accept(
        LifecycleOracle::initial(),
        LifecycleAction::start_fresh(),
    ));
    let assignment = reserved
        .observation()
        .eligible_action()
        .expect("reserved author assignment")
        .clone();
    let returned = accept(
        reserved,
        LifecycleAction::return_assignment(assignment.clone()),
    );
    let reseed = lower_mcp_intent("coordinator_next", &json!({"path": "P01"}), &returned)
        .expect_action("returned assignment must retain its reseed behavior");
    let lifecycle = reseed
        .lifecycle_action()
        .expect("returned assignment selection must mutate")
        .clone();
    assert!(
        matches!(&lifecycle, LifecycleAction::Reseed(action) if action == returned.observation().eligible_action().expect("returned envelope")),
        "returned selection was weakened into an ordinary reserve: {lifecycle:?}"
    );
    let reseeded = returned
        .transition(lifecycle)
        .expect_accepted("returned assignment reseed must remain admitted");
    assert_eq!(
        reseeded
            .observation()
            .eligible_action()
            .expect("reseeded author assignment")
            .generation(),
        assignment.generation() + 1
    );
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
    assert_eq!(states.len(), 44);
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
    assert_eq!(cells, 34 * 44);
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
fn p04_c03_t01_submitted_assignment_path_is_exact_for_every_lifecycle_target() {
    let targets = [
        Path::Project,
        Path::Initiative,
        Path::Cycle,
        Path::TaskOne,
        Path::TaskTwo,
    ];

    for target in targets {
        let available = LifecycleOracle::fixtures_for_each_stage()
            .into_iter()
            .find(|candidate| {
                let observation = candidate.observation();
                observation.reservation() == ReservationState::Available
                    && observation
                        .eligible_action()
                        .is_some_and(|action| action.path() == target)
            })
            .unwrap_or_else(|| panic!("available fixture assignment for {target:?}"));
        let action = available
            .observation()
            .eligible_action()
            .cloned()
            .expect("available assignment");
        let reserved = accept(available, LifecycleAction::reserve(action.clone()));

        let correct = json!({
            "path": target.normalized(),
            "generation": action.generation(),
            "context_digest": "sha256:fixture-context",
            "outcome": "returned"
        });
        assert!(
            lower_mcp_intent("coordinator_submit", &correct, &reserved).is_action(),
            "exact submitted target {target:?} must be admitted"
        );

        for substituted in Path::ALL {
            if substituted == target {
                continue;
            }
            let mut wrong = correct.clone();
            wrong["path"] = json!(substituted.normalized());
            assert_eq!(
                lower_mcp_intent("coordinator_submit", &wrong, &reserved)
                    .expect_rejected("wrong assignment target must reject before transition")
                    .code(),
                IntentRejectionCode::CoordinationRejected,
                "submitted {substituted:?} substituted for {target:?}"
            );
        }
    }
}

#[test]
fn p04_c03_t01_normalized_intent_is_independent_of_arbitrary_scenario_and_step_ids() {
    let worker = reserve(canonical_through_planning());
    let arguments = json!({
        "path": "P01/I01/S01/C01/T01",
        "generation": worker.observation().eligible_action().expect("worker").generation(),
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

    let mut oracle = canonical_through_holistic_acceptance();
    assert_eq!(
        oracle.observation().stage(),
        OracleStage::PublicationEligible
    );
    for _ in 0..4 {
        oracle = accept_current_post_holistic_assignment(oracle);
    }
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
    assert_eq!(action.generation(), 1);
    assert_eq!(action.state(), WorkState::Eligible);

    let imported_candidate = imported_candidate();
    assert_eq!(imported_candidate.allocation_cursor(), Some(1));
    assert!(imported_candidate.is_imported_candidate());
    let lowered = lower_mcp_intent(
        "coordinator_start",
        &json!({"path": "P01"}),
        &imported_candidate,
    )
    .expect_action("actual start request must consume imported-candidate state");
    assert_eq!(
        lowered.lifecycle_action(),
        Some(&LifecycleAction::start_imported_candidate())
    );
    let transition = imported_candidate.transition(
        lowered
            .lifecycle_action()
            .expect("imported start transition")
            .clone(),
    );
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
        imported_candidate(),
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
        .expect_rejected("duplicate submission must not match the successor assignment");
    assert_eq!(
        duplicate_submission.error().code(),
        StableErrorCode::CoordinationRejected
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
                        if action.generation() == current_assignment_generation(&before)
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
                            if action.generation() == current_assignment_generation(&before)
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
                action.generation() == current_assignment_generation(&case.before().observation())
            })
        })
        .count();
    let stale_generation_assignment_cells = matrix
        .iter()
        .filter(|case| {
            assignment_envelope(case.action()).is_some_and(|action| {
                action.generation() != current_assignment_generation(&case.before().observation())
            })
        })
        .count();
    let non_assignment_cells =
        matrix.len() - same_generation_assignment_cells - stale_generation_assignment_cells;

    assert_eq!(same_generation_assignment_cells, 679);
    assert_eq!(stale_generation_assignment_cells, 287);
    assert_eq!(non_assignment_cells, 440);
    assert_eq!(matrix.len(), 1_406);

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
            "reseed",
            "record_completion",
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
                            action.generation() == current_assignment_generation(&before)
                                && action.state() == envelope_state
                        })
                })
                .count();
            let expected_count = if reservation == ReservationState::Available {
                13
            } else {
                14
            };
            assert_eq!(
                count, expected_count,
                "each work stage must cover {reservation:?} x {envelope_state:?} x {operation}"
            );
        }
    }
    assert!(matrix.iter().all(|case| {
        let before = case.before().observation();
        assignment_envelope(case.action()).is_none_or(|action| {
            action.generation() != current_assignment_generation(&before)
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
        PublicResult::PublicationAttested,
        PublicResult::Published,
    ] {
        assert!(
            admitted_results.contains(&result),
            "closed matrix omitted public result {result:?}"
        );
    }
    assert_eq!(authorization_denials, 275);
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
        FixtureMutation::LifecycleRevision,
        FixtureMutation::AssignmentGeneration,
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
        FixtureMutation::PublicationAttestation,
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
