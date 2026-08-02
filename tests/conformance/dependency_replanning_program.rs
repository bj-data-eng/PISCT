use std::collections::{BTreeMap, BTreeSet};

use super::dependency_replanning_matrix::{
    CaseFamily, CaseId, DependencyReplanningMatrix, ExpectedResult, MatrixCase,
};

const MAX_PUBLIC_STEPS: usize = 12;

const AUTHORED_MATRIX_ROWS: [&str; 49] = [
    "TOP-01\tT03\ttopology\tno dependencies\tread next action\tfour pending tasks\tsuccess\tfirst task is eligible and dependency lists are empty",
    "TOP-02\tT03\ttopology\tchain T02->T01\tadd T01 to T02\tboth tasks pending\tsuccess\tT02 is blocked until T01 implementation and immediate review are accepted",
    "TOP-03\tT03\ttopology\tchain T03->T02->T01\tadd two ordered edges\tthree tasks pending\tsuccess\teligibility advances T01 then T02 then T03 only after each immediate review",
    "TOP-04\tT03\ttopology\tfan-in T03->{T01,T02}\tadd T02 and T01 in reverse request order\tthree tasks pending\tsuccess\tstored dependencies are canonical and T03 waits for both accepted reviews",
    "TOP-05\tT03\ttopology\tfan-out {T02,T03}->T01\tadd the shared prerequisite to two tasks\tthree tasks pending\tsuccess\tT02 and T03 become eligible in numeric order after T01 review",
    "TOP-06\tT03\ttopology\tindependent branches T02->T01 and T04->T03\tadd two disjoint edges\tfour tasks pending\tsuccess\tT01 and T03 are independently eligible in numeric order",
    "TOP-07\tT03\ttopology\tremove blocking edge\tremove T01 from T02\tT02 is pending and blocked by T01\tsuccess\tT02 becomes eligible without changing allocation cursor",
    "TOP-08\tT03\ttopology\tadd then remove same edge\tadd T01 to T02 then remove it\tboth tasks pending\tsuccess\tfinal graph and readiness equal the no-dependency baseline",
    "TOP-09\tT03\ttopology\tcanonical dependency order\tadd T03 T01 T02 to T04 in one batch\tfour tasks pending\tsuccess\treadback sorts dependencies by canonical numeric path",
    "TOP-10\tT03\ttopology\tcanonical eligible order\tread next action\tmultiple independent eligible tasks\tsuccess\tselection follows lifecycle precedence then numeric path order",
    "NEG-01\tT04\tinvalid topology\tduplicate add in one batch\tadd T01 twice to T02\tboth tasks pending\tsuccess\tone canonical edge exists and readiness changes once",
    "NEG-02\tT04\tinvalid topology\trepeated existing add\tadd existing T01 edge to T02\tT02 already depends on T01\tsuccess\tgraph is unchanged and contains no duplicate edge",
    "NEG-03\tT04\tinvalid topology\tabsent remove\tremove T01 from T02\tT02 has no dependencies\tsuccess\tgraph and readiness remain unchanged",
    "NEG-04\tT04\tinvalid topology\tself edge\tadd T01 to T01\tT01 pending\tcoordination_rejected\tfull status and allocation cursor have no effect",
    "NEG-05\tT04\tinvalid topology\ttwo-node cycle\tadd T01 to T02\tT01 already depends on T02\tcoordination_rejected\tprior graph readiness lifecycle revision and cursor are unchanged",
    "NEG-06\tT04\tinvalid topology\tlong cycle\tadd T01 to T03\tT01->T02 and T02->T03 already exist\tcoordination_rejected\tprior graph readiness lifecycle revision and cursor are unchanged",
    "NEG-07\tT04\tinvalid topology\tunknown target\tadd unknown same-project task to T02\tT02 pending\tcoordination_rejected\tfull status and allocation cursor have no effect",
    "NEG-08\tT04\tinvalid topology\tnon-task target\tadd cycle path to T02\tT02 pending\tcoordination_rejected\tfull status and allocation cursor have no effect",
    "NEG-09\tT04\tinvalid topology\tcross-project target\tadd P02 task to P01 task\tboth projects exist\tcoordination_rejected\tboth project readbacks and cursors have no effect",
    "NEG-10\tT04\tinvalid topology\tstale generation\tadd valid edge with old generation\ttarget has newer generation\tstale_generation\texpected and observed generation plus exact no-effect readback",
    "NEG-11\tT04\tinvalid topology\tineligible target state\tadd valid edge to checked-out completed or accepted implementation\timplementation is not pending or returned\tcoordination_rejected\tassignment graph readiness and cursor have no effect",
    "NEG-12\tT04\tinvalid topology\tactive candidate freeze\tadd valid edge while replacement snapshot is under review\tplanning candidate active\tcoordination_rejected\taccepted graph candidate basis assignments and cursor have no effect",
    "NEG-13\tT04\tinvalid topology\tmixed batch dependency failure\tinsert valid document section and add self edge\tT01 pending with unchanged document\tcoordination_rejected\tdocument graph readiness lifecycle revision and allocation cursor have no effect",
    "NEG-14\tT04\tinvalid topology\tmixed batch document failure\treplace unknown document section and add valid T01 edge to T02\tboth tasks pending with no dependency\tcoordination_rejected\tdocument graph readiness lifecycle revision and allocation cursor have no effect",
    "RPL-01\tT05\treplanning\tactive proposal\tpublish replacement snapshot during implementation\taccepted snapshot and active assignments\tsuccess\tcandidate basis and one planning-review action appear atomically",
    "RPL-02\tT05\treplanning\tcandidate freeze\tattempt next mutation submit verify correction and dependency edit\tcandidate under review\tcoordination_rejected\teach operation has exact public no-effect readback",
    "RPL-03\tT05\treplanning\tnested proposal\tpublish a second candidate\tone candidate is active\tcoordination_rejected\tcandidate basis review action and lifecycle stage are unchanged",
    "RPL-04\tT05\treplanning\treview rejection\tsubmit planning review as rejected\tcandidate review checked out\tsuccess\taccepted basis remains candidate returns to authoring and implementation is interrupted",
    "RPL-05\tT05\treplanning\treturned author resumption\treturn and reseed replacement author\tcandidate returned for correction\tsuccess\texact retry retains key and reseed advances generation without changing accepted basis",
    "RPL-06\tT05\treplanning\trevised candidate after rejection\tpublish corrected snapshot and reserve review\treturned author completed\tsuccess\tone new review action closes the corrected candidate basis",
    "RPL-07\tT05\treplanning\treview assignment return\treturn and reserve planning-review assignment\tcandidate review pending or checked out\tsuccess\texact retry retains assignment and reseed advances only its generation",
    "REC-01\tT06\treconciliation\tindependent preservation\taccept candidate changing T01\tT03 independent of T01\tsuccess\tT03 action assignment and generation are preserved",
    "REC-02\tT06\treconciliation\tdirect task replacement\taccept candidate changing T01\tT01 has accepted or active work\tsuccess\tT01 work and immediate review invalidate and replacement generation advances",
    "REC-03\tT06\treconciliation\tdependency closure\taccept candidate changing T01\tT02 depends transitively on T01\tsuccess\tT01 and the full dependent closure invalidate and reseed in canonical order",
    "REC-04\tT06\treconciliation\tancestor closure\taccept candidate changing cycle or sequence revision\tmultiple descendant tasks exist\tsuccess\tall affected descendants invalidate while unrelated branches remain",
    "REC-05\tT06\treconciliation\tadded task\taccept candidate containing new task\tprior accepted snapshot lacks task\tsuccess\tnew pending implementation action is seeded without disturbing preserved work",
    "REC-06\tT06\treconciliation\tremoved task\taccept candidate omitting task\tprior task has lifecycle actions\tsuccess\tremoved task actions invalidate and no replacement action is seeded",
    "REC-07\tT06\treconciliation\tactive reservation release\taccept candidate invalidating checked-out work\tGit reservation is active\tsuccess\treservation releases atomically and replacement generation advances",
    "REC-08\tT06\treconciliation\tstale authority after promotion\tuse invalidated assignment key and generation\tcandidate accepted and replacement exists\tauthorization_denied\tnew action and accepted basis remain unchanged",
    "REC-09\tT06\treconciliation\tplanning evidence invalidation\taccept candidate changing reviewed revision\tcurrent findings and review evidence bind old revision\tsuccess\tonly superseded planning findings and evidence cease to be current",
    "RES-01\tT07\tresumption\treturned candidate rebuild\trebuild projections after review rejection\tcandidate returned for authoring\tsuccess\taccepted candidate interrupted stage and replacement author bytes are identical",
    "RES-02\tT07\tresumption\taccepted reconciliation rebuild\trebuild projections after promotion\tmixed preserved invalidated and replacement actions\tsuccess\tgraph readiness actions generations reservations and evidence bytes are identical",
    "RES-03\tT07\tresumption\tproposal rollback\tforce pre-commit failure during proposal\tactive implementation\tretryable backend failure\tno candidate review action lifecycle or cursor residue",
    "RES-04\tT07\tresumption\tpromotion rollback\tforce pre-commit failure during acceptance\tcompleted planning review\tretryable backend failure\tcandidate review reservations findings and accepted basis remain retryable",
    "RES-05\tT07\tresumption\tpost-restart continuation\tcontinue returned then corrected candidate through public stdio\tfresh process over retained store\tsuccess\tsame deterministic next action and normalized readback as uninterrupted execution",
    "COV-01\tT08\tcoverage\tmatrix ownership\tvalidate this TSV\tall rows loaded\tsuccess\tevery row is unique task-owned and executed or explicitly negative-proved",
    "COV-02\tT08\tcoverage\treport stability\trender topology and replanning coverage\tall cases executed\tsuccess\treport is sorted byte-stable and receipt/readback linked",
    "COV-03\tT08\tcoverage\ttier authority\trun comprehensive scenario and mandatory fast rows\tregistry validated\tsuccess\tC05 evidence supplements and cannot replace mandatory fast coverage",
    "COV-04\tT08\tcoverage\tC06 handoff\tfreeze dependency and replanning vocabulary\tC05 gates clean\tsuccess\tno C06 document matrix or detailed C06 plan is created before publication",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicOperation {
    CoordinatorEdit,
    CoordinatorPublishPlanning,
    CoordinatorNext,
    CoordinatorPrompt,
    CoordinatorVerify,
    CoordinatorSubmit,
    AdminCorrect,
    CoordinatorStatus,
}

impl PublicOperation {
    pub(super) const fn tool(self) -> &'static str {
        match self {
            Self::CoordinatorEdit => "coordinator_edit",
            Self::CoordinatorPublishPlanning => "coordinator_publish",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorPrompt => "coordinator_prompt",
            Self::CoordinatorVerify => "coordinator_verify",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::AdminCorrect => "admin_correct",
            Self::CoordinatorStatus => "coordinator_status",
        }
    }

    const fn capability(self) -> PublicCapability {
        match self {
            Self::CoordinatorEdit => PublicCapability::EditDependenciesAndDocuments,
            Self::CoordinatorPublishPlanning => PublicCapability::PublishPlanningSnapshot,
            Self::CoordinatorNext => PublicCapability::ReserveNextAction,
            Self::CoordinatorPrompt => PublicCapability::ReadRolePrompt,
            Self::CoordinatorVerify => PublicCapability::VerifyRoleEvidence,
            Self::CoordinatorSubmit => PublicCapability::SubmitRoleOutcome,
            Self::AdminCorrect => PublicCapability::CorrectOrReturnAssignment,
            Self::CoordinatorStatus => PublicCapability::ReadNormalizedStatus,
        }
    }

    pub(super) fn from_tool(tool: &str) -> Option<Self> {
        match tool {
            "coordinator_edit" => Some(Self::CoordinatorEdit),
            "coordinator_publish" => Some(Self::CoordinatorPublishPlanning),
            "coordinator_next" => Some(Self::CoordinatorNext),
            "coordinator_prompt" => Some(Self::CoordinatorPrompt),
            "coordinator_verify" => Some(Self::CoordinatorVerify),
            "coordinator_submit" => Some(Self::CoordinatorSubmit),
            "admin_correct" => Some(Self::AdminCorrect),
            "coordinator_status" => Some(Self::CoordinatorStatus),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicCapability {
    EditDependenciesAndDocuments,
    PublishPlanningSnapshot,
    ReserveNextAction,
    ReadRolePrompt,
    VerifyRoleEvidence,
    SubmitRoleOutcome,
    CorrectOrReturnAssignment,
    ReadNormalizedStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DependencyRequestShape {
    AddSingle,
    AddChain,
    AddFanInReverse,
    AddFanOut,
    AddIndependentBranches,
    RemoveSingle,
    AddThreeReverseOrder,
    DuplicateAdd,
    RepeatedAdd,
    AbsentRemove,
    SelfEdge,
    TwoNodeCycle,
    LongCycle,
    UnknownTask,
    NonTask,
    CrossProject,
    StaleGeneration,
    IneligibleTarget,
    CandidateFrozen,
    ValidDocumentWithInvalidDependency,
    InvalidDocumentWithValidDependency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmitOutcome {
    Completed,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CaseSemantic {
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
    Rpl04,
    Rpl05,
    Rpl06,
    Rpl07,
    Rec01,
    Rec02,
    Rec03,
    Rec04,
    Rec05,
    Rec06,
    Rec07,
    Rec08,
    Rec09,
    Res01,
    Res02,
    Res03,
    Res04,
    Res05,
    Cov01,
    Cov02,
    Cov03,
    Cov04,
}

impl CaseSemantic {
    fn from_case_id(case_id: CaseId) -> Self {
        match case_id.as_str().as_str() {
            "TOP-01" => Self::Top01,
            "TOP-02" => Self::Top02,
            "TOP-03" => Self::Top03,
            "TOP-04" => Self::Top04,
            "TOP-05" => Self::Top05,
            "TOP-06" => Self::Top06,
            "TOP-07" => Self::Top07,
            "TOP-08" => Self::Top08,
            "TOP-09" => Self::Top09,
            "TOP-10" => Self::Top10,
            "NEG-01" => Self::Neg01,
            "NEG-02" => Self::Neg02,
            "NEG-03" => Self::Neg03,
            "NEG-04" => Self::Neg04,
            "NEG-05" => Self::Neg05,
            "NEG-06" => Self::Neg06,
            "NEG-07" => Self::Neg07,
            "NEG-08" => Self::Neg08,
            "NEG-09" => Self::Neg09,
            "NEG-10" => Self::Neg10,
            "NEG-11" => Self::Neg11,
            "NEG-12" => Self::Neg12,
            "NEG-13" => Self::Neg13,
            "NEG-14" => Self::Neg14,
            "RPL-01" => Self::Rpl01,
            "RPL-02" => Self::Rpl02,
            "RPL-03" => Self::Rpl03,
            "RPL-04" => Self::Rpl04,
            "RPL-05" => Self::Rpl05,
            "RPL-06" => Self::Rpl06,
            "RPL-07" => Self::Rpl07,
            "REC-01" => Self::Rec01,
            "REC-02" => Self::Rec02,
            "REC-03" => Self::Rec03,
            "REC-04" => Self::Rec04,
            "REC-05" => Self::Rec05,
            "REC-06" => Self::Rec06,
            "REC-07" => Self::Rec07,
            "REC-08" => Self::Rec08,
            "REC-09" => Self::Rec09,
            "RES-01" => Self::Res01,
            "RES-02" => Self::Res02,
            "RES-03" => Self::Res03,
            "RES-04" => Self::Res04,
            "RES-05" => Self::Res05,
            "COV-01" => Self::Cov01,
            "COV-02" => Self::Cov02,
            "COV-03" => Self::Cov03,
            "COV-04" => Self::Cov04,
            unknown => panic!("matrix parser admitted undeclared case {unknown}"),
        }
    }

    const fn authored_row_index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TaskReference {
    One,
    Two,
    Three,
    Four,
    Unknown,
    ForeignOne,
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GenerationReference {
    Requested,
    Observed,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SnapshotReference {
    Accepted,
    Candidate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AssignmentReference {
    Active,
    ReturnedAuthor,
    PlanningReview,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DependencyMutationKind {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DependencyMutation {
    pub(super) kind: DependencyMutationKind,
    pub(super) target: TaskReference,
    pub(super) prerequisite: TaskReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DocumentMutation {
    InsertValidSection,
    ReplaceUnknownSection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DependencyEditRequest {
    pub(super) semantic: CaseSemantic,
    pub(super) shape: DependencyRequestShape,
    pub(super) generation: GenerationReference,
    pub(super) edits: Vec<DependencyMutation>,
    pub(super) document: Option<DocumentMutation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CorrectionDirective {
    AttemptFrozen,
    ReturnAndReseedAuthor,
    ReturnAndReseedReview,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PublicRequestShape {
    DependencyEdit(DependencyEditRequest),
    PlanningPublication {
        semantic: CaseSemantic,
        accepted: SnapshotReference,
        candidate: SnapshotReference,
    },
    NextAction {
        semantic: CaseSemantic,
        generation: GenerationReference,
    },
    RolePrompt {
        semantic: CaseSemantic,
        assignment: AssignmentReference,
        generation: GenerationReference,
    },
    RoleVerification {
        semantic: CaseSemantic,
        assignment: AssignmentReference,
        generation: GenerationReference,
    },
    RoleSubmission {
        semantic: CaseSemantic,
        assignment: AssignmentReference,
        generation: GenerationReference,
        outcome: SubmitOutcome,
    },
    AssignmentCorrection {
        semantic: CaseSemantic,
        assignment: AssignmentReference,
        generation: GenerationReference,
        directive: CorrectionDirective,
    },
    FullStatusReadback {
        semantic: CaseSemantic,
    },
}

impl PublicRequestShape {
    const fn operation(&self) -> PublicOperation {
        match self {
            Self::DependencyEdit(_) => PublicOperation::CoordinatorEdit,
            Self::PlanningPublication { .. } => PublicOperation::CoordinatorPublishPlanning,
            Self::NextAction { .. } => PublicOperation::CoordinatorNext,
            Self::RolePrompt { .. } => PublicOperation::CoordinatorPrompt,
            Self::RoleVerification { .. } => PublicOperation::CoordinatorVerify,
            Self::RoleSubmission { .. } => PublicOperation::CoordinatorSubmit,
            Self::AssignmentCorrection { .. } => PublicOperation::AdminCorrect,
            Self::FullStatusReadback { .. } => PublicOperation::CoordinatorStatus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DescriptorStage {
    Planning,
    Implementation,
    ReplanningReview,
    Interrupted,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DescriptorActionState {
    Pending,
    Reserved,
    Returned,
    Accepted,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BasisState {
    AcceptedOnly,
    CandidateUnderReview,
    CandidateReturned,
    CorrectedCandidate,
    Promoted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskLifecycleState {
    Pending,
    CheckedOut,
    Completed,
    Accepted,
    Returned,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewLifecycleState {
    NotStarted,
    Pending,
    CheckedOut,
    Completed,
    Accepted,
    Invalidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ContextReference {
    Accepted,
    Candidate,
    Returned,
    Promoted,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LifecycleDescriptor {
    pub(super) stage: DescriptorStage,
    pub(super) basis: BasisState,
    pub(super) action: DescriptorActionState,
    pub(super) assignment: AssignmentReference,
    pub(super) generation: GenerationReference,
    pub(super) context: ContextReference,
    pub(super) task_states: BTreeMap<TaskReference, TaskLifecycleState>,
    pub(super) review_states: BTreeMap<TaskReference, ReviewLifecycleState>,
    pub(super) reservations: BTreeSet<TaskReference>,
    pub(super) evidence: BTreeSet<TaskReference>,
    pub(super) cursor_delta: i8,
    pub(super) revision_delta: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ReadbackAxis {
    Registration,
    Ownership,
    ProjectPaths,
    Cursor,
    Revision,
    Stage,
    Tasks,
    Graph,
    Readiness,
    Assignments,
    AcceptedBasis,
    CandidateBasis,
    Generations,
    Context,
    Reservations,
    Evidence,
    Findings,
    GitEvidence,
    GeneratedOperation,
    Publication,
}

impl ReadbackAxis {
    const ALL: [Self; 20] = [
        Self::Registration,
        Self::Ownership,
        Self::ProjectPaths,
        Self::Cursor,
        Self::Revision,
        Self::Stage,
        Self::Tasks,
        Self::Graph,
        Self::Readiness,
        Self::Assignments,
        Self::AcceptedBasis,
        Self::CandidateBasis,
        Self::Generations,
        Self::Context,
        Self::Reservations,
        Self::Evidence,
        Self::Findings,
        Self::GitEvidence,
        Self::GeneratedOperation,
        Self::Publication,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CasePrecondition {
    pub(super) semantic: CaseSemantic,
    pub(super) lifecycle: LifecycleDescriptor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransitionEffect {
    NoEffect,
    GraphEdit,
    ReadinessAdvance,
    CandidatePublished,
    CandidateRejected,
    AssignmentReseeded,
    CandidateCorrected,
    CandidateAccepted,
    Preservation,
    Invalidation,
    ReservationRelease,
    EvidenceInvalidation,
    ProjectionRebuilt,
    TransactionRolledBack,
    ProcessResumed,
    CoverageValidated,
    ReportRendered,
    TierExecuted,
    HandoffFrozen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpectedTransition {
    pub(super) semantic: CaseSemantic,
    pub(super) effect: TransitionEffect,
    pub(super) post: LifecycleDescriptor,
    pub(super) preserved: BTreeSet<TaskReference>,
    pub(super) invalidated: BTreeSet<TaskReference>,
    pub(super) released: BTreeSet<TaskReference>,
    pub(super) evidence_invalidated: BTreeSet<TaskReference>,
    pub(super) added: BTreeSet<TaskReference>,
    pub(super) removed: BTreeSet<TaskReference>,
    pub(super) reseeded: BTreeSet<TaskReference>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadbackDescription {
    pub(super) semantic: CaseSemantic,
    pub(super) client: CaptureSlot,
    pub(super) workspace: CaptureSlot,
    pub(super) target: CaptureSlot,
    pub(super) axes: BTreeSet<ReadbackAxis>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CaseDescriptor {
    pub(super) semantic: CaseSemantic,
    pub(super) authored_row: &'static str,
    pub(super) precondition: CasePrecondition,
    pub(super) requests: Vec<PublicRequestShape>,
    pub(super) expected_results: Vec<ExpectedResult>,
    pub(super) transition: ExpectedTransition,
    pub(super) readback: ReadbackDescription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CaptureSlot {
    Workspace,
    PrimaryClient,
    PrimaryTarget,
    TaskOnePath,
    TaskTwoPath,
    TaskThreePath,
    TaskFourPath,
    RequestedGeneration,
    ObservedGeneration,
    ContextKey,
    ContextDigest,
    AcceptedSnapshot,
    CandidateSnapshot,
    Assignment,
    AllocationCursor,
    LifecycleRevision,
    CleanupOwner,
    ResultEnvelope,
    PublicPreState,
    PublicPostState,
}

impl CaptureSlot {
    pub(super) const ALL: [Self; 20] = [
        Self::Workspace,
        Self::PrimaryClient,
        Self::PrimaryTarget,
        Self::TaskOnePath,
        Self::TaskTwoPath,
        Self::TaskThreePath,
        Self::TaskFourPath,
        Self::RequestedGeneration,
        Self::ObservedGeneration,
        Self::ContextKey,
        Self::ContextDigest,
        Self::AcceptedSnapshot,
        Self::CandidateSnapshot,
        Self::Assignment,
        Self::AllocationCursor,
        Self::LifecycleRevision,
        Self::CleanupOwner,
        Self::ResultEnvelope,
        Self::PublicPreState,
        Self::PublicPostState,
    ];

    const fn value_kind(self) -> CapturedValueKind {
        match self {
            Self::RequestedGeneration
            | Self::ObservedGeneration
            | Self::AllocationCursor
            | Self::LifecycleRevision => CapturedValueKind::Number,
            Self::ResultEnvelope => CapturedValueKind::ResultEnvelope,
            Self::PublicPreState | Self::PublicPostState => CapturedValueKind::PublicState,
            _ => CapturedValueKind::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptureSource {
    PreExecution,
    ResultEnvelope,
    PublicPreReadback,
    PublicPostReadback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CaptureDeclaration {
    slot: CaptureSlot,
    source: CaptureSource,
}

impl CaptureDeclaration {
    const fn expected(slot: CaptureSlot) -> Self {
        let source = match slot {
            CaptureSlot::ResultEnvelope => CaptureSource::ResultEnvelope,
            CaptureSlot::PublicPreState => CaptureSource::PublicPreReadback,
            CaptureSlot::PublicPostState => CaptureSource::PublicPostReadback,
            _ => CaptureSource::PreExecution,
        };
        Self { slot, source }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CapturedValueKind {
    Text,
    Number,
    ResultEnvelope,
    PublicState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CapturedValue {
    Text(String),
    Number(u64),
}

impl CapturedValue {
    const fn kind(&self) -> CapturedValueKind {
        match self {
            Self::Text(_) => CapturedValueKind::Text,
            Self::Number(_) => CapturedValueKind::Number,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CapturedBindings {
    values: BTreeMap<CaptureSlot, CapturedValue>,
}

impl CapturedBindings {
    pub(super) fn try_new(
        program: &ValidatedPublicProgram,
        values: impl IntoIterator<Item = (CaptureSlot, CapturedValue)>,
    ) -> Result<Self, BindingError> {
        let mut bound = BTreeMap::new();
        for (slot, value) in values {
            if slot.value_kind() != value.kind() {
                return Err(BindingError::TypeMismatch {
                    slot,
                    expected: slot.value_kind(),
                    actual: value.kind(),
                });
            }
            if bound.insert(slot, value).is_some() {
                return Err(BindingError::Duplicate(slot));
            }
        }
        let required = program
            .captures
            .iter()
            .filter_map(|capture| {
                (capture.source == CaptureSource::PreExecution).then_some(capture.slot)
            })
            .collect::<BTreeSet<_>>();
        let actual = bound.keys().copied().collect::<BTreeSet<_>>();
        if let Some(slot) = required.difference(&actual).next() {
            return Err(BindingError::Missing(*slot));
        }
        if let Some(slot) = actual.difference(&required).next() {
            return Err(BindingError::Unexpected(*slot));
        }
        Ok(Self { values: bound })
    }

    pub(super) fn text(&self, slot: CaptureSlot) -> &str {
        match self.values.get(&slot) {
            Some(CapturedValue::Text(value)) => value,
            _ => panic!("validated text capture {slot:?}"),
        }
    }

    pub(super) fn number(&self, slot: CaptureSlot) -> u64 {
        match self.values.get(&slot) {
            Some(CapturedValue::Number(value)) => *value,
            _ => panic!("validated numeric capture {slot:?}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BindingError {
    Missing(CaptureSlot),
    Unexpected(CaptureSlot),
    Duplicate(CaptureSlot),
    TypeMismatch {
        slot: CaptureSlot,
        expected: CapturedValueKind,
        actual: CapturedValueKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ProgramId(String);

impl ProgramId {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProgramToken {
    id: ProgramId,
    fixture_identity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PublicStep {
    ordinal: u8,
    operation: PublicOperation,
    request: PublicRequestShape,
    client: CaptureSlot,
    workspace: CaptureSlot,
    target: CaptureSlot,
    required_captures: BTreeSet<CaptureSlot>,
    owns_readback: bool,
}

impl PublicStep {
    fn new(ordinal: u8, request: PublicRequestShape, owns_readback: bool) -> Self {
        let operation = request.operation();
        Self {
            ordinal,
            operation,
            request,
            client: CaptureSlot::PrimaryClient,
            workspace: CaptureSlot::Workspace,
            target: CaptureSlot::PrimaryTarget,
            required_captures: operation_required_captures(operation),
            owns_readback,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CleanupPlan {
    owner: CaptureSlot,
    workspace: CaptureSlot,
    expected_spawned_processes: usize,
    expected_database_residue: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ValidatedPublicProgram {
    case_id: CaseId,
    id: ProgramId,
    fixture_identity: String,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: BTreeSet<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: CleanupPlan,
    descriptor: CaseDescriptor,
}

impl ValidatedPublicProgram {
    pub(super) const fn case_id(&self) -> CaseId {
        self.case_id
    }

    pub(super) fn id(&self) -> &ProgramId {
        &self.id
    }

    pub(super) fn token(&self) -> ProgramToken {
        ProgramToken {
            id: self.id.clone(),
            fixture_identity: self.fixture_identity.clone(),
        }
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) fn capabilities(&self) -> &BTreeSet<PublicCapability> {
        &self.capabilities
    }

    pub(super) fn operations(&self) -> impl Iterator<Item = PublicOperation> + '_ {
        self.steps.iter().map(|step| step.operation)
    }

    pub(super) fn requests(&self) -> impl Iterator<Item = PublicRequestShape> + '_ {
        self.steps.iter().map(|step| step.request.clone())
    }

    pub(super) const fn descriptor(&self) -> &CaseDescriptor {
        &self.descriptor
    }

    pub(super) fn result_operations(&self) -> Vec<PublicOperation> {
        self.result_step_ordinals
            .iter()
            .map(|ordinal| {
                self.steps
                    .iter()
                    .find(|step| step.ordinal == *ordinal)
                    .expect("validated result step")
                    .operation
            })
            .collect()
    }

    pub(super) fn materialized_readback_owner(&self, bindings: &CapturedBindings) -> ReadbackOwner {
        let step = self
            .steps
            .iter()
            .find(|step| step.owns_readback)
            .expect("validated readback owner");
        ReadbackOwner {
            client: bindings.text(step.client).to_owned(),
            workspace: bindings.text(step.workspace).to_owned(),
            target: bindings.text(step.target).to_owned(),
        }
    }

    pub(super) fn materialized_cleanup_owner(
        &self,
        bindings: &CapturedBindings,
    ) -> CleanupExpectation {
        CleanupExpectation {
            owner: bindings.text(self.cleanup.owner).to_owned(),
            workspace: bindings.text(self.cleanup.workspace).to_owned(),
            expected_spawned_processes: self.cleanup.expected_spawned_processes,
            expected_database_residue: self.cleanup.expected_database_residue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadbackOwner {
    pub(super) client: String,
    pub(super) workspace: String,
    pub(super) target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CleanupExpectation {
    pub(super) owner: String,
    pub(super) workspace: String,
    pub(super) expected_spawned_processes: usize,
    pub(super) expected_database_residue: usize,
}

#[derive(Debug, Clone)]
pub(super) struct AuthoredPublicProgram {
    case_id: CaseId,
    id: ProgramId,
    fixture_identity: String,
    expected_result: ExpectedResult,
    required_readback: String,
    capabilities: Vec<PublicCapability>,
    captures: Vec<CaptureDeclaration>,
    steps: Vec<PublicStep>,
    result_step_ordinals: Vec<u8>,
    cleanup: Vec<CleanupPlan>,
    descriptor: CaseDescriptor,
}

impl AuthoredPublicProgram {
    fn lower(case: &MatrixCase, fixture_ordinal: usize) -> Result<Self, ProgramValidationError> {
        let descriptor = descriptor_for_case(case.id());
        if !matrix_case_matches_authored_row(case, descriptor.authored_row) {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        let requests = descriptor.requests.clone();
        let operations = requests
            .iter()
            .map(PublicRequestShape::operation)
            .collect::<Vec<_>>();
        let result_step_ordinals = result_operation_indexes(case.id(), &operations)
            .into_iter()
            .map(|index| u8::try_from(index + 1).expect("bounded program result ordinal"))
            .collect();
        let mut steps = requests
            .into_iter()
            .enumerate()
            .map(|(index, request)| {
                PublicStep::new(
                    u8::try_from(index + 1).expect("bounded public step ordinal"),
                    request,
                    false,
                )
            })
            .collect::<Vec<_>>();
        if steps
            .last()
            .is_none_or(|step| step.operation != PublicOperation::CoordinatorStatus)
        {
            steps.push(PublicStep::new(
                u8::try_from(steps.len() + 1).expect("bounded status ordinal"),
                status(descriptor.semantic),
                true,
            ));
        } else if let Some(step) = steps.last_mut() {
            step.owns_readback = true;
        }
        let capabilities = steps
            .iter()
            .map(|step| step.operation.capability())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(Self {
            case_id: case.id(),
            id: ProgramId(format!("p04-c05-t02-{}", case.id().as_str())),
            fixture_identity: format!(
                "p04-c05-t02-fixture-{fixture_ordinal:02}-{}",
                case.id().as_str()
            ),
            expected_result: case.expected_result(),
            required_readback: case.required_readback().to_owned(),
            capabilities,
            captures: CaptureSlot::ALL
                .into_iter()
                .map(CaptureDeclaration::expected)
                .collect(),
            steps,
            result_step_ordinals,
            cleanup: vec![CleanupPlan {
                owner: CaptureSlot::CleanupOwner,
                workspace: CaptureSlot::Workspace,
                expected_spawned_processes: 0,
                expected_database_residue: 0,
            }],
            descriptor,
        })
    }

    pub(super) fn validate(self) -> Result<ValidatedPublicProgram, ProgramValidationError> {
        if self.steps.is_empty() || self.steps.len() > MAX_PUBLIC_STEPS {
            return Err(ProgramValidationError::StepBound(self.steps.len()));
        }
        for (index, step) in self.steps.iter().enumerate() {
            if usize::from(step.ordinal) != index + 1 {
                return Err(ProgramValidationError::StepOrder);
            }
            if step.request.operation() != step.operation {
                return Err(ProgramValidationError::RequestOperationMismatch);
            }
        }
        let canonical_descriptor = descriptor_for_case(self.case_id);
        if self.descriptor != canonical_descriptor {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        let mut expected_requests = canonical_descriptor.requests.clone();
        if expected_requests
            .last()
            .is_none_or(|request| request.operation() != PublicOperation::CoordinatorStatus)
        {
            expected_requests.push(status(canonical_descriptor.semantic));
        }
        if self
            .steps
            .iter()
            .map(|step| step.request.clone())
            .collect::<Vec<_>>()
            != expected_requests
        {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        if self.expected_result
            != *canonical_descriptor
                .expected_results
                .last()
                .expect("closed descriptor has a result")
        {
            return Err(ProgramValidationError::DescriptorMismatch);
        }
        let authored_operations = canonical_descriptor
            .requests
            .iter()
            .map(PublicRequestShape::operation)
            .collect::<Vec<_>>();
        let expected_result_ordinals = result_operation_indexes(self.case_id, &authored_operations)
            .into_iter()
            .map(|index| u8::try_from(index + 1).expect("bounded expected result ordinal"))
            .collect::<Vec<_>>();
        let mut expected_operations = authored_operations;
        if expected_operations
            .last()
            .is_none_or(|operation| *operation != PublicOperation::CoordinatorStatus)
        {
            expected_operations.push(PublicOperation::CoordinatorStatus);
        }
        let actual_operations = self
            .steps
            .iter()
            .map(|step| step.operation)
            .collect::<Vec<_>>();
        if actual_operations != expected_operations {
            let missing = expected_operations
                .iter()
                .copied()
                .find(|operation| !actual_operations.contains(operation))
                .unwrap_or(expected_operations[0]);
            return Err(ProgramValidationError::MissingOperation(missing));
        }
        if self.result_step_ordinals != expected_result_ordinals
            || self
                .result_step_ordinals
                .iter()
                .any(|ordinal| !self.steps.iter().any(|step| step.ordinal == *ordinal))
        {
            return Err(ProgramValidationError::MissingResultEnvelope);
        }
        let operations = self
            .steps
            .iter()
            .map(|step| step.operation)
            .collect::<BTreeSet<_>>();
        let expected_capabilities = operations
            .iter()
            .copied()
            .map(PublicOperation::capability)
            .collect::<BTreeSet<_>>();
        let actual_capabilities = self.capabilities.iter().copied().collect::<BTreeSet<_>>();
        if actual_capabilities.len() != self.capabilities.len() {
            return Err(ProgramValidationError::DuplicateCapability);
        }
        if let Some(capability) = expected_capabilities
            .difference(&actual_capabilities)
            .next()
        {
            return Err(ProgramValidationError::MissingCapability(*capability));
        }
        if let Some(capability) = actual_capabilities
            .difference(&expected_capabilities)
            .next()
        {
            return Err(ProgramValidationError::UnexpectedCapability(*capability));
        }
        let declared = self
            .captures
            .iter()
            .map(|capture| capture.slot)
            .collect::<BTreeSet<_>>();
        if declared.len() != self.captures.len() {
            return Err(ProgramValidationError::DuplicateCapture);
        }
        for slot in CaptureSlot::ALL {
            if !declared.contains(&slot) {
                return Err(ProgramValidationError::MissingCapture(slot));
            }
            let declaration = self
                .captures
                .iter()
                .find(|capture| capture.slot == slot)
                .expect("declared capture");
            if declaration.source != CaptureDeclaration::expected(slot).source {
                return Err(ProgramValidationError::CaptureSource(slot));
            }
        }
        for step in &self.steps {
            if !operations.contains(&step.operation) {
                return Err(ProgramValidationError::MissingOperation(step.operation));
            }
            for slot in step
                .required_captures
                .iter()
                .chain([step.client, step.workspace, step.target].iter())
            {
                if !declared.contains(slot) {
                    return Err(ProgramValidationError::MissingCapture(*slot));
                }
            }
        }
        let readback_owners = self.steps.iter().filter(|step| step.owns_readback).count();
        if readback_owners != 1 {
            return Err(ProgramValidationError::ReadbackOwnerCount(readback_owners));
        }
        let readback = self
            .steps
            .iter()
            .find(|step| step.owns_readback)
            .expect("single readback owner");
        if readback.operation != PublicOperation::CoordinatorStatus {
            return Err(ProgramValidationError::ReadbackOperation);
        }
        let [cleanup] = self.cleanup.as_slice() else {
            return Err(ProgramValidationError::CleanupOwnerCount(
                self.cleanup.len(),
            ));
        };
        if cleanup.owner != CaptureSlot::CleanupOwner
            || cleanup.workspace != CaptureSlot::Workspace
            || cleanup.expected_spawned_processes != 0
            || cleanup.expected_database_residue != 0
        {
            return Err(ProgramValidationError::CleanupContract);
        }
        Ok(ValidatedPublicProgram {
            case_id: self.case_id,
            id: self.id,
            fixture_identity: self.fixture_identity,
            expected_result: self.expected_result,
            required_readback: self.required_readback,
            capabilities: actual_capabilities,
            captures: self.captures,
            steps: self.steps,
            result_step_ordinals: self.result_step_ordinals,
            cleanup: cleanup.clone(),
            descriptor: self.descriptor,
        })
    }

    #[cfg(test)]
    pub(super) fn remove_capability_for_test(&mut self) {
        self.capabilities.pop();
    }

    #[cfg(test)]
    pub(super) fn duplicate_capability_for_test(&mut self) {
        if let Some(capability) = self.capabilities.first().copied() {
            self.capabilities.push(capability);
        }
    }

    #[cfg(test)]
    pub(super) fn remove_operation_for_test(&mut self) {
        if self.steps.len() > 1 {
            self.steps.remove(0);
        }
    }

    #[cfg(test)]
    pub(super) fn remove_capture_for_test(&mut self, slot: CaptureSlot) {
        self.captures.retain(|capture| capture.slot != slot);
    }

    #[cfg(test)]
    pub(super) fn duplicate_capture_for_test(&mut self, slot: CaptureSlot) {
        self.captures.push(CaptureDeclaration::expected(slot));
    }

    #[cfg(test)]
    pub(super) fn remove_result_envelope_for_test(&mut self) {
        self.result_step_ordinals.clear();
    }

    #[cfg(test)]
    pub(super) fn remove_readback_owner_for_test(&mut self) {
        for step in &mut self.steps {
            step.owns_readback = false;
        }
    }

    #[cfg(test)]
    pub(super) fn duplicate_readback_owner_for_test(&mut self) {
        if self.steps.len() > 1 {
            self.steps[0].owns_readback = true;
        }
    }

    #[cfg(test)]
    pub(super) fn remove_cleanup_for_test(&mut self) {
        self.cleanup.clear();
    }

    #[cfg(test)]
    pub(super) fn add_process_residue_for_test(&mut self) {
        if let Some(cleanup) = self.cleanup.first_mut() {
            cleanup.expected_spawned_processes = 1;
        }
    }

    #[cfg(test)]
    pub(super) fn replace_descriptor_for_test(&mut self, replacement: &MatrixCase) {
        self.descriptor = descriptor_for_case(replacement.id());
    }

    #[cfg(test)]
    pub(super) fn replace_precondition_for_test(&mut self, replacement: &MatrixCase) {
        self.descriptor.precondition = descriptor_for_case(replacement.id()).precondition;
    }

    #[cfg(test)]
    pub(super) fn replace_requests_for_test(&mut self, replacement: &MatrixCase) {
        self.descriptor.requests = descriptor_for_case(replacement.id()).requests;
    }

    #[cfg(test)]
    pub(super) fn replace_readback_for_test(&mut self, replacement: &MatrixCase) {
        self.descriptor.readback = descriptor_for_case(replacement.id()).readback;
    }

    #[cfg(test)]
    pub(super) fn replace_first_step_request_for_test(&mut self, replacement: &MatrixCase) {
        self.steps[0].request = descriptor_for_case(replacement.id()).requests[0].clone();
        self.steps[0].operation = self.steps[0].request.operation();
    }
}

pub(super) fn matrix_case_matches_authored_row(case: &MatrixCase, row: &str) -> bool {
    let fields = row.split('\t').collect::<Vec<_>>();
    fields.len() == 8
        && fields[0] == case.id().as_str()
        && fields[1] == owner_token(case.family())
        && fields[2] == family_token(case.family())
        && fields[3] == case.graph_or_transition()
        && fields[4] == case.request()
        && fields[5] == case.precondition()
        && fields[6] == result_token(case.expected_result())
        && fields[7] == case.required_readback()
}

const fn owner_token(family: CaseFamily) -> &'static str {
    match family {
        CaseFamily::Topology => "T03",
        CaseFamily::InvalidTopology => "T04",
        CaseFamily::Replanning => "T05",
        CaseFamily::Reconciliation => "T06",
        CaseFamily::Resumption => "T07",
        CaseFamily::Coverage => "T08",
    }
}

const fn family_token(family: CaseFamily) -> &'static str {
    match family {
        CaseFamily::Topology => "topology",
        CaseFamily::InvalidTopology => "invalid topology",
        CaseFamily::Replanning => "replanning",
        CaseFamily::Reconciliation => "reconciliation",
        CaseFamily::Resumption => "resumption",
        CaseFamily::Coverage => "coverage",
    }
}

const fn result_token(result: ExpectedResult) -> &'static str {
    match result {
        ExpectedResult::Success => "success",
        ExpectedResult::CoordinationRejected => "coordination_rejected",
        ExpectedResult::StaleGeneration => "stale_generation",
        ExpectedResult::AuthorizationDenied => "authorization_denied",
        ExpectedResult::RetryableBackendFailure => "retryable backend failure",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProgramValidationError {
    StepBound(usize),
    StepOrder,
    MissingCapability(PublicCapability),
    UnexpectedCapability(PublicCapability),
    DuplicateCapability,
    MissingOperation(PublicOperation),
    RequestOperationMismatch,
    MissingCapture(CaptureSlot),
    DuplicateCapture,
    CaptureSource(CaptureSlot),
    MissingResultEnvelope,
    ReadbackOwnerCount(usize),
    ReadbackOperation,
    CleanupOwnerCount(usize),
    CleanupContract,
    DescriptorMismatch,
}

#[derive(Debug)]
pub(super) struct DependencyReplanningPrograms {
    programs: Vec<ValidatedPublicProgram>,
}

impl DependencyReplanningPrograms {
    pub(super) fn lower(matrix: &DependencyReplanningMatrix) -> Result<Self, ProgramCatalogError> {
        let mut programs = Vec::with_capacity(matrix.cases().len());
        let mut cases = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut fixtures = BTreeSet::new();
        for (index, case) in matrix.cases().iter().enumerate() {
            let program = AuthoredPublicProgram::lower(case, index + 1)
                .map_err(|error| ProgramCatalogError::InvalidProgram {
                    case: case.id(),
                    error,
                })?
                .validate()
                .map_err(|error| ProgramCatalogError::InvalidProgram {
                    case: case.id(),
                    error,
                })?;
            if !cases.insert(program.case_id) {
                return Err(ProgramCatalogError::DuplicateCase(program.case_id));
            }
            if !ids.insert(program.id.clone()) {
                return Err(ProgramCatalogError::DuplicateProgramId(program.case_id));
            }
            if !fixtures.insert(program.fixture_identity.clone()) {
                return Err(ProgramCatalogError::ReusedFixture(program.case_id));
            }
            programs.push(program);
        }
        if programs.len() != 49 {
            return Err(ProgramCatalogError::ProgramCount(programs.len()));
        }
        Ok(Self { programs })
    }

    pub(super) fn programs(&self) -> &[ValidatedPublicProgram] {
        &self.programs
    }

    pub(super) fn program(&self, case_id: &str) -> Option<&ValidatedPublicProgram> {
        self.programs
            .iter()
            .find(|program| program.case_id.as_str() == case_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProgramCatalogError {
    InvalidProgram {
        case: CaseId,
        error: ProgramValidationError,
    },
    DuplicateCase(CaseId),
    DuplicateProgramId(CaseId),
    ReusedFixture(CaseId),
    ProgramCount(usize),
}

#[cfg(test)]
pub(super) fn authored_program_for_test(
    case: &MatrixCase,
    fixture_ordinal: usize,
) -> AuthoredPublicProgram {
    AuthoredPublicProgram::lower(case, fixture_ordinal).expect("canonical authored matrix row")
}

#[cfg(test)]
pub(super) fn try_authored_program_for_test(
    case: &MatrixCase,
    fixture_ordinal: usize,
) -> Result<AuthoredPublicProgram, ProgramValidationError> {
    AuthoredPublicProgram::lower(case, fixture_ordinal)
}

fn operation_required_captures(operation: PublicOperation) -> BTreeSet<CaptureSlot> {
    let common = [
        CaptureSlot::Workspace,
        CaptureSlot::PrimaryClient,
        CaptureSlot::PrimaryTarget,
    ];
    let specific: &[CaptureSlot] = match operation {
        PublicOperation::CoordinatorEdit => &[
            CaptureSlot::TaskOnePath,
            CaptureSlot::TaskTwoPath,
            CaptureSlot::RequestedGeneration,
        ],
        PublicOperation::CoordinatorPublishPlanning => &[
            CaptureSlot::AcceptedSnapshot,
            CaptureSlot::CandidateSnapshot,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::CoordinatorNext => &[CaptureSlot::AllocationCursor],
        PublicOperation::CoordinatorPrompt => &[
            CaptureSlot::Assignment,
            CaptureSlot::RequestedGeneration,
            CaptureSlot::ContextKey,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::CoordinatorVerify | PublicOperation::CoordinatorSubmit => &[
            CaptureSlot::Assignment,
            CaptureSlot::RequestedGeneration,
            CaptureSlot::ContextKey,
            CaptureSlot::ContextDigest,
        ],
        PublicOperation::AdminCorrect => &[
            CaptureSlot::Assignment,
            CaptureSlot::ObservedGeneration,
            CaptureSlot::ContextKey,
        ],
        PublicOperation::CoordinatorStatus => &[
            CaptureSlot::AllocationCursor,
            CaptureSlot::LifecycleRevision,
        ],
    };
    common.iter().chain(specific).copied().collect()
}

fn result_operation_indexes(case_id: CaseId, operations: &[PublicOperation]) -> Vec<usize> {
    match CaseSemantic::from_case_id(case_id) {
        CaseSemantic::Rpl02 => (0..operations.len()).collect(),
        CaseSemantic::Top01
        | CaseSemantic::Top02
        | CaseSemantic::Top03
        | CaseSemantic::Top04
        | CaseSemantic::Top05
        | CaseSemantic::Top06
        | CaseSemantic::Top07
        | CaseSemantic::Top08
        | CaseSemantic::Top09
        | CaseSemantic::Top10
        | CaseSemantic::Neg01
        | CaseSemantic::Neg02
        | CaseSemantic::Neg03
        | CaseSemantic::Neg04
        | CaseSemantic::Neg05
        | CaseSemantic::Neg06
        | CaseSemantic::Neg07
        | CaseSemantic::Neg08
        | CaseSemantic::Neg09
        | CaseSemantic::Neg10
        | CaseSemantic::Neg11
        | CaseSemantic::Neg12
        | CaseSemantic::Neg13
        | CaseSemantic::Neg14
        | CaseSemantic::Rpl01
        | CaseSemantic::Rpl03
        | CaseSemantic::Rpl04
        | CaseSemantic::Rpl05
        | CaseSemantic::Rpl06
        | CaseSemantic::Rpl07
        | CaseSemantic::Rec01
        | CaseSemantic::Rec02
        | CaseSemantic::Rec03
        | CaseSemantic::Rec04
        | CaseSemantic::Rec05
        | CaseSemantic::Rec06
        | CaseSemantic::Rec07
        | CaseSemantic::Rec08
        | CaseSemantic::Rec09
        | CaseSemantic::Res01
        | CaseSemantic::Res02
        | CaseSemantic::Res03
        | CaseSemantic::Res04
        | CaseSemantic::Res05
        | CaseSemantic::Cov01
        | CaseSemantic::Cov02
        | CaseSemantic::Cov03
        | CaseSemantic::Cov04 => vec![operations.len() - 1],
    }
}

fn mutation(
    kind: DependencyMutationKind,
    target: TaskReference,
    prerequisite: TaskReference,
) -> DependencyMutation {
    DependencyMutation {
        kind,
        target,
        prerequisite,
    }
}

fn edit(
    semantic: CaseSemantic,
    shape: DependencyRequestShape,
    generation: GenerationReference,
    edits: Vec<DependencyMutation>,
    document: Option<DocumentMutation>,
) -> PublicRequestShape {
    PublicRequestShape::DependencyEdit(DependencyEditRequest {
        semantic,
        shape,
        generation,
        edits,
        document,
    })
}

fn publish(semantic: CaseSemantic) -> PublicRequestShape {
    PublicRequestShape::PlanningPublication {
        semantic,
        accepted: SnapshotReference::Accepted,
        candidate: SnapshotReference::Candidate,
    }
}

fn next(semantic: CaseSemantic) -> PublicRequestShape {
    PublicRequestShape::NextAction {
        semantic,
        generation: GenerationReference::Next,
    }
}

fn prompt(semantic: CaseSemantic, assignment: AssignmentReference) -> PublicRequestShape {
    PublicRequestShape::RolePrompt {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
    }
}

fn verify(semantic: CaseSemantic, assignment: AssignmentReference) -> PublicRequestShape {
    PublicRequestShape::RoleVerification {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
    }
}

fn submit(
    semantic: CaseSemantic,
    assignment: AssignmentReference,
    outcome: SubmitOutcome,
) -> PublicRequestShape {
    PublicRequestShape::RoleSubmission {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
        outcome,
    }
}

fn correct(
    semantic: CaseSemantic,
    assignment: AssignmentReference,
    directive: CorrectionDirective,
) -> PublicRequestShape {
    PublicRequestShape::AssignmentCorrection {
        semantic,
        assignment,
        generation: GenerationReference::Observed,
        directive,
    }
}

fn status(semantic: CaseSemantic) -> PublicRequestShape {
    PublicRequestShape::FullStatusReadback { semantic }
}

fn dependency_requests(semantic: CaseSemantic) -> Vec<PublicRequestShape> {
    use DependencyMutationKind::{Add, Remove};
    use DependencyRequestShape as Shape;
    use TaskReference::{Cycle, ForeignOne, Four, One, Three, Two, Unknown};
    let requested = GenerationReference::Requested;
    match semantic {
        CaseSemantic::Top02 => vec![edit(
            semantic,
            Shape::AddSingle,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Top03 => vec![edit(
            semantic,
            Shape::AddChain,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Three, Two)],
            None,
        )],
        CaseSemantic::Top04 => vec![edit(
            semantic,
            Shape::AddFanInReverse,
            requested,
            vec![mutation(Add, Three, Two), mutation(Add, Three, One)],
            None,
        )],
        CaseSemantic::Top05 => vec![edit(
            semantic,
            Shape::AddFanOut,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Three, One)],
            None,
        )],
        CaseSemantic::Top06 => vec![edit(
            semantic,
            Shape::AddIndependentBranches,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Four, Three)],
            None,
        )],
        CaseSemantic::Top07 => vec![edit(
            semantic,
            Shape::RemoveSingle,
            requested,
            vec![mutation(Remove, Two, One)],
            None,
        )],
        CaseSemantic::Top08 => vec![
            edit(
                semantic,
                Shape::AddSingle,
                requested,
                vec![mutation(Add, Two, One)],
                None,
            ),
            edit(
                semantic,
                Shape::RemoveSingle,
                requested,
                vec![mutation(Remove, Two, One)],
                None,
            ),
        ],
        CaseSemantic::Top09 => vec![edit(
            semantic,
            Shape::AddThreeReverseOrder,
            requested,
            vec![
                mutation(Add, Four, Three),
                mutation(Add, Four, One),
                mutation(Add, Four, Two),
            ],
            None,
        )],
        CaseSemantic::Neg01 => vec![edit(
            semantic,
            Shape::DuplicateAdd,
            requested,
            vec![mutation(Add, Two, One), mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg02 => vec![edit(
            semantic,
            Shape::RepeatedAdd,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg03 => vec![edit(
            semantic,
            Shape::AbsentRemove,
            requested,
            vec![mutation(Remove, Two, One)],
            None,
        )],
        CaseSemantic::Neg04 => vec![edit(
            semantic,
            Shape::SelfEdge,
            requested,
            vec![mutation(Add, One, One)],
            None,
        )],
        CaseSemantic::Neg05 => vec![edit(
            semantic,
            Shape::TwoNodeCycle,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg06 => vec![edit(
            semantic,
            Shape::LongCycle,
            requested,
            vec![mutation(Add, Three, One)],
            None,
        )],
        CaseSemantic::Neg07 => vec![edit(
            semantic,
            Shape::UnknownTask,
            requested,
            vec![mutation(Add, Two, Unknown)],
            None,
        )],
        CaseSemantic::Neg08 => vec![edit(
            semantic,
            Shape::NonTask,
            requested,
            vec![mutation(Add, Two, Cycle)],
            None,
        )],
        CaseSemantic::Neg09 => vec![edit(
            semantic,
            Shape::CrossProject,
            requested,
            vec![mutation(Add, Two, ForeignOne)],
            None,
        )],
        CaseSemantic::Neg10 => vec![edit(
            semantic,
            Shape::StaleGeneration,
            GenerationReference::Requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg11 => vec![edit(
            semantic,
            Shape::IneligibleTarget,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg12 | CaseSemantic::Rpl02 => vec![edit(
            semantic,
            Shape::CandidateFrozen,
            requested,
            vec![mutation(Add, Two, One)],
            None,
        )],
        CaseSemantic::Neg13 => vec![edit(
            semantic,
            Shape::ValidDocumentWithInvalidDependency,
            requested,
            vec![mutation(Add, One, One)],
            Some(DocumentMutation::InsertValidSection),
        )],
        CaseSemantic::Neg14 => vec![edit(
            semantic,
            Shape::InvalidDocumentWithValidDependency,
            requested,
            vec![mutation(Add, Two, One)],
            Some(DocumentMutation::ReplaceUnknownSection),
        )],
        _ => panic!("non-dependency semantic passed to dependency_requests: {semantic:?}"),
    }
}

fn requests_for_semantic(semantic: CaseSemantic) -> Vec<PublicRequestShape> {
    let active = AssignmentReference::Active;
    let review = AssignmentReference::PlanningReview;
    let returned = AssignmentReference::ReturnedAuthor;
    match semantic {
        CaseSemantic::Top01 => vec![next(semantic)],
        CaseSemantic::Top02 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top03 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top04 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top05 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top06 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top07 => [dependency_requests(semantic), vec![next(semantic)]].concat(),
        CaseSemantic::Top08 => [dependency_requests(semantic), vec![next(semantic)]].concat(),
        CaseSemantic::Top09 => [
            dependency_requests(semantic),
            vec![
                next(semantic),
                prompt(semantic, active),
                submit(semantic, active, SubmitOutcome::Completed),
            ],
        ]
        .concat(),
        CaseSemantic::Top10 => vec![next(semantic)],
        CaseSemantic::Neg01 => dependency_requests(semantic),
        CaseSemantic::Neg02 => dependency_requests(semantic),
        CaseSemantic::Neg03 => dependency_requests(semantic),
        CaseSemantic::Neg04 => dependency_requests(semantic),
        CaseSemantic::Neg05 => dependency_requests(semantic),
        CaseSemantic::Neg06 => dependency_requests(semantic),
        CaseSemantic::Neg07 => dependency_requests(semantic),
        CaseSemantic::Neg08 => dependency_requests(semantic),
        CaseSemantic::Neg09 => dependency_requests(semantic),
        CaseSemantic::Neg10 => dependency_requests(semantic),
        CaseSemantic::Neg11 => dependency_requests(semantic),
        CaseSemantic::Neg12 => dependency_requests(semantic),
        CaseSemantic::Neg13 => dependency_requests(semantic),
        CaseSemantic::Neg14 => dependency_requests(semantic),
        CaseSemantic::Rpl01 => vec![publish(semantic), next(semantic)],
        CaseSemantic::Rpl02 => vec![
            next(semantic),
            prompt(semantic, active),
            verify(semantic, active),
            submit(semantic, active, SubmitOutcome::Completed),
            correct(semantic, active, CorrectionDirective::AttemptFrozen),
            dependency_requests(semantic).remove(0),
        ],
        CaseSemantic::Rpl03 => vec![publish(semantic), publish(semantic)],
        CaseSemantic::Rpl04 => vec![
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Rejected),
        ],
        CaseSemantic::Rpl05 => vec![
            correct(
                semantic,
                returned,
                CorrectionDirective::ReturnAndReseedAuthor,
            ),
            next(semantic),
            prompt(semantic, returned),
        ],
        CaseSemantic::Rpl06 => vec![publish(semantic), next(semantic), prompt(semantic, review)],
        CaseSemantic::Rpl07 => vec![
            correct(semantic, review, CorrectionDirective::ReturnAndReseedReview),
            next(semantic),
            prompt(semantic, review),
        ],
        CaseSemantic::Rec01 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec02 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec03 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec04 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec05 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec06 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec07 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Rec08 => vec![submit(
            semantic,
            AssignmentReference::Invalidated,
            SubmitOutcome::Completed,
        )],
        CaseSemantic::Rec09 => vec![
            publish(semantic),
            next(semantic),
            prompt(semantic, review),
            submit(semantic, review, SubmitOutcome::Completed),
        ],
        CaseSemantic::Res01 => vec![status(semantic)],
        CaseSemantic::Res02 => vec![status(semantic)],
        CaseSemantic::Res03 => vec![publish(semantic)],
        CaseSemantic::Res04 => vec![publish(semantic)],
        CaseSemantic::Res05 => vec![
            correct(
                semantic,
                returned,
                CorrectionDirective::ReturnAndReseedAuthor,
            ),
            next(semantic),
            prompt(semantic, returned),
            submit(semantic, returned, SubmitOutcome::Completed),
            publish(semantic),
        ],
        CaseSemantic::Cov01 => vec![status(semantic)],
        CaseSemantic::Cov02 => vec![status(semantic)],
        CaseSemantic::Cov03 => vec![next(semantic)],
        CaseSemantic::Cov04 => vec![status(semantic)],
    }
}

fn lifecycle_for_semantic(
    semantic: CaseSemantic,
) -> (LifecycleDescriptor, LifecycleDescriptor, TransitionEffect) {
    use AssignmentReference::{Active, Invalidated, PlanningReview, ReturnedAuthor};
    use BasisState::{
        AcceptedOnly, CandidateReturned, CandidateUnderReview, CorrectedCandidate, Promoted,
    };
    use DescriptorActionState::{
        Accepted, Invalidated as ActionInvalidated, Pending, Reserved, Returned,
    };
    use DescriptorStage::{Complete, Implementation, Interrupted, Planning, ReplanningReview};
    use GenerationReference::{Next, Observed, Requested};
    use TaskReference::{One, Three};
    let lifecycle = |stage: DescriptorStage,
                     basis: BasisState,
                     action: DescriptorActionState,
                     assignment: AssignmentReference,
                     generation: GenerationReference,
                     reserved: &[TaskReference],
                     evidence: &[TaskReference],
                     cursor_delta: i8,
                     revision_delta: i8| {
        let context = match basis {
            BasisState::AcceptedOnly => ContextReference::Accepted,
            BasisState::CandidateUnderReview | BasisState::CorrectedCandidate => {
                ContextReference::Candidate
            }
            BasisState::CandidateReturned => ContextReference::Returned,
            BasisState::Promoted => ContextReference::Promoted,
        };
        let mut task_states = [
            TaskReference::One,
            TaskReference::Two,
            TaskReference::Three,
            TaskReference::Four,
        ]
        .into_iter()
        .map(|task| (task, TaskLifecycleState::Pending))
        .collect::<BTreeMap<_, _>>();
        let mut review_states = [
            TaskReference::One,
            TaskReference::Two,
            TaskReference::Three,
            TaskReference::Four,
        ]
        .into_iter()
        .map(|task| (task, ReviewLifecycleState::NotStarted))
        .collect::<BTreeMap<_, _>>();
        match action {
            DescriptorActionState::Pending => {}
            DescriptorActionState::Reserved => {
                task_states.insert(TaskReference::One, TaskLifecycleState::CheckedOut);
            }
            DescriptorActionState::Returned => {
                task_states.insert(TaskReference::One, TaskLifecycleState::Returned);
            }
            DescriptorActionState::Accepted => {
                task_states.insert(TaskReference::One, TaskLifecycleState::Completed);
                review_states.insert(TaskReference::One, ReviewLifecycleState::Accepted);
            }
            DescriptorActionState::Invalidated => {
                task_states.insert(TaskReference::One, TaskLifecycleState::Invalidated);
                review_states.insert(TaskReference::One, ReviewLifecycleState::Invalidated);
            }
        }
        if stage == DescriptorStage::ReplanningReview {
            review_states.insert(
                TaskReference::One,
                if action == DescriptorActionState::Reserved {
                    ReviewLifecycleState::CheckedOut
                } else {
                    ReviewLifecycleState::Pending
                },
            );
        }
        LifecycleDescriptor {
            stage,
            basis,
            action,
            assignment,
            generation,
            context,
            task_states,
            review_states,
            reservations: reserved.iter().copied().collect(),
            evidence: evidence.iter().copied().collect(),
            cursor_delta,
            revision_delta,
        }
    };
    let pending = || {
        lifecycle(
            Implementation,
            AcceptedOnly,
            Pending,
            Active,
            Requested,
            &[],
            &[],
            0,
            0,
        )
    };
    let graph = |effect| {
        let pre = pending();
        let mut post = pre.clone();
        post.revision_delta = 1;
        (pre, post, effect)
    };
    let no_effect = || {
        let pre = pending();
        (pre.clone(), pre, TransitionEffect::NoEffect)
    };
    match semantic {
        CaseSemantic::Top01 => no_effect(),
        CaseSemantic::Top02 => graph(TransitionEffect::ReadinessAdvance),
        CaseSemantic::Top03 => graph(TransitionEffect::ReadinessAdvance),
        CaseSemantic::Top04 => graph(TransitionEffect::GraphEdit),
        CaseSemantic::Top05 => graph(TransitionEffect::ReadinessAdvance),
        CaseSemantic::Top06 => graph(TransitionEffect::ReadinessAdvance),
        CaseSemantic::Top07 => graph(TransitionEffect::ReadinessAdvance),
        CaseSemantic::Top08 => no_effect(),
        CaseSemantic::Top09 => graph(TransitionEffect::GraphEdit),
        CaseSemantic::Top10 => no_effect(),
        CaseSemantic::Neg01 => graph(TransitionEffect::GraphEdit),
        CaseSemantic::Neg02 => no_effect(),
        CaseSemantic::Neg03 => no_effect(),
        CaseSemantic::Neg04 => no_effect(),
        CaseSemantic::Neg05 => no_effect(),
        CaseSemantic::Neg06 => no_effect(),
        CaseSemantic::Neg07 => no_effect(),
        CaseSemantic::Neg08 => no_effect(),
        CaseSemantic::Neg09 => no_effect(),
        CaseSemantic::Neg10 => {
            let mut pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Pending,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            pre.context = ContextReference::Stale;
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Neg11 => {
            let mut pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[],
                0,
                0,
            );
            pre.task_states
                .insert(TaskReference::Two, TaskLifecycleState::Accepted);
            pre.review_states
                .insert(TaskReference::Two, ReviewLifecycleState::Accepted);
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Neg12 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Neg13 => no_effect(),
        CaseSemantic::Neg14 => no_effect(),
        CaseSemantic::Rpl01 => {
            let pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Pending,
                PlanningReview,
                Next,
                &[One],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::CandidatePublished)
        }
        CaseSemantic::Rpl02 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Rpl03 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Pending,
                PlanningReview,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Rpl04 => {
            let pre = lifecycle(
                ReplanningReview,
                CandidateUnderReview,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Interrupted,
                CandidateReturned,
                Returned,
                ReturnedAuthor,
                Observed,
                &[],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::CandidateRejected)
        }
        CaseSemantic::Rpl05 => {
            let pre = lifecycle(
                Interrupted,
                CandidateReturned,
                Returned,
                ReturnedAuthor,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Interrupted,
                CandidateReturned,
                Reserved,
                ReturnedAuthor,
                Next,
                &[],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::AssignmentReseeded)
        }
        CaseSemantic::Rpl06 => {
            let pre = lifecycle(
                Interrupted,
                CandidateReturned,
                Accepted,
                ReturnedAuthor,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Next,
                &[],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::CandidateCorrected)
        }
        CaseSemantic::Rpl07 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Returned,
                PlanningReview,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Next,
                &[],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::AssignmentReseeded)
        }
        CaseSemantic::Rec01 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One, Three],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Reserved,
                Active,
                Observed,
                &[One],
                &[One, Three],
                0,
                1,
            );
            (pre, post, TransitionEffect::Preservation)
        }
        CaseSemantic::Rec02 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Invalidated,
                Next,
                &[],
                &[],
                0,
                1,
            );
            (pre, post, TransitionEffect::Invalidation)
        }
        CaseSemantic::Rec03 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Invalidated,
                Next,
                &[],
                &[],
                0,
                1,
            );
            (pre, post, TransitionEffect::Invalidation)
        }
        CaseSemantic::Rec04 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One, Three],
                0,
                0,
            );
            let post = lifecycle(
                Planning,
                Promoted,
                Pending,
                Invalidated,
                Next,
                &[],
                &[],
                0,
                1,
            );
            (pre, post, TransitionEffect::Invalidation)
        }
        CaseSemantic::Rec05 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Active,
                Next,
                &[],
                &[One],
                0,
                1,
            );
            (pre, post, TransitionEffect::CandidateAccepted)
        }
        CaseSemantic::Rec06 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                ActionInvalidated,
                Invalidated,
                Next,
                &[],
                &[],
                0,
                1,
            );
            (pre, post, TransitionEffect::Invalidation)
        }
        CaseSemantic::Rec07 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Invalidated,
                Next,
                &[],
                &[],
                0,
                1,
            );
            (pre, post, TransitionEffect::ReservationRelease)
        }
        CaseSemantic::Rec08 => {
            let pre = lifecycle(
                Implementation,
                Promoted,
                ActionInvalidated,
                Invalidated,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::NoEffect)
        }
        CaseSemantic::Rec09 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Reserved,
                PlanningReview,
                Observed,
                &[],
                &[One, Three],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Active,
                Next,
                &[],
                &[Three],
                0,
                1,
            );
            (pre, post, TransitionEffect::EvidenceInvalidation)
        }
        CaseSemantic::Res01 => {
            let pre = lifecycle(
                Interrupted,
                CandidateReturned,
                Returned,
                ReturnedAuthor,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::ProjectionRebuilt)
        }
        CaseSemantic::Res02 => {
            let pre = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Active,
                Next,
                &[Three],
                &[Three],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::ProjectionRebuilt)
        }
        CaseSemantic::Res03 => {
            let pre = lifecycle(
                Implementation,
                AcceptedOnly,
                Reserved,
                Active,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::TransactionRolledBack)
        }
        CaseSemantic::Res04 => {
            let pre = lifecycle(
                ReplanningReview,
                CorrectedCandidate,
                Accepted,
                PlanningReview,
                Observed,
                &[One],
                &[One],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::TransactionRolledBack)
        }
        CaseSemantic::Res05 => {
            let pre = lifecycle(
                Interrupted,
                CandidateReturned,
                Returned,
                ReturnedAuthor,
                Observed,
                &[],
                &[One],
                0,
                0,
            );
            let post = lifecycle(
                Implementation,
                Promoted,
                Pending,
                Active,
                Next,
                &[],
                &[One],
                0,
                2,
            );
            (pre, post, TransitionEffect::ProcessResumed)
        }
        CaseSemantic::Cov01 => {
            let pre = lifecycle(
                Complete,
                Promoted,
                Accepted,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::CoverageValidated)
        }
        CaseSemantic::Cov02 => {
            let pre = lifecycle(
                Complete,
                Promoted,
                Accepted,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::ReportRendered)
        }
        CaseSemantic::Cov03 => {
            let pre = lifecycle(
                Complete,
                Promoted,
                Accepted,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::TierExecuted)
        }
        CaseSemantic::Cov04 => {
            let pre = lifecycle(
                Complete,
                Promoted,
                Accepted,
                Active,
                Observed,
                &[],
                &[],
                0,
                0,
            );
            (pre.clone(), pre, TransitionEffect::HandoffFrozen)
        }
    }
}

fn expected_results(semantic: CaseSemantic, request_count: usize) -> Vec<ExpectedResult> {
    let result = match semantic {
        CaseSemantic::Neg04
        | CaseSemantic::Neg05
        | CaseSemantic::Neg06
        | CaseSemantic::Neg07
        | CaseSemantic::Neg08
        | CaseSemantic::Neg09
        | CaseSemantic::Neg11
        | CaseSemantic::Neg12
        | CaseSemantic::Neg13
        | CaseSemantic::Neg14
        | CaseSemantic::Rpl02
        | CaseSemantic::Rpl03 => ExpectedResult::CoordinationRejected,
        CaseSemantic::Neg10 => ExpectedResult::StaleGeneration,
        CaseSemantic::Rec08 => ExpectedResult::AuthorizationDenied,
        CaseSemantic::Res03 | CaseSemantic::Res04 => ExpectedResult::RetryableBackendFailure,
        CaseSemantic::Top01
        | CaseSemantic::Top02
        | CaseSemantic::Top03
        | CaseSemantic::Top04
        | CaseSemantic::Top05
        | CaseSemantic::Top06
        | CaseSemantic::Top07
        | CaseSemantic::Top08
        | CaseSemantic::Top09
        | CaseSemantic::Top10
        | CaseSemantic::Neg01
        | CaseSemantic::Neg02
        | CaseSemantic::Neg03
        | CaseSemantic::Rpl01
        | CaseSemantic::Rpl04
        | CaseSemantic::Rpl05
        | CaseSemantic::Rpl06
        | CaseSemantic::Rpl07
        | CaseSemantic::Rec01
        | CaseSemantic::Rec02
        | CaseSemantic::Rec03
        | CaseSemantic::Rec04
        | CaseSemantic::Rec05
        | CaseSemantic::Rec06
        | CaseSemantic::Rec07
        | CaseSemantic::Rec09
        | CaseSemantic::Res01
        | CaseSemantic::Res02
        | CaseSemantic::Res05
        | CaseSemantic::Cov01
        | CaseSemantic::Cov02
        | CaseSemantic::Cov03
        | CaseSemantic::Cov04 => ExpectedResult::Success,
    };
    if semantic == CaseSemantic::Rpl02 {
        vec![result; request_count]
    } else {
        vec![result]
    }
}

type TransitionSets = (
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
    BTreeSet<TaskReference>,
);

fn transition_sets(semantic: CaseSemantic) -> TransitionSets {
    use TaskReference::{Four, One, Three, Two};
    let set = |tasks: &[TaskReference]| tasks.iter().copied().collect::<BTreeSet<_>>();
    let empty = || BTreeSet::new();
    match semantic {
        CaseSemantic::Rpl04 => (
            empty(),
            empty(),
            set(&[One]),
            empty(),
            empty(),
            empty(),
            set(&[One]),
        ),
        CaseSemantic::Rpl05 | CaseSemantic::Rpl07 => (
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            set(&[One]),
        ),
        CaseSemantic::Rec01 => (
            set(&[Three]),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
        CaseSemantic::Rec02 => (
            empty(),
            set(&[One]),
            empty(),
            empty(),
            empty(),
            empty(),
            set(&[One]),
        ),
        CaseSemantic::Rec03 => (
            empty(),
            set(&[One, Two, Three]),
            empty(),
            empty(),
            empty(),
            empty(),
            set(&[One, Two, Three]),
        ),
        CaseSemantic::Rec04 => (
            set(&[Four]),
            set(&[One, Two, Three]),
            empty(),
            empty(),
            empty(),
            empty(),
            set(&[One, Two, Three]),
        ),
        CaseSemantic::Rec05 => (
            set(&[One, Two, Three]),
            empty(),
            empty(),
            empty(),
            set(&[Four]),
            empty(),
            set(&[Four]),
        ),
        CaseSemantic::Rec06 => (
            set(&[Two, Three, Four]),
            set(&[One]),
            empty(),
            empty(),
            empty(),
            set(&[One]),
            empty(),
        ),
        CaseSemantic::Rec07 => (
            set(&[Three]),
            set(&[One]),
            set(&[One]),
            empty(),
            empty(),
            empty(),
            set(&[One]),
        ),
        CaseSemantic::Rec08 => (
            set(&[One, Two, Three, Four]),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
        CaseSemantic::Rec09 => (
            set(&[One, Two, Three, Four]),
            empty(),
            empty(),
            set(&[One]),
            empty(),
            empty(),
            empty(),
        ),
        CaseSemantic::Res01 | CaseSemantic::Res02 | CaseSemantic::Res03 | CaseSemantic::Res04 => (
            set(&[One, Two, Three, Four]),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
        CaseSemantic::Res05 => (
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            set(&[One]),
        ),
        CaseSemantic::Top01
        | CaseSemantic::Top02
        | CaseSemantic::Top03
        | CaseSemantic::Top04
        | CaseSemantic::Top05
        | CaseSemantic::Top06
        | CaseSemantic::Top07
        | CaseSemantic::Top08
        | CaseSemantic::Top09
        | CaseSemantic::Top10
        | CaseSemantic::Neg01
        | CaseSemantic::Neg02
        | CaseSemantic::Neg03
        | CaseSemantic::Neg04
        | CaseSemantic::Neg05
        | CaseSemantic::Neg06
        | CaseSemantic::Neg07
        | CaseSemantic::Neg08
        | CaseSemantic::Neg09
        | CaseSemantic::Neg10
        | CaseSemantic::Neg11
        | CaseSemantic::Neg12
        | CaseSemantic::Neg13
        | CaseSemantic::Neg14
        | CaseSemantic::Rpl01
        | CaseSemantic::Rpl02
        | CaseSemantic::Rpl03
        | CaseSemantic::Rpl06
        | CaseSemantic::Cov01
        | CaseSemantic::Cov02
        | CaseSemantic::Cov03
        | CaseSemantic::Cov04 => (
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
            empty(),
        ),
    }
}

fn descriptor_for_case(case_id: CaseId) -> CaseDescriptor {
    let semantic = CaseSemantic::from_case_id(case_id);
    let requests = requests_for_semantic(semantic);
    let (pre, post, effect) = lifecycle_for_semantic(semantic);
    let (preserved, invalidated, released, evidence_invalidated, added, removed, reseeded) =
        transition_sets(semantic);
    CaseDescriptor {
        semantic,
        authored_row: AUTHORED_MATRIX_ROWS[semantic.authored_row_index()],
        precondition: CasePrecondition {
            semantic,
            lifecycle: pre,
        },
        expected_results: expected_results(semantic, requests.len()),
        transition: ExpectedTransition {
            semantic,
            effect,
            post,
            preserved,
            invalidated,
            released,
            evidence_invalidated,
            added,
            removed,
            reseeded,
        },
        readback: ReadbackDescription {
            semantic,
            client: CaptureSlot::PrimaryClient,
            workspace: CaptureSlot::Workspace,
            target: CaptureSlot::PrimaryTarget,
            axes: ReadbackAxis::ALL.into_iter().collect(),
        },
        requests,
    }
}
