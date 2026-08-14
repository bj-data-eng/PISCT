use super::{
    bootstrap_tests::canonical_project,
    domain::{ContextDigest, WorkspaceId},
    lifecycle::{
        PlanningReviewReducerCheckpoint, RoleLedgerReadCheckpoint, StoredAssignmentState,
        SubmissionReceiptTestCorruption, causal_allocation_authority_query_count_for_test,
        corrupt_latest_structured_review_result_for_test,
        corrupt_latest_submission_receipt_for_test, planning_review_retry_key, read_role_events,
        reset_causal_allocation_authority_query_count_for_test, with_planning_review_checkpoint,
        with_role_ledger_read_checkpoint,
    },
    path::HierarchyPath,
    planning_review::NormalizedPlanningReviewReport,
    review_status::read_review_status,
    role::{
        FindingSeverityInput, PlanningReviewDispositionInput, PlanningReviewFindingInput,
        PlanningReviewReportInput, ReviewPageInput, ReviewRecordStateInput, SubmissionOutcome,
    },
    role_tests::{
        checkout_lifecycle_action, lifecycle_store, lifecycle_store_isolated,
        reserve_lifecycle_git_assignment,
    },
    transaction_boundary::StoreSql as _,
};
use turso::Value;

use tokio::time::{Duration, timeout};

#[test]
fn structured_review_retry_key_uses_exact_domain_framing() {
    let workspace = WorkspaceId::parse("0198a2b0-e21f-7ba1-8fe9-51e43ca1b483")
        .expect("canonical workspace UUID");
    let path = HierarchyPath::parse("P07/I03/S08/C02/T09").expect("canonical assignment path");
    let context = ContextDigest::parse(
        "sha256:f09e172203f48bad7c64bf1ffaf4c3d2de8f5328fc663ec4e5cafb2511de461f",
    )
    .expect("canonical context digest");

    assert_eq!(
        planning_review_retry_key(&workspace, &path, 0x0102_0304_0506_0708, &context),
        "sha256:8d050417ae9c2312e8622ffc938c113218521311f1cc80e19f051f4a5278d58d"
    );
}

fn clean_report() -> NormalizedPlanningReviewReport {
    NormalizedPlanningReviewReport::for_submission(
        super::domain::LifecycleStage::PlanningReview,
        SubmissionOutcome::Accepted,
        None,
        Some(PlanningReviewReportInput {
            disposition: PlanningReviewDispositionInput::Clean,
            findings: Vec::new(),
        }),
    )
    .expect("valid clean report")
    .expect("present clean report")
}

#[tokio::test]
async fn role_event_decode_batches_causal_allocation_authority_queries() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 719).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap();
    let connection = store.database.connect().expect("receipt count connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_role_events
             WHERE command_kind IN (
                 'assignment_submitted',
                 'planning_snapshot_returned_with_review',
                 'planning_snapshot_accepted_with_review',
                 'boundary_review_accepted'
             )",
            Vec::<Value>::new(),
        )
        .await
        .expect("receipt count query");
    let receipt_count = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap();
    assert!(receipt_count > 0, "fixture must contain a receipt event");

    reset_causal_allocation_authority_query_count_for_test();
    read_role_events(&store.database)
        .await
        .expect("valid role ledger");
    assert_eq!(
        causal_allocation_authority_query_count_for_test(),
        1,
        "one set-based causal authority query must validate any receipt-event count"
    );
}

#[tokio::test]
async fn role_event_read_keeps_causal_authority_and_receipt_event_in_one_snapshot() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 720).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("planning review assignment completes before its decision");
    let before = read_role_events(&store.database)
        .await
        .expect("pre-write role ledger")
        .len();
    let checkpoint = RoleLedgerReadCheckpoint::new();
    let reader_checkpoint = checkpoint.clone();
    let reader_database = store.database.clone();
    let reader = tokio::spawn(async move {
        with_role_ledger_read_checkpoint(reader_checkpoint, read_role_events(&reader_database))
            .await
    });
    timeout(Duration::from_secs(5), checkpoint.reached())
        .await
        .expect("reader reached the causal-authority checkpoint");

    store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect("atomic receipt writer commits during the read");
    checkpoint.resume();

    let snapshot = timeout(Duration::from_secs(5), reader)
        .await
        .expect("snapshot reader completed")
        .expect("snapshot reader task")
        .expect("coherent pre-write role ledger");
    assert_eq!(
        snapshot.len(),
        before,
        "the in-flight reader must retain its pre-write snapshot"
    );
    assert_eq!(
        read_role_events(&store.database)
            .await
            .expect("post-write role ledger")
            .len(),
        before + 1,
        "the next read must observe the newly committed valid receipt event"
    );
}

#[tokio::test]
async fn cancelled_role_event_snapshot_releases_writer_without_lock_leakage() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 721).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("planning review assignment completes before cancellation");

    let checkpoint = RoleLedgerReadCheckpoint::new();
    let reader_checkpoint = checkpoint.clone();
    let reader_database = store.database.clone();
    let reader = tokio::spawn(async move {
        with_role_ledger_read_checkpoint(reader_checkpoint, read_role_events(&reader_database))
            .await
    });
    timeout(Duration::from_secs(5), checkpoint.reached())
        .await
        .expect("reader reached the cancellation checkpoint");
    reader.abort();
    assert!(
        reader
            .await
            .expect_err("reader cancellation")
            .is_cancelled(),
        "the paused reader must be cancelled"
    );

    timeout(
        Duration::from_secs(5),
        store.transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        ),
    )
    .await
    .expect("writer was not blocked by the cancelled read snapshot")
    .expect("atomic writer commits after reader cancellation");
    read_role_events(&store.database)
        .await
        .expect("post-cancellation role ledger is valid");
}

#[tokio::test]
async fn failed_role_event_snapshot_rolls_back_and_releases_writer() {
    let (store, _workspace_id, _project, _repository) = lifecycle_store().await;
    let connection = store.database.connect().expect("corruption connection");
    let mut rows = connection
        .sql_query(
            "SELECT sequence, command_digest FROM coordination_role_events
             ORDER BY sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("latest role event query");
    let row = rows.next().await.unwrap().expect("latest role event");
    let sequence = row.get::<i64>(0).expect("latest sequence");
    let original_digest = row.get::<String>(1).expect("original digest");
    let mut trigger_rows = connection
        .sql_query(
            "SELECT sql FROM sqlite_schema
             WHERE type = 'trigger' AND name = 'coordination_role_events_no_update'",
            Vec::<Value>::new(),
        )
        .await
        .expect("append-only trigger query");
    let trigger_sql = trigger_rows
        .next()
        .await
        .unwrap()
        .expect("append-only trigger")
        .get::<String>(0)
        .expect("append-only trigger SQL");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("open test-only corruption boundary");
    connection
        .sql_execute(
            "UPDATE coordination_role_events SET command_digest = ? WHERE sequence = ?",
            vec![
                Value::Text("corrupt-digest".into()),
                Value::Integer(sequence),
            ],
        )
        .await
        .expect("install role event corruption");

    assert!(
        read_role_events(&store.database).await.is_err(),
        "corrupt role ledger must fail its snapshot read"
    );
    timeout(
        Duration::from_secs(5),
        connection.sql_execute(
            "UPDATE coordination_role_events SET command_digest = ? WHERE sequence = ?",
            vec![Value::Text(original_digest), Value::Integer(sequence)],
        ),
    )
    .await
    .expect("rollback failure leaked a read lock")
    .expect("restore role event digest");
    connection
        .sql_execute_batch(trigger_sql)
        .await
        .expect("restore append-only trigger");
    read_role_events(&store.database)
        .await
        .expect("restored role ledger is valid");
}

async fn changes_requested_report(
    store: &super::store::CoordinationStore,
    snapshot_id: &super::domain::PlanningSnapshotId,
    summary: &str,
) -> NormalizedPlanningReviewReport {
    let connection = store.database.connect().expect("fixture connection");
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
        .expect("fixture target query");
    let row = rows
        .next()
        .await
        .expect("fixture row read")
        .expect("candidate section");
    NormalizedPlanningReviewReport::for_submission(
        super::domain::LifecycleStage::PlanningReview,
        SubmissionOutcome::Returned,
        None,
        Some(PlanningReviewReportInput {
            disposition: PlanningReviewDispositionInput::ChangesRequested,
            findings: vec![PlanningReviewFindingInput {
                revision_path: row.get::<String>(0).expect("revision path"),
                section_id: row.get::<String>(1).expect("section identity"),
                severity: FindingSeverityInput::High,
                summary: summary.into(),
                detail: "The selected section contradicts its stated invariant.".into(),
            }],
        }),
    )
    .expect("valid changes-requested report")
    .expect("present changes-requested report")
}

async fn report_row_counts(
    store: &super::store::CoordinationStore,
) -> (u64, u64, u64, u64, u64, u64, u64, u64) {
    let connection = store.database.connect().expect("count connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_role_events),
                (SELECT COUNT(*) FROM coordination_planning_review_evidence),
                (SELECT COUNT(*) FROM coordination_findings),
                (SELECT COUNT(*) FROM coordination_planning_review_report_findings),
                (SELECT COUNT(*) FROM coordination_git_worktrees
                 WHERE active_assignment_id IS NOT NULL),
                (SELECT COUNT(*) FROM coordination_action_projection),
                (SELECT COUNT(*) FROM coordination_lifecycle_decisions),
                (SELECT COALESCE(MAX(last_workspace_sequence), 0)
                 FROM coordination_role_projection_metadata)",
            Vec::<Value>::new(),
        )
        .await
        .expect("count query");
    let row = rows
        .next()
        .await
        .expect("count row read")
        .expect("count row");
    (
        u64::try_from(row.get::<i64>(0).expect("event count")).expect("event count domain"),
        u64::try_from(row.get::<i64>(1).expect("evidence count")).expect("evidence count domain"),
        u64::try_from(row.get::<i64>(2).expect("finding count")).expect("finding count domain"),
        u64::try_from(row.get::<i64>(3).expect("link count")).expect("link count domain"),
        u64::try_from(row.get::<i64>(4).expect("reservation count"))
            .expect("reservation count domain"),
        u64::try_from(row.get::<i64>(5).expect("action count")).expect("action count domain"),
        u64::try_from(row.get::<i64>(6).expect("lifecycle count")).expect("lifecycle count domain"),
        u64::try_from(row.get::<i64>(7).expect("role cursor")).expect("role cursor domain"),
    )
}

#[tokio::test]
#[cfg(any())]
async fn parent_candidate_structured_return_retries_and_rebuilds_with_session_binding() {
    let (store, workspace, project, repository, _session_id) =
        super::parent_reauthoring_tests::review::enter_candidate_review().await;
    let reviewer = store.next_action(&workspace, &project).await.unwrap();
    let context = crate::coordination::role_tests::checkout_lifecycle_action_with_git(
        &store,
        &repository,
        reviewer.clone(),
        805,
    )
    .await;
    let report = changes_requested_report(
        &store,
        reviewer.planning_snapshot_id.as_ref().unwrap(),
        "Correct the parent replacement",
    )
    .await;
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
    let committed = store.role_projection_bytes().await.unwrap();
    store.rebuild_projections().await.unwrap();
    assert_eq!(store.role_projection_bytes().await.unwrap(), committed);
}

#[tokio::test]
async fn structured_review_event_commits_report_and_reconciliation_atomically() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 701).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("planning review completion");
    let result = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect("atomic clean decision");

    let receipt = result.review_report.expect("structured receipt");
    assert_eq!(receipt.disposition, PlanningReviewDispositionInput::Clean);
    assert!(receipt.finding_ids.is_empty());
    assert_eq!(report_row_counts(&store).await.1, 1);
    let child_scope = HierarchyPath::parse("P02/I01").expect("selected descendant scope");
    let child_status = read_review_status(
        &store.database,
        &workspace_id,
        &child_scope,
        ReviewPageInput::default(),
    )
    .await
    .expect("authored clean descendant status");
    assert_eq!(child_status.review_records.evidence.items.len(), 1);
    assert_eq!(
        child_status.review_records.evidence.items[0].state,
        ReviewRecordStateInput::Current
    );
    assert_eq!(
        child_status.review_records.evidence.items[0].evidence_id,
        receipt.evidence_id
    );
    let next = store
        .next_action(&workspace_id, &project)
        .await
        .expect("post-acceptance implementation action");
    assert_eq!(next.state, StoredAssignmentState::Pending);
}

#[tokio::test]
async fn structured_review_retry_recovers_exact_receipt_before_state_validation() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 702).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("planning review completion");
    let first = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect("first clean decision");
    let counts = report_row_counts(&store).await;
    let retried = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect("exact retry after assignment changed state");

    assert_eq!(retried, first);
    assert_eq!(report_row_counts(&store).await, counts);

    let (returned_store, returned_workspace, returned_project, returned_repository) =
        lifecycle_store().await;
    let returned_action = returned_store
        .next_action(&returned_workspace, &returned_project)
        .await
        .expect("returned planning review action");
    let returned_context = checkout_lifecycle_action(
        &returned_store,
        &returned_repository,
        returned_action.clone(),
        712,
    )
    .await;
    let (_, frozen) = returned_store
        .current_action_for_request(
            &returned_workspace,
            &returned_project,
            returned_action.generation,
            &returned_context,
        )
        .await
        .expect("returned checked-out review");
    reserve_lifecycle_git_assignment(
        &returned_store,
        &returned_repository,
        &returned_action,
        &frozen,
    )
    .await;
    let snapshot_id = returned_action
        .planning_snapshot_id
        .as_ref()
        .expect("returned snapshot identity");
    returned_store
        .transition_structured_planning_review(
            &returned_workspace,
            &returned_project,
            returned_action.generation,
            &returned_context,
            SubmissionOutcome::Returned,
            changes_requested_report(&returned_store, snapshot_id, "First issue").await,
        )
        .await
        .expect("first changes-requested decision");
    let returned_counts = report_row_counts(&returned_store).await;
    let error = returned_store
        .transition_structured_planning_review(
            &returned_workspace,
            &returned_project,
            returned_action.generation,
            &returned_context,
            SubmissionOutcome::Returned,
            changes_requested_report(&returned_store, snapshot_id, "Changed issue").await,
        )
        .await
        .expect_err("changed request under occupied retry key");
    assert!(matches!(
        error,
        super::lifecycle::LifecycleError::StaleContext
    ));
    assert_eq!(report_row_counts(&returned_store).await, returned_counts);
}

#[tokio::test]
async fn structured_review_retry_uses_the_historical_allocation_cursor_after_later_allocation() {
    for outcome in [SubmissionOutcome::Accepted, SubmissionOutcome::Returned] {
        let root = std::env::temp_dir().join(format!(
            "surgeist-agent-planning-historical-cursor-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let database = root.join("coordination.db");
        let (store, workspace_id, project, repository) = lifecycle_store_isolated(&database).await;
        let action = store.next_action(&workspace_id, &project).await.unwrap();
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), 715).await;
        let report = if outcome == SubmissionOutcome::Accepted {
            store
                .transition_assignment(
                    &workspace_id,
                    &project,
                    action.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await
                .unwrap();
            clean_report()
        } else {
            let (_, frozen) = store
                .current_action_for_request(&workspace_id, &project, action.generation, &context)
                .await
                .unwrap();
            reserve_lifecycle_git_assignment(&store, &repository, &action, &frozen).await;
            changes_requested_report(
                &store,
                action.planning_snapshot_id.as_ref().unwrap(),
                "Historical allocation retry",
            )
            .await
        };
        let committed = store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report.clone(),
            )
            .await
            .unwrap();
        let committed_bytes = serde_json::to_vec(&committed).unwrap();
        let historical_cursor = committed.workspace_cursor;
        let canonical_repository = repository.path().join(".git").canonicalize().unwrap();
        canonical_project(
            &store,
            canonical_repository.to_str().unwrap(),
            "Later unrelated project",
            historical_cursor,
        )
        .await;
        assert_eq!(
            store.workspace_cursor(&workspace_id).await.unwrap(),
            historical_cursor + 1
        );

        let live_retry = store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report.clone(),
            )
            .await
            .expect("historical retry after later allocation");
        assert_eq!(serde_json::to_vec(&live_retry).unwrap(), committed_bytes);
        drop(store);
        let store = super::store::CoordinationStore::open_isolated(&database)
            .await
            .expect("historical cursor receipt restarts");
        let restarted_retry = store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report.clone(),
            )
            .await
            .expect("historical retry after restart");
        assert_eq!(
            serde_json::to_vec(&restarted_retry).unwrap(),
            committed_bytes
        );
        store
            .rebuild_projections()
            .await
            .expect("historical cursor rebuild");
        let replayed_retry = store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report,
            )
            .await
            .expect("historical retry after rebuild");
        assert_eq!(
            serde_json::to_vec(&replayed_retry).unwrap(),
            committed_bytes
        );
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[tokio::test]
async fn structured_review_retry_uses_causal_cursor_when_later_event_id_sorts_first() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-agent-planning-causal-cursor-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("coordination.db");
    let (store, workspace_id, project, repository) = lifecycle_store_isolated(&database).await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 717).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    let report = clean_report();
    let committed = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            report.clone(),
        )
        .await
        .unwrap();
    let committed_bytes = serde_json::to_vec(&committed).unwrap();
    let canonical_repository = repository.path().join(".git").canonicalize().unwrap();
    for index in 0_u64..64 {
        canonical_project(
            &store,
            canonical_repository.to_str().unwrap(),
            &format!("Later unrelated project {index}"),
            committed.workspace_cursor + index,
        )
        .await;
    }

    let connection = store.database.connect().expect("causal cursor connection");
    let mut allocation_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("allocation history count query");
    assert!(
        allocation_rows
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<i64>(0)
            .unwrap()
            >= 64,
        "fixture must exercise a high allocation-history partition"
    );
    let mut receipt_rows = connection
        .sql_query(
            "SELECT command_digest, historical_allocation_source,
                    historical_allocation_event_sequence
             FROM coordination_role_events
             WHERE workspace_id = ?
               AND command_kind = 'planning_snapshot_accepted_with_review'
             ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("receipt digest query");
    let receipt_digest = receipt_rows
        .next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap();
    let mut receipt_authority = connection
        .sql_query(
            "SELECT historical_allocation_source, historical_allocation_event_sequence
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_digest = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt_digest.clone()),
            ],
        )
        .await
        .expect("receipt allocation authority query");
    let receipt_authority = receipt_authority.next().await.unwrap().unwrap();
    assert_eq!(receipt_authority.get::<String>(0).unwrap(), "core");
    let allocation_sequence = receipt_authority.get::<i64>(1).unwrap();
    let mut allocation_event = connection
        .sql_query(
            "SELECT event_id, incarnation FROM coordination_events
             WHERE sequence = ? AND workspace_id = ?",
            vec![
                Value::Integer(allocation_sequence),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await
        .expect("causal allocation event query");
    let allocation_event = allocation_event.next().await.unwrap().unwrap();
    let allocation_event_id = allocation_event.get::<String>(0).unwrap();
    let allocation_incarnation = allocation_event.get::<String>(1).unwrap();
    let mut plan_rows = connection
        .sql_query(
            "EXPLAIN QUERY PLAN
             SELECT role.event_id, role.command_kind, role.payload_json
             FROM coordination_role_events AS role
             WHERE role.workspace_id = ? AND role.command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt_digest),
            ],
        )
        .await
        .expect("receipt lookup query plan");
    let mut plan = Vec::new();
    while let Some(row) = plan_rows.next().await.unwrap() {
        plan.push(row.get::<String>(3).unwrap());
    }
    assert!(
        plan.iter().any(|step| {
            step.contains("coordination_role_events")
                && step.contains("workspace_id")
                && step.contains("command_digest")
        }),
        "receipt lookup did not use its unique exact key: {plan:?}"
    );
    assert!(
        plan.iter()
            .all(|step| !step.contains("coordination_allocation_history")),
        "receipt lookup still scans allocation history: {plan:?}"
    );
    let mut allocation_plan_rows = connection
        .sql_query(
            "EXPLAIN QUERY PLAN
             SELECT COUNT(*), MAX(cursor)
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND event_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(allocation_incarnation),
                Value::Text(allocation_event_id),
            ],
        )
        .await
        .expect("allocation authority query plan");
    let mut allocation_plan = Vec::new();
    while let Some(row) = allocation_plan_rows.next().await.unwrap() {
        allocation_plan.push(row.get::<String>(3).unwrap());
    }
    assert!(
        allocation_plan
            .iter()
            .any(|step| step.contains("coordination_allocation_event_cursor")),
        "allocation authority lookup did not use its causal index: {allocation_plan:?}"
    );
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_role_events_no_update;
             UPDATE coordination_role_events
             SET event_id = 'ffffffff-ffff-7fff-bfff-ffffffffffff'
             WHERE workspace_id = (SELECT workspace_id FROM coordination_role_events
                                    WHERE command_kind = 'planning_snapshot_accepted_with_review'
                                    ORDER BY sequence DESC LIMIT 1)
               AND command_kind = 'planning_snapshot_accepted_with_review';
             CREATE TRIGGER coordination_role_events_no_update
             BEFORE UPDATE ON coordination_role_events
             BEGIN
                 SELECT RAISE(ABORT, 'coordination role events are append-only');
             END;",
        )
        .await
        .expect("install UUID lexical-order counterexample");

    let live_retry = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            report.clone(),
        )
        .await
        .expect("causal historical retry");
    assert_eq!(serde_json::to_vec(&live_retry).unwrap(), committed_bytes);
    drop(store);

    let store = super::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("causal historical receipt restarts");
    store
        .rebuild_projections()
        .await
        .expect("causal historical cursor rebuild");
    let replayed_retry = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            report,
        )
        .await
        .expect("causal historical retry after rebuild");
    assert_eq!(
        serde_json::to_vec(&replayed_retry).unwrap(),
        committed_bytes
    );
    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn structured_review_retry_rejects_a_coherent_nonhistorical_cursor_without_mutation() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-agent-planning-wrong-historical-cursor-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("coordination.db");
    let (store, workspace_id, project, repository) = lifecycle_store_isolated(&database).await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 716).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap();
    let historical_cursor = store.workspace_cursor(&workspace_id).await.unwrap();
    let canonical_repository = repository.path().join(".git").canonicalize().unwrap();
    canonical_project(
        &store,
        canonical_repository.to_str().unwrap(),
        "Later cursor authority",
        historical_cursor,
    )
    .await;
    corrupt_latest_submission_receipt_for_test(
        &store.database,
        "planning_snapshot_accepted_with_review",
        SubmissionReceiptTestCorruption::HistoricalCursorSubstitution,
    )
    .await
    .unwrap();
    let before = store.role_projection_bytes().await.unwrap();
    assert!(
        store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                SubmissionOutcome::Accepted,
                clean_report(),
            )
            .await
            .is_err()
    );
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    assert!(store.rebuild_projections().await.is_err());
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    drop(store);
    assert!(
        super::store::CoordinationStore::open_isolated(&database)
            .await
            .is_err()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn structured_review_rebuild_validates_receipt_links_and_bindings() {
    let (store, workspace_id, project, repository) = lifecycle_store().await;
    let action = store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 703).await;
    let (_, frozen) = store
        .current_action_for_request(&workspace_id, &project, action.generation, &context)
        .await
        .expect("checked-out planning review");
    reserve_lifecycle_git_assignment(&store, &repository, &action, &frozen).await;
    let report = changes_requested_report(
        &store,
        action
            .planning_snapshot_id
            .as_ref()
            .expect("planning snapshot identity"),
        "Frozen candidate issue",
    )
    .await;
    store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
            report,
        )
        .await
        .expect("changes-requested decision");
    let stable = store
        .role_projection_bytes()
        .await
        .expect("stable role projection");
    store
        .rebuild_projections()
        .await
        .expect("strict valid replay");
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("replayed role projection"),
        stable
    );

    corrupt_latest_structured_review_result_for_test(&store.database)
        .await
        .expect("corrupt receipt binding");
    let before_failed_rebuild = store
        .role_projection_bytes()
        .await
        .expect("projection before corrupt replay");
    let error = store
        .rebuild_projections()
        .await
        .expect_err("corrupt receipt must fail closed");
    assert!(error.to_string().contains("receipt") || error.to_string().contains("result"));
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("projection after rejected rebuild"),
        before_failed_rebuild
    );
}

#[tokio::test]
async fn planning_canonical_submission_receipt_corruption_fails_live_restart_and_rebuild() {
    for (outcome, command_kind, corruption) in [
        (
            SubmissionOutcome::Accepted,
            "planning_snapshot_accepted_with_review",
            SubmissionReceiptTestCorruption::NestedReceipt,
        ),
        (
            SubmissionOutcome::Returned,
            "planning_snapshot_returned_with_review",
            SubmissionReceiptTestCorruption::CanonicalSubstitution,
        ),
    ] {
        let (store, workspace_id, project, repository) = lifecycle_store().await;
        let action = store.next_action(&workspace_id, &project).await.unwrap();
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), 713).await;
        let report = if outcome == SubmissionOutcome::Accepted {
            store
                .transition_assignment(
                    &workspace_id,
                    &project,
                    action.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await
                .unwrap();
            clean_report()
        } else {
            let (_, frozen) = store
                .current_action_for_request(&workspace_id, &project, action.generation, &context)
                .await
                .unwrap();
            reserve_lifecycle_git_assignment(&store, &repository, &action, &frozen).await;
            changes_requested_report(
                &store,
                action.planning_snapshot_id.as_ref().unwrap(),
                "Canonical receipt corruption",
            )
            .await
        };
        store
            .transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report.clone(),
            )
            .await
            .unwrap();
        corrupt_latest_submission_receipt_for_test(&store.database, command_kind, corruption)
            .await
            .unwrap();
        let before = store.role_projection_bytes().await.unwrap();
        assert!(
            store
                .transition_structured_planning_review(
                    &workspace_id,
                    &project,
                    action.generation,
                    &context,
                    outcome,
                    report,
                )
                .await
                .is_err(),
            "live retry admitted {outcome:?} receipt corruption"
        );
        assert_eq!(store.role_projection_bytes().await.unwrap(), before);
        assert!(store.rebuild_projections().await.is_err());
        assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    }

    let root = std::env::temp_dir().join(format!(
        "surgeist-agent-planning-receipt-startup-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("coordination.db");
    let (store, workspace_id, project, repository) = lifecycle_store_isolated(&database).await;
    let action = store.next_action(&workspace_id, &project).await.unwrap();
    let context = checkout_lifecycle_action(&store, &repository, action.clone(), 714).await;
    store
        .transition_assignment(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .unwrap();
    let committed = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .unwrap();
    drop(store);
    let store = super::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("valid planning submission receipt restarts");
    let restarted_retry = store
        .transition_structured_planning_review(
            &workspace_id,
            &project,
            action.generation,
            &context,
            SubmissionOutcome::Accepted,
            clean_report(),
        )
        .await
        .expect("planning receipt retry after restart");
    assert_eq!(
        serde_json::to_vec(&restarted_retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
    corrupt_latest_submission_receipt_for_test(
        &store.database,
        "planning_snapshot_accepted_with_review",
        SubmissionReceiptTestCorruption::CanonicalSubstitution,
    )
    .await
    .unwrap();
    drop(store);
    assert!(
        super::store::CoordinationStore::open_isolated(&database)
            .await
            .is_err()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn structured_review_reducer_boundaries_roll_back_without_partial_state() {
    for point in [
        PlanningReviewReducerCheckpoint::EvidenceInserted,
        PlanningReviewReducerCheckpoint::OneFindingInserted,
        PlanningReviewReducerCheckpoint::AssignmentTransitioned,
        PlanningReviewReducerCheckpoint::BeforeProjectionMetadataUpdate,
    ] {
        let (store, workspace_id, project, repository) = lifecycle_store().await;
        let action = store
            .next_action(&workspace_id, &project)
            .await
            .expect("planning review action");
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), 704).await;
        let outcome = if point == PlanningReviewReducerCheckpoint::OneFindingInserted {
            SubmissionOutcome::Returned
        } else {
            SubmissionOutcome::Accepted
        };
        let report = if outcome == SubmissionOutcome::Returned {
            let (_, frozen) = store
                .current_action_for_request(&workspace_id, &project, action.generation, &context)
                .await
                .expect("checked-out planning review");
            reserve_lifecycle_git_assignment(&store, &repository, &action, &frozen).await;
            changes_requested_report(
                &store,
                action
                    .planning_snapshot_id
                    .as_ref()
                    .expect("planning snapshot identity"),
                "Frozen candidate issue",
            )
            .await
        } else {
            store
                .transition_assignment(
                    &workspace_id,
                    &project,
                    action.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await
                .expect("planning review completion");
            clean_report()
        };
        let before_counts = report_row_counts(&store).await;
        let before_projection = store
            .role_projection_bytes()
            .await
            .expect("projection before interruption");
        with_planning_review_checkpoint(
            point,
            store.transition_structured_planning_review(
                &workspace_id,
                &project,
                action.generation,
                &context,
                outcome,
                report,
            ),
        )
        .await
        .expect_err("checkpoint must abort the decision transaction");
        assert_eq!(report_row_counts(&store).await, before_counts, "{point:?}");
        assert_eq!(
            store
                .role_projection_bytes()
                .await
                .expect("projection after interruption"),
            before_projection,
            "{point:?}"
        );
        let current = store
            .current_action_for_request(&workspace_id, &project, action.generation, &context)
            .await
            .expect("assignment remains current after rollback")
            .0;
        assert_eq!(
            current.state,
            if outcome == SubmissionOutcome::Accepted {
                StoredAssignmentState::Completed
            } else {
                StoredAssignmentState::CheckedOut
            },
            "{point:?}"
        );
    }
}
