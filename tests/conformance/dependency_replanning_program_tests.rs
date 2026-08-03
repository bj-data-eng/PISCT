use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Barrier, Mutex, mpsc},
    thread,
    time::Duration,
};

use serde_json::json;

use super::{
    dependency_replanning_matrix::{
        CoordinationIdentity, CycleIdentity, DependencyEdit, DependencyReplanningMatrix,
        ExpectedResult, MatrixCase, OracleDependencyGraph, ProjectIdentity, TaskIdentity,
    },
    dependency_replanning_observation::{
        ObservationClosurePhase, ObservationError, ObservationGateTestPoint,
        PreparedObservationClosure, PreparedObservationExpectation,
    },
    dependency_replanning_program::{
        AssignmentReference, BasisState, BindingError, CaptureSlot, CapturedBindings,
        CapturedValue, CaseSemantic, DependencyMutationKind, DependencyReplanningPrograms,
        DescriptorActionState, DescriptorStage, DocumentMutation, ProgramValidationError,
        PublicOperation, PublicRequestShape, ReviewLifecycleState, TaskLifecycleState,
        TaskReference, ValidatedPublicProgram, authored_case_ids_for_test,
        authored_program_for_test, matrix_case_matches_authored_row, try_authored_program_for_test,
    },
    dependency_replanning_receipt::{
        CapturedAssignmentState, CapturedPlanningState, CapturedPublicReadback,
        CapturedPublicState, CapturedReconciliationState, CapturedTransportResult, CleanupReport,
        NormalizedActionState, NormalizedFindingState, NormalizedGitEvidenceState,
        NormalizedGitOperationState, NormalizedStage, ObservationEvidence, PublicResultClass,
    },
    dependency_topology_runner::{runner_accepts_case_id_for_test, runner_case_ids_for_test},
    lifecycle::LifecycleScenario,
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

const C06_DEFERRED_CASE_IDS: [&str; 17] = [
    "RPL-04", "RPL-05", "RPL-06", "RPL-07", "REC-01", "REC-02", "REC-03", "REC-04", "REC-05",
    "REC-06", "REC-07", "REC-08", "REC-09", "RES-01", "RES-02", "RES-04", "RES-05",
];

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

fn oracle_fixture(
    case: &MatrixCase,
    raw_case: RawCaptureCase,
) -> (OracleDependencyGraph, PreparedObservationExpectation) {
    let mut oracle = graph();
    use RawCaptureCase as Case;
    let (pre_edits, request_edits, external_no_effect) = match raw_case {
        Case::Top01 => (vec![], vec![], false),
        Case::Top02 => (vec![], vec![add(2, 1)], false),
        Case::Top03 => (vec![], vec![add(2, 1), add(3, 2)], false),
        Case::Top04 => (vec![], vec![add(3, 2), add(3, 1)], false),
        Case::Top05 => (vec![], vec![add(2, 1), add(3, 1)], false),
        Case::Top06 => (vec![], vec![add(2, 1), add(4, 3)], false),
        Case::Top07 => (vec![add(2, 1)], vec![remove(2, 1)], false),
        Case::Top08 => (vec![], vec![], false),
        Case::Top09 => (vec![], vec![add(4, 3), add(4, 1), add(4, 2)], false),
        Case::Top10 => (vec![], vec![], false),
        Case::Neg01 => (vec![], vec![add(2, 1), add(2, 1)], false),
        Case::Neg02 => (vec![add(2, 1)], vec![add(2, 1)], false),
        Case::Neg03 => (vec![], vec![remove(2, 1)], false),
        Case::Neg04 => (vec![], vec![add(1, 1)], false),
        Case::Neg05 => (vec![add(1, 2)], vec![add(2, 1)], false),
        Case::Neg06 => (vec![add(1, 2), add(2, 3)], vec![add(3, 1)], false),
        Case::Neg07 => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Task(
                    TaskIdentity::new(project(), 1, 2, 5, 99).expect("unknown task identity"),
                ),
            )],
            false,
        ),
        Case::Neg08 => (
            vec![],
            vec![DependencyEdit::add(
                CoordinationIdentity::Task(task(2)),
                CoordinationIdentity::Cycle(
                    CycleIdentity::new(project(), 1, 2, 5).expect("cycle identity"),
                ),
            )],
            false,
        ),
        Case::Neg09 => (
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
        Case::Neg10 | Case::Neg11 | Case::Neg12 | Case::Neg14 => (vec![], vec![], true),
        Case::Neg13 => (vec![], vec![add(1, 1)], false),
        Case::Rpl02 | Case::Rpl03 | Case::Res03 => (vec![], vec![], true),
        Case::Rpl01 | Case::Cov01 | Case::Cov02 | Case::Cov03 | Case::Cov04 => {
            (vec![], vec![], false)
        }
    };
    oracle
        .apply_proposed_batch(&pre_edits)
        .expect("authored oracle pre-state");
    let expectation = if external_no_effect {
        PreparedObservationExpectation::external_no_effect(case, &oracle)
            .expect("external rejection has exact no-effect expectation")
    } else {
        PreparedObservationExpectation::from_batch(
            oracle
                .prepare_batch_expectation(case, &request_edits)
                .expect("authored result and independent oracle pre-state agree"),
        )
    };
    (oracle, expectation)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RawCaptureCase {
    Top01,
    Top02,
    Top03,
    Top04,
    Top05,
    Top06,
    Top07,
    Top08,
    Top09,
    Top10,
    Neg01,
    Neg02,
    Neg03,
    Neg04,
    Neg05,
    Neg06,
    Neg07,
    Neg08,
    Neg09,
    Neg10,
    Neg11,
    Neg12,
    Neg13,
    Neg14,
    Rpl01,
    Rpl02,
    Rpl03,
    Res03,
    Cov01,
    Cov02,
    Cov03,
    Cov04,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnknownRawCaptureCase;

impl RawCaptureCase {
    const ALL: [Self; 32] = [
        Self::Top01,
        Self::Top02,
        Self::Top03,
        Self::Top04,
        Self::Top05,
        Self::Top06,
        Self::Top07,
        Self::Top08,
        Self::Top09,
        Self::Top10,
        Self::Neg01,
        Self::Neg02,
        Self::Neg03,
        Self::Neg04,
        Self::Neg05,
        Self::Neg06,
        Self::Neg07,
        Self::Neg08,
        Self::Neg09,
        Self::Neg10,
        Self::Neg11,
        Self::Neg12,
        Self::Neg13,
        Self::Neg14,
        Self::Rpl01,
        Self::Rpl02,
        Self::Rpl03,
        Self::Res03,
        Self::Cov01,
        Self::Cov02,
        Self::Cov03,
        Self::Cov04,
    ];

    fn try_from_case_id(case_id: &str) -> Result<Self, UnknownRawCaptureCase> {
        match case_id {
            "TOP-01" => Ok(Self::Top01),
            "TOP-02" => Ok(Self::Top02),
            "TOP-03" => Ok(Self::Top03),
            "TOP-04" => Ok(Self::Top04),
            "TOP-05" => Ok(Self::Top05),
            "TOP-06" => Ok(Self::Top06),
            "TOP-07" => Ok(Self::Top07),
            "TOP-08" => Ok(Self::Top08),
            "TOP-09" => Ok(Self::Top09),
            "TOP-10" => Ok(Self::Top10),
            "NEG-01" => Ok(Self::Neg01),
            "NEG-02" => Ok(Self::Neg02),
            "NEG-03" => Ok(Self::Neg03),
            "NEG-04" => Ok(Self::Neg04),
            "NEG-05" => Ok(Self::Neg05),
            "NEG-06" => Ok(Self::Neg06),
            "NEG-07" => Ok(Self::Neg07),
            "NEG-08" => Ok(Self::Neg08),
            "NEG-09" => Ok(Self::Neg09),
            "NEG-10" => Ok(Self::Neg10),
            "NEG-11" => Ok(Self::Neg11),
            "NEG-12" => Ok(Self::Neg12),
            "NEG-13" => Ok(Self::Neg13),
            "NEG-14" => Ok(Self::Neg14),
            "RPL-01" => Ok(Self::Rpl01),
            "RPL-02" => Ok(Self::Rpl02),
            "RPL-03" => Ok(Self::Rpl03),
            "RES-03" => Ok(Self::Res03),
            "COV-01" => Ok(Self::Cov01),
            "COV-02" => Ok(Self::Cov02),
            "COV-03" => Ok(Self::Cov03),
            "COV-04" => Ok(Self::Cov04),
            _ => Err(UnknownRawCaptureCase),
        }
    }

    fn from_case_id(case_id: &str) -> Self {
        Self::try_from_case_id(case_id).unwrap_or_else(|UnknownRawCaptureCase| {
            panic!("raw capture received unrecognized case {case_id}")
        })
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Top01 => "TOP-01",
            Self::Top02 => "TOP-02",
            Self::Top03 => "TOP-03",
            Self::Top04 => "TOP-04",
            Self::Top05 => "TOP-05",
            Self::Top06 => "TOP-06",
            Self::Top07 => "TOP-07",
            Self::Top08 => "TOP-08",
            Self::Top09 => "TOP-09",
            Self::Top10 => "TOP-10",
            Self::Neg01 => "NEG-01",
            Self::Neg02 => "NEG-02",
            Self::Neg03 => "NEG-03",
            Self::Neg04 => "NEG-04",
            Self::Neg05 => "NEG-05",
            Self::Neg06 => "NEG-06",
            Self::Neg07 => "NEG-07",
            Self::Neg08 => "NEG-08",
            Self::Neg09 => "NEG-09",
            Self::Neg10 => "NEG-10",
            Self::Neg11 => "NEG-11",
            Self::Neg12 => "NEG-12",
            Self::Neg13 => "NEG-13",
            Self::Neg14 => "NEG-14",
            Self::Rpl01 => "RPL-01",
            Self::Rpl02 => "RPL-02",
            Self::Rpl03 => "RPL-03",
            Self::Res03 => "RES-03",
            Self::Cov01 => "COV-01",
            Self::Cov02 => "COV-02",
            Self::Cov03 => "COV-03",
            Self::Cov04 => "COV-04",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum CapturedLifecycleKind {
    Pending,
    Stale,
    CheckedOut,
    CandidateReviewPending,
    CandidateReview,
    Complete,
}

fn captured_lifecycle_kinds(
    case: RawCaptureCase,
) -> (CapturedLifecycleKind, CapturedLifecycleKind) {
    use CapturedLifecycleKind as Kind;
    use RawCaptureCase as Case;
    match case {
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg13
        | Case::Neg14 => (Kind::Pending, Kind::Pending),
        Case::Neg10 => (Kind::Stale, Kind::Stale),
        Case::Neg11 => (Kind::CheckedOut, Kind::CheckedOut),
        Case::Neg12 => (Kind::CandidateReview, Kind::CandidateReview),
        Case::Rpl01 => (Kind::CheckedOut, Kind::CandidateReviewPending),
        Case::Rpl02 => (Kind::CandidateReview, Kind::CandidateReview),
        Case::Rpl03 => (Kind::CandidateReviewPending, Kind::CandidateReviewPending),
        Case::Res03 => (Kind::CheckedOut, Kind::CheckedOut),
        Case::Cov01 | Case::Cov02 | Case::Cov03 | Case::Cov04 => (Kind::Complete, Kind::Complete),
    }
}

fn captured_edges(
    case: RawCaptureCase,
    post: bool,
) -> BTreeSet<super::dependency_replanning_matrix::DependencyEdge> {
    use super::dependency_replanning_matrix::DependencyEdge;
    use RawCaptureCase as Case;
    let pairs: &[(u16, u16)] = match case {
        Case::Top02 => {
            if post {
                &[(2, 1)]
            } else {
                &[]
            }
        }
        Case::Top03 => {
            if post {
                &[(2, 1), (3, 2)]
            } else {
                &[]
            }
        }
        Case::Top04 => {
            if post {
                &[(3, 1), (3, 2)]
            } else {
                &[]
            }
        }
        Case::Top05 => {
            if post {
                &[(2, 1), (3, 1)]
            } else {
                &[]
            }
        }
        Case::Top06 => {
            if post {
                &[(2, 1), (4, 3)]
            } else {
                &[]
            }
        }
        Case::Top07 => {
            if post {
                &[]
            } else {
                &[(2, 1)]
            }
        }
        Case::Top09 => {
            if post {
                &[(4, 1), (4, 2), (4, 3)]
            } else {
                &[]
            }
        }
        Case::Neg01 => {
            if post {
                &[(2, 1)]
            } else {
                &[]
            }
        }
        Case::Neg02 => &[(2, 1)],
        Case::Neg05 => &[(1, 2)],
        Case::Neg06 => &[(1, 2), (2, 3)],
        Case::Top01
        | Case::Top08
        | Case::Top10
        | Case::Neg03
        | Case::Neg04
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg11
        | Case::Neg12
        | Case::Neg13
        | Case::Neg14
        | Case::Rpl01
        | Case::Rpl02
        | Case::Rpl03
        | Case::Res03
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => &[],
    };
    pairs
        .iter()
        .map(|(target, prerequisite)| DependencyEdge::new(task(*target), task(*prerequisite)))
        .collect()
}

fn captured_result_operations(case: RawCaptureCase) -> Vec<&'static str> {
    use RawCaptureCase as Case;
    match case {
        Case::Top01 | Case::Top07 | Case::Top08 | Case::Top10 => vec!["coordinator_next"],
        Case::Top02 | Case::Top03 | Case::Top04 | Case::Top05 | Case::Top06 | Case::Top09 => {
            vec!["coordinator_submit"]
        }
        Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg11
        | Case::Neg12
        | Case::Neg13
        | Case::Neg14 => {
            vec!["coordinator_edit"]
        }
        Case::Rpl01 => vec!["coordinator_next"],
        Case::Rpl02 => vec![
            "coordinator_next",
            "coordinator_prompt",
            "coordinator_verify",
            "coordinator_submit",
            "admin_correct",
            "coordinator_edit",
        ],
        Case::Rpl03 => vec!["coordinator_publish"],
        Case::Res03 => vec!["coordinator_publish"],
        Case::Cov01 | Case::Cov02 | Case::Cov04 => vec!["coordinator_status"],
        Case::Cov03 => vec!["coordinator_next"],
    }
}

fn captured_result_class(case: RawCaptureCase, bindings: &CapturedBindings) -> PublicResultClass {
    use RawCaptureCase as Case;
    match case {
        Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg11
        | Case::Neg12
        | Case::Neg13
        | Case::Neg14
        | Case::Rpl02
        | Case::Rpl03 => PublicResultClass::CoordinationRejected,
        Case::Neg10 => PublicResultClass::StaleGeneration {
            expected: bindings.number(CaptureSlot::RequestedGeneration),
            observed: bindings.number(CaptureSlot::ObservedGeneration),
        },
        Case::Res03 => PublicResultClass::RetryableBackendFailure,
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Rpl01
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => PublicResultClass::Success,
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
            "checked_out",
            "worker",
            "implement",
            observed,
            false,
            vec![task(1)],
            vec![task(1)],
        ),
        CapturedLifecycleKind::CandidateReviewPending => (
            "replanning_review",
            "pending",
            "reviewer",
            "review_planning",
            observed,
            true,
            vec![],
            vec![task(1)],
        ),
        CapturedLifecycleKind::CandidateReview => (
            "replanning_review",
            "checked_out",
            "reviewer",
            "review_planning",
            observed,
            true,
            vec![task(1)],
            vec![task(1)],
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

fn captured_revision_delta(case: RawCaptureCase, post: bool) -> u64 {
    if !post {
        return 0;
    }
    use RawCaptureCase as Case;
    match case {
        Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top09
        | Case::Neg01
        | Case::Rpl01 => 1,
        Case::Top01
        | Case::Top08
        | Case::Top10
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg11
        | Case::Neg12
        | Case::Neg13
        | Case::Neg14
        | Case::Rpl02
        | Case::Rpl03
        | Case::Res03
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => 0,
    }
}

#[derive(Debug, Clone)]
struct CapturedClosureReferences {
    preserved: BTreeSet<u16>,
    invalidated: BTreeSet<u16>,
    released: BTreeSet<u16>,
    evidence_invalidated: BTreeSet<u16>,
    added: BTreeSet<u16>,
    removed: BTreeSet<u16>,
    reseeded: BTreeSet<u16>,
}

#[derive(Debug, Clone, Copy)]
enum RawClosureProfile {
    Empty,
    PreserveAll,
}

fn captured_closure_profile(case: RawCaptureCase) -> RawClosureProfile {
    use RawCaptureCase as Case;
    match case {
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg11
        | Case::Neg12
        | Case::Neg13
        | Case::Neg14
        | Case::Rpl01
        | Case::Rpl02
        | Case::Rpl03
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => RawClosureProfile::Empty,
        Case::Res03 => RawClosureProfile::PreserveAll,
    }
}

fn captured_closure_references(case: RawCaptureCase) -> CapturedClosureReferences {
    let set = |values: &[u16]| values.iter().copied().collect::<BTreeSet<_>>();
    let empty = || BTreeSet::new();
    let (preserved, invalidated, released, evidence_invalidated, added, removed, reseeded) =
        match captured_closure_profile(case) {
            RawClosureProfile::Empty => (
                empty(),
                empty(),
                empty(),
                empty(),
                empty(),
                empty(),
                empty(),
            ),
            RawClosureProfile::PreserveAll => (
                set(&[1, 2, 3, 4]),
                empty(),
                empty(),
                empty(),
                empty(),
                empty(),
                empty(),
            ),
        };
    CapturedClosureReferences {
        preserved,
        invalidated,
        released,
        evidence_invalidated,
        added,
        removed,
        reseeded,
    }
}

fn captured_generation(case: RawCaptureCase, post: bool, bindings: &CapturedBindings) -> u64 {
    use RawCaptureCase as Case;
    let observed = bindings.number(CaptureSlot::ObservedGeneration);
    match case {
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg13
        | Case::Neg14 => bindings.number(CaptureSlot::RequestedGeneration),
        Case::Rpl01 => match post {
            false => observed,
            true => observed + 1,
        },
        Case::Neg10
        | Case::Neg11
        | Case::Neg12
        | Case::Rpl02
        | Case::Rpl03
        | Case::Res03
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => observed,
    }
}

fn captured_reservations(case: RawCaptureCase, _post: bool) -> BTreeSet<TaskIdentity> {
    use RawCaptureCase as Case;
    match case {
        Case::Neg11 | Case::Neg12 | Case::Rpl01 | Case::Rpl02 | Case::Res03 => {
            BTreeSet::from([task(1)])
        }
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg13
        | Case::Neg14
        | Case::Rpl03
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => BTreeSet::new(),
    }
}

fn captured_evidence(case: RawCaptureCase, _post: bool) -> BTreeSet<TaskIdentity> {
    use RawCaptureCase as Case;
    let numbers: &[u16] = match case {
        Case::Neg12 | Case::Rpl01 | Case::Rpl02 | Case::Rpl03 | Case::Res03 => &[1],
        Case::Top01
        | Case::Top02
        | Case::Top03
        | Case::Top04
        | Case::Top05
        | Case::Top06
        | Case::Top07
        | Case::Top08
        | Case::Top09
        | Case::Top10
        | Case::Neg01
        | Case::Neg02
        | Case::Neg03
        | Case::Neg04
        | Case::Neg05
        | Case::Neg06
        | Case::Neg07
        | Case::Neg08
        | Case::Neg09
        | Case::Neg10
        | Case::Neg11
        | Case::Neg13
        | Case::Neg14
        | Case::Cov01
        | Case::Cov02
        | Case::Cov03
        | Case::Cov04 => &[],
    };
    numbers.iter().map(|number| task(*number)).collect()
}

fn captured_task_lifecycle(
    kind: CapturedLifecycleKind,
) -> (BTreeMap<u16, &'static str>, BTreeMap<u16, &'static str>) {
    let mut tasks = (1..=4)
        .map(|number| (number, "pending"))
        .collect::<BTreeMap<_, _>>();
    let mut reviews = (1..=4)
        .map(|number| (number, "not_started"))
        .collect::<BTreeMap<_, _>>();
    match kind {
        CapturedLifecycleKind::Pending | CapturedLifecycleKind::Stale => {}
        CapturedLifecycleKind::CandidateReviewPending => {
            reviews.insert(1, "pending");
        }
        CapturedLifecycleKind::CheckedOut => {
            tasks.insert(1, "checked_out");
        }
        CapturedLifecycleKind::CandidateReview => {
            tasks.insert(1, "checked_out");
            reviews.insert(1, "checked_out");
        }
        CapturedLifecycleKind::Complete => {
            tasks.insert(1, "completed");
            reviews.insert(1, "accepted");
        }
    }
    (tasks, reviews)
}

fn captured_context(kind: CapturedLifecycleKind) -> &'static str {
    match kind {
        CapturedLifecycleKind::Pending | CapturedLifecycleKind::CheckedOut => "accepted",
        CapturedLifecycleKind::Stale => "stale",
        CapturedLifecycleKind::CandidateReviewPending | CapturedLifecycleKind::CandidateReview => {
            "candidate"
        }
        CapturedLifecycleKind::Complete => "promoted",
    }
}

fn captured_reconciliation(references: &CapturedClosureReferences) -> CapturedReconciliationState {
    let map = |values: &BTreeSet<u16>| values.iter().map(|number| task(*number)).collect();
    CapturedReconciliationState {
        preserved: map(&references.preserved),
        invalidated: map(&references.invalidated),
        released: map(&references.released),
        evidence_invalidated: map(&references.evidence_invalidated),
        added: map(&references.added),
        removed: map(&references.removed),
        reseeded: map(&references.reseeded),
    }
}

fn captured_state(
    case: RawCaptureCase,
    post: bool,
    bindings: &CapturedBindings,
) -> CapturedPublicState {
    let kinds = captured_lifecycle_kinds(case);
    let kind = if post { kinds.1 } else { kinds.0 };
    let (stage, _, _, _, _, candidate, _, _) = lifecycle_capture(kind, bindings);
    let generation = captured_generation(case, post, bindings);
    let closure = captured_closure_references(case);
    let mut members = (1..=4).collect::<BTreeSet<_>>();
    if post {
        members.retain(|number| !closure.removed.contains(number));
    } else {
        members.retain(|number| !closure.added.contains(number));
    }
    let (mut task_lifecycle, mut review_lifecycle) = captured_task_lifecycle(kind);
    if case == RawCaptureCase::Neg11 {
        task_lifecycle.insert(2, "accepted");
        review_lifecycle.insert(2, "accepted");
    }
    if post {
        let pre_kind = captured_lifecycle_kinds(case).0;
        let (pre_tasks, pre_reviews) = captured_task_lifecycle(pre_kind);
        for number in &closure.invalidated {
            if closure.removed.contains(number) {
                task_lifecycle.remove(number);
                review_lifecycle.remove(number);
            } else if closure.reseeded.contains(number) {
                task_lifecycle.insert(*number, "pending");
                review_lifecycle.insert(*number, "not_started");
            } else {
                task_lifecycle.insert(*number, "invalidated");
                review_lifecycle.insert(*number, "invalidated");
            }
        }
        for number in &closure.added {
            task_lifecycle.insert(*number, "pending");
            review_lifecycle.insert(*number, "not_started");
        }
        for number in &closure.preserved {
            task_lifecycle.insert(*number, pre_tasks[number]);
            review_lifecycle.insert(*number, pre_reviews[number]);
        }
    }
    task_lifecycle.retain(|number, _| members.contains(number));
    review_lifecycle.retain(|number, _| members.contains(number));
    let revision_delta = captured_revision_delta(case, post);
    let edges = captured_edges(case, post);
    let blocked = edges
        .iter()
        .map(|edge| edge.target())
        .collect::<BTreeSet<_>>();
    let eligible = [task(1), task(2), task(3), task(4)]
        .into_iter()
        .filter(|identity| !blocked.contains(identity) && members.contains(&identity.task_number()))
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
        ])
        .into_iter()
        .filter(|(identity, _)| members.contains(&identity.task_number()))
        .collect(),
        task_lifecycle: task_lifecycle
            .clone()
            .into_iter()
            .map(|(number, state)| (task(number), state.into()))
            .collect(),
        immediate_review_lifecycle: review_lifecycle
            .into_iter()
            .map(|(number, state)| (task(number), state.into()))
            .collect(),
        dependencies: edges.clone(),
        eligible,
        assignments: members
            .iter()
            .map(|number| {
                let preserved = post && closure.preserved.contains(number);
                let reseeded = post && closure.reseeded.contains(number);
                let replacement = reseeded
                    && (closure.invalidated.contains(number) || closure.added.contains(number));
                let invalidated = post
                    && closure.invalidated.contains(number)
                    && !closure.reseeded.contains(number);
                let source_kind = if preserved {
                    captured_lifecycle_kinds(case).0
                } else {
                    kind
                };
                let member_generation = if reseeded {
                    bindings.number(CaptureSlot::ObservedGeneration) + 1
                } else if preserved {
                    captured_generation(case, false, bindings)
                } else {
                    generation
                };
                let (member_stage, member_state, member_role, member_action, member_context) =
                    if replacement {
                        (
                            "implementation",
                            "pending",
                            "worker",
                            "implement",
                            "promoted",
                        )
                    } else if invalidated {
                        (
                            "implementation",
                            "invalidated",
                            "worker",
                            "invalidated_implementation",
                            "stale",
                        )
                    } else if *number == 1 {
                        let (source_stage, source_state, source_role, source_action, _, _, _, _) =
                            lifecycle_capture(source_kind, bindings);
                        (
                            source_stage,
                            source_state,
                            source_role,
                            source_action,
                            captured_context(source_kind),
                        )
                    } else {
                        let member_state = match task_lifecycle[number] {
                            "checked_out" => "checked_out",
                            "completed" => "completed",
                            "accepted" => "accepted",
                            "invalidated" => "invalidated",
                            "pending" => "pending",
                            "returned" => "returned",
                            unknown => panic!("unknown captured task state {unknown}"),
                        };
                        (
                            "implementation",
                            member_state,
                            "worker",
                            "implement",
                            captured_context(source_kind),
                        )
                    };
                let suffix = format!("T{number:02}");
                let dependency_paths = edges
                    .iter()
                    .filter(|edge| edge.target() == task(*number))
                    .map(|edge| {
                        format!("P01/I01/S02/C05/T{:02}", edge.prerequisite().task_number())
                    })
                    .collect();
                (
                    task(*number),
                    CapturedAssignmentState {
                        assignment: Some(format!(
                            "{}:{suffix}:g{member_generation}",
                            bindings.text(CaptureSlot::Assignment)
                        )),
                        generation: member_generation,
                        context_key: format!(
                            "{}:{suffix}:{member_context}",
                            bindings.text(CaptureSlot::ContextKey)
                        ),
                        context_digest: Some(format!(
                            "{}:{suffix}:{member_context}",
                            bindings.text(CaptureSlot::ContextDigest)
                        )),
                        role: member_role.into(),
                        action: member_action.into(),
                        stage: member_stage.into(),
                        state: member_state.into(),
                        dependencies: dependency_paths,
                        reservation_owner: (member_state == "checked_out")
                            .then(|| bindings.text(CaptureSlot::PrimaryClient).to_owned()),
                        persisted_gate_digest: None,
                    },
                )
            })
            .collect(),
        planning: CapturedPlanningState {
            accepted_snapshot_id: None,
            accepted_snapshot: bindings.text(CaptureSlot::AcceptedSnapshot).to_owned(),
            candidate_snapshot_id: None,
            candidate_snapshot: candidate
                .then(|| bindings.text(CaptureSlot::CandidateSnapshot).to_owned()),
            basis_digest: bindings.text(CaptureSlot::ContextDigest).to_owned(),
            interrupted_stage: (stage == "interrupted").then(|| "implementation".into()),
            author_assignment: None,
            review_assignment: None,
        },
        reservations: captured_reservations(case, post),
        evidence_digests: captured_evidence(case, post)
            .into_iter()
            .map(|task| (task, bindings.text(CaptureSlot::ContextDigest).to_owned()))
            .collect(),
        reconciliation: captured_reconciliation(&closure),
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
    case: RawCaptureCase,
    post: bool,
    bindings: &CapturedBindings,
) -> CapturedPublicReadback {
    CapturedPublicReadback {
        client: bindings.text(CaptureSlot::PrimaryClient).to_owned(),
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
        state: captured_state(case, post, bindings),
    }
}

#[derive(Debug, Clone)]
struct Fixture {
    program: ValidatedPublicProgram,
    bindings: CapturedBindings,
    oracle_pre: OracleDependencyGraph,
    oracle: PreparedObservationExpectation,
    evidence: ObservationEvidence,
}

fn fixture(case_id: &str) -> Fixture {
    let raw_case = RawCaptureCase::from_case_id(case_id);
    let matrix = matrix();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("validated public programs");
    let program = programs
        .program(case_id)
        .expect("known matrix case")
        .clone();
    let case = matrix.case(case_id).expect("known matrix row");
    let (oracle_pre, oracle) = oracle_fixture(case, raw_case);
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
            operation_names: captured_result_operations(raw_case)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            target: bindings.text(CaptureSlot::PrimaryTarget).to_owned(),
            class: captured_result_class(raw_case, &bindings),
        },
        pre_readback: captured_readback(raw_case, false, &bindings),
        post_readback: captured_readback(raw_case, true, &bindings),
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

#[derive(Debug, Clone, Copy)]
enum ConcurrentClosureTransition {
    Consumed,
    Committed,
}

impl ConcurrentClosureTransition {
    const fn phase(self) -> ObservationClosurePhase {
        match self {
            Self::Consumed => ObservationClosurePhase::Consumed,
            Self::Committed => ObservationClosurePhase::Committed,
        }
    }
}

fn run_closure_transition(
    closure: &Mutex<PreparedObservationClosure>,
    transition: ConcurrentClosureTransition,
    evidence: ObservationEvidence,
) -> Result<(), ObservationError> {
    let mut closure = closure.lock().expect("prepared closure lock");
    match transition {
        ConcurrentClosureTransition::Consumed => closure.consume_for_transport_test(),
        ConcurrentClosureTransition::Committed => closure.observe(evidence).map(|_| ()),
    }
}

#[derive(Debug, Clone, Copy)]
enum ClosureAxis {
    Preserved,
    Invalidated,
    Released,
    EvidenceInvalidated,
    Added,
    Removed,
    Reseeded,
}

fn closure_set_mut(
    state: &mut CapturedReconciliationState,
    axis: ClosureAxis,
) -> &mut BTreeSet<TaskIdentity> {
    match axis {
        ClosureAxis::Preserved => &mut state.preserved,
        ClosureAxis::Invalidated => &mut state.invalidated,
        ClosureAxis::Released => &mut state.released,
        ClosureAxis::EvidenceInvalidated => &mut state.evidence_invalidated,
        ClosureAxis::Added => &mut state.added,
        ClosureAxis::Removed => &mut state.removed,
        ClosureAxis::Reseeded => &mut state.reseeded,
    }
}

fn assert_post_mutation_rejected(fixture: &Fixture, mutate: impl FnOnce(&mut CapturedPublicState)) {
    let mut evidence = fixture.evidence.clone();
    mutate(&mut evidence.post_readback.state);
    let mut closure = prepared(fixture);
    assert_eq!(
        closure.observe(evidence),
        Err(ObservationError::ReadbackMismatch)
    );
    assert!(closure.committed_receipt().is_none());
}

#[test]
fn p04_c05_t02_every_matrix_row_has_one_fresh_validated_public_program_and_readback_owner() {
    let matrix = matrix();
    let catalog = DependencyReplanningPrograms::lower(&matrix).expect("all rows lower");
    assert_eq!(catalog.programs().len(), 32);
    assert_eq!(
        catalog
            .programs()
            .iter()
            .map(|program| program.id().as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        32
    );
    assert_eq!(
        catalog
            .programs()
            .iter()
            .map(|program| program.descriptor().semantic)
            .collect::<BTreeSet<_>>()
            .len(),
        32,
        "the catalog preserves one closed semantic identity per authored row"
    );
    assert_eq!(
        catalog
            .programs()
            .iter()
            .map(|program| program.descriptor().authored_row)
            .collect::<BTreeSet<_>>()
            .len(),
        32,
        "every exact authored row is consumed once by the closed descriptor catalog"
    );
    for program in catalog.programs() {
        let descriptor = program.descriptor();
        let case = matrix
            .case(&program.case_id().as_str())
            .expect("program row");
        assert!(
            matrix_case_matches_authored_row(case, descriptor.authored_row),
            "{} must bind all eight exact authored fields",
            program.id().as_str()
        );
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
    assert_eq!(administrative_cases, BTreeSet::from(["RPL-02".to_owned()]));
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
fn p04_c05_t02_all_inventories_equal_the_reviewed_matrix_and_reject_c06_deferred_ids() {
    let matrix = matrix();
    let matrix_ids = matrix
        .cases()
        .iter()
        .map(|case| case.id().as_str())
        .collect::<BTreeSet<_>>();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("active catalog");
    assert!(
        matrix
            .cases()
            .iter()
            .all(|case| case.expected_result() != ExpectedResult::AuthorizationDenied),
        "the C05 matrix must reject the C06-only authorization-denied result"
    );
    let program_ids = programs
        .programs()
        .iter()
        .map(|program| program.case_id().as_str())
        .collect::<BTreeSet<_>>();
    let raw_capture_ids = RawCaptureCase::ALL
        .into_iter()
        .map(|case| case.as_str().to_owned())
        .collect::<BTreeSet<_>>();
    let authored_ids = authored_case_ids_for_test()
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let semantic_variant_ids = CaseSemantic::ALL
        .into_iter()
        .map(|semantic| semantic.as_str().to_owned())
        .collect::<BTreeSet<_>>();
    let semantic_mapping_ids = matrix_ids
        .iter()
        .filter(|case_id| CaseSemantic::try_from_case_id(case_id).is_some())
        .cloned()
        .collect::<BTreeSet<_>>();
    let runner_ids = runner_case_ids_for_test()
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();

    assert_eq!(
        authored_ids, matrix_ids,
        "authored-row inventory drifted from TSV"
    );
    assert_eq!(
        program_ids, matrix_ids,
        "program inventory drifted from TSV"
    );
    assert_eq!(
        semantic_variant_ids, matrix_ids,
        "semantic variant inventory drifted from TSV"
    );
    assert_eq!(
        semantic_mapping_ids, matrix_ids,
        "semantic mapping inventory drifted from TSV"
    );
    assert_eq!(
        raw_capture_ids, matrix_ids,
        "raw-capture variant/registry inventory drifted from TSV"
    );
    assert_eq!(runner_ids, matrix_ids, "runner registry drifted from TSV");

    let program_source = include_str!("dependency_replanning_program.rs");
    let runner_source = include_str!("dependency_topology_runner.rs");
    for deferred in C06_DEFERRED_CASE_IDS {
        assert!(programs.program(deferred).is_none());
        assert!(CaseSemantic::try_from_case_id(deferred).is_none());
        assert!(RawCaptureCase::try_from_case_id(deferred).is_err());
        assert!(!runner_accepts_case_id_for_test(deferred));
        assert!(
            !program_source.contains(deferred),
            "program authored-row/variant/mapping inventory retained {deferred}"
        );
        assert!(
            !runner_source.contains(deferred),
            "runner registration/dispatch retained {deferred}"
        );
    }
}

#[test]
fn p04_c05_t02_swapped_or_family_replaced_descriptors_fail_before_execution() {
    let matrix = matrix();
    for (case_id, replacement_id) in [
        ("TOP-02", "TOP-03"),
        ("NEG-11", "NEG-12"),
        ("RPL-01", "RPL-03"),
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
        ("TOP-04", "TOP-05"),
        ("NEG-01", "NEG-02"),
        ("RPL-01", "RPL-02"),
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
fn p04_c05_t02_each_authored_text_axis_and_cross_family_row_swap_fail_before_lowering() {
    let matrix = matrix();
    let original = matrix.case("RPL-03").expect("RPL-03");
    for axis in 0..4 {
        let mut mutated = original.clone();
        mutated.replace_authored_field_for_test(axis, "authored-field-mutation");
        assert!(
            matches!(
                try_authored_program_for_test(&mutated, 1),
                Err(ProgramValidationError::DescriptorMismatch)
            ),
            "authored field axis {axis} must be bound to the descriptor"
        );
    }

    for replacement_id in ["TOP-02", "NEG-04", "RES-03", "COV-01"] {
        let mut swapped = original.clone();
        swapped.replace_authored_fields_for_test(
            matrix
                .case(replacement_id)
                .expect("cross-family replacement"),
        );
        assert!(
            matches!(
                try_authored_program_for_test(&swapped, 1),
                Err(ProgramValidationError::DescriptorMismatch)
            ),
            "RPL-03 must reject authored fields from {replacement_id}"
        );
    }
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
fn p04_c05_t02_active_descriptors_bind_only_proposal_rollback_preservation() {
    let matrix = matrix();
    let programs = DependencyReplanningPrograms::lower(&matrix).expect("catalog");
    for program in programs.programs() {
        let transition = &program.descriptor().transition;
        let expected_preserved = if program.case_id().as_str() == "RES-03" {
            BTreeSet::from([
                TaskReference::One,
                TaskReference::Two,
                TaskReference::Three,
                TaskReference::Four,
            ])
        } else {
            BTreeSet::new()
        };
        assert_eq!(transition.preserved, expected_preserved);
        for members in [
            &transition.invalidated,
            &transition.released,
            &transition.evidence_invalidated,
            &transition.added,
            &transition.removed,
            &transition.reseeded,
        ] {
            assert!(
                members.is_empty(),
                "{} retained a deferred reconciliation set",
                program.id().as_str()
            );
        }
    }
}

#[test]
fn p04_c05_t02_active_receipts_require_every_declared_assignment_member() {
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        for member in fixture
            .evidence
            .post_readback
            .state
            .assignments
            .keys()
            .copied()
            .collect::<Vec<_>>()
        {
            let mut evidence = fixture.evidence.clone();
            evidence.post_readback.state.assignments.remove(&member);
            let mut closure = prepared(&fixture);
            assert_eq!(
                closure.observe(evidence),
                Err(ObservationError::ReadbackMismatch),
                "{case_id} must compare every declared assignment"
            );
            assert!(closure.committed_receipt().is_none());
        }
    }
}

#[test]
fn p04_c05_t02_every_row_exact_independent_capture_can_commit_one_receipt() {
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        let mut closure = prepared(&fixture);
        closure
            .observe(fixture.evidence)
            .unwrap_or_else(|error| panic!("{case_id} capture did not close: {error:?}"));
        assert!(closure.committed_receipt().is_some());
    }
}

#[test]
fn p04_c05_t02_all_exact_rows_classify_every_independent_raw_capture_axis() {
    let matrix = matrix();
    let mut classified = BTreeSet::new();
    let sample_bindings = fixture("TOP-01").bindings;
    for case in matrix.cases() {
        let case_id = case.id().as_str();
        let raw_case =
            RawCaptureCase::try_from_case_id(&case_id).unwrap_or_else(|UnknownRawCaptureCase| {
                panic!("authored row {case_id} was not classified")
            });
        assert!(classified.insert(raw_case), "duplicate class for {case_id}");

        let closure = captured_closure_references(raw_case);
        assert_eq!(
            [
                &closure.preserved,
                &closure.invalidated,
                &closure.released,
                &closure.evidence_invalidated,
                &closure.added,
                &closure.removed,
                &closure.reseeded,
            ]
            .len(),
            7
        );
        for post in [false, true] {
            let _ = captured_generation(raw_case, post, &sample_bindings);
            let _ = captured_reservations(raw_case, post);
            let _ = captured_evidence(raw_case, post);
        }
    }
    assert_eq!(
        classified,
        RawCaptureCase::ALL.into_iter().collect(),
        "the exact 32 authored IDs must map one-to-one onto the active raw-capture cases"
    );
    assert!(RawCaptureCase::ALL.len() == 32);
    assert!(RawCaptureCase::try_from_case_id("TOP-11").is_err());
}

#[test]
fn p04_c05_t02_active_receipts_validate_every_rollback_closure_axis() {
    let axes = [
        ClosureAxis::Preserved,
        ClosureAxis::Invalidated,
        ClosureAxis::Released,
        ClosureAxis::EvidenceInvalidated,
        ClosureAxis::Added,
        ClosureAxis::Removed,
        ClosureAxis::Reseeded,
    ];
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        for axis in axes {
            let members = closure_set_mut(
                &mut fixture.evidence.post_readback.state.reconciliation.clone(),
                axis,
            )
            .clone();
            for member in members {
                assert_post_mutation_rejected(&fixture, |state| {
                    closure_set_mut(&mut state.reconciliation, axis).remove(&member);
                });
            }
            assert_post_mutation_rejected(&fixture, |state| {
                closure_set_mut(&mut state.reconciliation, axis).insert(task(99));
            });
        }
    }
}

#[test]
fn p04_c05_t02_active_assignment_generation_remains_receipt_bound() {
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        if let Some(member) = fixture
            .evidence
            .post_readback
            .state
            .assignments
            .keys()
            .next()
            .copied()
        {
            assert_post_mutation_rejected(&fixture, |state| {
                state
                    .assignments
                    .get_mut(&member)
                    .expect("declared assignment")
                    .generation += 1;
            });
        }
    }
}

#[test]
fn p04_c05_t02_active_cases_retain_only_proposal_rollback_preservation() {
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        for reconciliation in [
            &fixture.evidence.pre_readback.state.reconciliation,
            &fixture.evidence.post_readback.state.reconciliation,
        ] {
            let expected_preserved = if case_id == "RES-03" {
                BTreeSet::from([task(1), task(2), task(3), task(4)])
            } else {
                BTreeSet::new()
            };
            assert_eq!(reconciliation.preserved, expected_preserved);
            assert!(reconciliation.invalidated.is_empty());
            assert!(reconciliation.released.is_empty());
            assert!(reconciliation.evidence_invalidated.is_empty());
            assert!(reconciliation.added.is_empty());
            assert!(reconciliation.removed.is_empty());
            assert!(reconciliation.reseeded.is_empty());
        }
    }
}

#[test]
fn p04_c05_t02_active_cases_preserve_task_membership() {
    for case in matrix().cases() {
        let case_id = case.id().as_str();
        let fixture = fixture(&case_id);
        assert_eq!(
            fixture
                .evidence
                .pre_readback
                .state
                .task_paths
                .keys()
                .collect::<BTreeSet<_>>(),
            fixture
                .evidence
                .post_readback
                .state
                .task_paths
                .keys()
                .collect::<BTreeSet<_>>()
        );
        if let Some(member) = fixture
            .evidence
            .post_readback
            .state
            .task_paths
            .keys()
            .next()
            .copied()
        {
            assert_post_mutation_rejected(&fixture, |state| {
                state.task_paths.remove(&member);
            });
        }
    }
}

#[test]
fn p04_c05_t02_normalized_readback_vocabulary_is_closed_for_all_replanning_phases() {
    assert_eq!(
        [
            AssignmentReference::Active,
            AssignmentReference::ReturnedAuthor,
            AssignmentReference::PlanningReview,
            AssignmentReference::Invalidated,
        ]
        .len(),
        4
    );
    assert_eq!(
        [
            DescriptorStage::Planning,
            DescriptorStage::Implementation,
            DescriptorStage::ReplanningReview,
            DescriptorStage::Interrupted,
            DescriptorStage::Complete,
        ]
        .len(),
        5
    );
    assert_eq!(
        [
            DescriptorActionState::Pending,
            DescriptorActionState::Reserved,
            DescriptorActionState::Returned,
            DescriptorActionState::Accepted,
            DescriptorActionState::Invalidated,
        ]
        .len(),
        5
    );
    assert_eq!(
        [
            BasisState::AcceptedOnly,
            BasisState::CandidateUnderReview,
            BasisState::CandidateReturned,
            BasisState::CorrectedCandidate,
            BasisState::Promoted,
        ]
        .len(),
        5
    );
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
            NormalizedActionState::CheckedOut,
            NormalizedActionState::Completed,
            NormalizedActionState::Accepted,
            NormalizedActionState::Returned,
            NormalizedActionState::Invalidated,
        ]
        .len(),
        6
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
fn p04_c05_t03_transition_wins_gate_before_cloned_call_and_rejects_without_wire_effects() {
    for transition in [
        ConcurrentClosureTransition::Consumed,
        ConcurrentClosureTransition::Committed,
    ] {
        let fixture = fixture("TOP-02");
        let closure = Arc::new(Mutex::new(prepared(&fixture)));
        let gate = closure.lock().expect("prepared closure lock").phase_gate();
        let transition_reached = Arc::new(Barrier::new(2));
        let release_transition = Arc::new(Barrier::new(2));
        let (admission_sender, admission_receiver) = mpsc::sync_channel(1);
        gate.install_test_hook({
            let transition_reached = Arc::clone(&transition_reached);
            let release_transition = Arc::clone(&release_transition);
            move |point| match point {
                ObservationGateTestPoint::TransitionStateUpdated => {
                    transition_reached.wait();
                    release_transition.wait();
                }
                ObservationGateTestPoint::AdmissionGranted => {
                    let _ = admission_sender.try_send(());
                }
            }
        });

        let label = format!("p04-c05-t03-transition-wins-{transition:?}");
        let mut scenario =
            LifecycleScenario::new(&label, "p04_c05_t03_").expect("concurrency fixture starts");
        scenario
            .install_observation_phase_gate(gate)
            .expect("pending observation gate installs");
        let client = scenario.client_for_test();
        let caller = client.clone();
        let metadata = scenario.metadata_for_test();
        let requests_before = scenario.request_count();
        let tools_before = scenario.tool_call_count();
        let sequence_before = scenario.tool_call_sequence();

        let transition_closure = Arc::clone(&closure);
        let evidence = fixture.evidence.clone();
        let transition_thread = thread::spawn(move || {
            run_closure_transition(&transition_closure, transition, evidence)
        });
        transition_reached.wait();

        let (call_sender, call_receiver) = mpsc::sync_channel(1);
        let call_thread = thread::spawn(move || {
            let result = caller.begin_tool_call(
                "coordinator_status",
                json!({"format": "json"}),
                Some(metadata),
            );
            call_sender.send(result).expect("return cloned call result");
        });
        let admitted_before_transition = admission_receiver
            .recv_timeout(Duration::from_millis(250))
            .is_ok();

        release_transition.wait();
        transition_thread
            .join()
            .expect("transition thread joins")
            .expect("closure transition succeeds");
        let call_result = call_receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("blocked cloned call returns after transition");
        call_thread.join().expect("call thread joins");
        let call_error = match call_result {
            Ok(pending) => {
                let _ = client.finish_tool_call(pending);
                None
            }
            Err(error) => Some(error),
        };

        let closure = closure.lock().expect("prepared closure lock");
        let phase = closure.phase();
        let has_receipt = closure.committed_receipt().is_some();
        drop(closure);
        let requests_after = scenario.request_count();
        let tools_after = scenario.tool_call_count();
        let sequence_after = scenario.tool_call_sequence();
        scenario.finish().expect("concurrency fixture cleans up");

        assert!(
            !admitted_before_transition,
            "{transition:?} published local closure state before excluding cloned admission"
        );
        let error = call_error.expect("post-transition cloned call must reject");
        assert!(error.detail.contains("tools/call requires Pending"));
        assert_eq!(phase, transition.phase());
        assert_eq!(
            has_receipt,
            matches!(transition, ConcurrentClosureTransition::Committed)
        );
        assert_eq!(requests_after, requests_before);
        assert_eq!(tools_after, tools_before);
        assert_eq!(sequence_after, sequence_before);
    }
}

#[test]
fn p04_c05_t03_admitted_cloned_call_holds_gate_through_send_and_recording() {
    for transition in [
        ConcurrentClosureTransition::Consumed,
        ConcurrentClosureTransition::Committed,
    ] {
        let fixture = fixture("TOP-02");
        let closure = Arc::new(Mutex::new(prepared(&fixture)));
        let gate = closure.lock().expect("prepared closure lock").phase_gate();
        let admission_reached = Arc::new(Barrier::new(2));
        let release_admission = Arc::new(Barrier::new(2));
        let (transition_sender, transition_receiver) = mpsc::sync_channel(1);
        gate.install_test_hook({
            let admission_reached = Arc::clone(&admission_reached);
            let release_admission = Arc::clone(&release_admission);
            move |point| match point {
                ObservationGateTestPoint::AdmissionGranted => {
                    admission_reached.wait();
                    release_admission.wait();
                }
                ObservationGateTestPoint::TransitionStateUpdated => {
                    let _ = transition_sender.try_send(());
                }
            }
        });

        let label = format!("p04-c05-t03-admission-wins-{transition:?}");
        let mut scenario =
            LifecycleScenario::new(&label, "p04_c05_t03_").expect("concurrency fixture starts");
        scenario
            .install_observation_phase_gate(gate)
            .expect("pending observation gate installs");
        let client = scenario.client_for_test();
        let caller = client.clone();
        let metadata = scenario.metadata_for_test();
        let requests_before = scenario.request_count();
        let tools_before = scenario.tool_call_count();
        let sequence_before = scenario.tool_call_sequence();

        let (call_sender, call_receiver) = mpsc::sync_channel(1);
        let call_thread = thread::spawn(move || {
            let result = caller.begin_tool_call(
                "coordinator_status",
                json!({"format": "json"}),
                Some(metadata),
            );
            call_sender
                .send(result)
                .expect("return admitted call result");
        });
        admission_reached.wait();

        let transition_closure = Arc::clone(&closure);
        let evidence = fixture.evidence.clone();
        let transition_thread = thread::spawn(move || {
            run_closure_transition(&transition_closure, transition, evidence)
        });
        let transition_overtook_admission = transition_receiver
            .recv_timeout(Duration::from_millis(250))
            .is_ok();

        release_admission.wait();
        let pending = call_receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("admitted call returns after hook release")
            .expect("admitted call sends successfully");
        call_thread.join().expect("call thread joins");
        transition_thread
            .join()
            .expect("transition thread joins")
            .expect("closure transition succeeds");
        client
            .finish_tool_call(pending)
            .expect("admitted call receives its response");

        let rejected = client
            .begin_tool_call(
                "coordinator_status",
                json!({"format": "json"}),
                Some(scenario.metadata_for_test()),
            )
            .expect_err("next cloned call rejects after transition");
        let closure = closure.lock().expect("prepared closure lock");
        let phase = closure.phase();
        let has_receipt = closure.committed_receipt().is_some();
        drop(closure);
        let requests_after = scenario.request_count();
        let tools_after = scenario.tool_call_count();
        let sequence_after = scenario.tool_call_sequence();
        scenario.finish().expect("concurrency fixture cleans up");

        assert!(
            !transition_overtook_admission,
            "{transition:?} completed while an admitted call was still sending/recording"
        );
        assert!(rejected.detail.contains("tools/call requires Pending"));
        assert_eq!(phase, transition.phase());
        assert_eq!(
            has_receipt,
            matches!(transition, ConcurrentClosureTransition::Committed)
        );
        assert_eq!(requests_after, requests_before + 1);
        assert_eq!(tools_after, tools_before + 1);
        let mut expected_sequence = sequence_before;
        expected_sequence.push("coordinator_status".to_owned());
        assert_eq!(sequence_after, expected_sequence);
    }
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
        assignment.context_digest = Some("sha256:forged".into());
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
    let fixture = fixture("RES-03");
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
    let capture_start = test_source
        .find("fn captured_lifecycle_kinds")
        .expect("captured mapping start");
    let capture_end = test_source
        .find("#[derive(Debug, Clone)]\nstruct Fixture")
        .expect("captured mapping end");
    let capture_mapping = &test_source[capture_start..capture_end];
    for forbidden in [
        "ExpectedTransition",
        "descriptor().transition",
        "expected_state",
    ] {
        assert!(
            !capture_mapping.contains(forbidden),
            "raw capture mapping must not read {forbidden}"
        );
    }
    assert!(capture_mapping.contains("fn captured_closure_references"));
}

#[test]
fn p04_c05_t02_raw_capture_boundary_is_closed_and_typed_once() {
    let _: fn(
        &MatrixCase,
        RawCaptureCase,
    ) -> (OracleDependencyGraph, PreparedObservationExpectation) = oracle_fixture;
    let _: fn(RawCaptureCase) -> (CapturedLifecycleKind, CapturedLifecycleKind) =
        captured_lifecycle_kinds;
    let _: fn(
        RawCaptureCase,
        bool,
    ) -> BTreeSet<super::dependency_replanning_matrix::DependencyEdge> = captured_edges;
    let _: fn(RawCaptureCase) -> Vec<&'static str> = captured_result_operations;
    let _: fn(RawCaptureCase, &CapturedBindings) -> PublicResultClass = captured_result_class;
    let _: fn(RawCaptureCase, bool) -> u64 = captured_revision_delta;
    let _: fn(RawCaptureCase) -> RawClosureProfile = captured_closure_profile;
    let _: fn(RawCaptureCase) -> CapturedClosureReferences = captured_closure_references;
    let _: fn(RawCaptureCase, bool, &CapturedBindings) -> u64 = captured_generation;
    let _: fn(RawCaptureCase, bool) -> BTreeSet<TaskIdentity> = captured_reservations;
    let _: fn(RawCaptureCase, bool) -> BTreeSet<TaskIdentity> = captured_evidence;
    let _: fn(RawCaptureCase, bool, &CapturedBindings) -> CapturedPublicState = captured_state;
    let _: fn(RawCaptureCase, bool, &CapturedBindings) -> CapturedPublicReadback =
        captured_readback;

    let source = include_str!("dependency_replanning_program_tests.rs");
    let capture_start = source
        .find("fn captured_lifecycle_kinds")
        .expect("raw capture mappings start");
    let capture_end = source
        .find("#[derive(Debug, Clone)]\nstruct Fixture")
        .expect("raw capture mappings end");
    let capture_mappings = &source[capture_start..capture_end];
    assert!(
        !capture_mappings.contains("case_id: &str"),
        "closed capture helpers cannot accept unchecked case strings"
    );
    assert!(
        !capture_mappings.contains("no captured lifecycle row")
            && !capture_mappings.contains("no captured graph row")
            && !capture_mappings.contains("no captured result row")
            && !capture_mappings.contains("no captured result class")
            && !capture_mappings.contains("no captured revision row"),
        "closed capture axes must use compiler-checked exhaustive enum matches"
    );
}

#[test]
fn p04_c05_t02_matrix_source_retains_only_cfg_test_support_additions() {
    let matrix_source = include_str!("dependency_replanning_matrix.rs");
    assert!(
        !matrix_source.contains("fn matches_authored_row"),
        "T02 authored-row semantics belong to the T02 program layer"
    );
    assert!(
        !matrix_source.contains("fn prepare_external_no_effect_expectation"),
        "T02 external no-effect preparation cannot alter the T01 oracle authority"
    );
    for accessor in [
        "pub(super) const fn task_number(self) -> u16",
        "pub(super) const fn target(self) -> TaskIdentity",
        "pub(super) const fn prerequisite(self) -> TaskIdentity",
    ] {
        let offset = matrix_source
            .find(accessor)
            .unwrap_or_else(|| panic!("retained T02 accessor missing: {accessor}"));
        let prefix = &matrix_source[..offset];
        assert_eq!(
            prefix.lines().rev().find(|line| !line.trim().is_empty()),
            Some("    #[cfg(test)]"),
            "retained matrix accessor must be cfg(test): {accessor}"
        );
    }
}
