use std::collections::BTreeSet;

use rmcp::handler::server::wrapper::Parameters;
use turso::Value;

use crate::coordination::{
    document::NormalizedPublishSnapshot,
    domain::{CommandId, LifecycleStage},
    lifecycle::{ActionRecord, LifecycleError, StoredActionKind},
    mcp::{CoordinationService, CoordinationServiceConfig, ToolError},
    parent_reauthoring_tests::{
        candidate::{add_task, edit_and_publish, edit_and_publish_again, sibling_cycle_fixture},
        checkout_reauthoring_author,
        opening::{complete_project, completed_fixture},
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_review::NormalizedPlanningReviewReport,
    request_workspace::CallerMetadata,
    role::{
        CoordinatorReopenRequest, DashboardInfo, FindingSeverityInput, LifecycleStageInput,
        PlanningReviewDispositionInput, PlanningReviewFindingInput, PlanningReviewReportInput,
        SubmissionOutcome,
    },
    role_tests::{
        PolicyRepository, checkout_lifecycle_action, checkout_lifecycle_action_with_git,
        lifecycle_store,
    },
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlanningBasis {
    id: String,
    digest: String,
}

fn service(store: CoordinationStore) -> CoordinationService {
    CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("closure service")
}

fn reopen_request(
    path: &HierarchyPath,
    expected_generation: u64,
    reason: &str,
) -> CoordinatorReopenRequest {
    CoordinatorReopenRequest {
        path: path.to_string(),
        expected_generation,
        reason: reason.into(),
    }
}

async fn reopen_through_mcp(
    service: &CoordinationService,
    repository: &PolicyRepository,
    path: &HierarchyPath,
    expected_generation: u64,
    reason: &str,
) -> crate::coordination::role::CoordinatorReopenResult {
    service
        .coordinator_reopen(
            Parameters(reopen_request(path, expected_generation, reason)),
            CallerMetadata::for_worktree(&repository.path().canonicalize().unwrap()),
        )
        .await
        .expect("public parent reopen")
        .0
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

async fn planning_basis(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    column: &str,
) -> PlanningBasis {
    let connection = store.database.connect().unwrap();
    let query = format!(
        "SELECT {column}_snapshot_id, {column}_snapshot_digest
         FROM coordination_project_planning_projection
         WHERE workspace_id = ? AND project_path = ?"
    );
    let mut rows = connection
        .sql_query(
            &query,
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    PlanningBasis {
        id: row.get::<String>(0).unwrap(),
        digest: row.get::<String>(1).unwrap(),
    }
}

async fn publish_suffix_candidate(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    parent: &HierarchyPath,
    repository: &PolicyRepository,
    direct_branches: usize,
    checked_out_author: Option<(ActionRecord, crate::coordination::domain::ContextDigest)>,
) -> (Vec<HierarchyPath>, PlanningBasis) {
    let (author, context) = match checked_out_author {
        Some(checked_out) => checked_out,
        None => checkout_reauthoring_author(store, workspace, parent, repository).await,
    };
    let mut created = Vec::new();
    let mut replacements = Vec::new();
    for _ in 0..direct_branches {
        let mut cursor = parent.clone();
        loop {
            cursor = add_task(store, workspace, repository, &author, &context, &cursor).await;
            created.push(cursor.clone());
            replacements.push(edit_and_publish(store, workspace, &cursor, 1).await);
            if cursor.kind() == EntityKind::Task {
                break;
            }
        }
    }
    replacements.push(edit_and_publish(store, workspace, parent, 2).await);
    let mut revisions = accepted_revision_paths(store, workspace, project).await;
    for replacement in replacements {
        revisions.retain(|revision| revision.document() != replacement.document());
        revisions.push(replacement);
    }
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(workspace).await.unwrap(),
        project.clone(),
        revisions,
    )
    .unwrap();
    store.publish_planning_snapshot(candidate).await.unwrap();
    (
        created,
        planning_basis(store, workspace, project, "candidate").await,
    )
}

async fn submit_author_candidate(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    parent: &HierarchyPath,
) {
    let (author, frozen) = store
        .current_action_any_role(workspace, parent)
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
                workspace,
                parent,
                author.generation,
                &frozen.context_digest,
                outcome,
            )
            .await
            .unwrap();
    }
}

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
    snapshot: &PlanningBasis,
    parent: &HierarchyPath,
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
             WHERE selection.snapshot_id = ? AND selection.entity_path = ?
             ORDER BY section.ordinal LIMIT 1",
            vec![
                Value::Text(snapshot.id.clone()),
                Value::Text(parent.to_string()),
            ],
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
                summary: "Correct the resumed parent plan".into(),
                detail: "The replacement needs a corrected parent objective before acceptance."
                    .into(),
            }],
        }),
    )
    .unwrap()
    .unwrap()
}

async fn request_correction(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    parent: &HierarchyPath,
    repository: &PolicyRepository,
    candidate: &PlanningBasis,
    checkout_index: usize,
) {
    let reviewer = store.next_action(workspace, project).await.unwrap();
    let context =
        checkout_lifecycle_action_with_git(store, repository, reviewer.clone(), checkout_index)
            .await;
    store
        .transition_structured_planning_review(
            workspace,
            project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Returned,
            changes_requested_report(store, candidate, parent).await,
        )
        .await
        .unwrap();
}

async fn complete_resumed_project(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
    checkout_base: usize,
) {
    for index in 0..64 {
        let action = match store.next_action(workspace, project).await {
            Ok(action) => action,
            Err(LifecycleError::NoEligibleAction(_)) => break,
            Err(error) => panic!("next resumed lifecycle action: {error}"),
        };
        let context =
            checkout_lifecycle_action(store, repository, action.clone(), checkout_base + index)
                .await;
        store
            .transition_assignment(
                workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .unwrap();
        if action.action != StoredActionKind::Implement {
            store
                .transition_assignment(
                    workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .unwrap();
        }
    }
    assert_eq!(
        store
            .lifecycle_status(workspace, project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        LifecycleStageInput::Complete
    );
}

async fn republish_corrected_candidate(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    parent: &HierarchyPath,
    repository: &PolicyRepository,
    prior_candidate: &PlanningBasis,
) -> PlanningBasis {
    let (_author, _context) =
        checkout_reauthoring_author(store, workspace, parent, repository).await;
    let corrected_parent = edit_and_publish_again(store, workspace, parent).await;
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_path
             FROM coordination_snapshot_revisions selection
             JOIN coordination_document_revisions revision
               ON revision.revision_id = selection.revision_id
             WHERE selection.snapshot_id = ?
             ORDER BY selection.entity_path",
            vec![Value::Text(prior_candidate.id.clone())],
        )
        .await
        .unwrap();
    let mut revisions = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        let revision = RevisionPath::parse(&row.get::<String>(0).unwrap()).unwrap();
        revisions.push(revision);
    }
    drop(rows);
    drop(connection);
    assert!(!revisions.is_empty());
    revisions.retain(|revision| revision.document() != corrected_parent.document());
    revisions.push(corrected_parent);
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(workspace).await.unwrap(),
        project.clone(),
        revisions,
    )
    .unwrap();
    store.publish_planning_snapshot(candidate).await.unwrap();
    planning_basis(store, workspace, project, "candidate").await
}

async fn accept_candidate(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
    checkout_index: usize,
) {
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
    let result = store
        .transition_structured_planning_review(
            workspace,
            project,
            reviewer.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap();
    assert_eq!(
        result.review_report.unwrap().disposition,
        PlanningReviewDispositionInput::Clean
    );
}

async fn action_contracts(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
) -> BTreeSet<(String, String, String, String)> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT target_path, lifecycle_stage, action_kind, state
             FROM coordination_action_projection
             WHERE workspace_id = ? AND invalidated_sequence IS NULL
             ORDER BY target_path, lifecycle_stage, action_kind",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let mut output = BTreeSet::new();
    while let Some(row) = rows.next().await.unwrap() {
        output.insert((
            row.get::<String>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<String>(3).unwrap(),
        ));
    }
    output
}

async fn action_row(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    path: &str,
    stage: &str,
) -> Vec<String> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT action_id, target_path, generation, role, action_kind,
                    lifecycle_stage, state, precedence, COALESCE(assignment_id, ''),
                    COALESCE(planning_snapshot_id, ''),
                    COALESCE(planning_snapshot_digest, ''), last_sequence
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND lifecycle_stage = ?
               AND invalidated_sequence IS NULL",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.into()),
                Value::Text(stage.into()),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    (0..row.column_count())
        .map(|column| match row.get_value(column).unwrap() {
            Value::Null => "null".into(),
            Value::Integer(value) => value.to_string(),
            Value::Real(value) => value.to_string(),
            Value::Text(value) => value,
            Value::Blob(value) => format!("{value:?}"),
        })
        .collect()
}

async fn immutable_history(
    store: &CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
) -> Vec<Vec<String>> {
    let connection = store.database.connect().unwrap();
    let mut output = Vec::new();
    for query in [
        "SELECT request_key, session_id, event_id, event_sequence, result_json
         FROM coordination_parent_reauthoring_receipts
         WHERE workspace_id = ? ORDER BY event_sequence",
        "SELECT snapshot_id, content_digest, published_sequence
         FROM coordination_planning_snapshots
         WHERE workspace_id = ? ORDER BY published_sequence",
        "SELECT evidence_id, snapshot_id, disposition, recorded_sequence,
                COALESCE(invalidated_sequence, -1)
         FROM coordination_planning_review_evidence
         WHERE workspace_id = ? ORDER BY recorded_sequence",
        "SELECT action_id, generation, state, last_sequence
         FROM coordination_action_projection
         WHERE workspace_id = ? AND lifecycle_stage IN (
             'generated_planning_snapshot', 'authorized_publication'
         ) ORDER BY lifecycle_stage, generation",
    ] {
        let mut rows = connection
            .sql_query(query, vec![Value::Text(workspace.to_string())])
            .await
            .unwrap();
        let mut table = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            let values = (0..row.column_count())
                .map(|column| match row.get_value(column).unwrap() {
                    Value::Null => "null".into(),
                    Value::Integer(value) => value.to_string(),
                    Value::Real(value) => value.to_string(),
                    Value::Text(value) => value,
                    Value::Blob(value) => format!("{value:?}"),
                })
                .collect::<Vec<String>>();
            table.push(values.join("\u{1f}"));
        }
        output.push(table);
    }
    output
}

fn tool_failure(
    result: Result<rmcp::Json<crate::coordination::role::CoordinatorReopenResult>, ToolError>,
) -> crate::coordination::mcp::ToolFailure {
    match result {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("reopen unexpectedly succeeded"),
    }
}

#[tokio::test]
async fn public_cycle_reopen_appends_task_and_republishes_to_complete() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let service = service(store.clone());
    let opened = reopen_through_mcp(&service, &repository, &parent, 0, "add reviewed task").await;
    assert_eq!(opened.generation, 1);

    let (created, first_candidate) =
        publish_suffix_candidate(&store, &workspace, &project, &parent, &repository, 1, None).await;
    assert_eq!(
        created,
        [HierarchyPath::parse("P02/I01/S01/C01/T02").unwrap()]
    );

    let exact_retry =
        reopen_through_mcp(&service, &repository, &parent, 0, "add reviewed task").await;
    assert_eq!(exact_retry, opened);
    let before_changed = store.role_projection_bytes().await.unwrap();
    let changed = tool_failure(
        service
            .coordinator_reopen(
                Parameters(reopen_request(&parent, 0, "changed reopen intent")),
                CallerMetadata::for_worktree(&repository.path().canonicalize().unwrap()),
            )
            .await,
    );
    assert_eq!(changed.code, "stale_generation");
    assert_eq!(store.role_projection_bytes().await.unwrap(), before_changed);

    submit_author_candidate(&store, &workspace, &parent).await;
    request_correction(
        &store,
        &workspace,
        &project,
        &parent,
        &repository,
        &first_candidate,
        1001,
    )
    .await;
    let corrected = republish_corrected_candidate(
        &store,
        &workspace,
        &project,
        &parent,
        &repository,
        &first_candidate,
    )
    .await;
    assert_ne!(corrected, first_candidate);
    submit_author_candidate(&store, &workspace, &parent).await;
    accept_candidate(&store, &workspace, &project, &repository, 1002).await;
    complete_resumed_project(&store, &workspace, &project, &repository, 1010).await;

    assert_eq!(
        planning_basis(&store, &workspace, &project, "accepted").await,
        corrected
    );
    let contracts = action_contracts(&store, &workspace).await;
    for expected in [
        ("P02/I01/S01/C01/T02", "implementation", "implement"),
        ("P02/I01/S01/C01/T02", "task_review", "review"),
        ("P02/I01/S01/C01", "holistic_cycle_review", "review"),
        ("P02/I01", "initiative_sprawl_review", "review"),
        ("P02/I01", "semver_classification", "verify"),
        ("P02", "generated_planning_snapshot", "generate"),
        ("P02", "authorized_publication", "publish"),
    ] {
        assert!(contracts.contains(&(
            expected.0.into(),
            expected.1.into(),
            expected.2.into(),
            "accepted".into(),
        )));
    }
}

#[tokio::test]
async fn public_sequence_initiative_and_project_reopen_complete_valid_suffixes() {
    for (index, parent_text, branch_count, expected_tasks) in [
        (1100, "P02/I01/S01", 1, vec!["P02/I01/S01/C02/T01"]),
        (1200, "P02/I01", 1, vec!["P02/I01/S02/C01/T01"]),
        (
            1300,
            "P02",
            2,
            vec!["P02/I02/S01/C01/T01", "P02/I03/S01/C01/T01"],
        ),
    ] {
        let (store, workspace, project, repository) = completed_fixture().await;
        let parent = HierarchyPath::parse(parent_text).unwrap();
        let service = service(store.clone());
        let opened =
            reopen_through_mcp(&service, &repository, &parent, 0, "extend complete parent").await;
        assert_eq!(opened.generation, 1);

        let cursor_before_escape = store.workspace_cursor(&workspace).await.unwrap();
        let checked_out_author = if parent.kind() == EntityKind::Sequence {
            let (author, context) =
                checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
            let existing_cycle = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
            let before_escape = store.role_projection_bytes().await.unwrap();
            assert!(matches!(
                super::resolve_reauthoring_create_authorization(
                    &store,
                    &workspace,
                    &repository,
                    &author,
                    &context,
                    &existing_cycle,
                )
                .await,
                Err(LifecycleError::AuthorizationDenied(_))
            ));
            assert_eq!(
                store.workspace_cursor(&workspace).await.unwrap(),
                cursor_before_escape
            );
            assert_eq!(store.role_projection_bytes().await.unwrap(), before_escape);
            Some((author, context))
        } else {
            None
        };

        let (created, candidate) = publish_suffix_candidate(
            &store,
            &workspace,
            &project,
            &parent,
            &repository,
            branch_count,
            checked_out_author,
        )
        .await;
        for task in &expected_tasks {
            assert!(created.contains(&HierarchyPath::parse(task).unwrap()));
        }
        submit_author_candidate(&store, &workspace, &parent).await;
        accept_candidate(&store, &workspace, &project, &repository, index).await;
        complete_resumed_project(&store, &workspace, &project, &repository, index + 10).await;
        assert_eq!(
            planning_basis(&store, &workspace, &project, "accepted").await,
            candidate
        );
        let contracts = action_contracts(&store, &workspace).await;
        for task in expected_tasks {
            assert!(contracts.contains(&(
                task.into(),
                "task_review".into(),
                "review".into(),
                "accepted".into(),
            )));
        }
        assert_eq!(
            store
                .lifecycle_status(&workspace, &project)
                .await
                .unwrap()
                .scope
                .unwrap()
                .lifecycle_stage,
            LifecycleStageInput::Complete
        );
    }
}

#[tokio::test]
async fn child_reopen_preserves_pending_sibling_and_repeated_generation_history() {
    let (store, workspace, project, repository) = sibling_cycle_fixture().await;
    loop {
        let action = store.next_action(&workspace, &project).await.unwrap();
        if action.target_path.to_string() == "P02/I01/S01/C02"
            && action.stage == LifecycleStage::HolisticCycleReview
        {
            break;
        }
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), 1400).await;
        store
            .transition_assignment(
                &workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .unwrap();
        if action.action != StoredActionKind::Implement {
            store
                .transition_assignment(
                    &workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .unwrap();
        }
    }
    let sibling_before = action_row(
        &store,
        &workspace,
        "P02/I01/S01/C02",
        "holistic_cycle_review",
    )
    .await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let first_service = service(store.clone());
    reopen_through_mcp(
        &first_service,
        &repository,
        &parent,
        0,
        "extend completed sibling",
    )
    .await;
    let (_created, candidate) =
        publish_suffix_candidate(&store, &workspace, &project, &parent, &repository, 1, None).await;
    submit_author_candidate(&store, &workspace, &parent).await;
    accept_candidate(&store, &workspace, &project, &repository, 1401).await;
    assert_eq!(
        action_row(
            &store,
            &workspace,
            "P02/I01/S01/C02",
            "holistic_cycle_review"
        )
        .await,
        sibling_before
    );
    complete_resumed_project(&store, &workspace, &project, &repository, 1410).await;
    assert_eq!(
        planning_basis(&store, &workspace, &project, "accepted").await,
        candidate
    );

    let history_before = immutable_history(&store, &workspace).await;
    let second_service = service(store.clone());
    let second = reopen_through_mcp(
        &second_service,
        &repository,
        &parent,
        1,
        "extend completed cycle again",
    )
    .await;
    assert_eq!(second.generation, 2);
    let history_after = immutable_history(&store, &workspace).await;
    assert_eq!(&history_after[1..], &history_before[1..]);
    assert_eq!(
        &history_after[0][..history_before[0].len()],
        &history_before[0]
    );

    let before_conflict = store.role_projection_bytes().await.unwrap();
    let sibling = HierarchyPath::parse("P02/I01/S01/C02").unwrap();
    let conflict = tool_failure(
        second_service
            .coordinator_reopen(
                Parameters(reopen_request(&sibling, 0, "conflicting sibling session")),
                CallerMetadata::for_worktree(&repository.path().canonicalize().unwrap()),
            )
            .await,
    );
    assert_eq!(conflict.code, "coordination_rejected");
    assert!(conflict.retryable);
    assert_eq!(
        store.role_projection_bytes().await.unwrap(),
        before_conflict
    );
}

#[tokio::test]
async fn active_replanning_and_preexisting_tool_contracts_remain_compatible() {
    let (store, workspace, project, repository) = lifecycle_store().await;
    let initial_review = store.next_action(&workspace, &project).await.unwrap();
    let initial_context =
        checkout_lifecycle_action(&store, &repository, initial_review.clone(), 1500).await;
    for outcome in [SubmissionOutcome::Completed, SubmissionOutcome::Accepted] {
        store
            .transition_assignment(
                &workspace,
                &project,
                initial_review.generation,
                &initial_context,
                outcome,
            )
            .await
            .unwrap();
    }
    let task = HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap();
    let replacement = edit_and_publish(&store, &workspace, &task, 2).await;
    let mut revisions = accepted_revision_paths(&store, &workspace, &project).await;
    revisions.retain(|revision| revision.document() != replacement.document());
    revisions.push(replacement);
    let command = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        revisions,
    )
    .unwrap();
    store.publish_planning_snapshot(command).await.unwrap();
    assert_eq!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        LifecycleStageInput::PlanningReview
    );
    accept_candidate(&store, &workspace, &project, &repository, 1501).await;
    assert_eq!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        LifecycleStageInput::Implementation
    );
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ?",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        0
    );
    complete_project(&store, &workspace, &project, &repository).await;
}
