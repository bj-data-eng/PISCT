use crate::coordination::path::RevisionPath;
use crate::coordination::{
    document::{
        DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot, SectionContent, SectionKind,
        SectionPlacement,
    },
    domain::{
        Body, CommandId, LifecycleStage, NormalizedCommand, PlanningSnapshotId, SectionId, Title,
    },
    git_store::ReservationRelease,
    lifecycle::StoredAssignmentState,
    parent_reauthoring_storage,
    parent_reauthoring_tests::{
        candidate::{base_revisions_with, prepare_cycle_candidate_in, published_cycle_candidate},
        checkout_reauthoring_author,
        opening::complete_project,
    },
    planning_review::NormalizedPlanningReviewReport,
    role::{
        FindingSeverityInput, PlanningReviewDispositionInput, PlanningReviewFindingInput,
        PlanningReviewReportInput, SubmissionOutcome,
    },
    role_tests::{
        checkout_lifecycle_action, checkout_lifecycle_action_with_git, lifecycle_store_isolated,
    },
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};
use turso::Value;

#[derive(Debug, PartialEq, Eq)]
struct GenericReviewDecisionState {
    role_projection: Vec<u8>,
    assignment_projection: Vec<u8>,
    parent_reauthoring_projection: Vec<u8>,
    lifecycle_status: Vec<u8>,
    row_counts: (u64, u64, u64, u64, u64, u64, u64),
    role_cursor: u64,
    core_cursor: u64,
    event_count: u64,
}

impl GenericReviewDecisionState {
    async fn capture(
        store: &crate::coordination::store::CoordinationStore,
        workspace: &crate::coordination::domain::WorkspaceId,
        project: &crate::coordination::path::HierarchyPath,
    ) -> Self {
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_role_events),
                    (SELECT COUNT(*) FROM coordination_action_projection),
                    (SELECT COUNT(*) FROM coordination_assignments),
                    (SELECT COUNT(*) FROM coordination_lifecycle_decisions),
                    (SELECT COUNT(*) FROM coordination_planning_review_evidence),
                    (SELECT COUNT(*) FROM coordination_findings),
                    (SELECT COUNT(*) FROM coordination_planning_review_report_findings),
                    (SELECT last_workspace_sequence
                       FROM coordination_role_projection_metadata
                      WHERE workspace_id = ?)",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        let row = rows.next().await.unwrap().unwrap();
        let count = |column| u64::try_from(row.get::<i64>(column).unwrap()).unwrap();
        let row_counts = (
            count(0),
            count(1),
            count(2),
            count(3),
            count(4),
            count(5),
            count(6),
        );
        let role_cursor = count(7);
        drop(rows);
        drop(connection);
        Self {
            role_projection: store.role_projection_bytes().await.unwrap(),
            assignment_projection: store.assignment_projection_bytes().await.unwrap(),
            parent_reauthoring_projection:
                parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                    .await
                    .unwrap(),
            lifecycle_status: serde_json::to_vec(
                &store.lifecycle_status(workspace, project).await.unwrap(),
            )
            .unwrap(),
            row_counts,
            role_cursor,
            core_cursor: store.core_workspace_cursor(workspace).await.unwrap(),
            event_count: store.event_count().await.unwrap(),
        }
    }
}

pub(in crate::coordination) async fn enter_candidate_review() -> (
    crate::coordination::store::CoordinationStore,
    crate::coordination::domain::WorkspaceId,
    crate::coordination::path::HierarchyPath,
    crate::coordination::role_tests::PolicyRepository,
    String,
) {
    let (store, workspace, project, repository, _candidate, session_id) =
        published_cycle_candidate().await;
    let parent = crate::coordination::path::HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (author, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    store
        .release_git_reservation(
            author.assignment_id.as_ref().unwrap(),
            ReservationRelease::Completion,
        )
        .await
        .unwrap();
    store
        .transition_assignment(
            &workspace,
            &parent,
            author.generation,
            &frozen.context_digest,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    store
        .transition_assignment(
            &workspace,
            &parent,
            author.generation,
            &frozen.context_digest,
            SubmissionOutcome::Accepted,
        )
        .await
        .unwrap();
    (store, workspace, project, repository, session_id)
}

async fn changes_requested_report(
    store: &crate::coordination::store::CoordinationStore,
    snapshot_id: &PlanningSnapshotId,
) -> NormalizedPlanningReviewReport {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_path, section.section_id
             FROM coordination_snapshot_revisions selection
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
              AND section.archived = 0
             WHERE selection.snapshot_id = ?
             ORDER BY revision.revision_path, section.ordinal LIMIT 1",
            vec![Value::Text(snapshot_id.to_string())],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    NormalizedPlanningReviewReport::for_submission(
        LifecycleStage::PlanningReview,
        SubmissionOutcome::Returned,
        None,
        Some(PlanningReviewReportInput {
            disposition: PlanningReviewDispositionInput::ChangesRequested,
            findings: vec![PlanningReviewFindingInput {
                revision_path: row.get::<String>(0).unwrap(),
                section_id: row.get::<String>(1).unwrap(),
                severity: FindingSeverityInput::High,
                summary: "Correct the replacement candidate".into(),
                detail: "The candidate section does not yet satisfy the parent objective.".into(),
            }],
        }),
    )
    .unwrap()
    .unwrap()
}

#[tokio::test]
async fn candidate_author_completes_then_accepts_into_bound_planning_review() {
    let (store, workspace, project, _repository, session_id) = enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    assert_eq!(reviewer.stage, LifecycleStage::PlanningReview);
    assert_eq!(reviewer.state, StoredAssignmentState::Pending);
    assert_eq!(reviewer.target_path, project);

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session.state, session.generation, session.parent_path,
                    session.interrupted_stage, planning.candidate_snapshot_id,
                    planning.accepted_snapshot_id, planning.resume_stage
             FROM coordination_parent_reauthoring_projection session
             JOIN coordination_project_planning_projection planning
               ON planning.workspace_id = session.workspace_id
             WHERE session.workspace_id = ? AND session.session_id = ?",
            vec![Value::Text(workspace.to_string()), Value::Text(session_id)],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "candidate_review");
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
    assert_eq!(row.get::<String>(2).unwrap(), "P02/I01/S01/C01");
    assert_eq!(row.get::<String>(3).unwrap(), "complete");
    assert!(row.get::<Option<String>>(4).unwrap().is_some());
    assert!(row.get::<Option<String>>(5).unwrap().is_some());
    assert_eq!(row.get::<String>(6).unwrap(), "complete");
}

#[tokio::test]
async fn changes_requested_returns_to_same_session_with_fresh_author_generation() {
    let (store, workspace, project, repository, session_id) = enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context =
        checkout_lifecycle_action_with_git(&store, &repository, reviewer.clone(), 801).await;
    let report =
        changes_requested_report(&store, reviewer.planning_snapshot_id.as_ref().unwrap()).await;
    let receipt = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Returned,
            report,
        )
        .await
        .unwrap()
        .review_report
        .unwrap();
    assert_eq!(
        receipt.disposition,
        PlanningReviewDispositionInput::ChangesRequested
    );
    assert_eq!(receipt.finding_ids.len(), 1);

    let parent = crate::coordination::path::HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let author = store.next_action(&workspace, &project).await.unwrap();
    assert_eq!(author.target_path, parent);
    assert_eq!(author.stage, LifecycleStage::Reauthoring);
    assert_eq!(author.state, StoredAssignmentState::Pending);
    assert_eq!(author.generation, 2);

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session_id, generation, state, author_action_id,
                    (SELECT candidate_snapshot_id
                       FROM coordination_project_planning_projection
                      WHERE workspace_id = ? AND project_path = ?),
                    (SELECT COUNT(*) FROM coordination_planning_review_evidence),
                    (SELECT COUNT(*) FROM coordination_findings)
             FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ?",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(project.to_string()),
                Value::Text(workspace.to_string()),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), session_id);
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
    assert_eq!(row.get::<String>(2).unwrap(), "authoring");
    assert_eq!(row.get::<String>(3).unwrap(), author.action_id);
    assert!(row.get::<Option<String>>(4).unwrap().is_none());
    assert_eq!(row.get::<i64>(5).unwrap(), 1);
    assert_eq!(row.get::<i64>(6).unwrap(), 1);

    drop(rows);
    drop(connection);
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let cursor = store.core_workspace_cursor(&workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                parent.clone(),
                DocumentEditBatch::new(
                    1,
                    vec![DocumentEditOperation::Insert {
                        section_id: SectionId::generate(),
                        placement: SectionPlacement::root(3).unwrap(),
                        content: SectionContent::new(
                            Title::normalize("Corrected replacement").unwrap(),
                            Body::normalize("Address the structured review finding.").unwrap(),
                            SectionKind::Objective,
                        ),
                    }],
                )
                .unwrap(),
            ),
        ))
        .await
        .unwrap();
    let cursor = store.core_workspace_cursor(&workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                parent.clone(),
                2,
            ),
        ))
        .await
        .unwrap();
    let corrected = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        base_revisions_with(&[
            RevisionPath::parse("P02/I01/S01/C01/V03").unwrap(),
            RevisionPath::parse("P02/I01/S01/C01/T02/V01").unwrap(),
        ]),
    )
    .unwrap();
    store.publish_planning_snapshot(corrected).await.unwrap();
    let (current, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    assert_eq!(current.action_id, author.action_id);
    assert_eq!(frozen.context_digest, context);
    assert!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .planning
            .candidate
            .is_some()
    );
}

#[tokio::test]
async fn administrative_reviewer_return_stays_candidate_review() {
    let (store, workspace, project, repository, session_id) = enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context =
        checkout_lifecycle_action_with_git(&store, &repository, reviewer.clone(), 802).await;
    let result = store
        .administratively_return_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            "reviewer process exited".into(),
        )
        .await
        .unwrap();
    assert_eq!(
        result.operation,
        "planning_review_administratively_returned"
    );
    assert!(result.review_report.is_none());

    let returned = store.next_action(&workspace, &project).await.unwrap();
    assert_eq!(returned.action_id, reviewer.action_id);
    assert_eq!(returned.state, StoredAssignmentState::Returned);
    let retry = store.retry_returned(&returned).await.unwrap();
    assert_eq!(retry.generation, reviewer.generation + 1);
    assert_eq!(retry.stage, LifecycleStage::PlanningReview);
    let committed = store.role_projection_bytes().await.unwrap();
    store.rebuild_projections().await.unwrap();
    assert_eq!(store.role_projection_bytes().await.unwrap(), committed);
    assert_eq!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        crate::coordination::role::LifecycleStageInput::PlanningReview
    );

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session.state, planning.candidate_snapshot_id
             FROM coordination_parent_reauthoring_projection session
             JOIN coordination_project_planning_projection planning
               ON planning.workspace_id = session.workspace_id
             WHERE session.workspace_id = ? AND session.session_id = ?",
            vec![Value::Text(workspace.to_string()), Value::Text(session_id)],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "candidate_review");
    assert!(row.get::<Option<String>>(1).unwrap().is_some());
}

async fn assert_generic_parent_review_decision_rejected_without_effect(
    outcome: SubmissionOutcome,
    checkout_index: usize,
) {
    let (store, workspace, project, repository, _session_id) = enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context =
        checkout_lifecycle_action_with_git(&store, &repository, reviewer.clone(), checkout_index)
            .await;
    if outcome == SubmissionOutcome::Accepted {
        store
            .transition_assignment(
                &workspace,
                &project,
                reviewer.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .unwrap();
    }
    let before = GenericReviewDecisionState::capture(&store, &workspace, &project).await;

    let result = store
        .transition_assignment(&workspace, &project, reviewer.generation, &context, outcome)
        .await;

    assert!(
        matches!(
            &result,
            Err(crate::coordination::lifecycle::LifecycleError::InvalidPlanningReview(reason))
                if reason.contains("structured planning review")
        ),
        "unexpected generic parent review result for {outcome:?}: {result:?}"
    );
    assert_eq!(
        GenericReviewDecisionState::capture(&store, &workspace, &project).await,
        before,
        "generic {outcome:?} must not mutate parent review bytes, rows, cursors, or events"
    );
}

#[tokio::test]
async fn generic_accepted_rejects_parent_candidate_without_effect() {
    assert_generic_parent_review_decision_rejected_without_effect(SubmissionOutcome::Accepted, 805)
        .await;
}

#[tokio::test]
async fn generic_returned_rejects_parent_candidate_without_effect() {
    assert_generic_parent_review_decision_rejected_without_effect(SubmissionOutcome::Returned, 806)
        .await;
}

#[tokio::test]
async fn clean_parent_candidate_acceptance_remains_deferred_to_reconciliation() {
    let (store, workspace, project, repository, _session_id) = enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, reviewer.clone(), 804).await;
    store
        .transition_assignment(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    let report = NormalizedPlanningReviewReport::for_submission(
        LifecycleStage::PlanningReview,
        SubmissionOutcome::Accepted,
        None,
        Some(PlanningReviewReportInput {
            disposition: PlanningReviewDispositionInput::Clean,
            findings: Vec::new(),
        }),
    )
    .unwrap()
    .unwrap();
    let before = store.role_projection_bytes().await.unwrap();
    let result = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Accepted,
            report,
        )
        .await;
    assert!(
        matches!(
            &result,
            Err(crate::coordination::lifecycle::LifecycleError::InvalidPlanningReview(_))
        ),
        "unexpected acceptance result: {result:?}"
    );
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
}

#[tokio::test]
async fn review_transition_retry_rollback_restart_and_rebuild_are_deterministic() {
    let root =
        std::env::temp_dir().join(format!("surgeist-parent-review-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let (store, workspace, project, repository, candidate, _session_id) =
        prepare_cycle_candidate_in(store, workspace, project, repository).await;
    store.publish_planning_snapshot(candidate).await.unwrap();
    let parent = crate::coordination::path::HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (author, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    store
        .release_git_reservation(
            author.assignment_id.as_ref().unwrap(),
            ReservationRelease::Completion,
        )
        .await
        .unwrap();
    for outcome in [SubmissionOutcome::Completed, SubmissionOutcome::Accepted] {
        store
            .transition_assignment(
                &workspace,
                &parent,
                author.generation,
                &frozen.context_digest,
                outcome,
            )
            .await
            .unwrap();
    }
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context =
        checkout_lifecycle_action_with_git(&store, &repository, reviewer.clone(), 803).await;
    let report =
        changes_requested_report(&store, reviewer.planning_snapshot_id.as_ref().unwrap()).await;
    let before = store.role_projection_bytes().await.unwrap();
    assert!(
        with_interruption(
            MutationClassification::LifecyclePlanningSnapshotReturned,
            InterruptionPoint::BeforeCommit,
            store.transition_structured_planning_review(
                &workspace,
                &project,
                reviewer.generation,
                &context,
                SubmissionOutcome::Returned,
                report.clone(),
            ),
        )
        .await
        .is_err()
    );
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    let first = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Returned,
            report.clone(),
        )
        .await
        .unwrap();
    let committed = store.role_projection_bytes().await.unwrap();
    let retry = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Returned,
            report,
        )
        .await
        .unwrap();
    assert_eq!(retry, first);
    assert_eq!(store.role_projection_bytes().await.unwrap(), committed);

    drop(store);
    let reopened = crate::coordination::store::CoordinationStore::open_isolated(&database_path)
        .await
        .unwrap();
    assert_eq!(reopened.role_projection_bytes().await.unwrap(), committed);
    reopened.rebuild_projections().await.unwrap();
    assert_eq!(reopened.role_projection_bytes().await.unwrap(), committed);
    drop(reopened);
    drop(repository);
    std::fs::remove_dir_all(root).unwrap();
}
