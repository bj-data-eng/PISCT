use std::collections::BTreeSet;

use super::{
    dependency_replanning_matrix::{
        CoordinationIdentity, CycleIdentity, DependencyEdit, DependencyReplanningMatrix,
        ExpectedResult, MatrixCase, OracleDependencyGraph, PreparedOracleExpectation,
        ProjectIdentity, TaskIdentity,
    },
    dependency_replanning_observation::{ObservationError, PreparedObservationClosure},
    dependency_replanning_program::{
        BindingError, CaptureSlot, CapturedBindings, CapturedValue, DependencyReplanningPrograms,
        ProgramValidationError, PublicOperation, PublicRequestShape, ValidatedPublicProgram,
        authored_program_for_test,
    },
    dependency_replanning_receipt::{
        CleanupReport, NormalizedActionState, NormalizedFindingState, NormalizedGitOperationState,
        NormalizedPublicReadback, NormalizedPublicState, NormalizedStage, ObservationEvidence,
        PublicResultClass, PublicResultEnvelope,
    },
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

fn matrix() -> DependencyReplanningMatrix {
    DependencyReplanningMatrix::parse(MATRIX).expect("reviewed C05 matrix")
}

fn project() -> ProjectIdentity {
    ProjectIdentity::new(1).expect("positive project")
}

fn task(number: u16) -> TaskIdentity {
    TaskIdentity::new(project(), 1, 2, 5, number).expect("positive canonical task path")
}

fn graph() -> OracleDependencyGraph {
    OracleDependencyGraph::try_new(project(), [task(1), task(2), task(3), task(4)])
        .expect("four-task oracle")
}

fn bindings(program: &ValidatedPublicProgram) -> CapturedBindings {
    CapturedBindings::try_new(
        program,
        [
            (
                CaptureSlot::Workspace,
                CapturedValue::Text("repo-sha256:fixture-workspace".into()),
            ),
            (
                CaptureSlot::PrimaryClient,
                CapturedValue::Text("client-primary".into()),
            ),
            (
                CaptureSlot::PrimaryTarget,
                CapturedValue::Text("P01/I01/S02/C05/T01".into()),
            ),
            (
                CaptureSlot::TaskOnePath,
                CapturedValue::Text("P01/I01/S02/C05/T01".into()),
            ),
            (
                CaptureSlot::TaskTwoPath,
                CapturedValue::Text("P01/I01/S02/C05/T02".into()),
            ),
            (
                CaptureSlot::TaskThreePath,
                CapturedValue::Text("P01/I01/S02/C05/T03".into()),
            ),
            (
                CaptureSlot::TaskFourPath,
                CapturedValue::Text("P01/I01/S02/C05/T04".into()),
            ),
            (CaptureSlot::RequestedGeneration, CapturedValue::Number(7)),
            (CaptureSlot::ObservedGeneration, CapturedValue::Number(8)),
            (
                CaptureSlot::ContextKey,
                CapturedValue::Text("context-key:fixture".into()),
            ),
            (
                CaptureSlot::ContextDigest,
                CapturedValue::Text("sha256:fixture-context".into()),
            ),
            (
                CaptureSlot::AcceptedSnapshot,
                CapturedValue::Text("snapshot:accepted".into()),
            ),
            (
                CaptureSlot::CandidateSnapshot,
                CapturedValue::Text("snapshot:candidate".into()),
            ),
            (
                CaptureSlot::Assignment,
                CapturedValue::Text("assignment:fixture".into()),
            ),
            (CaptureSlot::AllocationCursor, CapturedValue::Number(11)),
            (CaptureSlot::LifecycleRevision, CapturedValue::Number(19)),
            (
                CaptureSlot::CleanupOwner,
                CapturedValue::Text("fixture-owner:case".into()),
            ),
        ],
    )
    .expect("complete typed capture bindings")
}

fn add(target: u16, prerequisite: u16) -> DependencyEdit {
    DependencyEdit::add(
        CoordinationIdentity::Task(task(target)),
        CoordinationIdentity::Task(task(prerequisite)),
    )
}

fn remove(target: u16, prerequisite: u16) -> DependencyEdit {
    DependencyEdit::remove(
        CoordinationIdentity::Task(task(target)),
        CoordinationIdentity::Task(task(prerequisite)),
    )
}

fn oracle_fixture(case: &MatrixCase) -> (OracleDependencyGraph, PreparedOracleExpectation) {
    let mut oracle = graph();
    let (pre_edits, request_edits) = match case.id().as_str().as_str() {
        "TOP-02" => (vec![], vec![add(2, 1)]),
        "TOP-03" => (vec![], vec![add(2, 1), add(3, 2)]),
        "TOP-04" => (vec![], vec![add(3, 2), add(3, 1)]),
        "TOP-05" => (vec![], vec![add(2, 1), add(3, 1)]),
        "TOP-06" => (vec![], vec![add(2, 1), add(4, 3)]),
        "TOP-07" => (vec![add(2, 1)], vec![remove(2, 1)]),
        "TOP-08" => (vec![], vec![]),
        "TOP-09" => (vec![], vec![add(4, 3), add(4, 1), add(4, 2)]),
        "NEG-01" => (vec![], vec![add(2, 1), add(2, 1)]),
        "NEG-02" => (vec![add(2, 1)], vec![add(2, 1)]),
        "NEG-03" => (vec![], vec![remove(2, 1)]),
        "NEG-04" => (vec![], vec![add(1, 1)]),
        "NEG-05" => (vec![add(1, 2)], vec![add(2, 1)]),
        "NEG-06" => (vec![add(1, 2), add(2, 3)], vec![add(3, 1)]),
        "NEG-07" => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Task(
                    TaskIdentity::new(project(), 1, 2, 5, 99).expect("unknown task identity"),
                ),
            )],
        ),
        "NEG-08" => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Cycle(
                    CycleIdentity::new(project(), 1, 2, 5).expect("cycle identity"),
                ),
            )],
        ),
        "NEG-09" => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Task(
                    TaskIdentity::new(
                        ProjectIdentity::new(2).expect("foreign project"),
                        1,
                        2,
                        5,
                        1,
                    )
                    .expect("foreign task"),
                ),
            )],
        ),
        "NEG-10" => (vec![], vec![]),
        id if case.expected_result() == ExpectedResult::CoordinationRejected => {
            let _ = id;
            (vec![], vec![add(1, 1)])
        }
        _ => (vec![], vec![]),
    };
    oracle
        .apply_proposed_batch(&pre_edits)
        .expect("authored oracle pre-state");
    let expectation = oracle
        .prepare_batch_expectation(case, &request_edits)
        .expect("authored result and independent oracle pre-state agree");
    (oracle, expectation)
}

#[derive(Debug, Clone)]
struct Fixture {
    program: ValidatedPublicProgram,
    bindings: CapturedBindings,
    oracle: PreparedOracleExpectation,
    pre: NormalizedPublicState,
    post: NormalizedPublicState,
    evidence: ObservationEvidence,
}

fn fixture(case_id: &str) -> Fixture {
    let matrix = matrix();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("validated public programs");
    let program = programs
        .program(case_id)
        .expect("known matrix case")
        .clone();
    let case = matrix.case(case_id).expect("known matrix row");
    let (graph, oracle) = oracle_fixture(case);
    let bindings = bindings(&program);
    let pre = NormalizedPublicState::fixture(
        &bindings,
        [task(1), task(2), task(3), task(4)],
        graph.edges().clone(),
        graph.eligible_tasks(),
    );
    let mut post = NormalizedPublicState::fixture(
        &bindings,
        [task(1), task(2), task(3), task(4)],
        oracle.expected_edges().clone(),
        oracle.expected_eligible().to_vec(),
    );
    if program.expected_result() != ExpectedResult::Success {
        post = pre.clone();
    }
    let owner = program.materialized_readback_owner(&bindings);
    let cleanup = CleanupReport::expected(&program.materialized_cleanup_owner(&bindings));
    let evidence = ObservationEvidence {
        execution_id: format!("execution:{case_id}"),
        case_id: case_id.to_owned(),
        program_token: program.token(),
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        result: PublicResultEnvelope::expected(&program, &bindings),
        pre_readback: NormalizedPublicReadback {
            owner: owner.clone(),
            state: pre.clone(),
        },
        post_readback: NormalizedPublicReadback {
            owner,
            state: post.clone(),
        },
        cleanup,
    };
    Fixture {
        program,
        bindings,
        oracle,
        pre,
        post,
        evidence,
    }
}

fn prepared(fixture: &Fixture) -> PreparedObservationClosure {
    let mut closure = PreparedObservationClosure::new();
    closure
        .prepare(
            &fixture.program,
            fixture.oracle.clone(),
            &fixture.bindings,
            fixture.pre.clone(),
            fixture.post.clone(),
        )
        .expect("fixture prepares before execution");
    closure
}

#[test]
fn p04_c05_t02_every_matrix_row_has_one_fresh_validated_public_program_and_readback_owner() {
    let matrix = matrix();
    let catalog = DependencyReplanningPrograms::lower(&matrix).expect("all rows lower");
    assert_eq!(catalog.programs().len(), 49);
    assert_eq!(
        catalog
            .programs()
            .iter()
            .map(|program| program.id().as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        49
    );
    for program in catalog.programs() {
        assert_eq!(
            program
                .operations()
                .filter(|operation| { *operation == PublicOperation::CoordinatorStatus })
                .count(),
            1,
            "{} owns exactly one status readback",
            program.id().as_str()
        );
        assert!(!program.capabilities().is_empty());
        assert_eq!(program.requests().count(), program.operations().count());
        let bound = bindings(program);
        let owner = program.materialized_readback_owner(&bound);
        assert_eq!(owner.workspace, bound.text(CaptureSlot::Workspace));
        assert_eq!(owner.client, bound.text(CaptureSlot::PrimaryClient));
        assert_eq!(owner.target, bound.text(CaptureSlot::PrimaryTarget));
        let cleanup = program.materialized_cleanup_owner(&bound);
        assert_eq!(cleanup.expected_spawned_processes, 0);
        assert_eq!(cleanup.expected_database_residue, 0);
    }

    let administrative_cases = catalog
        .programs()
        .iter()
        .filter(|program| {
            program
                .operations()
                .any(|operation| operation == PublicOperation::AdminCorrect)
        })
        .map(|program| program.case_id().as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        administrative_cases,
        BTreeSet::from([
            "RPL-02".to_owned(),
            "RPL-05".to_owned(),
            "RPL-07".to_owned(),
            "RES-05".to_owned(),
        ])
    );
    assert_eq!(
        catalog
            .program("RPL-02")
            .expect("candidate-freeze row")
            .result_operations()
            .len(),
        6,
        "the composite freeze request binds every rejected operation in one envelope"
    );
    assert!(
        catalog
            .programs()
            .iter()
            .filter(|program| program.case_id().as_str() != "RPL-02")
            .all(|program| program.result_operations().len() == 1)
    );
    assert_eq!(
        catalog
            .programs()
            .iter()
            .flat_map(ValidatedPublicProgram::requests)
            .filter(|request| matches!(request, PublicRequestShape::DependencyEdit(_)))
            .count(),
        24,
        "nine topology edit calls, fourteen invalid-topology calls, and one frozen replanning edit"
    );
}

#[test]
fn p04_c05_t02_normalized_readback_vocabulary_is_closed_for_all_replanning_phases() {
    assert_eq!(
        [
            NormalizedStage::Planning,
            NormalizedStage::Implementation,
            NormalizedStage::ImmediateReview,
            NormalizedStage::ReplanningReview,
            NormalizedStage::Interrupted,
            NormalizedStage::Complete,
        ]
        .len(),
        6
    );
    assert_eq!(
        [
            NormalizedActionState::Pending,
            NormalizedActionState::Reserved,
            NormalizedActionState::Accepted,
            NormalizedActionState::Invalidated,
        ]
        .len(),
        4
    );
}

#[test]
fn p04_c05_t02_program_validation_fails_closed_for_every_required_axis() {
    let matrix = matrix();
    let case = matrix.case("TOP-02").expect("row");

    let mut missing_capability = authored_program_for_test(case, 1);
    missing_capability.remove_capability_for_test();
    assert!(matches!(
        missing_capability.validate(),
        Err(ProgramValidationError::MissingCapability(_))
    ));

    let mut duplicate_capability = authored_program_for_test(case, 1);
    duplicate_capability.duplicate_capability_for_test();
    assert_eq!(
        duplicate_capability.validate(),
        Err(ProgramValidationError::DuplicateCapability)
    );

    let mut missing_operation = authored_program_for_test(case, 1);
    missing_operation.remove_operation_for_test();
    assert!(missing_operation.validate().is_err());

    for slot in CaptureSlot::ALL {
        let mut missing_capture = authored_program_for_test(case, 1);
        missing_capture.remove_capture_for_test(slot);
        assert!(matches!(
            missing_capture.validate(),
            Err(ProgramValidationError::MissingCapture(observed)) if observed == slot
        ));
    }

    let mut duplicate_capture = authored_program_for_test(case, 1);
    duplicate_capture.duplicate_capture_for_test(CaptureSlot::ContextDigest);
    assert_eq!(
        duplicate_capture.validate(),
        Err(ProgramValidationError::DuplicateCapture)
    );

    let mut missing_result = authored_program_for_test(case, 1);
    missing_result.remove_result_envelope_for_test();
    assert_eq!(
        missing_result.validate(),
        Err(ProgramValidationError::MissingResultEnvelope)
    );

    let mut missing_readback = authored_program_for_test(case, 1);
    missing_readback.remove_readback_owner_for_test();
    assert_eq!(
        missing_readback.validate(),
        Err(ProgramValidationError::ReadbackOwnerCount(0))
    );

    let mut duplicate_readback = authored_program_for_test(case, 1);
    duplicate_readback.duplicate_readback_owner_for_test();
    assert_eq!(
        duplicate_readback.validate(),
        Err(ProgramValidationError::ReadbackOwnerCount(2))
    );

    let mut missing_cleanup = authored_program_for_test(case, 1);
    missing_cleanup.remove_cleanup_for_test();
    assert_eq!(
        missing_cleanup.validate(),
        Err(ProgramValidationError::CleanupOwnerCount(0))
    );

    let mut process_residue = authored_program_for_test(case, 1);
    process_residue.add_process_residue_for_test();
    assert_eq!(
        process_residue.validate(),
        Err(ProgramValidationError::CleanupContract)
    );
}

#[test]
fn p04_c05_t02_capture_bindings_are_complete_unique_and_typed_before_execution() {
    let fixture = fixture("TOP-02");
    let values = fixture.bindings.clone();
    assert_eq!(
        values.text(CaptureSlot::Workspace),
        "repo-sha256:fixture-workspace"
    );
    assert_eq!(values.number(CaptureSlot::RequestedGeneration), 7);

    let missing = CapturedBindings::try_new(
        &fixture.program,
        [(
            CaptureSlot::Workspace,
            CapturedValue::Text("repo-sha256:fixture-workspace".into()),
        )],
    );
    assert!(matches!(missing, Err(BindingError::Missing(_))));

    let duplicate = CapturedBindings::try_new(
        &fixture.program,
        [
            (
                CaptureSlot::Workspace,
                CapturedValue::Text("repo-sha256:first".into()),
            ),
            (
                CaptureSlot::Workspace,
                CapturedValue::Text("repo-sha256:second".into()),
            ),
        ],
    );
    assert_eq!(
        duplicate,
        Err(BindingError::Duplicate(CaptureSlot::Workspace))
    );

    let wrong_type = CapturedBindings::try_new(
        &fixture.program,
        [(CaptureSlot::Workspace, CapturedValue::Number(1))],
    );
    assert!(matches!(wrong_type, Err(BindingError::TypeMismatch { .. })));
    assert_eq!(values.number(CaptureSlot::ObservedGeneration), 8);
}

#[test]
fn p04_c05_t02_observation_without_pre_execution_preparation_fails_and_earns_no_receipt() {
    let fixture = fixture("TOP-02");
    let mut closure = PreparedObservationClosure::new();
    assert_eq!(
        closure.observe(fixture.evidence),
        Err(ObservationError::NotPrepared)
    );
    assert!(closure.committed_receipt().is_none());
}

#[test]
fn p04_c05_t02_every_row_prepares_one_typed_pending_expectation_before_transport() {
    let matrix = matrix();
    for case in matrix.cases() {
        let fixture = fixture(&case.id().as_str());
        let mut closure = PreparedObservationClosure::new();
        closure
            .prepare(
                &fixture.program,
                fixture.oracle.clone(),
                &fixture.bindings,
                fixture.pre.clone(),
                fixture.post.clone(),
            )
            .unwrap_or_else(|error| panic!("{} failed preparation: {error:?}", case.id().as_str()));
        assert_eq!(
            closure.prepare(
                &fixture.program,
                fixture.oracle,
                &fixture.bindings,
                fixture.pre,
                fixture.post,
            ),
            Err(ObservationError::AlreadyPrepared)
        );
        assert!(closure.committed_receipt().is_none());
    }
}

#[test]
fn p04_c05_t02_prepare_rejects_a_mismatched_program_without_installing_intent() {
    let fixture = fixture("TOP-02");
    let foreign = self::fixture("TOP-03");
    let mut closure = PreparedObservationClosure::new();
    assert_eq!(
        closure.prepare(
            &fixture.program,
            foreign.oracle,
            &fixture.bindings,
            fixture.pre,
            fixture.post,
        ),
        Err(ObservationError::CaseMismatch)
    );
    assert!(closure.committed_receipt().is_none());
    assert_eq!(
        closure.observe(fixture.evidence),
        Err(ObservationError::NotPrepared)
    );
}

#[test]
fn p04_c05_t02_success_and_rejection_commit_exactly_one_authoritative_receipt() {
    for case_id in ["TOP-02", "NEG-04"] {
        let fixture = fixture(case_id);
        let mut closure = prepared(&fixture);
        let evidence = fixture.evidence.clone();
        let receipt = closure
            .observe(evidence.clone())
            .expect("exact observation");
        assert_eq!(receipt.execution_id(), evidence.execution_id);
        assert_eq!(receipt.case_id(), case_id);
        assert_eq!(receipt.program_id(), fixture.program.id());
        assert_eq!(receipt.workspace(), evidence.workspace);
        assert_eq!(receipt.client(), evidence.client);
        assert_eq!(receipt.target(), evidence.target);
        assert_eq!(receipt.result(), &evidence.result);
        assert_eq!(receipt.pre_readback(), &evidence.pre_readback);
        assert_eq!(receipt.post_readback(), &evidence.post_readback);
        assert_eq!(
            receipt.required_readback(),
            fixture.program.required_readback()
        );
        assert_eq!(receipt.cleanup(), &evidence.cleanup);
        assert_eq!(
            closure.observe(evidence),
            Err(ObservationError::SecondCommit)
        );
        assert_eq!(
            closure.prepare(
                &fixture.program,
                fixture.oracle,
                &fixture.bindings,
                fixture.pre,
                fixture.post,
            ),
            Err(ObservationError::IntentConsumed)
        );
    }
}

#[test]
fn p04_c05_t02_observation_rejects_identity_result_readback_and_cleanup_mutations_uncommitted() {
    let fixture = fixture("TOP-02");
    let other_program_token = self::fixture("TOP-03").program.token();
    let mutations: Vec<(ObservationEvidence, ObservationError)> = vec![
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.execution_id.clear();
                evidence
            },
            ObservationError::MissingExecutionIdentity,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.case_id = "TOP-03".into();
                evidence
            },
            ObservationError::CaseMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.program_token = other_program_token;
                evidence
            },
            ObservationError::ProgramMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.workspace = "repo-sha256:substituted".into();
                evidence
            },
            ObservationError::WorkspaceMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.client = "client-substituted".into();
                evidence
            },
            ObservationError::ClientMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.target = "P09/I09/S09/C09/T09".into();
                evidence
            },
            ObservationError::TargetMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.result.class = PublicResultClass::CoordinationRejected;
                evidence
            },
            ObservationError::ResultMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.result.operation_names[0] = "coordinator_status".into();
                evidence
            },
            ObservationError::ResultMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.result.target = "P09/I09/S09/C09/T09".into();
                evidence
            },
            ObservationError::ResultMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.pre_readback.state.lifecycle_revision += 1;
                evidence
            },
            ObservationError::ReadbackMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.post_readback.owner.client = "wrong-observer".into();
                evidence
            },
            ObservationError::ReadbackMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.cleanup.spawned_processes = 1;
                evidence
            },
            ObservationError::CleanupMismatch,
        ),
        (
            {
                let mut evidence = fixture.evidence.clone();
                evidence.cleanup.database_residue = 1;
                evidence
            },
            ObservationError::CleanupMismatch,
        ),
    ];
    let mut closure = prepared(&fixture);
    for (evidence, expected) in mutations {
        assert_eq!(closure.observe(evidence), Err(expected));
        assert!(closure.committed_receipt().is_none());
    }
    assert!(closure.observe(fixture.evidence).is_ok());
}

#[test]
fn p04_c05_t02_all_result_classes_are_exact_and_stale_generations_are_bound() {
    let cases = [
        ("TOP-01", PublicResultClass::Success),
        ("NEG-04", PublicResultClass::CoordinationRejected),
        (
            "NEG-10",
            PublicResultClass::StaleGeneration {
                expected: 7,
                observed: 8,
            },
        ),
        ("REC-08", PublicResultClass::AuthorizationDenied),
        ("RES-03", PublicResultClass::RetryableBackendFailure),
    ];
    for (case_id, expected) in cases {
        let fixture = fixture(case_id);
        assert_eq!(fixture.evidence.result.class, expected);
    }

    let fixture = fixture("NEG-10");
    let mut evidence = fixture.evidence.clone();
    evidence.result.class = PublicResultClass::StaleGeneration {
        expected: 6,
        observed: 8,
    };
    let mut closure = prepared(&fixture);
    assert_eq!(
        closure.observe(evidence),
        Err(ObservationError::ResultMismatch)
    );
    assert!(closure.committed_receipt().is_none());
}

#[test]
fn p04_c05_t02_joint_nested_normalized_readback_divergence_cannot_self_certify() {
    let fixture = fixture("TOP-02");
    let mut evidence = fixture.evidence.clone();
    evidence.pre_readback.state.planning.candidate_snapshot = Some("snapshot:forged".into());
    evidence.post_readback.state.planning.candidate_snapshot = Some("snapshot:forged".into());
    for readback in [&mut evidence.pre_readback, &mut evidence.post_readback] {
        let assignment = readback
            .state
            .assignments
            .get_mut(&task(1))
            .expect("fixture assignment");
        assignment.context_digest = "sha256:forged".into();
        assignment.state = NormalizedActionState::Accepted;
        readback
            .state
            .evidence_digests
            .insert(task(1), "sha256:forged".into());
        readback.state.git_evidence.status_digest = "sha256:forged-status".into();
        readback.state.findings.push(NormalizedFindingState {
            finding_id: "finding:forged".into(),
            path: "P01/I01/S02/C05/T01".into(),
            kind: "implementation".into(),
            severity: "critical".into(),
            summary: "forged".into(),
            disposition: "open".into(),
        });
        readback.state.generated_operation = Some(NormalizedGitOperationState {
            kind: "generated_plans".into(),
            state: "recorded".into(),
            recovery: "complete".into(),
            prepared_digest: "sha256:forged-operation".into(),
            expected_head: "commit:forged".into(),
            resulting_commit: Some("commit:forged".into()),
            snapshot_digest: "sha256:forged-snapshot".into(),
            target: None,
            failure: None,
            attestation_state: None,
        });
    }
    let mut closure = prepared(&fixture);
    assert_eq!(
        closure.observe(evidence),
        Err(ObservationError::ReadbackMismatch)
    );
    assert!(closure.committed_receipt().is_none());
}

#[test]
fn p04_c05_t02_rejection_preparation_requires_exact_full_no_effect_state() {
    let fixture = fixture("NEG-04");
    let mut changed_post = fixture.post.clone();
    changed_post.lifecycle_revision += 1;
    let mut closure = PreparedObservationClosure::new();
    assert_eq!(
        closure.prepare(
            &fixture.program,
            fixture.oracle,
            &fixture.bindings,
            fixture.pre,
            changed_post,
        ),
        Err(ObservationError::RejectedEffect)
    );
    assert!(closure.committed_receipt().is_none());
}

#[test]
fn p04_c05_t02_fixtures_are_typed_in_memory_descriptions_with_no_process_or_database_path() {
    let sources = [
        include_str!("dependency_replanning_program.rs"),
        include_str!("dependency_replanning_receipt.rs"),
        include_str!("dependency_replanning_observation.rs"),
    ];
    let forbidden = [
        ["Mcp", "Process"].concat(),
        ["std::", "process"].concat(),
        ["Command", "::new"].concat(),
        ["turso", "::"].concat(),
        ["Store", "::open"].concat(),
    ];
    for source in sources {
        for token in &forbidden {
            assert!(!source.contains(token), "T02 source contains {token}");
        }
    }
    let fixture = fixture("RES-05");
    assert_eq!(fixture.evidence.cleanup.spawned_processes, 0);
    assert_eq!(fixture.evidence.cleanup.database_residue, 0);
}
