use std::collections::{BTreeMap, BTreeSet};

use super::{
    dependency_replanning_matrix::{
        CoordinationIdentity, CycleIdentity, DependencyEdit, DependencyReplanningMatrix,
        MatrixCase, OracleDependencyGraph, PreparedOracleExpectation, ProjectIdentity,
        TaskIdentity,
    },
    dependency_replanning_observation::{ObservationError, PreparedObservationClosure},
    dependency_replanning_program::{
        AssignmentReference, BasisState, BindingError, CaptureSlot, CapturedBindings,
        CapturedValue, CaseSemantic, DependencyMutationKind, DependencyReplanningPrograms,
        DescriptorActionState, DocumentMutation, ProgramValidationError, PublicOperation,
        PublicRequestShape, ReviewLifecycleState, TaskLifecycleState, TaskReference,
        ValidatedPublicProgram, authored_program_for_test,
    },
    dependency_replanning_receipt::{
        CapturedAssignmentState, CapturedPlanningState, CapturedPublicReadback,
        CapturedPublicState, CapturedTransportResult, CleanupReport, NormalizedActionState,
        NormalizedFindingState, NormalizedGitEvidenceState, NormalizedGitOperationState,
        NormalizedStage, ObservationEvidence, PublicResultClass,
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
    let (pre_edits, request_edits, external_no_effect) = match case.id().as_str().as_str() {
        "TOP-01" => (vec![], vec![], false),
        "TOP-02" => (vec![], vec![add(2, 1)], false),
        "TOP-03" => (vec![], vec![add(2, 1), add(3, 2)], false),
        "TOP-04" => (vec![], vec![add(3, 2), add(3, 1)], false),
        "TOP-05" => (vec![], vec![add(2, 1), add(3, 1)], false),
        "TOP-06" => (vec![], vec![add(2, 1), add(4, 3)], false),
        "TOP-07" => (vec![add(2, 1)], vec![remove(2, 1)], false),
        "TOP-08" => (vec![], vec![], false),
        "TOP-09" => (vec![], vec![add(4, 3), add(4, 1), add(4, 2)], false),
        "TOP-10" => (vec![], vec![], false),
        "NEG-01" => (vec![], vec![add(2, 1), add(2, 1)], false),
        "NEG-02" => (vec![add(2, 1)], vec![add(2, 1)], false),
        "NEG-03" => (vec![], vec![remove(2, 1)], false),
        "NEG-04" => (vec![], vec![add(1, 1)], false),
        "NEG-05" => (vec![add(1, 2)], vec![add(2, 1)], false),
        "NEG-06" => (vec![add(1, 2), add(2, 3)], vec![add(3, 1)], false),
        "NEG-07" => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Task(
                    TaskIdentity::new(project(), 1, 2, 5, 99).expect("unknown task identity"),
                ),
            )],
            false,
        ),
        "NEG-08" => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Cycle(
                    CycleIdentity::new(project(), 1, 2, 5).expect("cycle identity"),
                ),
            )],
            false,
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
            false,
        ),
        "NEG-10" => (vec![], vec![], true),
        "NEG-11" => (vec![], vec![], true),
        "NEG-12" => (vec![], vec![], true),
        "NEG-13" => (vec![], vec![add(1, 1)], false),
        "NEG-14" => (vec![], vec![], true),
        "RPL-01" => (vec![], vec![], false),
        "RPL-02" => (vec![], vec![], true),
        "RPL-03" => (vec![], vec![], true),
        "RPL-04" => (vec![], vec![], false),
        "RPL-05" => (vec![], vec![], false),
        "RPL-06" => (vec![], vec![], false),
        "RPL-07" => (vec![], vec![], false),
        "REC-01" => (vec![], vec![], false),
        "REC-02" => (vec![], vec![], false),
        "REC-03" => (vec![], vec![], false),
        "REC-04" => (vec![], vec![], false),
        "REC-05" => (vec![], vec![], false),
        "REC-06" => (vec![], vec![], false),
        "REC-07" => (vec![], vec![], false),
        "REC-08" => (vec![], vec![], true),
        "REC-09" => (vec![], vec![], false),
        "RES-01" => (vec![], vec![], false),
        "RES-02" => (vec![], vec![], false),
        "RES-03" => (vec![], vec![], true),
        "RES-04" => (vec![], vec![], true),
        "RES-05" => (vec![], vec![], false),
        "COV-01" => (vec![], vec![], false),
        "COV-02" => (vec![], vec![], false),
        "COV-03" => (vec![], vec![], false),
        "COV-04" => (vec![], vec![], false),
        unknown => panic!("matrix parser admitted unknown case {unknown}"),
    };
    oracle
        .apply_proposed_batch(&pre_edits)
        .expect("authored oracle pre-state");
    let expectation = if external_no_effect {
        oracle.prepare_external_no_effect_expectation(case)
    } else {
        oracle.prepare_batch_expectation(case, &request_edits)
    }
    .expect("authored result and independent oracle pre-state agree");
    (oracle, expectation)
}

#[derive(Debug, Clone, Copy)]
enum CapturedLifecycleKind {
    Pending,
    Stale,
    CheckedOut,
    CandidateReview,
    CandidateReturned,
    CorrectedReview,
    PromotedPending,
    PromotedPreserved,
    PromotedInvalidated,
    Complete,
}

fn captured_lifecycle_kinds(case_id: &str) -> (CapturedLifecycleKind, CapturedLifecycleKind) {
    use CapturedLifecycleKind as Kind;
    match case_id {
        "TOP-01" => (Kind::Pending, Kind::Pending),
        "TOP-02" => (Kind::Pending, Kind::Pending),
        "TOP-03" => (Kind::Pending, Kind::Pending),
        "TOP-04" => (Kind::Pending, Kind::Pending),
        "TOP-05" => (Kind::Pending, Kind::Pending),
        "TOP-06" => (Kind::Pending, Kind::Pending),
        "TOP-07" => (Kind::Pending, Kind::Pending),
        "TOP-08" => (Kind::Pending, Kind::Pending),
        "TOP-09" => (Kind::Pending, Kind::Pending),
        "TOP-10" => (Kind::Pending, Kind::Pending),
        "NEG-01" => (Kind::Pending, Kind::Pending),
        "NEG-02" => (Kind::Pending, Kind::Pending),
        "NEG-03" => (Kind::Pending, Kind::Pending),
        "NEG-04" => (Kind::Pending, Kind::Pending),
        "NEG-05" => (Kind::Pending, Kind::Pending),
        "NEG-06" => (Kind::Pending, Kind::Pending),
        "NEG-07" => (Kind::Pending, Kind::Pending),
        "NEG-08" => (Kind::Pending, Kind::Pending),
        "NEG-09" => (Kind::Pending, Kind::Pending),
        "NEG-10" => (Kind::Stale, Kind::Stale),
        "NEG-11" => (Kind::CheckedOut, Kind::CheckedOut),
        "NEG-12" => (Kind::CandidateReview, Kind::CandidateReview),
        "NEG-13" => (Kind::Pending, Kind::Pending),
        "NEG-14" => (Kind::Pending, Kind::Pending),
        "RPL-01" => (Kind::CheckedOut, Kind::CandidateReview),
        "RPL-02" => (Kind::CandidateReview, Kind::CandidateReview),
        "RPL-03" => (Kind::CandidateReview, Kind::CandidateReview),
        "RPL-04" => (Kind::CandidateReview, Kind::CandidateReturned),
        "RPL-05" => (Kind::CandidateReturned, Kind::CandidateReturned),
        "RPL-06" => (Kind::CandidateReturned, Kind::CorrectedReview),
        "RPL-07" => (Kind::CorrectedReview, Kind::CorrectedReview),
        "REC-01" => (Kind::CorrectedReview, Kind::PromotedPreserved),
        "REC-02" => (Kind::CorrectedReview, Kind::PromotedInvalidated),
        "REC-03" => (Kind::CorrectedReview, Kind::PromotedInvalidated),
        "REC-04" => (Kind::CorrectedReview, Kind::PromotedInvalidated),
        "REC-05" => (Kind::CorrectedReview, Kind::PromotedPending),
        "REC-06" => (Kind::CorrectedReview, Kind::PromotedInvalidated),
        "REC-07" => (Kind::CorrectedReview, Kind::PromotedInvalidated),
        "REC-08" => (Kind::PromotedInvalidated, Kind::PromotedInvalidated),
        "REC-09" => (Kind::CorrectedReview, Kind::PromotedPending),
        "RES-01" => (Kind::CandidateReturned, Kind::CandidateReturned),
        "RES-02" => (Kind::PromotedPending, Kind::PromotedPending),
        "RES-03" => (Kind::CheckedOut, Kind::CheckedOut),
        "RES-04" => (Kind::CorrectedReview, Kind::CorrectedReview),
        "RES-05" => (Kind::CandidateReturned, Kind::PromotedPending),
        "COV-01" => (Kind::Complete, Kind::Complete),
        "COV-02" => (Kind::Complete, Kind::Complete),
        "COV-03" => (Kind::Complete, Kind::Complete),
        "COV-04" => (Kind::Complete, Kind::Complete),
        unknown => panic!("no captured lifecycle row for {unknown}"),
    }
}

fn captured_edges(
    case_id: &str,
    post: bool,
) -> BTreeSet<super::dependency_replanning_matrix::DependencyEdge> {
    use super::dependency_replanning_matrix::DependencyEdge;
    let pairs: &[(u16, u16)] = match (case_id, post) {
        ("TOP-02", false) => &[],
        ("TOP-02", true) => &[(2, 1)],
        ("TOP-03", false) => &[],
        ("TOP-03", true) => &[(2, 1), (3, 2)],
        ("TOP-04", false) => &[],
        ("TOP-04", true) => &[(3, 1), (3, 2)],
        ("TOP-05", false) => &[],
        ("TOP-05", true) => &[(2, 1), (3, 1)],
        ("TOP-06", false) => &[],
        ("TOP-06", true) => &[(2, 1), (4, 3)],
        ("TOP-07", false) => &[(2, 1)],
        ("TOP-07", true) => &[],
        ("TOP-09", false) => &[],
        ("TOP-09", true) => &[(4, 1), (4, 2), (4, 3)],
        ("NEG-01", false) => &[],
        ("NEG-01", true) => &[(2, 1)],
        ("NEG-02", _) => &[(2, 1)],
        ("NEG-05", _) => &[(1, 2)],
        ("NEG-06", _) => &[(1, 2), (2, 3)],
        ("TOP-01", _)
        | ("TOP-08", _)
        | ("TOP-10", _)
        | ("NEG-03", _)
        | ("NEG-04", _)
        | ("NEG-07", _)
        | ("NEG-08", _)
        | ("NEG-09", _)
        | ("NEG-10", _)
        | ("NEG-11", _)
        | ("NEG-12", _)
        | ("NEG-13", _)
        | ("NEG-14", _)
        | ("RPL-01", _)
        | ("RPL-02", _)
        | ("RPL-03", _)
        | ("RPL-04", _)
        | ("RPL-05", _)
        | ("RPL-06", _)
        | ("RPL-07", _)
        | ("REC-01", _)
        | ("REC-02", _)
        | ("REC-03", _)
        | ("REC-04", _)
        | ("REC-05", _)
        | ("REC-06", _)
        | ("REC-07", _)
        | ("REC-08", _)
        | ("REC-09", _)
        | ("RES-01", _)
        | ("RES-02", _)
        | ("RES-03", _)
        | ("RES-04", _)
        | ("RES-05", _)
        | ("COV-01", _)
        | ("COV-02", _)
        | ("COV-03", _)
        | ("COV-04", _) => &[],
        (unknown, _) => panic!("no captured graph row for {unknown}"),
    };
    pairs
        .iter()
        .map(|(target, prerequisite)| DependencyEdge::new(task(*target), task(*prerequisite)))
        .collect()
}

fn captured_result_operations(case_id: &str) -> Vec<&'static str> {
    match case_id {
        "TOP-01" => vec!["coordinator_next"],
        "TOP-02" => vec!["coordinator_submit"],
        "TOP-03" => vec!["coordinator_submit"],
        "TOP-04" => vec!["coordinator_submit"],
        "TOP-05" => vec!["coordinator_submit"],
        "TOP-06" => vec!["coordinator_submit"],
        "TOP-07" => vec!["coordinator_next"],
        "TOP-08" => vec!["coordinator_next"],
        "TOP-09" => vec!["coordinator_submit"],
        "TOP-10" => vec!["coordinator_next"],
        "NEG-01" | "NEG-02" | "NEG-03" | "NEG-04" | "NEG-05" | "NEG-06" | "NEG-07" | "NEG-08"
        | "NEG-09" | "NEG-10" | "NEG-11" | "NEG-12" | "NEG-13" | "NEG-14" => {
            vec!["coordinator_edit"]
        }
        "RPL-01" => vec!["coordinator_next"],
        "RPL-02" => vec![
            "coordinator_next",
            "coordinator_prompt",
            "coordinator_verify",
            "coordinator_submit",
            "admin_correct",
            "coordinator_edit",
        ],
        "RPL-03" => vec!["coordinator_publish"],
        "RPL-04" => vec!["coordinator_submit"],
        "RPL-05" => vec!["coordinator_prompt"],
        "RPL-06" => vec!["coordinator_prompt"],
        "RPL-07" => vec!["coordinator_prompt"],
        "REC-01" | "REC-02" | "REC-03" | "REC-04" | "REC-05" | "REC-06" | "REC-07" | "REC-09" => {
            vec!["coordinator_submit"]
        }
        "REC-08" => vec!["coordinator_submit"],
        "RES-01" | "RES-02" => vec!["coordinator_status"],
        "RES-03" | "RES-04" => vec!["coordinator_publish"],
        "RES-05" => vec!["coordinator_publish"],
        "COV-01" | "COV-02" | "COV-04" => vec!["coordinator_status"],
        "COV-03" => vec!["coordinator_next"],
        unknown => panic!("no captured result row for {unknown}"),
    }
}

fn captured_result_class(case_id: &str, bindings: &CapturedBindings) -> PublicResultClass {
    match case_id {
        "NEG-04" | "NEG-05" | "NEG-06" | "NEG-07" | "NEG-08" | "NEG-09" | "NEG-11" | "NEG-12"
        | "NEG-13" | "NEG-14" | "RPL-02" | "RPL-03" => PublicResultClass::CoordinationRejected,
        "NEG-10" => PublicResultClass::StaleGeneration {
            expected: bindings.number(CaptureSlot::RequestedGeneration),
            observed: bindings.number(CaptureSlot::ObservedGeneration),
        },
        "REC-08" => PublicResultClass::AuthorizationDenied,
        "RES-03" | "RES-04" => PublicResultClass::RetryableBackendFailure,
        "TOP-01" | "TOP-02" | "TOP-03" | "TOP-04" | "TOP-05" | "TOP-06" | "TOP-07" | "TOP-08"
        | "TOP-09" | "TOP-10" | "NEG-01" | "NEG-02" | "NEG-03" | "RPL-01" | "RPL-04" | "RPL-05"
        | "RPL-06" | "RPL-07" | "REC-01" | "REC-02" | "REC-03" | "REC-04" | "REC-05" | "REC-06"
        | "REC-07" | "REC-09" | "RES-01" | "RES-02" | "RES-05" | "COV-01" | "COV-02" | "COV-03"
        | "COV-04" => PublicResultClass::Success,
        unknown => panic!("no captured result class for {unknown}"),
    }
}

fn lifecycle_capture(
    kind: CapturedLifecycleKind,
    bindings: &CapturedBindings,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u64,
    bool,
    Vec<TaskIdentity>,
    Vec<TaskIdentity>,
) {
    let observed = bindings.number(CaptureSlot::ObservedGeneration);
    match kind {
        CapturedLifecycleKind::Pending => (
            "implementation",
            "pending",
            "worker",
            "implement",
            bindings.number(CaptureSlot::RequestedGeneration),
            false,
            vec![],
            vec![],
        ),
        CapturedLifecycleKind::Stale => (
            "implementation",
            "pending",
            "worker",
            "implement",
            observed,
            false,
            vec![],
            vec![],
        ),
        CapturedLifecycleKind::CheckedOut => (
            "implementation",
            "reserved",
            "worker",
            "implement",
            observed,
            false,
            vec![task(1)],
            vec![task(1)],
        ),
        CapturedLifecycleKind::CandidateReview => (
            "replanning_review",
            "reserved",
            "reviewer",
            "review_planning",
            observed,
            true,
            vec![task(1)],
            vec![task(1)],
        ),
        CapturedLifecycleKind::CandidateReturned => (
            "interrupted",
            "returned",
            "author",
            "revise_planning",
            observed,
            true,
            vec![],
            vec![task(1)],
        ),
        CapturedLifecycleKind::CorrectedReview => (
            "replanning_review",
            "reserved",
            "reviewer",
            "review_planning",
            observed + 1,
            true,
            vec![],
            vec![task(1)],
        ),
        CapturedLifecycleKind::PromotedPending => (
            "implementation",
            "pending",
            "worker",
            "implement",
            observed + 1,
            false,
            vec![],
            vec![task(1)],
        ),
        CapturedLifecycleKind::PromotedPreserved => (
            "implementation",
            "reserved",
            "worker",
            "implement",
            observed,
            false,
            vec![task(1)],
            vec![task(1), task(3)],
        ),
        CapturedLifecycleKind::PromotedInvalidated => (
            "implementation",
            "invalidated",
            "worker",
            "invalidated_implementation",
            observed + 1,
            false,
            vec![],
            vec![],
        ),
        CapturedLifecycleKind::Complete => (
            "complete",
            "accepted",
            "worker",
            "implement",
            observed,
            false,
            vec![],
            vec![],
        ),
    }
}

fn captured_revision_delta(case_id: &str, post: bool) -> u64 {
    if !post {
        return 0;
    }
    match case_id {
        "TOP-02" | "TOP-03" | "TOP-04" | "TOP-05" | "TOP-06" | "TOP-07" | "TOP-09" | "NEG-01"
        | "RPL-01" | "RPL-04" | "RPL-05" | "RPL-06" | "RPL-07" | "REC-01" | "REC-02" | "REC-03"
        | "REC-04" | "REC-05" | "REC-06" | "REC-07" | "REC-09" => 1,
        "RES-05" => 2,
        "TOP-01" | "TOP-08" | "TOP-10" | "NEG-02" | "NEG-03" | "NEG-04" | "NEG-05" | "NEG-06"
        | "NEG-07" | "NEG-08" | "NEG-09" | "NEG-10" | "NEG-11" | "NEG-12" | "NEG-13" | "NEG-14"
        | "RPL-02" | "RPL-03" | "REC-08" | "RES-01" | "RES-02" | "RES-03" | "RES-04" | "COV-01"
        | "COV-02" | "COV-03" | "COV-04" => 0,
        unknown => panic!("no captured revision row for {unknown}"),
    }
}

fn captured_state(case_id: &str, post: bool, bindings: &CapturedBindings) -> CapturedPublicState {
    let kinds = captured_lifecycle_kinds(case_id);
    let kind = if post { kinds.1 } else { kinds.0 };
    let (stage, state, role, action, generation, candidate, reservations, evidence) =
        lifecycle_capture(kind, bindings);
    let revision_delta = captured_revision_delta(case_id, post);
    let edges = captured_edges(case_id, post);
    let blocked = edges
        .iter()
        .map(|edge| edge.target())
        .collect::<BTreeSet<_>>();
    let eligible = [task(1), task(2), task(3), task(4)]
        .into_iter()
        .filter(|task| !blocked.contains(task))
        .collect();
    CapturedPublicState {
        registered: true,
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        project_paths: vec!["P01".into()],
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        allocation_cursor: bindings.number(CaptureSlot::AllocationCursor),
        lifecycle_revision: bindings.number(CaptureSlot::LifecycleRevision) + revision_delta,
        stage: stage.into(),
        task_paths: BTreeMap::from([
            (task(1), bindings.text(CaptureSlot::TaskOnePath).to_owned()),
            (task(2), bindings.text(CaptureSlot::TaskTwoPath).to_owned()),
            (
                task(3),
                bindings.text(CaptureSlot::TaskThreePath).to_owned(),
            ),
            (task(4), bindings.text(CaptureSlot::TaskFourPath).to_owned()),
        ]),
        dependencies: edges,
        eligible,
        assignments: BTreeMap::from([(
            task(1),
            CapturedAssignmentState {
                assignment: bindings.text(CaptureSlot::Assignment).to_owned(),
                generation,
                context_key: bindings.text(CaptureSlot::ContextKey).to_owned(),
                context_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
                role: role.into(),
                action: action.into(),
                stage: stage.into(),
                state: state.into(),
                dependencies: Vec::new(),
                reservation_owner: (state == "reserved")
                    .then(|| bindings.text(CaptureSlot::PrimaryClient).to_owned()),
                persisted_gate_digest: None,
            },
        )]),
        planning: CapturedPlanningState {
            accepted_snapshot: bindings.text(CaptureSlot::AcceptedSnapshot).to_owned(),
            candidate_snapshot: candidate
                .then(|| bindings.text(CaptureSlot::CandidateSnapshot).to_owned()),
            basis_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
            interrupted_stage: (stage == "interrupted").then(|| "implementation".into()),
        },
        reservations: reservations.into_iter().collect(),
        evidence_digests: evidence
            .into_iter()
            .map(|task| (task, bindings.text(CaptureSlot::ContextDigest).to_owned()))
            .collect(),
        findings: Vec::new(),
        git_evidence: NormalizedGitEvidenceState {
            repository_head: "commit:fixture-head".into(),
            status_digest: "sha256:fixture-status".into(),
            commits: Vec::new(),
            spans: Vec::new(),
        },
        generated_operation: None,
        publication: None,
    }
}

fn captured_readback(
    case_id: &str,
    post: bool,
    bindings: &CapturedBindings,
) -> CapturedPublicReadback {
    CapturedPublicReadback {
        client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        state: captured_state(case_id, post, bindings),
    }
}

#[derive(Debug, Clone)]
struct Fixture {
    program: ValidatedPublicProgram,
    bindings: CapturedBindings,
    oracle_pre: OracleDependencyGraph,
    oracle: PreparedOracleExpectation,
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
    let (oracle_pre, oracle) = oracle_fixture(case);
    let bindings = bindings(&program);
    let cleanup = CleanupReport::expected(&program.materialized_cleanup_owner(&bindings));
    let evidence = ObservationEvidence {
        execution_id: format!("execution:{case_id}"),
        case_id: case_id.to_owned(),
        program_token: program.token(),
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        result: CapturedTransportResult {
            operation_names: captured_result_operations(case_id)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            class: captured_result_class(case_id, &bindings),
        },
        pre_readback: captured_readback(case_id, false, &bindings),
        post_readback: captured_readback(case_id, true, &bindings),
        cleanup,
    };
    Fixture {
        program,
        bindings,
        oracle_pre,
        oracle,
        evidence,
    }
}

fn prepared(fixture: &Fixture) -> PreparedObservationClosure {
    let mut closure = PreparedObservationClosure::new();
    closure
        .prepare(
            &fixture.program,
            &fixture.oracle_pre,
            fixture.oracle.clone(),
            &fixture.bindings,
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
    assert_eq!(
        catalog
            .programs()
            .iter()
            .map(|program| program.descriptor().semantic)
            .collect::<BTreeSet<_>>()
            .len(),
        49,
        "the catalog preserves one closed semantic identity per authored row"
    );
    for program in catalog.programs() {
        let descriptor = program.descriptor();
        assert_eq!(descriptor.semantic, descriptor.precondition.semantic);
        assert_eq!(descriptor.semantic, descriptor.transition.semantic);
        assert_eq!(descriptor.semantic, descriptor.readback.semantic);
        assert_eq!(
            descriptor.requests,
            program
                .requests()
                .take(descriptor.requests.len())
                .collect::<Vec<_>>()
        );
        assert_eq!(descriptor.readback.axes.len(), 20);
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
fn p04_c05_t02_swapped_or_family_replaced_descriptors_fail_before_execution() {
    let matrix = matrix();
    for (case_id, replacement_id) in [
        ("TOP-02", "TOP-03"),
        ("NEG-11", "NEG-12"),
        ("RPL-04", "RPL-05"),
        ("REC-02", "REC-03"),
        ("RES-03", "RES-04"),
        ("COV-01", "COV-02"),
    ] {
        let case = matrix.case(case_id).expect("case");
        let replacement = matrix.case(replacement_id).expect("replacement");
        let mut authored = authored_program_for_test(case, 1);
        authored.replace_descriptor_for_test(replacement);
        assert_eq!(
            authored.validate(),
            Err(ProgramValidationError::DescriptorMismatch)
        );
    }

    for (case_id, replacement_id) in [
        ("RPL-04", "RPL-05"),
        ("REC-01", "REC-02"),
        ("RES-01", "RES-02"),
        ("COV-03", "COV-04"),
    ] {
        let case = matrix.case(case_id).expect("case");
        let replacement = matrix.case(replacement_id).expect("replacement");
        let mut precondition = authored_program_for_test(case, 1);
        precondition.replace_precondition_for_test(replacement);
        assert_eq!(
            precondition.validate(),
            Err(ProgramValidationError::DescriptorMismatch)
        );
        let mut requests = authored_program_for_test(case, 1);
        requests.replace_requests_for_test(replacement);
        assert_eq!(
            requests.validate(),
            Err(ProgramValidationError::DescriptorMismatch)
        );
        let mut readback = authored_program_for_test(case, 1);
        readback.replace_readback_for_test(replacement);
        assert_eq!(
            readback.validate(),
            Err(ProgramValidationError::DescriptorMismatch)
        );
        let mut captured_request = authored_program_for_test(case, 1);
        captured_request.replace_first_step_request_for_test(replacement);
        assert_eq!(
            captured_request.validate(),
            Err(ProgramValidationError::DescriptorMismatch)
        );
    }

    let mut dependency_payload =
        authored_program_for_test(matrix.case("TOP-02").expect("TOP-02"), 1);
    dependency_payload.replace_first_step_request_for_test(matrix.case("NEG-02").expect("NEG-02"));
    assert_eq!(
        dependency_payload.validate(),
        Err(ProgramValidationError::DescriptorMismatch)
    );
}

#[test]
fn p04_c05_t02_neg_11_through_14_keep_exact_distinct_prestate_and_batches() {
    let matrix = matrix();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("catalog");
    let neg11 = programs.program("NEG-11").expect("NEG-11").descriptor();
    assert_eq!(neg11.semantic, CaseSemantic::Neg11);
    assert_eq!(neg11.precondition.lifecycle.basis, BasisState::AcceptedOnly);
    assert_eq!(
        neg11.precondition.lifecycle.action,
        DescriptorActionState::Reserved
    );
    assert_eq!(
        neg11.precondition.lifecycle.assignment,
        AssignmentReference::Active
    );
    assert_eq!(
        neg11.precondition.lifecycle.task_states[&TaskReference::Two],
        TaskLifecycleState::Accepted
    );
    assert_eq!(
        neg11.precondition.lifecycle.review_states[&TaskReference::Two],
        ReviewLifecycleState::Accepted
    );

    let neg12 = programs.program("NEG-12").expect("NEG-12").descriptor();
    assert_eq!(neg12.semantic, CaseSemantic::Neg12);
    assert_eq!(
        neg12.precondition.lifecycle.basis,
        BasisState::CandidateUnderReview
    );
    assert_eq!(
        neg12.precondition.lifecycle.assignment,
        AssignmentReference::PlanningReview
    );

    let PublicRequestShape::DependencyEdit(neg13) = &programs
        .program("NEG-13")
        .expect("NEG-13")
        .descriptor()
        .requests[0]
    else {
        panic!("NEG-13 must be an edit")
    };
    assert_eq!(neg13.document, Some(DocumentMutation::InsertValidSection));
    assert_eq!(neg13.edits.len(), 1);
    assert_eq!(neg13.edits[0].kind, DependencyMutationKind::Add);
    assert_eq!(neg13.edits[0].target, TaskReference::One);
    assert_eq!(neg13.edits[0].prerequisite, TaskReference::One);

    let PublicRequestShape::DependencyEdit(neg14) = &programs
        .program("NEG-14")
        .expect("NEG-14")
        .descriptor()
        .requests[0]
    else {
        panic!("NEG-14 must be an edit")
    };
    assert_eq!(
        neg14.document,
        Some(DocumentMutation::ReplaceUnknownSection)
    );
    assert_eq!(neg14.edits.len(), 1);
    assert_eq!(neg14.edits[0].target, TaskReference::Two);
    assert_eq!(neg14.edits[0].prerequisite, TaskReference::One);
    assert_ne!(neg13, neg14);
}

#[test]
fn p04_c05_t02_reconciliation_descriptors_close_exact_preservation_and_invalidation_sets() {
    let matrix = matrix();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("catalog");
    let rec03 = &programs
        .program("REC-03")
        .expect("REC-03")
        .descriptor()
        .transition;
    assert_eq!(
        rec03.invalidated,
        BTreeSet::from([TaskReference::One, TaskReference::Two, TaskReference::Three])
    );
    assert_eq!(rec03.reseeded, rec03.invalidated);

    let rec04 = &programs
        .program("REC-04")
        .expect("REC-04")
        .descriptor()
        .transition;
    assert_eq!(rec04.preserved, BTreeSet::from([TaskReference::Four]));
    assert_eq!(
        rec04.invalidated,
        BTreeSet::from([TaskReference::One, TaskReference::Two, TaskReference::Three])
    );

    let rec05 = &programs
        .program("REC-05")
        .expect("REC-05")
        .descriptor()
        .transition;
    assert_eq!(rec05.added, BTreeSet::from([TaskReference::Four]));
    assert_eq!(rec05.reseeded, BTreeSet::from([TaskReference::Four]));

    let rec06 = &programs
        .program("REC-06")
        .expect("REC-06")
        .descriptor()
        .transition;
    assert_eq!(rec06.removed, BTreeSet::from([TaskReference::One]));
    let rec07 = &programs
        .program("REC-07")
        .expect("REC-07")
        .descriptor()
        .transition;
    assert_eq!(rec07.released, BTreeSet::from([TaskReference::One]));
    let rec09 = &programs
        .program("REC-09")
        .expect("REC-09")
        .descriptor()
        .transition;
    assert_eq!(
        rec09.evidence_invalidated,
        BTreeSet::from([TaskReference::One])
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
                &fixture.oracle_pre,
                fixture.oracle.clone(),
                &fixture.bindings,
            )
            .unwrap_or_else(|error| panic!("{} failed preparation: {error:?}", case.id().as_str()));
        assert_eq!(
            closure.prepare(
                &fixture.program,
                &fixture.oracle_pre,
                fixture.oracle.clone(),
                &fixture.bindings,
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
            &foreign.oracle_pre,
            foreign.oracle.clone(),
            &fixture.bindings,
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
        let normalized = evidence
            .clone()
            .normalize()
            .expect("captured evidence normalizes");
        let receipt = closure
            .observe(evidence.clone())
            .expect("exact observation");
        assert_eq!(receipt.execution_id(), evidence.execution_id);
        assert_eq!(receipt.case_id(), case_id);
        assert_eq!(receipt.program_id(), fixture.program.id());
        assert_eq!(receipt.workspace(), evidence.workspace);
        assert_eq!(receipt.client(), evidence.client);
        assert_eq!(receipt.target(), evidence.target);
        assert_eq!(receipt.result(), &normalized.result);
        assert_eq!(receipt.pre_readback(), &normalized.pre_readback);
        assert_eq!(receipt.post_readback(), &normalized.post_readback);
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
                &fixture.oracle_pre,
                fixture.oracle.clone(),
                &fixture.bindings,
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
                evidence.post_readback.client = "wrong-observer".into();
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
        assignment.state = "accepted".into();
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
    let mut evidence = fixture.evidence.clone();
    evidence.post_readback.state.lifecycle_revision += 1;
    let mut closure = prepared(&fixture);
    assert_eq!(
        closure.observe(evidence),
        Err(ObservationError::ReadbackMismatch)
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

#[test]
fn p04_c05_t02_expectation_and_observation_sources_are_independent() {
    let receipt_source = include_str!("dependency_replanning_receipt.rs");
    let test_source = include_str!("dependency_replanning_program_tests.rs");

    assert!(
        !receipt_source.contains("PublicResultEnvelope::expected"),
        "captured transport results must not be manufactured from the expected program"
    );
    assert!(
        !test_source.contains(&["NormalizedPublicState", "fixture"].join("::")),
        "captured readback must come from a separate explicit observation source"
    );
    assert!(
        !test_source.contains(&["id if case", "expected_result()"].join(".")),
        "every matrix row needs a closed row-specific precondition and edit descriptor"
    );
}
