use serde_json::{Value, json};

use super::{
    dependency_replanning_program::{ReviewLifecycleState, TaskLifecycleState},
    dependency_replanning_receipt::{
        NormalizedActionState, NormalizedPublicReadback, NormalizedStage, PublicResultClass,
    },
    dependency_topology_model::CaseFamily,
    dependency_topology_product_catalog::C05ProductCatalog,
    dependency_topology_runner::{
        RetainedLegacyC05Execution, TopologyExecutionError,
        execute_retained_legacy_c05_product_cases,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyInterruptionCharacterization {
    pub(super) classification: String,
    pub(super) point: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyCharacterization {
    pub(super) case_id: String,
    pub(super) family: String,
    pub(super) public_request: Vec<String>,
    pub(super) raw_result: Value,
    pub(super) pre_readback: Value,
    pub(super) post_readback: Value,
    pub(super) required_readback: String,
    pub(super) interruption: Option<LegacyInterruptionCharacterization>,
    pub(super) cleanup_closed: bool,
}

pub(super) fn execute_fresh_legacy_characterization()
-> Result<Vec<LegacyCharacterization>, TopologyExecutionError> {
    let catalog = C05ProductCatalog::load()
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    execute_retained_legacy_c05_product_cases(catalog.legacy_characterization_view())?
        .into_iter()
        .map(characterize_retained_execution)
        .collect()
}

fn characterize_retained_execution(
    execution: RetainedLegacyC05Execution,
) -> Result<LegacyCharacterization, TopologyExecutionError> {
    let pre_readback = legacy_readback(
        execution.family,
        execution.observation.pre_readback(),
        execution.pre_document,
        execution.document_unchanged,
        execution.foreign_project_unchanged,
    )?;
    let post_readback = legacy_readback(
        execution.family,
        execution.observation.post_readback(),
        execution.post_document,
        execution.document_unchanged,
        execution.foreign_project_unchanged,
    )?;
    let raw_result = legacy_raw_result(
        &execution.operation_trace,
        &execution.observation.result().target,
        execution.observation.result().class,
    );
    let interruption =
        execution.interruption.map(
            |(classification, point)| LegacyInterruptionCharacterization {
                classification,
                point,
            },
        );
    Ok(LegacyCharacterization {
        case_id: execution.observation.case_id().to_owned(),
        family: family_name(execution.family).to_owned(),
        public_request: execution.operation_trace,
        raw_result,
        pre_readback,
        post_readback,
        required_readback: execution.observation.required_readback().to_owned(),
        interruption,
        cleanup_closed: execution.cleanup_closed,
    })
}

fn legacy_raw_result(operations: &[String], target: &str, class: PublicResultClass) -> Value {
    let class = match class {
        PublicResultClass::Success => json!({"kind": "success"}),
        PublicResultClass::CoordinationRejected => json!({"kind": "coordination_rejected"}),
        PublicResultClass::StaleGeneration { expected, observed } => {
            json!({"kind": "stale_generation", "expected": expected, "observed": observed})
        }
        PublicResultClass::RetryableBackendFailure => {
            json!({"kind": "retryable_backend_failure"})
        }
        PublicResultClass::AuthorizationDenied => json!({"kind": "authorization_denied"}),
    };
    json!({"operations": operations, "target": target, "class": class})
}

fn legacy_readback(
    family: CaseFamily,
    readback: &NormalizedPublicReadback,
    document: Option<Value>,
    document_unchanged: Option<bool>,
    foreign_project_unchanged: Option<bool>,
) -> Result<Value, TopologyExecutionError> {
    match family {
        CaseFamily::Topology => Ok(legacy_topology_readback(readback)),
        CaseFamily::InvalidTopology => {
            let document = document.ok_or_else(|| {
                TopologyExecutionError::PublicReadback(
                    "retained invalid-topology observation omitted its observed document".into(),
                )
            })?;
            let assignments = readback
                .state
                .assignments
                .iter()
                .map(|(task, assignment)| {
                    json!({
                        "task": task.task_number(),
                        "generation": assignment.generation,
                        "state": action_state_name(assignment.state),
                        "dependencies": assignment.dependencies.iter().map(|path| {
                            path.rsplit_once('T')
                                .and_then(|(_, number)| number.parse::<u16>().ok())
                                .unwrap_or(u16::MAX)
                        }).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({
                "owner_client": readback.owner.client,
                "owner_target": readback.owner.target,
                "owner_workspace_matches_state": readback.owner.workspace == readback.state.workspace,
                "state": legacy_topology_readback(readback),
                "assignments": assignments,
                "accepted_basis_active": readback.state.planning.accepted_snapshot_id.is_some(),
                "candidate_active": readback.state.planning.candidate_snapshot_id.is_some(),
                "document": document,
                "document_unchanged": document_unchanged.unwrap_or(false),
                "foreign_project_unchanged": foreign_project_unchanged.unwrap_or(false),
            }))
        }
        CaseFamily::Replanning | CaseFamily::Resumption => {
            let candidate = readback.state.planning.candidate_snapshot_id.as_deref();
            let review = readback.state.planning.review_assignment.as_ref();
            let task_one_state = readback
                .state
                .task_lifecycle
                .iter()
                .find(|(task, _)| task.task_number() == 1)
                .map(|(_, state)| task_lifecycle_name(*state))
                .ok_or_else(|| {
                    TopologyExecutionError::PublicReadback(
                        "retained replanning observation omitted task one lifecycle".into(),
                    )
                })?;
            Ok(json!({
                "target": readback.state.target,
                "stage": stage_name(readback.state.stage),
                "allocation_cursor": readback.state.allocation_cursor,
                "lifecycle_revision": readback.state.lifecycle_revision,
                "accepted_basis_active": readback.state.planning.accepted_snapshot_id.is_some(),
                "candidate_active": candidate.is_some() && readback.state.planning.candidate_snapshot.is_some(),
                "candidate_review_state": candidate.and_then(|_| review.map(|assignment| action_state_name(assignment.state))),
                "candidate_review_matches_candidate": candidate.is_some_and(|candidate| {
                    review.is_some_and(|assignment| assignment.context_key == candidate)
                }),
                "interrupted_stage": readback.state.planning.interrupted_stage.map(stage_name),
                "task_one_state": task_one_state,
            }))
        }
    }
}

fn legacy_topology_readback(readback: &NormalizedPublicReadback) -> Value {
    json!({
        "target": readback.state.target,
        "stage": stage_name(readback.state.stage),
        "allocation_cursor": readback.state.allocation_cursor,
        "lifecycle_revision": readback.state.lifecycle_revision,
        "dependencies": readback.state.dependencies.iter().map(|edge| {
            [edge.target().task_number(), edge.prerequisite().task_number()]
        }).collect::<Vec<_>>(),
        "eligible": readback.state.eligible.iter().map(|task| task.task_number()).collect::<Vec<_>>(),
        "task_lifecycle": readback.state.task_lifecycle.iter().map(|(task, state)| {
            [task.task_number().to_string(), task_lifecycle_name(*state).to_owned()]
        }).collect::<Vec<_>>(),
        "immediate_review_lifecycle": readback.state.immediate_review_lifecycle.iter().map(|(task, state)| {
            [task.task_number().to_string(), review_lifecycle_name(*state).to_owned()]
        }).collect::<Vec<_>>(),
        "reservations": readback.state.reservations.iter().map(|task| task.task_number()).collect::<Vec<_>>(),
    })
}

fn family_name(family: CaseFamily) -> &'static str {
    match family {
        CaseFamily::Topology => "topology",
        CaseFamily::InvalidTopology => "invalid-topology",
        CaseFamily::Replanning => "replanning",
        CaseFamily::Resumption => "resumption",
    }
}

const fn stage_name(stage: NormalizedStage) -> &'static str {
    match stage {
        NormalizedStage::Planning => "planning",
        NormalizedStage::Implementation => "implementation",
        NormalizedStage::ImmediateReview => "immediate_review",
        NormalizedStage::ReplanningReview => "replanning_review",
        NormalizedStage::Interrupted => "interrupted",
        NormalizedStage::Complete => "complete",
    }
}

const fn action_state_name(state: NormalizedActionState) -> &'static str {
    match state {
        NormalizedActionState::Pending => "pending",
        NormalizedActionState::CheckedOut => "checked_out",
        NormalizedActionState::Completed => "completed",
        NormalizedActionState::Accepted => "accepted",
        NormalizedActionState::Returned => "returned",
        NormalizedActionState::Invalidated => "invalidated",
    }
}

const fn task_lifecycle_name(state: TaskLifecycleState) -> &'static str {
    match state {
        TaskLifecycleState::Pending => "pending",
        TaskLifecycleState::CheckedOut => "checked_out",
        TaskLifecycleState::Completed => "completed",
        TaskLifecycleState::Accepted => "accepted",
        TaskLifecycleState::Returned => "returned",
        TaskLifecycleState::Invalidated => "invalidated",
    }
}

const fn review_lifecycle_name(state: ReviewLifecycleState) -> &'static str {
    match state {
        ReviewLifecycleState::NotStarted => "not_started",
        ReviewLifecycleState::Pending => "pending",
        ReviewLifecycleState::CheckedOut => "checked_out",
        ReviewLifecycleState::Completed => "completed",
        ReviewLifecycleState::Accepted => "accepted",
        ReviewLifecycleState::Invalidated => "invalidated",
    }
}
