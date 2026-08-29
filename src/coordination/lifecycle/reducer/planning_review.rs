use std::collections::BTreeSet;

use turso::{Connection, Value};

use super::super::{
    AssignmentStateInput, LifecycleError, LifecycleStage, SnapshotBasis, StoredAssignmentState,
    SubmissionOutcome, WorkspaceId,
    planning_review_orchestration::{
        AuthoredPlanningReviewCommand, PlanningReviewBindings, PlanningReviewFindingBinding,
        PlanningSnapshotAcceptedWithReview, PlanningSnapshotReturnedWithReview,
        StoredPlanningReviewResult, planning_review_retry_key, request_digest,
    },
    to_i64,
};
use crate::coordination::{
    domain::{DocumentRevisionId, FindingId, FindingSeverity, SectionId},
    planning_review::{
        NormalizedPlanningReviewFinding, NormalizedPlanningReviewReceipt,
        NormalizedPlanningReviewReport, PlanningReviewDisposition,
    },
    planning_store::load_revision_by_id,
    transaction_boundary::StoreSql as _,
};

use super::findings_reviews::{
    PlanningSnapshotAcceptanceRef, PlanningSnapshotReturnRef, apply_planning_snapshot_accepted,
    validate_planning_snapshot_accepted, validate_planning_snapshot_returned,
};

pub(in crate::coordination::lifecycle) async fn resolve_finding_bindings(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    candidate: &SnapshotBasis,
    findings: &[NormalizedPlanningReviewFinding],
) -> Result<Vec<PlanningReviewFindingBinding>, LifecycleError> {
    super::super::require_snapshot_identity(connection, workspace_id, candidate).await?;
    let mut bindings = Vec::with_capacity(findings.len());
    for finding in findings {
        let mut rows = connection
            .sql_query(
                "SELECT revision.revision_id, section.section_id
                 FROM coordination_planning_snapshots snapshot
                 JOIN coordination_snapshot_revisions selection
                   ON selection.snapshot_id = snapshot.snapshot_id
                 JOIN coordination_document_revisions revision
                   ON revision.workspace_id = snapshot.workspace_id
                  AND revision.revision_id = selection.revision_id
                  AND selection.entity_path = revision.entity_path
                 JOIN coordination_document_projection document
                   ON document.workspace_id = revision.workspace_id
                  AND document.document_id = revision.document_id
                 JOIN coordination_entity_projection entity
                   ON entity.workspace_id = document.workspace_id
                  AND entity.entity_id = document.entity_id
                  AND entity.canonical_path = revision.entity_path
                 JOIN coordination_revision_sections section
                   ON section.revision_id = revision.revision_id
                  AND section.section_id = ?
                 JOIN coordination_document_sections mutable
                   ON mutable.workspace_id = revision.workspace_id
                  AND mutable.document_id = revision.document_id
                  AND mutable.section_id = section.section_id
                 WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
                   AND snapshot.content_digest = ? AND revision.revision_path = ?
                 LIMIT 2",
                vec![
                    Value::Text(finding.section_id().to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(candidate.id.to_string()),
                    Value::Text(candidate.digest.as_str().to_owned()),
                    Value::Text(finding.revision_path().to_string()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::InvalidPlanningReview(format!(
                "planning-review target ({}, {}) is outside the frozen candidate",
                finding.revision_path(),
                finding.section_id()
            ))
        })?;
        let binding = PlanningReviewFindingBinding {
            revision_path: finding.revision_path().clone(),
            revision_id: DocumentRevisionId::parse(row.get::<String>(0)?)?,
            section_id: SectionId::parse(row.get::<String>(1)?)?,
        };
        if rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "planning-review target resolves to more than one frozen revision section".into(),
            ));
        }
        let revision = load_revision_by_id(connection, workspace_id, &binding.revision_id).await?;
        if revision.revision_path != binding.revision_path
            || revision.entity_path != *binding.revision_path.document()
            || !revision
                .sections
                .iter()
                .any(|section| section.section_id() == &binding.section_id)
        {
            return Err(LifecycleError::Corrupt(
                "planning-review target disagrees with its immutable document lineage".into(),
            ));
        }
        bindings.push(binding);
    }
    Ok(bindings)
}

pub(in crate::coordination::lifecycle) async fn require_no_retained_open_findings(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    candidate: &SnapshotBasis,
    invalidated_finding_ids: &[String],
) -> Result<(), LifecycleError> {
    super::super::require_snapshot_identity(connection, workspace_id, candidate).await?;
    let invalidated = invalidated_finding_ids.iter().collect::<BTreeSet<_>>();
    let mut rows = connection
        .sql_query(
            "SELECT finding.finding_id
             FROM coordination_findings finding
             JOIN coordination_planning_snapshots snapshot
               ON snapshot.workspace_id = finding.workspace_id
              AND snapshot.snapshot_id = ?
              AND snapshot.content_digest = ?
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
              AND selection.revision_id = finding.revision_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE finding.workspace_id = ? AND finding.finding_kind = 'planning'
               AND finding.disposition = 'open'
               AND finding.invalidated_sequence IS NULL
             ORDER BY finding.finding_id",
            vec![
                Value::Text(candidate.id.to_string()),
                Value::Text(candidate.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let finding_id = row.get::<String>(0)?;
        if !invalidated.contains(&finding_id) {
            return Err(LifecycleError::InvalidPlanningReview(format!(
                "open planning finding '{finding_id}' remains selected by the candidate"
            )));
        }
    }
    Ok(())
}

struct ValidatedReview {
    report: NormalizedPlanningReviewReport,
    receipt: NormalizedPlanningReviewReceipt,
}

#[expect(
    clippy::too_many_arguments,
    reason = "validation relates one complete authored event across command, binding, result, action, and candidate"
)]
async fn validate_common(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command: &AuthoredPlanningReviewCommand,
    bindings: &PlanningReviewBindings,
    result: &StoredPlanningReviewResult,
    action: &super::super::ActionRecord,
    candidate: &SnapshotBasis,
    expected_outcome: SubmissionOutcome,
) -> Result<ValidatedReview, LifecycleError> {
    let report = NormalizedPlanningReviewReport::for_submission(
        LifecycleStage::PlanningReview,
        command.outcome,
        command.summary.as_deref(),
        Some(command.review_report.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?
    .ok_or_else(|| LifecycleError::Corrupt("authored review event has no report".into()))?;
    if command.outcome != expected_outcome
        || command.review_report != report.to_input()
        || command.retry_key
            != planning_review_retry_key(
                workspace_id,
                &command.path,
                command.generation,
                &command.context_digest,
            )
        || command.request_digest != request_digest(&report, command.outcome)?
        || command.path != bindings.assignment_path
        || command.generation != bindings.generation
        || command.context_digest != bindings.context_digest
        || action.workspace_id != *workspace_id
        || action.target_path != bindings.assignment_path
        || action.generation != bindings.generation
        || action.assignment_id.as_ref() != Some(&bindings.assignment_id)
        || action.planning_snapshot_id.as_ref() != Some(&bindings.snapshot_id)
        || action.planning_snapshot_digest.as_ref() != Some(&bindings.snapshot_digest)
        || bindings.snapshot_id != candidate.id
        || bindings.snapshot_digest != candidate.digest
    {
        return Err(LifecycleError::Corrupt(
            "authored planning-review command and frozen bindings disagree".into(),
        ));
    }
    let expected_bindings =
        resolve_finding_bindings(connection, workspace_id, candidate, report.findings()).await?;
    if bindings.findings != expected_bindings {
        return Err(LifecycleError::Corrupt(
            "authored planning-review finding bindings disagree with the frozen candidate".into(),
        ));
    }
    let expected_sequence_candidates = crate::coordination::sequence_storage::snapshot_candidates(
        connection,
        workspace_id,
        &candidate.id,
    )
    .await?
    .into_iter()
    .filter_map(|(revision_id, candidate, status)| match status.as_str() {
        "candidate" => Some(Ok(
            super::super::planning_review_orchestration::SequenceReviewBinding {
                sequence_path: candidate.sequence_path,
                generation: candidate.generation,
                revision_id,
                revision_path: candidate.revision_path,
                sequence_digest: candidate.sequence_digest,
            },
        )),
        "accepted" => None,
        _ => Some(Err(LifecycleError::StaleContext)),
    })
    .collect::<Result<Vec<_>, _>>()?;
    if bindings.sequence_candidates != expected_sequence_candidates {
        return Err(LifecycleError::Corrupt(
            "planning-review sequence bindings disagree with the frozen candidate".into(),
        ));
    }
    let receipt = NormalizedPlanningReviewReceipt::try_from(result.review_report.clone())
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    result.complete_result.validate()?;
    let expected_disposition = report.disposition();
    if receipt.snapshot_id() != &candidate.id
        || receipt.disposition() != expected_disposition
        || receipt.finding_ids().len() != report.findings().len()
        || result.path != command.path.to_string()
        || result.operation != "coordinator_submit"
        || result.context_digest.as_deref() != Some(command.context_digest.as_str())
        || result.detail != expected_disposition.to_string()
        || command.result_digest != result.complete_result.result_digest
    {
        return Err(LifecycleError::Corrupt(
            "authored planning-review result disagrees with its command or receipt".into(),
        ));
    }
    let identity_count = receipt.finding_ids().iter().collect::<BTreeSet<_>>().len();
    if identity_count != receipt.finding_ids().len()
        || receipt
            .finding_ids()
            .iter()
            .any(|finding_id| finding_id.as_str() == receipt.evidence_id().as_str())
    {
        return Err(LifecycleError::Corrupt(
            "authored planning-review receipt repeats an identity".into(),
        ));
    }
    let expected_state = match expected_outcome {
        SubmissionOutcome::Returned => StoredAssignmentState::Returned,
        SubmissionOutcome::Accepted => StoredAssignmentState::Accepted,
        SubmissionOutcome::Blocked | SubmissionOutcome::Completed => unreachable!(),
    };
    if action.state != expected_state {
        return Err(LifecycleError::Corrupt(format!(
            "authored planning-review action has invalid {:?} state",
            AssignmentStateInput::from(action.state)
        )));
    }
    require_fresh_report_identities(connection, workspace_id, &receipt).await?;
    Ok(ValidatedReview { report, receipt })
}

async fn require_fresh_report_identities(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &NormalizedPlanningReviewReceipt,
) -> Result<(), LifecycleError> {
    let mut values = Vec::with_capacity(receipt.finding_ids().len() + 1);
    values.push(receipt.evidence_id().as_str());
    values.extend(receipt.finding_ids().iter().map(FindingId::as_str));
    for identity in values {
        let mut rows = connection
            .sql_query(
                "SELECT (
                    EXISTS (SELECT 1 FROM coordination_planning_review_evidence
                            WHERE workspace_id = ? AND evidence_id = ?)
                    OR EXISTS (SELECT 1 FROM coordination_findings
                               WHERE workspace_id = ? AND finding_id = ?)
                 )",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(identity.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(identity.to_owned()),
                ],
            )
            .await?;
        if rows
            .next()
            .await?
            .is_some_and(|row| row.get::<i64>(0).ok() == Some(1))
        {
            return Err(LifecycleError::Corrupt(
                "authored planning-review event reuses a durable identity".into(),
            ));
        }
    }
    Ok(())
}

async fn insert_report(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    bindings: &PlanningReviewBindings,
    validated: &ValidatedReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_planning_review_evidence (
                evidence_id, workspace_id, snapshot_id, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, ?, ?, ?, NULL)",
            vec![
                Value::Text(validated.receipt.evidence_id().to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(bindings.snapshot_id.to_string()),
                Value::Text(validated.receipt.disposition().to_string()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    checkpoint(PlanningReviewReducerCheckpoint::EvidenceInserted)?;
    for (index, ((finding, binding), finding_id)) in validated
        .report
        .findings()
        .iter()
        .zip(&bindings.findings)
        .zip(validated.receipt.finding_ids())
        .enumerate()
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'planning', ?, ?, ?, ?, ?, ?, ?, 'open', ?, NULL)",
                vec![
                    Value::Text(finding_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(bindings.snapshot_id.to_string()),
                    Value::Text(binding.revision_id.to_string()),
                    Value::Text(binding.section_id.to_string()),
                    Value::Text(bindings.assignment_id.to_string()),
                    Value::Text(severity_token(finding.severity()).to_owned()),
                    Value::Text(finding.summary().as_str().to_owned()),
                    Value::Text(finding.detail().as_str().to_owned()),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_review_report_findings (
                    workspace_id, evidence_id, finding_id, ordinal
                 ) VALUES (?, ?, ?, ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(validated.receipt.evidence_id().to_string()),
                    Value::Text(finding_id.to_string()),
                    Value::Integer(to_i64(u64::try_from(index + 1).map_err(|_| {
                        LifecycleError::Corrupt("planning-review ordinal overflow".into())
                    })?)?),
                ],
            )
            .await?;
        if index == 0 {
            checkpoint(PlanningReviewReducerCheckpoint::OneFindingInserted)?;
        }
    }
    Ok(())
}

const fn severity_token(severity: FindingSeverity) -> &'static str {
    match severity {
        FindingSeverity::Low => "low",
        FindingSeverity::Medium => "medium",
        FindingSeverity::High => "high",
        FindingSeverity::Critical => "critical",
    }
}

pub(in crate::coordination::lifecycle) async fn apply_returned_with_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &PlanningSnapshotReturnedWithReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_returned_with_review(connection, workspace_id, decision).await?;
    let validated = validate_common(
        connection,
        workspace_id,
        &decision.command,
        &decision.bindings,
        &decision.result,
        &decision.action,
        &decision.candidate_snapshot,
        SubmissionOutcome::Returned,
    )
    .await?;
    insert_report(
        connection,
        workspace_id,
        &decision.bindings,
        &validated,
        event_sequence,
    )
    .await?;
    crate::coordination::sequence_storage::transition_snapshot_candidates(
        connection,
        workspace_id,
        &decision.candidate_snapshot.id,
        false,
        event_sequence,
    )
    .await?;
    let preserved_finding_ids = validated
        .receipt
        .finding_ids()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    super::findings_reviews::apply_planning_snapshot_returned_preserving_findings(
        connection,
        workspace_id,
        returned_ref(decision),
        &preserved_finding_ids,
        event_sequence,
    )
    .await?;
    Ok(())
}

fn returned_ref(decision: &PlanningSnapshotReturnedWithReview) -> PlanningSnapshotReturnRef<'_> {
    PlanningSnapshotReturnRef {
        action: &decision.action,
        accepted_snapshot: decision.accepted_snapshot.as_ref(),
        candidate_snapshot: &decision.candidate_snapshot,
        interrupted_stage: decision.interrupted_stage,
        discarded_action_ids: &decision.discarded_action_ids,
        replacement_author: decision.replacement_author.as_ref(),
        lifecycle_resume: &decision.lifecycle_resume,
    }
}

pub(in crate::coordination::lifecycle) async fn validate_returned_with_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &PlanningSnapshotReturnedWithReview,
) -> Result<(), LifecycleError> {
    let returned = PlanningSnapshotReturnRef {
        action: &decision.action,
        accepted_snapshot: decision.accepted_snapshot.as_ref(),
        candidate_snapshot: &decision.candidate_snapshot,
        interrupted_stage: decision.interrupted_stage,
        discarded_action_ids: &decision.discarded_action_ids,
        replacement_author: decision.replacement_author.as_ref(),
        lifecycle_resume: &decision.lifecycle_resume,
    };
    validate_common(
        connection,
        workspace_id,
        &decision.command,
        &decision.bindings,
        &decision.result,
        &decision.action,
        &decision.candidate_snapshot,
        SubmissionOutcome::Returned,
    )
    .await?;
    validate_planning_snapshot_returned(connection, workspace_id, returned).await
}

pub(in crate::coordination::lifecycle) async fn apply_accepted_with_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &PlanningSnapshotAcceptedWithReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let validated = validate_accepted_decision(connection, workspace_id, decision).await?;
    let accepted = accepted_ref(decision);
    insert_report(
        connection,
        workspace_id,
        &decision.bindings,
        &validated,
        event_sequence,
    )
    .await?;
    crate::coordination::sequence_storage::transition_snapshot_candidates(
        connection,
        workspace_id,
        &decision.candidate_snapshot.id,
        true,
        event_sequence,
    )
    .await?;
    apply_planning_snapshot_accepted(connection, workspace_id, accepted, event_sequence).await?;
    Ok(())
}

fn accepted_ref(
    decision: &PlanningSnapshotAcceptedWithReview,
) -> PlanningSnapshotAcceptanceRef<'_> {
    PlanningSnapshotAcceptanceRef {
        action: &decision.action,
        prior_accepted_snapshot: decision.prior_accepted_snapshot.as_ref(),
        candidate_snapshot: &decision.candidate_snapshot,
        interrupted_stage: decision.interrupted_stage,
        invalidated_action_ids: &decision.invalidated_action_ids,
        preserved_action_ids: &decision.preserved_action_ids,
        released_assignment_ids: &decision.released_assignment_ids,
        invalidated_planning_finding_ids: &decision.invalidated_planning_finding_ids,
        invalidated_planning_review_evidence_ids: &decision
            .invalidated_planning_review_evidence_ids,
        replacement_actions: &decision.replacement_actions,
        lifecycle_advance: &decision.lifecycle_advance,
    }
}

pub(in crate::coordination::lifecycle) async fn validate_accepted_with_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &PlanningSnapshotAcceptedWithReview,
) -> Result<(), LifecycleError> {
    validate_accepted_decision(connection, workspace_id, decision)
        .await
        .map(drop)
}

async fn validate_accepted_decision(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &PlanningSnapshotAcceptedWithReview,
) -> Result<ValidatedReview, LifecycleError> {
    let accepted = PlanningSnapshotAcceptanceRef {
        action: &decision.action,
        prior_accepted_snapshot: decision.prior_accepted_snapshot.as_ref(),
        candidate_snapshot: &decision.candidate_snapshot,
        interrupted_stage: decision.interrupted_stage,
        invalidated_action_ids: &decision.invalidated_action_ids,
        preserved_action_ids: &decision.preserved_action_ids,
        released_assignment_ids: &decision.released_assignment_ids,
        invalidated_planning_finding_ids: &decision.invalidated_planning_finding_ids,
        invalidated_planning_review_evidence_ids: &decision
            .invalidated_planning_review_evidence_ids,
        replacement_actions: &decision.replacement_actions,
        lifecycle_advance: &decision.lifecycle_advance,
    };
    let validated = validate_common(
        connection,
        workspace_id,
        &decision.command,
        &decision.bindings,
        &decision.result,
        &decision.action,
        &decision.candidate_snapshot,
        SubmissionOutcome::Accepted,
    )
    .await?;
    if validated.report.disposition() != PlanningReviewDisposition::Clean {
        return Err(LifecycleError::Corrupt(
            "accepted planning-review event is not clean".into(),
        ));
    }
    validate_planning_snapshot_accepted(connection, workspace_id, accepted).await?;
    Ok(validated)
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::coordination) enum PlanningReviewReducerCheckpoint {
    EvidenceInserted,
    OneFindingInserted,
    AssignmentTransitioned,
    BeforeProjectionMetadataUpdate,
}

#[cfg(not(test))]
#[derive(Clone, Copy)]
enum PlanningReviewReducerCheckpoint {
    EvidenceInserted,
    OneFindingInserted,
    AssignmentTransitioned,
}

#[cfg(test)]
tokio::task_local! {
    static ACTIVE_CHECKPOINT: PlanningReviewReducerCheckpoint;
}

#[cfg(test)]
pub(in crate::coordination) async fn with_checkpoint<F>(
    point: PlanningReviewReducerCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    ACTIVE_CHECKPOINT.scope(point, future).await
}

fn checkpoint(point: PlanningReviewReducerCheckpoint) -> Result<(), LifecycleError> {
    #[cfg(test)]
    if ACTIVE_CHECKPOINT
        .try_with(|active| *active == point)
        .unwrap_or(false)
    {
        return Err(LifecycleError::Corrupt(format!(
            "test-only planning-review reducer interruption at {point:?}"
        )));
    }
    #[cfg(not(test))]
    let _ = point;
    Ok(())
}

pub(in crate::coordination::lifecycle) fn after_assignment_transition() -> Result<(), LifecycleError>
{
    checkpoint(PlanningReviewReducerCheckpoint::AssignmentTransitioned)
}

pub(in crate::coordination::lifecycle) fn before_projection_metadata(
    structured: bool,
) -> Result<(), LifecycleError> {
    if structured {
        #[cfg(test)]
        {
            return checkpoint(PlanningReviewReducerCheckpoint::BeforeProjectionMetadataUpdate);
        }
    }
    Ok(())
}

#[cfg(test)]
mod lineage_tests {
    use super::*;
    use crate::coordination::{
        bootstrap_tests::{import_entry, strict_packet},
        domain::{CanonicalRepositoryRoot, ContentDigest, PlanningSnapshotId},
        planning_review::NormalizedPlanningReviewFinding,
        role::{FindingSeverityInput, PlanningReviewFindingInput},
        store::CoordinationStore,
    };

    #[tokio::test]
    async fn planning_review_binding_rejects_revision_section_outside_mutable_lineage() {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("store");
        let workspace_id = store
            .import_test_packet(
                strict_packet(
                    "P02",
                    vec![import_entry("P02", "Planning review project")],
                    vec![("P01", "archived")],
                ),
                CanonicalRepositoryRoot::normalize("/workspace/planning-review-lineage")
                    .expect("repository root"),
            )
            .await
            .expect("planning import");
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT snapshot.snapshot_id, snapshot.content_digest,
                        revision.revision_path, section.section_id
                 FROM coordination_planning_snapshots snapshot
                 JOIN coordination_snapshot_revisions selection
                   ON selection.snapshot_id = snapshot.snapshot_id
                 JOIN coordination_document_revisions revision
                   ON revision.workspace_id = snapshot.workspace_id
                  AND revision.revision_id = selection.revision_id
                 JOIN coordination_revision_sections section
                   ON section.revision_id = revision.revision_id
                 WHERE snapshot.workspace_id = ? AND selection.entity_path = 'P02'
                 ORDER BY section.ordinal LIMIT 1",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("binding query");
        let row = rows
            .next()
            .await
            .expect("binding row read")
            .expect("binding row");
        let candidate = SnapshotBasis {
            id: PlanningSnapshotId::parse(row.get::<String>(0).expect("snapshot ID"))
                .expect("snapshot identity"),
            digest: ContentDigest::parse(row.get::<String>(1).expect("snapshot digest"))
                .expect("snapshot digest model"),
        };
        let finding = NormalizedPlanningReviewFinding::try_from(PlanningReviewFindingInput {
            revision_path: row.get::<String>(2).expect("revision path"),
            section_id: row.get::<String>(3).expect("section ID"),
            severity: FindingSeverityInput::Medium,
            summary: "Lineage finding".into(),
            detail: "The frozen section must retain its mutable document source.".into(),
        })
        .expect("normalized finding");
        resolve_finding_bindings(
            &connection,
            &workspace_id,
            &candidate,
            std::slice::from_ref(&finding),
        )
        .await
        .expect("valid planning-review binding");

        let changed = connection
            .sql_execute(
                "UPDATE coordination_document_sections
                 SET document_id = ?
                 WHERE workspace_id = ? AND section_id = ?",
                vec![
                    Value::Text("018f0000-0000-7000-8000-000000009999".into()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(finding.section_id().to_string()),
                ],
            )
            .await
            .expect("rebound mutable section source");
        assert_eq!(changed, 1);

        let error = resolve_finding_bindings(
            &connection,
            &workspace_id,
            &candidate,
            std::slice::from_ref(&finding),
        )
        .await
        .expect_err("planning review must reject rebound section lineage");
        assert!(matches!(
            error,
            LifecycleError::InvalidPlanningReview(_)
                | LifecycleError::Store(
                    crate::coordination::store::CoordinationStoreError::CorruptPlanningData(_)
                )
        ));
    }
}
