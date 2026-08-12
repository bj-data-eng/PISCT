use std::collections::{BTreeMap, BTreeSet};

use turso::Value;

use crate::coordination::{
    document::NormalizedPublishSnapshot,
    domain::{CommandId, LifecycleStage},
    issues::NormalizedIssueCreate,
    parent_reauthoring_tests::{
        candidate::{
            add_task, completed_fixture_with_sibling_cycle, edit_and_publish,
            edit_and_publish_again, prepare_cycle_candidate_in,
        },
        checkout_reauthoring_author,
        opening::{command, complete_project, completed_fixture},
    },
    path::{HierarchyPath, RevisionPath},
    planning_review::NormalizedPlanningReviewReport,
    role::{
        FindingSeverityInput, IssuePriorityInput, PlanningReviewDispositionInput,
        PlanningReviewFindingInput, PlanningReviewReportInput, SubmissionOutcome,
        issue_contract::{IssueCreateRequest, IssueCreateRowInput},
    },
    role_tests::{PolicyRepository, checkout_lifecycle_action, lifecycle_store_isolated},
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

fn clean_report() -> NormalizedPlanningReviewReport {
    NormalizedPlanningReviewReport::for_submission(
        LifecycleStage::PlanningReview,
        SubmissionOutcome::Accepted,
        None,
        Some(PlanningReviewReportInput {
            disposition: PlanningReviewDispositionInput::Clean,
            findings: Vec::new(),
        }),
    )
    .unwrap()
    .unwrap()
}

async fn changes_requested_report(
    store: &CoordinationStore,
    snapshot_id: &crate::coordination::domain::PlanningSnapshotId,
) -> NormalizedPlanningReviewReport {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_path, section.section_id
             FROM coordination_snapshot_revisions selection
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id AND section.archived = 0
             WHERE selection.snapshot_id = ?
             ORDER BY selection.entity_path, section.ordinal LIMIT 1",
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
                summary: "Retained replacement finding".into(),
                detail: "A later clean decision cannot retain this open finding.".into(),
            }],
        }),
    )
    .unwrap()
    .unwrap()
}

async fn accepted_revision_paths(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
) -> Vec<RevisionPath> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_path
             FROM coordination_project_planning_projection planning
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = planning.accepted_snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             WHERE planning.workspace_id = ? AND planning.project_path = ?
             ORDER BY selection.entity_path",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .unwrap();
    let mut revisions = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        revisions.push(RevisionPath::parse(&row.get::<String>(0).unwrap()).unwrap());
    }
    revisions
}

async fn snapshot_revision_paths(
    store: &CoordinationStore,
    snapshot_id: &crate::coordination::domain::PlanningSnapshotId,
) -> Vec<RevisionPath> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_path
             FROM coordination_snapshot_revisions selection
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             WHERE selection.snapshot_id = ? ORDER BY selection.entity_path",
            vec![Value::Text(snapshot_id.to_string())],
        )
        .await
        .unwrap();
    let mut revisions = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        revisions.push(RevisionPath::parse(&row.get::<String>(0).unwrap()).unwrap());
    }
    revisions
}

async fn publish_parent_candidate(
    store: CoordinationStore,
    workspace: crate::coordination::domain::WorkspaceId,
    project: HierarchyPath,
    repository: PolicyRepository,
    parent_text: &str,
) -> (
    CoordinationStore,
    crate::coordination::domain::WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    String,
) {
    let parent = HierarchyPath::parse(parent_text).unwrap();
    let opened = command(
        &store,
        workspace.clone(),
        &repository,
        parent_text,
        0,
        "reconcile accepted replacement",
    )
    .await;
    let session = store.open_parent_reauthoring(opened).await.unwrap();
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let mut cursor = parent.clone();
    let mut replacements = Vec::new();
    loop {
        cursor = add_task(&store, &workspace, &repository, &author, &context, &cursor).await;
        replacements.push(edit_and_publish(&store, &workspace, &cursor, 1).await);
        if cursor.kind() == crate::coordination::path::EntityKind::Task {
            break;
        }
    }
    replacements.push(edit_and_publish(&store, &workspace, &parent, 2).await);
    let mut revisions = accepted_revision_paths(&store, &workspace, &project).await;
    for replacement in replacements {
        revisions.retain(|revision| revision.document() != replacement.document());
        revisions.push(replacement);
    }
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        revisions,
    )
    .unwrap();
    store.publish_planning_snapshot(candidate).await.unwrap();
    let (author, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    store
        .release_git_reservation(
            author.assignment_id.as_ref().unwrap(),
            crate::coordination::git_store::ReservationRelease::Completion,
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
    (
        store,
        workspace,
        project,
        repository,
        session.session_id().as_str().to_owned(),
    )
}

async fn accept_parent_candidate(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
    checkout_index: usize,
) -> crate::coordination::role::OperationResult {
    let reviewer = store.next_action(workspace, project).await.unwrap();
    let context =
        checkout_lifecycle_action(store, repository, reviewer.clone(), checkout_index).await;
    store
        .transition_assignment(
            workspace,
            project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    store
        .transition_structured_planning_review(
            workspace,
            project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap()
}

async fn pending_contracts(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
) -> BTreeSet<(String, String, String)> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT target_path, lifecycle_stage, action_kind
             FROM coordination_action_projection
             WHERE workspace_id = ? AND invalidated_sequence IS NULL AND state = 'pending'
             ORDER BY target_path, lifecycle_stage, action_kind",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let mut contracts = BTreeSet::new();
    while let Some(row) = rows.next().await.unwrap() {
        contracts.insert((
            row.get::<String>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
        ));
    }
    contracts
}

#[tokio::test]
async fn accepted_cycle_extension_reseeds_exact_c_i_and_project_closure() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let (store, workspace, project, repository, session_id) =
        publish_parent_candidate(store, workspace, project, repository, "P02/I01/S01/C01").await;
    let result = accept_parent_candidate(&store, &workspace, &project, &repository, 901).await;
    assert_eq!(
        result.review_report.unwrap().disposition,
        PlanningReviewDispositionInput::Clean
    );
    let status = store.lifecycle_status(&workspace, &project).await.unwrap();
    assert_eq!(
        status.scope.unwrap().lifecycle_stage,
        crate::coordination::role::LifecycleStageInput::Implementation
    );
    let contracts = pending_contracts(&store, &workspace).await;
    for expected in [
        ("P02/I01/S01/C01/T02", "implementation", "implement"),
        ("P02/I01/S01/C01", "holistic_cycle_review", "review"),
        ("P02/I01", "initiative_sprawl_review", "review"),
        ("P02/I01", "semver_classification", "verify"),
        ("P02", "generated_planning_snapshot", "generate"),
        ("P02", "authorized_publication", "publish"),
    ] {
        assert!(
            contracts.contains(&(expected.0.into(), expected.1.into(), expected.2.into())),
            "missing reseeded contract {expected:?}: {contracts:?}"
        );
    }
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session.state, planning.candidate_snapshot_id,
                    planning.candidate_origin, planning.resume_stage
             FROM coordination_parent_reauthoring_projection session
             JOIN coordination_project_planning_projection planning
               ON planning.workspace_id = session.workspace_id
             WHERE session.workspace_id = ? AND session.session_id = ?",
            vec![Value::Text(workspace.to_string()), Value::Text(session_id)],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "resumed");
    assert!(row.get::<Option<String>>(1).unwrap().is_none());
    assert!(row.get::<Option<String>>(2).unwrap().is_none());
    assert!(row.get::<Option<String>>(3).unwrap().is_none());
}

#[tokio::test]
async fn accepted_sequence_initiative_and_project_extensions_follow_scope_matrix() {
    for (index, parent, new_cycle, affected_initiative) in [
        (910, "P02/I01/S01", "P02/I01/S01/C02", "P02/I01"),
        (920, "P02/I01", "P02/I01/S02/C01", "P02/I01"),
        (930, "P02", "P02/I02/S01/C01", "P02/I02"),
    ] {
        let (store, workspace, project, repository) = completed_fixture().await;
        let (store, workspace, project, repository, _) =
            publish_parent_candidate(store, workspace, project, repository, parent).await;
        accept_parent_candidate(&store, &workspace, &project, &repository, index).await;
        let contracts = pending_contracts(&store, &workspace).await;
        assert!(contracts.contains(&(
            new_cycle.to_owned(),
            "holistic_cycle_review".into(),
            "review".into()
        )));
        for (stage, action) in [
            ("initiative_sprawl_review", "review"),
            ("semver_classification", "verify"),
        ] {
            assert!(contracts.contains(&(
                affected_initiative.to_owned(),
                stage.into(),
                action.into()
            )));
        }
        for (stage, action) in [
            ("generated_planning_snapshot", "generate"),
            ("authorized_publication", "publish"),
        ] {
            assert!(contracts.contains(&("P02".into(), stage.into(), action.into())));
        }
    }
}

async fn sibling_evidence(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
) -> Vec<Vec<String>> {
    let connection = store.database.connect().unwrap();
    let mut output = Vec::new();
    for query in [
        "SELECT action_id, target_path, state, generation, COALESCE(assignment_id, ''),
                COALESCE(planning_snapshot_id, ''), COALESCE(planning_snapshot_digest, ''),
                last_sequence
         FROM coordination_action_projection
         WHERE workspace_id = ? AND target_path IN ('P02/I01/S01/C02', 'P02/I01/S01/C02/T01')
           AND invalidated_sequence IS NULL
         ORDER BY action_id",
        "SELECT assignment.assignment_id, assignment.target_path, assignment.state,
                context.context_digest
         FROM coordination_assignments assignment
         JOIN coordination_role_assignment_context context
           ON context.assignment_id = assignment.assignment_id
         WHERE assignment.workspace_id = ?
           AND assignment.target_path IN ('P02/I01/S01/C02', 'P02/I01/S01/C02/T01')
         ORDER BY assignment.assignment_id",
        "SELECT span.git_span_id, span.assignment_id, span.git_basis_id, span.head_commit
         FROM coordination_git_spans span
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = span.assignment_id
         WHERE assignment.workspace_id = ?
           AND assignment.target_path IN ('P02/I01/S01/C02', 'P02/I01/S01/C02/T01')
         ORDER BY span.git_span_id",
        "SELECT finding.finding_id, finding.assignment_id, finding.disposition,
                COALESCE(finding.invalidated_sequence, -1)
         FROM coordination_findings finding
         JOIN coordination_assignments assignment
           ON assignment.assignment_id = finding.assignment_id
         WHERE assignment.workspace_id = ?
           AND assignment.target_path IN ('P02/I01/S01/C02', 'P02/I01/S01/C02/T01')
         ORDER BY finding.finding_id",
    ] {
        let mut rows = connection
            .sql_query(query, vec![Value::Text(workspace.to_string())])
            .await
            .unwrap();
        let mut table = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            let mut values = Vec::new();
            for column in 0..row.column_count() {
                values.push(match row.get_value(column).unwrap() {
                    Value::Null => "null".into(),
                    Value::Integer(value) => value.to_string(),
                    Value::Real(value) => value.to_string(),
                    Value::Text(value) => value,
                    Value::Blob(value) => format!("{value:?}"),
                });
            }
            table.push(values.join("\u{1f}"));
        }
        output.push(table);
    }
    output
}

async fn current_existing_descendant_contracts(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
) -> BTreeSet<(String, String, String, String)> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT target_path, lifecycle_stage, action_kind, state
             FROM coordination_action_projection
             WHERE workspace_id = ?
               AND target_path IN ('P02/I01/S01/C02', 'P02/I01/S01/C02/T01')
               AND invalidated_sequence IS NULL
             ORDER BY target_path, lifecycle_stage, action_kind",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let mut contracts = BTreeSet::new();
    while let Some(row) = rows.next().await.unwrap() {
        contracts.insert((
            row.get::<String>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<String>(3).unwrap(),
        ));
    }
    contracts
}

#[tokio::test]
async fn changed_p_i_s_ancestor_inputs_invalidate_affected_descendant_closure() {
    for (index, parent, new_cycle) in [
        (935, "P02/I01/S01", "P02/I01/S01/C03"),
        (936, "P02/I01", "P02/I01/S02/C01"),
        (937, "P02", "P02/I02/S01/C01"),
    ] {
        let (store, workspace, project, repository) = completed_fixture_with_sibling_cycle().await;
        let before_descendant = sibling_evidence(&store, &workspace).await;
        let (store, workspace, project, repository, _) =
            publish_parent_candidate(store, workspace, project, repository, parent).await;
        accept_parent_candidate(&store, &workspace, &project, &repository, index).await;

        let after_descendant = sibling_evidence(&store, &workspace).await;
        assert_ne!(
            after_descendant[0], before_descendant[0],
            "{parent} revision did not invalidate descendant C02/T01 actions"
        );
        assert_eq!(
            &after_descendant[1..],
            &before_descendant[1..],
            "{parent} revision rewrote immutable descendant evidence"
        );
        assert_eq!(
            current_existing_descendant_contracts(&store, &workspace).await,
            [
                (
                    "P02/I01/S01/C02".into(),
                    "holistic_cycle_review".into(),
                    "review".into(),
                    "pending".into(),
                ),
                (
                    "P02/I01/S01/C02/T01".into(),
                    "implementation".into(),
                    "implement".into(),
                    "pending".into(),
                ),
            ]
            .into_iter()
            .collect(),
            "{parent} revision did not reseed exactly the affected existing descendant closure"
        );
        let contracts = pending_contracts(&store, &workspace).await;
        assert!(contracts.contains(&(
            new_cycle.to_owned(),
            "holistic_cycle_review".into(),
            "review".into()
        )));
        assert!(contracts.contains(&(
            "P02/I01".into(),
            "initiative_sprawl_review".into(),
            "review".into()
        )));
        assert!(contracts.contains(&(
            "P02/I01".into(),
            "semver_classification".into(),
            "verify".into()
        )));
    }
}

#[tokio::test]
async fn acceptance_preserves_unaffected_actions_git_reviews_findings_and_issues() {
    let (store, workspace, project, repository) = completed_fixture_with_sibling_cycle().await;
    let repository_identity = repository.path().join(".git").canonicalize().unwrap();
    let runtime = store
        .workspace_for_repository(&repository_identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let issue = NormalizedIssueCreate::try_from(IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![IssueCreateRowInput {
            path: "P02/I01/S01/C02/T01".into(),
            title: "Preserved sibling issue".into(),
            body: "Reconciliation does not drive issue state.".into(),
            priority: IssuePriorityInput::High,
            labels: Vec::new(),
            attributes: BTreeMap::new(),
            references: Vec::new(),
        }],
    })
    .unwrap();
    store.create_issues(&runtime, issue).await.unwrap();
    let before_evidence = sibling_evidence(&store, &workspace).await;
    let before_issues = store.issue_projection_bytes().await.unwrap();
    let (store, workspace, project, repository, _) =
        publish_parent_candidate(store, workspace, project, repository, "P02/I01/S01/C01").await;
    accept_parent_candidate(&store, &workspace, &project, &repository, 940).await;
    assert_eq!(sibling_evidence(&store, &workspace).await, before_evidence);
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before_issues);
}

#[tokio::test]
async fn acceptance_rejects_retained_open_findings_without_effect() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let (store, workspace, project, repository, candidate, _) =
        prepare_cycle_candidate_in(store, workspace, project, repository).await;
    store.publish_planning_snapshot(candidate).await.unwrap();
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (author, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    store
        .release_git_reservation(
            author.assignment_id.as_ref().unwrap(),
            crate::coordination::git_store::ReservationRelease::Completion,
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
    let mut candidate_revisions =
        snapshot_revision_paths(&store, reviewer.planning_snapshot_id.as_ref().unwrap()).await;
    let context = crate::coordination::role_tests::checkout_lifecycle_action_with_git(
        &store,
        &repository,
        reviewer.clone(),
        945,
    )
    .await;
    let report =
        changes_requested_report(&store, reviewer.planning_snapshot_id.as_ref().unwrap()).await;
    store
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
    let (author, frozen) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let corrected_parent = edit_and_publish_again(&store, &workspace, &parent).await;
    candidate_revisions.retain(|revision| revision.document() != corrected_parent.document());
    candidate_revisions.push(corrected_parent);
    let corrected = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        candidate_revisions,
    )
    .unwrap();
    store.publish_planning_snapshot(corrected).await.unwrap();
    let current_author = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap()
        .0;
    store
        .release_git_reservation(
            current_author.assignment_id.as_ref().unwrap(),
            crate::coordination::git_store::ReservationRelease::Completion,
        )
        .await
        .unwrap();
    for outcome in [SubmissionOutcome::Completed, SubmissionOutcome::Accepted] {
        store
            .transition_assignment(&workspace, &parent, author.generation, &frozen, outcome)
            .await
            .unwrap();
    }
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, reviewer.clone(), 946).await;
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
    let before = store.role_projection_bytes().await.unwrap();
    let error = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect_err("retained open finding must block acceptance");
    assert!(matches!(
        error,
        crate::coordination::lifecycle::LifecycleError::InvalidPlanningReview(reason)
            if reason.contains("open planning finding")
    ));
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
}

#[tokio::test]
async fn acceptance_rollback_retry_restart_rebuild_and_corruption_are_deterministic() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-reconciliation-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let (store, workspace, project, repository, candidate, _) =
        prepare_cycle_candidate_in(store, workspace, project, repository).await;
    store.publish_planning_snapshot(candidate).await.unwrap();
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (author, frozen) = store
        .current_action_any_role(&workspace, &parent)
        .await
        .unwrap();
    store
        .release_git_reservation(
            author.assignment_id.as_ref().unwrap(),
            crate::coordination::git_store::ReservationRelease::Completion,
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
    let context = checkout_lifecycle_action(&store, &repository, reviewer.clone(), 950).await;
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
    let before = store.role_projection_bytes().await.unwrap();
    assert!(
        with_interruption(
            MutationClassification::LifecyclePlanningSnapshotAccepted,
            InterruptionPoint::BeforeCommit,
            store.transition_structured_planning_review(
                &workspace,
                &project,
                reviewer.generation,
                &context,
                SubmissionOutcome::Accepted,
                clean_report(),
            ),
        )
        .await
        .is_err()
    );
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    assert!(
        with_interruption(
            MutationClassification::LifecyclePlanningSnapshotAccepted,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            store.transition_structured_planning_review(
                &workspace,
                &project,
                reviewer.generation,
                &context,
                SubmissionOutcome::Accepted,
                clean_report(),
            ),
        )
        .await
        .is_err()
    );
    let committed = store.role_projection_bytes().await.unwrap();
    let recovered = store
        .transition_structured_planning_review(
            &workspace,
            &project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap();
    assert_eq!(
        recovered.review_report.unwrap().disposition,
        PlanningReviewDispositionInput::Clean
    );
    assert_eq!(store.role_projection_bytes().await.unwrap(), committed);
    let changed =
        changes_requested_report(&store, reviewer.planning_snapshot_id.as_ref().unwrap()).await;
    assert!(matches!(
        store
            .transition_structured_planning_review(
                &workspace,
                &project,
                reviewer.generation,
                &context,
                SubmissionOutcome::Returned,
                changed,
            )
            .await,
        Err(crate::coordination::lifecycle::LifecycleError::ReplayConflict)
    ));
    assert_eq!(store.role_projection_bytes().await.unwrap(), committed);
    complete_project(&store, &workspace, &project, &repository).await;
    let second = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        1,
        "second generation",
    )
    .await;
    assert_eq!(
        store
            .open_parent_reauthoring(second)
            .await
            .unwrap()
            .generation()
            .get(),
        2
    );
    let stable = store.role_projection_bytes().await.unwrap();
    store.rebuild_projections().await.unwrap();
    assert_eq!(store.role_projection_bytes().await.unwrap(), stable);
    drop(store);
    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .unwrap();
    assert_eq!(reopened.role_projection_bytes().await.unwrap(), stable);
    let connection = reopened.database.connect().unwrap();
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET payload_json = json_set(
                    payload_json,
                    '$.decision.parent_reauthoring.authority.session_id',
                    '0198a2b0-e21f-7ba1-8fe9-51e43ca1b483'
                 )
             WHERE command_kind = 'planning_snapshot_accepted_with_review'",
            (),
        )
        .await
        .unwrap();
    drop(connection);
    let before_corrupt_rebuild = reopened.role_projection_bytes().await.unwrap();
    reopened
        .rebuild_projections()
        .await
        .expect_err("corrupt acceptance authority must fail closed");
    assert_eq!(
        reopened.role_projection_bytes().await.unwrap(),
        before_corrupt_rebuild
    );
    drop(reopened);
    drop(repository);
    std::fs::remove_dir_all(root).unwrap();
}
