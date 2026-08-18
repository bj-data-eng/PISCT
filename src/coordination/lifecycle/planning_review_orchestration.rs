use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::*;
use crate::coordination::{
    domain::{DocumentRevisionId, FindingId, SectionId},
    planning_review::{
        NormalizedPlanningReviewReceipt, NormalizedPlanningReviewReport, PlanningReviewDisposition,
        PlanningReviewEvidenceId,
    },
    role::{OperationResult, PlanningReviewReceiptView, PlanningReviewReportInput},
};

const RETRY_FRAME: &[u8] = b"surgeist-agent:planning-review-submit:v1";
const RETURNED_COMMAND_KIND: &str = "planning_snapshot_returned_with_review";
const ACCEPTED_COMMAND_KIND: &str = "planning_snapshot_accepted_with_review";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct AuthoredPlanningReviewCommand {
    pub(in crate::coordination::lifecycle) retry_key: String,
    pub(in crate::coordination::lifecycle) request_digest: String,
    pub(in crate::coordination::lifecycle) incarnation: WorkspaceIncarnationId,
    pub(in crate::coordination::lifecycle) path: HierarchyPath,
    pub(in crate::coordination::lifecycle) generation: u64,
    pub(in crate::coordination::lifecycle) context_digest: ContextDigest,
    pub(in crate::coordination::lifecycle) outcome: SubmissionOutcome,
    pub(in crate::coordination::lifecycle) summary: Option<String>,
    pub(in crate::coordination::lifecycle) review_report: PlanningReviewReportInput,
    pub(in crate::coordination::lifecycle) result_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct PlanningReviewFindingBinding {
    pub(in crate::coordination::lifecycle) revision_path: super::super::path::RevisionPath,
    pub(in crate::coordination::lifecycle) revision_id: DocumentRevisionId,
    pub(in crate::coordination::lifecycle) section_id: SectionId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct PlanningReviewBindings {
    pub(in crate::coordination::lifecycle) assignment_id: AssignmentId,
    pub(in crate::coordination::lifecycle) assignment_path: HierarchyPath,
    pub(in crate::coordination::lifecycle) generation: u64,
    pub(in crate::coordination::lifecycle) context_digest: ContextDigest,
    pub(in crate::coordination::lifecycle) snapshot_id: PlanningSnapshotId,
    pub(in crate::coordination::lifecycle) snapshot_digest: ContentDigest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::coordination::lifecycle) sequence_candidates: Vec<SequenceReviewBinding>,
    pub(in crate::coordination::lifecycle) findings: Vec<PlanningReviewFindingBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct SequenceReviewBinding {
    pub(in crate::coordination::lifecycle) sequence_path: HierarchyPath,
    pub(in crate::coordination::lifecycle) generation: u64,
    pub(in crate::coordination::lifecycle) revision_id: DocumentRevisionId,
    pub(in crate::coordination::lifecycle) revision_path: super::super::path::RevisionPath,
    pub(in crate::coordination::lifecycle) sequence_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct StoredPlanningReviewResult {
    pub(in crate::coordination::lifecycle) path: String,
    pub(in crate::coordination::lifecycle) operation: String,
    pub(in crate::coordination::lifecycle) workspace_cursor: u64,
    pub(in crate::coordination::lifecycle) context_digest: Option<String>,
    pub(in crate::coordination::lifecycle) detail: String,
    pub(in crate::coordination::lifecycle) review_report: PlanningReviewReceiptView,
    pub(in crate::coordination::lifecycle) complete_result: CanonicalSubmissionReceipt,
}

impl StoredPlanningReviewResult {
    pub(in crate::coordination::lifecycle) fn to_public(&self) -> OperationResult {
        OperationResult {
            path: self.path.clone(),
            operation: self.operation.clone(),
            workspace_cursor: self.workspace_cursor,
            context_digest: self.context_digest.clone(),
            detail: self.detail.clone(),
            review_report: Some(self.review_report.clone()),
            publication_preparation: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct PlanningSnapshotReturnedWithReview {
    pub(in crate::coordination::lifecycle) command: AuthoredPlanningReviewCommand,
    pub(in crate::coordination::lifecycle) bindings: PlanningReviewBindings,
    pub(in crate::coordination::lifecycle) result: StoredPlanningReviewResult,
    pub(in crate::coordination::lifecycle) action: ActionRecord,
    pub(in crate::coordination::lifecycle) accepted_snapshot: Option<SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) discarded_action_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) replacement_author: Option<ActionRecord>,
    pub(in crate::coordination::lifecycle) lifecycle_resume: LifecycleAdvance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::coordination::lifecycle) parent_reauthoring:
        Option<Box<FrozenParentReauthoringAuthority>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct PlanningSnapshotAcceptedWithReview {
    pub(in crate::coordination::lifecycle) command: AuthoredPlanningReviewCommand,
    pub(in crate::coordination::lifecycle) bindings: PlanningReviewBindings,
    pub(in crate::coordination::lifecycle) result: StoredPlanningReviewResult,
    pub(in crate::coordination::lifecycle) action: ActionRecord,
    pub(in crate::coordination::lifecycle) prior_accepted_snapshot: Option<SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) invalidated_action_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) preserved_action_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) released_assignment_ids: Vec<AssignmentId>,
    pub(in crate::coordination::lifecycle) invalidated_planning_finding_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) invalidated_planning_review_evidence_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) replacement_actions: Vec<ActionRecord>,
    pub(in crate::coordination::lifecycle) lifecycle_advance: LifecycleAdvance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::coordination::lifecycle) parent_reauthoring:
        Option<Box<ParentReauthoringReconciliation>>,
}

#[must_use]
pub(in crate::coordination) fn planning_review_retry_key(
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
) -> String {
    let mut framed = Vec::new();
    append_part(&mut framed, RETRY_FRAME);
    append_part(&mut framed, workspace_id.as_str().as_bytes());
    append_part(&mut framed, path.to_string().as_bytes());
    append_part(&mut framed, &generation.to_be_bytes());
    append_part(&mut framed, context_digest.as_str().as_bytes());
    sha256::digest_hex(&framed)
}

fn append_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

pub(in crate::coordination::lifecycle) fn request_digest(
    report: &NormalizedPlanningReviewReport,
    outcome: SubmissionOutcome,
) -> Result<String, LifecycleError> {
    Ok(sha256::digest_hex(
        &report.canonical_request_bytes(outcome)?,
    ))
}

enum ReceiptLookup {
    Missing,
    Exact(Box<StoredPlanningReviewResult>),
    Conflict,
}

async fn lookup_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    retry_key: &str,
    requested_digest: &str,
    incarnation: &WorkspaceIncarnationId,
) -> Result<ReceiptLookup, LifecycleError> {
    let lookup = SubmissionReceiptLookup {
        retry_key: retry_key.to_owned(),
        request_digest: requested_digest.to_owned(),
        incarnation: incarnation.clone(),
    };
    let mut rows = connection
        .sql_query(
            "SELECT role.event_id, role.command_kind, role.payload_json
             FROM coordination_role_events AS role
             WHERE role.workspace_id = ? AND role.command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(lookup.command_digest()?),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(ReceiptLookup::Missing);
    };
    let event_id = EventId::parse(row.get::<String>(0)?)?;
    let command_kind = row.get::<String>(1)?;
    let payload_json = row.get::<String>(2)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "planning-review retry key resolves to more than one role event".into(),
        ));
    }
    drop(rows);
    let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
    let (
        stored_command,
        bindings,
        result,
        expected_outcome,
        action,
        invalidated_action_ids,
        reseeded_actions,
    ) = match (command_kind.as_str(), payload) {
        (
            RETURNED_COMMAND_KIND,
            RoleEventPayload::PlanningSnapshotReturnedWithReview { decision },
        ) => (
            decision.command,
            decision.bindings,
            decision.result,
            SubmissionOutcome::Returned,
            decision.action,
            decision.discarded_action_ids,
            decision.replacement_author.into_iter().collect::<Vec<_>>(),
        ),
        (
            ACCEPTED_COMMAND_KIND,
            RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision },
        ) => (
            decision.command,
            decision.bindings,
            decision.result,
            SubmissionOutcome::Accepted,
            decision.action,
            decision.invalidated_action_ids,
            decision.replacement_actions,
        ),
        _ => {
            return Err(LifecycleError::Corrupt(
                "planning-review retry lookup selected a mismatched event kind".into(),
            ));
        }
    };
    if stored_command.retry_key != retry_key
        || stored_command.request_digest != requested_digest
        || stored_command.incarnation != *incarnation
    {
        return Err(LifecycleError::Corrupt(
            "planning-review retry lookup returned a different retry key".into(),
        ));
    }
    let normalized_report = NormalizedPlanningReviewReport::for_submission(
        LifecycleStage::PlanningReview,
        stored_command.outcome,
        stored_command.summary.as_deref(),
        Some(stored_command.review_report.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?
    .ok_or_else(|| LifecycleError::Corrupt("stored planning-review retry has no report".into()))?;
    let receipt = NormalizedPlanningReviewReceipt::try_from(result.review_report.clone())
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let complete = result.complete_result.validate()?;
    let expected_disposition = match expected_outcome {
        SubmissionOutcome::Accepted => SubmissionDisposition::Accepted,
        SubmissionOutcome::Returned => SubmissionDisposition::ChangesRequested,
        SubmissionOutcome::Blocked | SubmissionOutcome::Completed => unreachable!(),
    };
    let expected_review_disposition = match expected_outcome {
        SubmissionOutcome::Accepted => ReviewReceiptDisposition::Clean,
        SubmissionOutcome::Returned => ReviewReceiptDisposition::ChangesRequested,
        SubmissionOutcome::Blocked | SubmissionOutcome::Completed => unreachable!(),
    };
    let review = complete.review_receipt.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("stored planning-review retry lost its review receipt".into())
    })?;
    let invalidated_ids = complete
        .invalidated
        .iter()
        .map(|row| row.action_id.as_str())
        .collect::<BTreeSet<_>>();
    let expected_invalidated_ids = invalidated_action_ids
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let expected_reseeded = reseeded_action_rows_from_actions(&reseeded_actions);
    if stored_command.outcome != expected_outcome
        || stored_command.review_report != normalized_report.to_input()
        || stored_command.request_digest
            != request_digest(&normalized_report, stored_command.outcome)?
        || stored_command.result_digest != result.complete_result.result_digest
        || stored_command.path != bindings.assignment_path
        || stored_command.generation != bindings.generation
        || stored_command.context_digest != bindings.context_digest
        || stored_command.path != bindings.assignment_path
        || receipt.snapshot_id() != &bindings.snapshot_id
        || receipt.disposition() != normalized_report.disposition()
        || receipt.finding_ids().len() != normalized_report.findings().len()
        || result.path != stored_command.path.to_string()
        || result.operation != "coordinator_submit"
        || result.context_digest.as_deref() != Some(stored_command.context_digest.as_str())
        || result.detail != normalized_report.disposition().to_string()
        || complete.operation != SubmittedOperation::Submitted
        || complete.path != stored_command.path.to_string()
        || complete.generation != stored_command.generation
        || complete.assignment_id != bindings.assignment_id.to_string()
        || complete.outcome != expected_disposition
        || complete.before.role != action.role.into()
        || complete.before.action != action.action.into()
        || complete.before.stage != action.stage.into()
        || complete.before.state != AssignmentStateInput::CheckedOut
        || complete.after.role != action.role.into()
        || complete.after.action != action.action.into()
        || complete.after.stage != action.stage.into()
        || complete.after.state != action.state.into()
        || complete.workspace_cursor != result.workspace_cursor
        || complete.prompt_request.is_some()
        || complete.invalidated != review.invalidated
        || complete.reseeded != review.reseeded
        || invalidated_ids != expected_invalidated_ids
        || complete.reseeded != expected_reseeded
        || review.kind != ReviewReceiptKind::Planning
        || review.disposition != expected_review_disposition
        || review.frozen_basis_digest != bindings.snapshot_digest.as_str()
        || review.evidence_id != result.review_report.evidence_id
        || review.finding_ids != result.review_report.finding_ids
        || review.finding_targets
            != bindings
                .findings
                .iter()
                .map(|finding| format!("{}#{}", finding.revision_path, finding.section_id.as_str()))
                .collect::<Vec<_>>()
    {
        return Err(LifecycleError::Corrupt(
            "stored planning-review retry receipt is internally inconsistent".into(),
        ));
    }
    require_exact_historical_workspace_cursor(
        result.workspace_cursor,
        historical_workspace_allocation_cursor(connection, workspace_id, &event_id)
            .await?
            .get(),
    )?;
    Ok(if stored_command.request_digest == requested_digest {
        ReceiptLookup::Exact(Box::new(result))
    } else {
        ReceiptLookup::Conflict
    })
}

fn normalized_command(
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
    outcome: SubmissionOutcome,
    report: &NormalizedPlanningReviewReport,
) -> Result<AuthoredPlanningReviewCommand, LifecycleError> {
    Ok(AuthoredPlanningReviewCommand {
        retry_key: planning_review_retry_key(workspace_id, path, generation, context_digest),
        request_digest: request_digest(report, outcome)?,
        incarnation: incarnation.clone(),
        path: path.clone(),
        generation,
        context_digest: context_digest.clone(),
        outcome,
        summary: None,
        review_report: report.to_input(),
        result_digest: String::new(),
    })
}

async fn public_result(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    context_digest: &ContextDigest,
    receipt: NormalizedPlanningReviewReceipt,
) -> Result<StoredPlanningReviewResult, LifecycleError> {
    let cursor = workspace_allocation_cursor(connection, workspace_id)
        .await?
        .get();
    Ok(StoredPlanningReviewResult {
        path: path.to_string(),
        operation: "coordinator_submit".into(),
        workspace_cursor: cursor,
        context_digest: Some(context_digest.as_str().to_owned()),
        detail: receipt.disposition().to_string(),
        review_report: receipt.to_view(),
        complete_result: CanonicalSubmissionReceipt {
            result_json: String::new(),
            result_digest: String::new(),
        },
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "the complete planning receipt binds its transition and ordered effects"
)]
pub(in crate::coordination::lifecycle) async fn planning_submission_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    bindings: &PlanningReviewBindings,
    result: &StoredPlanningReviewResult,
    invalidated_action_ids: &[String],
    reseeded_actions: &[ActionRecord],
    outcome: SubmissionDisposition,
) -> Result<SubmissionReceipt, LifecycleError> {
    let invalidated = submission_action_rows_in_transaction(
        connection,
        workspace_id,
        invalidated_action_ids,
        Some(&action.action_id),
    )
    .await?;
    let reseeded = reseeded_action_rows_from_actions(reseeded_actions);
    let disposition = match outcome {
        SubmissionDisposition::Accepted => ReviewReceiptDisposition::Clean,
        SubmissionDisposition::ChangesRequested => ReviewReceiptDisposition::ChangesRequested,
        SubmissionDisposition::Blocked
        | SubmissionDisposition::ReturnedAssignment
        | SubmissionDisposition::Completed => {
            return Err(LifecycleError::Corrupt(
                "planning decision has a non-review disposition".into(),
            ));
        }
    };
    let review_receipt = ReviewReceiptView {
        kind: ReviewReceiptKind::Planning,
        disposition,
        frozen_basis_digest: bindings.snapshot_digest.as_str().to_owned(),
        evidence_id: result.review_report.evidence_id.clone(),
        finding_ids: result.review_report.finding_ids.clone(),
        finding_targets: bindings
            .findings
            .iter()
            .map(|finding| format!("{}#{}", finding.revision_path, finding.section_id.as_str()))
            .collect(),
        invalidated: invalidated.clone(),
        reseeded: reseeded.clone(),
    };
    Ok(SubmissionReceipt {
        operation: SubmittedOperation::Submitted,
        path: action.target_path.to_string(),
        generation: action.generation,
        assignment_id: action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("planning review has no assignment".into()))?
            .to_string(),
        outcome,
        before: AssignmentStateView {
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            state: AssignmentStateInput::CheckedOut,
        },
        after: AssignmentStateView {
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            state: match outcome {
                SubmissionDisposition::Accepted => AssignmentStateInput::Accepted,
                SubmissionDisposition::ChangesRequested => AssignmentStateInput::Returned,
                SubmissionDisposition::Blocked
                | SubmissionDisposition::ReturnedAssignment
                | SubmissionDisposition::Completed => unreachable!(),
            },
        },
        workspace_cursor: result.workspace_cursor,
        review_receipt: Some(review_receipt),
        invalidated,
        reseeded,
        prompt_request: None,
    })
}

impl CoordinationStore {
    pub(in crate::coordination) async fn structured_planning_review_retry(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
        report: &NormalizedPlanningReviewReport,
    ) -> Result<Option<OperationResult>, LifecycleError> {
        let connection = self.database.connect()?;
        let runtime = workspace_runtime_by_id(&connection, workspace_id).await?;
        let command = normalized_command(
            workspace_id,
            runtime.incarnation_id(),
            path,
            generation,
            context_digest,
            outcome,
            report,
        )?;
        match Box::pin(lookup_receipt(
            &connection,
            workspace_id,
            &command.retry_key,
            &command.request_digest,
            &command.incarnation,
        ))
        .await?
        {
            ReceiptLookup::Missing => Ok(None),
            ReceiptLookup::Exact(result) => Ok(Some(result.to_public())),
            ReceiptLookup::Conflict => Err(LifecycleError::ReplayConflict),
        }
    }

    pub(in crate::coordination) async fn transition_structured_planning_review(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
        report: NormalizedPlanningReviewReport,
    ) -> Result<OperationResult, LifecycleError> {
        Box::pin(self.transition_structured_planning_review_inner(
            workspace_id,
            path,
            generation,
            context_digest,
            outcome,
            report,
            usize::MAX,
        ))
        .await
        .map(|result| result.to_public())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one atomic planning submission binds its retry identity and response limit"
    )]
    pub(in crate::coordination) async fn transition_structured_planning_review_closed(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
        report: NormalizedPlanningReviewReport,
        max_response_bytes: usize,
    ) -> Result<SubmissionReceipt, LifecycleError> {
        Box::pin(self.transition_structured_planning_review_inner(
            workspace_id,
            path,
            generation,
            context_digest,
            outcome,
            report,
            max_response_bytes,
        ))
        .await?
        .complete_result
        .validate()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one atomic planning decision binds its retry identity and response limit"
    )]
    async fn transition_structured_planning_review_inner(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
        report: NormalizedPlanningReviewReport,
        max_response_bytes: usize,
    ) -> Result<StoredPlanningReviewResult, LifecycleError> {
        let compatible = matches!(
            (outcome, report.disposition()),
            (
                SubmissionOutcome::Accepted,
                PlanningReviewDisposition::Clean
            ) | (
                SubmissionOutcome::Returned,
                PlanningReviewDisposition::ChangesRequested
            )
        );
        if !compatible {
            return Err(LifecycleError::InvalidPlanningReview(
                "submission outcome and normalized report disposition disagree".into(),
            ));
        }
        let classification = match outcome {
            SubmissionOutcome::Returned => {
                MutationClassification::LifecyclePlanningSnapshotReturned
            }
            SubmissionOutcome::Accepted => {
                MutationClassification::LifecyclePlanningSnapshotAccepted
            }
            SubmissionOutcome::Blocked | SubmissionOutcome::Completed => {
                return Err(LifecycleError::Corrupt(
                    "structured planning review received a non-decision outcome".into(),
                ));
            }
        };
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::TransitionPlanningSnapshotReview,
            classification,
        )
        .await?;
        let attempt = async {
            let runtime = workspace_runtime_by_id(&transaction, workspace_id).await?;
            let command = normalized_command(
                workspace_id,
                runtime.incarnation_id(),
                path,
                generation,
                context_digest,
                outcome,
                &report,
            )?;
            match Box::pin(lookup_receipt(
                &transaction,
                workspace_id,
                &command.retry_key,
                &command.request_digest,
                &command.incarnation,
            ))
            .await?
            {
                ReceiptLookup::Exact(result) => return Ok(*result),
                ReceiptLookup::Conflict => return Err(LifecycleError::ReplayConflict),
                ReceiptLookup::Missing => {}
            }

            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            if action.stage != LifecycleStage::PlanningReview
                || action.role != CoordinationRole::Reviewer
                || action.action != StoredActionKind::Review
            {
                return Err(LifecycleError::Corrupt(
                    "structured planning decision targets a non-planning review".into(),
                ));
            }
            let prior_state = action.state;
            let from: AssignmentStateInput = prior_state.into();
            action.state = if action.state == StoredAssignmentState::CheckedOut
                && outcome == SubmissionOutcome::Accepted
            {
                StoredAssignmentState::Accepted
            } else {
                transition_state(action.state, outcome)
                    .ok_or(LifecycleError::InvalidTransition { from, to: outcome })?
            };
            let project_path = action.project_path.clone();
            let planning_state =
                planning_projection_state(&transaction, workspace_id, &project_path).await?;
            if planning_state.candidate_origin == Some(PlanningCandidateOrigin::ParentReauthoring) {
                return Err(LifecycleError::Corrupt(
                    "obsolete P08 parent-session planning review cannot be submitted".into(),
                ));
            }
            let candidate_snapshot = planning_state.candidate.clone().ok_or_else(|| {
                LifecycleError::Corrupt("planning review has no candidate snapshot".into())
            })?;
            let interrupted_stage = planning_state.interrupted_stage.ok_or_else(|| {
                LifecycleError::Corrupt("planning candidate has no interrupted stage".into())
            })?;
            let assignment_id = action.assignment_id.clone().ok_or_else(|| {
                LifecycleError::Corrupt("planning review has no checked-out assignment".into())
            })?;
            if action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
                || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
            {
                return Err(LifecycleError::StaleContext);
            }
            if outcome == SubmissionOutcome::Accepted {
                crate::coordination::sequence_storage::require_snapshot_candidates_current(
                    &transaction,
                    workspace_id,
                    &candidate_snapshot.id,
                )
                .await?;
            }
            let parent_reauthoring = if planning_state.candidate_origin
                == Some(PlanningCandidateOrigin::ParentReauthoring)
            {
                Some(
                    frozen_parent_reauthoring_authority(&transaction, &action)
                        .await?
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "parent candidate review has no session binding".into(),
                            )
                        })?,
                )
            } else {
                None
            };
            let finding_bindings = reducer::planning_review::resolve_finding_bindings(
                &transaction,
                workspace_id,
                &candidate_snapshot,
                report.findings(),
            )
            .await?;
            let sequence_candidates = crate::coordination::sequence_storage::snapshot_candidates(
                &transaction,
                workspace_id,
                &candidate_snapshot.id,
            )
            .await?
            .into_iter()
            .filter_map(|(revision_id, candidate, status)| match status.as_str() {
                "candidate" => Some(Ok(SequenceReviewBinding {
                    sequence_path: candidate.sequence_path,
                    generation: candidate.generation,
                    revision_id,
                    revision_path: candidate.revision_path,
                    sequence_digest: candidate.sequence_digest,
                })),
                "accepted" => None,
                _ => Some(Err(LifecycleError::StaleContext)),
            })
            .collect::<Result<Vec<_>, _>>()?;
            let bindings = PlanningReviewBindings {
                assignment_id,
                assignment_path: path.clone(),
                generation,
                context_digest: context_digest.clone(),
                snapshot_id: candidate_snapshot.id.clone(),
                snapshot_digest: candidate_snapshot.digest.clone(),
                sequence_candidates,
                findings: finding_bindings,
            };

            match outcome {
                SubmissionOutcome::Returned => {
                    let assignment_id = bindings.assignment_id.clone();
                    let discarded_action_ids = if parent_reauthoring.is_some() {
                        Vec::new()
                    } else {
                        candidate_return_discarded_action_ids(
                            &transaction,
                            workspace_id,
                            &project_path,
                            planning_state.accepted.as_ref(),
                            &candidate_snapshot,
                        )
                        .await?
                    };
                    let replacement_author = match parent_reauthoring.as_ref() {
                        Some(authority) => Some(
                            parent_reauthoring_replacement_author(
                                &transaction,
                                workspace_id,
                                &project_path,
                                authority,
                            )
                            .await?,
                        ),
                        None => {
                            candidate_return_replacement_author(
                                &transaction,
                                workspace_id,
                                &project_path,
                                interrupted_stage,
                            )
                            .await?
                        }
                    };
                    let lifecycle_resume = LifecycleAdvance {
                        decision_id: super::super::domain::LifecycleDecisionId::generate()
                            .to_string(),
                        from: LifecycleStage::PlanningReview,
                        to: if parent_reauthoring.is_some() {
                            LifecycleStage::Reauthoring
                        } else {
                            interrupted_stage
                        },
                        basis_digest: parent_reauthoring.as_ref().map_or_else(
                            || {
                                candidate_review_basis_digest(
                                    planning_state.accepted.as_ref(),
                                    &candidate_snapshot,
                                    "returned",
                                )
                            },
                            |authority| {
                                parent_reauthoring_review_return_basis_digest(
                                    authority,
                                    &candidate_snapshot,
                                )
                            },
                        ),
                    };
                    let evidence_id = PlanningReviewEvidenceId::generate();
                    let finding_ids = report
                        .findings()
                        .iter()
                        .map(|_| FindingId::generate())
                        .collect::<Vec<_>>();
                    let receipt = NormalizedPlanningReviewReceipt::new(
                        evidence_id,
                        candidate_snapshot.id.clone(),
                        PlanningReviewDisposition::ChangesRequested,
                        finding_ids,
                    )
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
                    let result =
                        public_result(&transaction, workspace_id, path, context_digest, receipt)
                            .await?;
                    let mut decision = PlanningSnapshotReturnedWithReview {
                        command,
                        bindings,
                        result: result.clone(),
                        action,
                        accepted_snapshot: planning_state.accepted,
                        candidate_snapshot,
                        interrupted_stage,
                        discarded_action_ids,
                        replacement_author,
                        lifecycle_resume,
                        parent_reauthoring: parent_reauthoring.map(Box::new),
                    };
                    let replacement_actions = decision
                        .replacement_author
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>();
                    let complete = planning_submission_receipt(
                        &transaction,
                        workspace_id,
                        &decision.action,
                        &decision.bindings,
                        &decision.result,
                        &decision.discarded_action_ids,
                        &replacement_actions,
                        SubmissionDisposition::ChangesRequested,
                    )
                    .await?;
                    preflight_submission_receipt(&complete, max_response_bytes)?;
                    decision.result.complete_result = CanonicalSubmissionReceipt::new(&complete)?;
                    decision
                        .command
                        .result_digest
                        .clone_from(&decision.result.complete_result.result_digest);
                    reducer::planning_review::validate_returned_with_review(
                        &transaction,
                        workspace_id,
                        &decision,
                    )
                    .await?;
                    release_git_reservation_in_transaction(
                        &transaction,
                        &assignment_id,
                        ReservationRelease::CheckIn,
                    )
                    .await?;
                    let payload = RoleEventPayload::PlanningSnapshotReturnedWithReview {
                        decision: Box::new(decision.clone()),
                    };
                    let event_command = payload.submission_receipt_lookup().ok_or_else(|| {
                        LifecycleError::Corrupt("planning return lost retry lookup".into())
                    })?;
                    append_role_event_in_transaction(
                        &transaction,
                        workspace_id,
                        RETURNED_COMMAND_KIND,
                        path,
                        &event_command,
                        &payload,
                    )
                    .await?;
                    Ok(decision.result)
                }
                SubmissionOutcome::Accepted => {
                    let reconciliation = match planning_state.accepted.as_ref() {
                        Some(accepted) => {
                            prepare_planning_reconciliation(
                                &transaction,
                                workspace_id,
                                &project_path,
                                accepted,
                                &candidate_snapshot,
                            )
                            .await?
                        }
                        None => {
                            initial_planning_reconciliation(
                                &transaction,
                                workspace_id,
                                &project_path,
                                &candidate_snapshot,
                            )
                            .await?
                        }
                    };
                    let parent_reconciliation = match parent_reauthoring.as_ref() {
                        Some(authority) => {
                            let accepted = planning_state.accepted.as_ref().ok_or_else(|| {
                                LifecycleError::Corrupt(
                                    "parent replacement acceptance has no accepted base".into(),
                                )
                            })?;
                            let parent = derive_parent_reauthoring_reconciliation(
                                &transaction,
                                accepted,
                                &candidate_snapshot,
                                authority.clone(),
                            )
                            .await?;
                            validate_parent_reauthoring_reconciliation_matrix(
                                &transaction,
                                workspace_id,
                                &project_path,
                                &reconciliation,
                                &parent,
                            )
                            .await?;
                            Some(Box::new(parent))
                        }
                        None => None,
                    };
                    reducer::planning_review::require_no_retained_open_findings(
                        &transaction,
                        workspace_id,
                        &candidate_snapshot,
                        &reconciliation.invalidated_planning_finding_ids,
                    )
                    .await?;
                    let next_stage = if parent_reconciliation.is_some() {
                        LifecycleStage::Implementation
                    } else {
                        planning_acceptance_stage(
                            &transaction,
                            workspace_id,
                            &project_path,
                            &reconciliation.invalidated_action_ids,
                            &reconciliation.replacement_actions,
                        )
                        .await?
                    };
                    let lifecycle_advance = LifecycleAdvance {
                        decision_id: super::super::domain::LifecycleDecisionId::generate()
                            .to_string(),
                        from: LifecycleStage::PlanningReview,
                        to: next_stage,
                        basis_digest: candidate_review_basis_digest(
                            planning_state.accepted.as_ref(),
                            &candidate_snapshot,
                            "accepted",
                        ),
                    };
                    let receipt = NormalizedPlanningReviewReceipt::new(
                        PlanningReviewEvidenceId::generate(),
                        candidate_snapshot.id.clone(),
                        PlanningReviewDisposition::Clean,
                        Vec::new(),
                    )
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
                    let result =
                        public_result(&transaction, workspace_id, path, context_digest, receipt)
                            .await?;
                    let mut decision = PlanningSnapshotAcceptedWithReview {
                        command,
                        bindings,
                        result: result.clone(),
                        action,
                        prior_accepted_snapshot: planning_state.accepted,
                        candidate_snapshot,
                        interrupted_stage,
                        invalidated_action_ids: reconciliation.invalidated_action_ids,
                        preserved_action_ids: reconciliation.preserved_action_ids,
                        released_assignment_ids: reconciliation.released_assignment_ids,
                        invalidated_planning_finding_ids: reconciliation
                            .invalidated_planning_finding_ids,
                        invalidated_planning_review_evidence_ids: reconciliation
                            .invalidated_planning_review_evidence_ids,
                        replacement_actions: reconciliation.replacement_actions,
                        lifecycle_advance,
                        parent_reauthoring: parent_reconciliation,
                    };
                    let complete = planning_submission_receipt(
                        &transaction,
                        workspace_id,
                        &decision.action,
                        &decision.bindings,
                        &decision.result,
                        &decision.invalidated_action_ids,
                        &decision.replacement_actions,
                        SubmissionDisposition::Accepted,
                    )
                    .await?;
                    preflight_submission_receipt(&complete, max_response_bytes)?;
                    decision.result.complete_result = CanonicalSubmissionReceipt::new(&complete)?;
                    decision
                        .command
                        .result_digest
                        .clone_from(&decision.result.complete_result.result_digest);
                    reducer::planning_review::validate_accepted_with_review(
                        &transaction,
                        workspace_id,
                        &decision,
                    )
                    .await?;
                    if prior_state == StoredAssignmentState::CheckedOut
                        && git_reservation_is_active_in_transaction(
                            &transaction,
                            &decision.bindings.assignment_id,
                        )
                        .await?
                    {
                        release_git_reservation_in_transaction(
                            &transaction,
                            &decision.bindings.assignment_id,
                            ReservationRelease::Completion,
                        )
                        .await?;
                    }
                    for assignment_id in &decision.released_assignment_ids {
                        release_git_reservation_in_transaction(
                            &transaction,
                            assignment_id,
                            ReservationRelease::PlanningRevision,
                        )
                        .await?;
                    }
                    let payload = RoleEventPayload::PlanningSnapshotAcceptedWithReview {
                        decision: Box::new(decision.clone()),
                    };
                    let event_command = payload.submission_receipt_lookup().ok_or_else(|| {
                        LifecycleError::Corrupt("planning acceptance lost retry lookup".into())
                    })?;
                    append_role_event_in_transaction(
                        &transaction,
                        workspace_id,
                        ACCEPTED_COMMAND_KIND,
                        path,
                        &event_command,
                        &payload,
                    )
                    .await?;
                    Ok(decision.result)
                }
                SubmissionOutcome::Blocked | SubmissionOutcome::Completed => unreachable!(),
            }
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }
}
