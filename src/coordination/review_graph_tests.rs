use super::transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption};
use super::{
    domain::WorkspaceId,
    lifecycle::{
        ActionRecord, BoundaryChangesRequestedReceipt, BoundaryReviewFindingInput, LifecycleError,
        StoredActionKind,
    },
    path::HierarchyPath,
    review_graph::{
        ActionPrerequisitesFact, BoundaryReviewBasis, BoundaryReviewFindingFact,
        ReviewDecisionFact, ReviewDisposition, ReviewFindingSeverity, ReviewGraphFact,
        ReviewGraphMutation, ReviewInvalidationFact, ReviewPrerequisite,
    },
    review_graph_storage,
    role::SubmissionOutcome,
    role_tests::{
        PolicyRepository, accept_initial_imported_planning, checkout_lifecycle_action,
        checkout_verified_lifecycle_action, lifecycle_store_isolated_with_task_count,
        lifecycle_store_with_task_count_and_dependencies,
        record_not_applicable_lifecycle_verification,
    },
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};
use std::path::Path;

async fn submit_boundary_changes_requested(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    context: &super::domain::ContextDigest,
    findings: Vec<BoundaryReviewFindingInput>,
) -> Result<BoundaryChangesRequestedReceipt, LifecycleError> {
    store
        .transition_boundary_review_changes_requested(
            workspace_id,
            &action.target_path,
            action.generation,
            context,
            findings,
        )
        .await
}

async fn accept_task(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    task: &HierarchyPath,
    index: usize,
) -> (ActionRecord, ActionRecord) {
    let implementation = store
        .next_action(workspace_id, task)
        .await
        .expect("task implementation");
    assert_eq!(implementation.action, StoredActionKind::Implement);
    let implementation_context = checkout_verified_lifecycle_action(
        store,
        workspace_id,
        repository,
        implementation.clone(),
        index,
    )
    .await;
    store
        .transition_assignment(
            workspace_id,
            task,
            implementation.generation,
            &implementation_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("implementation completion");
    let review = store
        .next_action(workspace_id, task)
        .await
        .expect("task review");
    let review_context =
        checkout_lifecycle_action(store, repository, review.clone(), index + 1).await;
    let (checked_out_review, frozen_review) = store
        .current_action_for_request(
            workspace_id,
            &review.target_path,
            review.generation,
            &review_context,
        )
        .await
        .expect("checked-out task review");
    record_not_applicable_lifecycle_verification(
        store,
        workspace_id,
        repository,
        &checked_out_review,
        &frozen_review,
    )
    .await;
    store
        .transition_assignment(
            workspace_id,
            task,
            review.generation,
            &review_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("review completion");
    store
        .transition_assignment(
            workspace_id,
            task,
            review.generation,
            &review_context,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("review acceptance");
    (implementation, review)
}

async fn accept_boundary(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    path: &HierarchyPath,
    index: usize,
) -> (ActionRecord, super::domain::ContextDigest) {
    let review = store
        .next_action(workspace_id, path)
        .await
        .expect("boundary review");
    let context = checkout_lifecycle_action(store, repository, review.clone(), index).await;
    let (checked_out_review, frozen_review) = store
        .current_action_for_request(
            workspace_id,
            &review.target_path,
            review.generation,
            &context,
        )
        .await
        .expect("checked-out boundary review");
    record_not_applicable_lifecycle_verification(
        store,
        workspace_id,
        repository,
        &checked_out_review,
        &frozen_review,
    )
    .await;
    store
        .transition_assignment(
            workspace_id,
            path,
            review.generation,
            &context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("boundary review completion");
    store
        .transition_assignment(
            workspace_id,
            path,
            review.generation,
            &context,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("boundary review acceptance");
    (review, context)
}

pub(super) async fn lifecycle_boundary_fixture() -> (
    CoordinationStore,
    WorkspaceId,
    PolicyRepository,
    HierarchyPath,
    ActionRecord,
    super::domain::ContextDigest,
    [(ActionRecord, ActionRecord); 2],
) {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(2, false).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task_one = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task one");
    let task_two = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("task two");
    let first = accept_task(&store, &workspace_id, &repository, &task_one, 401).await;
    let second = accept_task(&store, &workspace_id, &repository, &task_two, 403).await;
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").expect("cycle");
    let review = store
        .next_action(&workspace_id, &cycle)
        .await
        .expect("cycle review");
    let context = checkout_lifecycle_action(&store, &repository, review.clone(), 405).await;
    (
        store,
        workspace_id,
        repository,
        cycle,
        review,
        context,
        [first, second],
    )
}

pub(super) async fn lifecycle_boundary_fixture_isolated(
    database_path: &Path,
) -> (
    CoordinationStore,
    WorkspaceId,
    PolicyRepository,
    HierarchyPath,
    ActionRecord,
    super::domain::ContextDigest,
    [(ActionRecord, ActionRecord); 2],
) {
    let (store, workspace_id, project, repository) =
        lifecycle_store_isolated_with_task_count(database_path, 2).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task_one = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task one");
    let task_two = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("task two");
    let first = accept_task(&store, &workspace_id, &repository, &task_one, 411).await;
    let second = accept_task(&store, &workspace_id, &repository, &task_two, 413).await;
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").expect("cycle");
    let review = store
        .next_action(&workspace_id, &cycle)
        .await
        .expect("cycle review");
    let context = checkout_lifecycle_action(&store, &repository, review.clone(), 415).await;
    (
        store,
        workspace_id,
        repository,
        cycle,
        review,
        context,
        [first, second],
    )
}

async fn current_review_receipts(
    store: &CoordinationStore,
) -> Vec<(String, String, String, String)> {
    let connection = store.database.connect().expect("receipt connection");
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id, review_path, disposition, finding_ids_json
             FROM coordination_review_receipt_projection
             WHERE current = 1 ORDER BY review_path, receipt_id",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("receipt query");
    let mut receipts = Vec::new();
    while let Some(row) = rows.next().await.expect("receipt row") {
        receipts.push((
            row.get::<String>(0).expect("receipt id"),
            row.get::<String>(1).expect("review path"),
            row.get::<String>(2).expect("disposition"),
            row.get::<String>(3).expect("finding identities"),
        ));
    }
    receipts
}

fn correction_finding(path: &str, generation: u64, summary: &str) -> BoundaryReviewFindingInput {
    BoundaryReviewFindingInput {
        task_path: HierarchyPath::parse(path).expect("finding task"),
        task_generation: generation,
        severity: ReviewFindingSeverity::High,
        summary: summary.into(),
        detail: format!("{summary} detail"),
    }
}

async fn durable_boundary_state(store: &CoordinationStore) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "role": String::from_utf8(store.role_projection_bytes().await.expect("role bytes"))
            .expect("role UTF-8"),
        "assignment": String::from_utf8(
            store.assignment_projection_bytes().await.expect("assignment bytes")
        )
        .expect("assignment UTF-8"),
        "review": String::from_utf8(
            review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review bytes")
        )
        .expect("review UTF-8"),
    }))
    .expect("durable boundary state")
}

fn digest(byte: u8) -> String {
    format!("sha256:{}", char::from(byte).to_string().repeat(64))
}

fn workspace() -> WorkspaceId {
    WorkspaceId::parse("00000000-0000-7000-8000-000000000003").expect("workspace")
}

fn task_decision(action_id: &str, path: &str, receipt_id: &str) -> ReviewDecisionFact {
    ReviewDecisionFact::new(
        action_id,
        BoundaryReviewBasis::freeze(path, 1, Vec::new(), digest(b'a')).expect("task basis"),
        ReviewDisposition::Accepted,
        receipt_id,
        format!("evidence-{receipt_id}"),
        Vec::new(),
    )
    .expect("task decision")
}

fn prerequisite(path: &str, generation: u64, receipt_id: &str) -> ReviewPrerequisite {
    ReviewPrerequisite::new(path, generation, receipt_id).expect("review prerequisite")
}

fn accepted_boundary_decision(
    action_id: &str,
    path: &str,
    receipt_id: &str,
    prerequisites: Vec<ReviewPrerequisite>,
) -> ReviewDecisionFact {
    ReviewDecisionFact::new(
        action_id,
        BoundaryReviewBasis::freeze(path, 1, prerequisites, digest(b'b')).expect("boundary basis"),
        ReviewDisposition::Accepted,
        receipt_id,
        format!("evidence-{receipt_id}"),
        Vec::new(),
    )
    .expect("accepted boundary decision")
}

fn changes_requested_decision(
    action_id: &str,
    path: &str,
    receipt_id: &str,
    prerequisites: Vec<ReviewPrerequisite>,
    task_path: &str,
) -> ReviewDecisionFact {
    ReviewDecisionFact::changes_requested(
        action_id,
        BoundaryReviewBasis::freeze(path, 1, prerequisites, digest(b'c'))
            .expect("changes-requested basis"),
        receipt_id,
        format!("evidence-{receipt_id}"),
        vec![
            BoundaryReviewFindingFact::new(
                format!("finding-{receipt_id}"),
                task_path,
                1,
                ReviewFindingSeverity::High,
                "frozen closure correction",
                "the task receipt must occur in the exact frozen closure",
            )
            .expect("boundary finding"),
        ],
    )
    .expect("changes-requested decision")
}

async fn persist(store: &CoordinationStore, request: &str, fact: ReviewGraphFact) {
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(workspace(), request, fact).expect("review mutation"),
    )
    .await
    .expect("persist review mutation");
}

#[tokio::test]
async fn boundary_reviews_freeze_exact_children_and_git_basis() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    persist(
        &store,
        "task-one",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-one",
            "P01/I01/S01/C01/T01",
            "receipt-t01",
        )),
    )
    .await;
    persist(
        &store,
        "task-two",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-two",
            "P01/I01/S01/C01/T02",
            "receipt-t02",
        )),
    )
    .await;

    let incomplete = ActionPrerequisitesFact::new(
        "P01/I01/S01/C01",
        1,
        "cycle-review",
        vec![
            super::review_graph::ReviewPrerequisite::new("P01/I01/S01/C01/T01", 1, "receipt-t01")
                .expect("task prerequisite"),
        ],
    )
    .expect("syntactically valid but incomplete basis");
    let error = review_graph_storage::persist(
        &store,
        ReviewGraphMutation::new(
            workspace(),
            "incomplete-cycle-basis",
            ReviewGraphFact::ActionPrerequisites(incomplete),
        )
        .expect("review mutation"),
    )
    .await
    .expect_err("cycle review must freeze every current accepted task receipt");
    assert!(
        error.to_string().contains("complete prerequisite"),
        "unexpected incomplete-basis error: {error}"
    );
}

#[tokio::test]
async fn changes_requested_accepts_a_task_in_the_multilevel_frozen_receipt_closure() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    persist(
        &store,
        "accepted-task",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review",
            "P01/I01/S01/C01/T01",
            "receipt-task",
        )),
    )
    .await;
    let task = prerequisite("P01/I01/S01/C01/T01", 1, "receipt-task");
    persist(
        &store,
        "cycle-action",
        ReviewGraphFact::ActionPrerequisites(
            ActionPrerequisitesFact::new("P01/I01/S01/C01", 1, "cycle-review", vec![task.clone()])
                .expect("cycle prerequisites"),
        ),
    )
    .await;
    persist(
        &store,
        "accepted-cycle",
        ReviewGraphFact::ReviewDecision(accepted_boundary_decision(
            "cycle-review",
            "P01/I01/S01/C01",
            "receipt-cycle",
            vec![task],
        )),
    )
    .await;
    let cycle = prerequisite("P01/I01/S01/C01", 1, "receipt-cycle");
    persist(
        &store,
        "initiative-action",
        ReviewGraphFact::ActionPrerequisites(
            ActionPrerequisitesFact::new("P01/I01", 1, "initiative-review", vec![cycle.clone()])
                .expect("initiative prerequisites"),
        ),
    )
    .await;
    persist(
        &store,
        "accepted-initiative",
        ReviewGraphFact::ReviewDecision(accepted_boundary_decision(
            "initiative-review",
            "P01/I01",
            "receipt-initiative",
            vec![cycle],
        )),
    )
    .await;
    let initiative = prerequisite("P01/I01", 1, "receipt-initiative");
    persist(
        &store,
        "project-action",
        ReviewGraphFact::ActionPrerequisites(
            ActionPrerequisitesFact::new("P01", 1, "project-review", vec![initiative.clone()])
                .expect("project prerequisites"),
        ),
    )
    .await;

    persist(
        &store,
        "project-changes",
        ReviewGraphFact::ReviewDecision(changes_requested_decision(
            "project-review",
            "P01",
            "receipt-project-changes",
            vec![initiative],
            "P01/I01/S01/C01/T01",
        )),
    )
    .await;
}

#[tokio::test]
async fn boundary_changes_requested_rejects_a_later_current_task_absent_from_the_frozen_basis_without_writing()
 {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(1, false).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task");
    accept_task(&store, &workspace_id, &repository, &task, 801).await;
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").expect("cycle");
    accept_boundary(&store, &workspace_id, &repository, &cycle, 803).await;
    for index in 804..806 {
        let closure = store
            .next_action(&workspace_id, &cycle)
            .await
            .expect("cycle closure action");
        let closure_context = checkout_verified_lifecycle_action(
            &store,
            &workspace_id,
            &repository,
            closure.clone(),
            index,
        )
        .await;
        store
            .transition_assignment(
                &workspace_id,
                &cycle,
                closure.generation,
                &closure_context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("cycle closure completion");
        store
            .transition_assignment(
                &workspace_id,
                &cycle,
                closure.generation,
                &closure_context,
                SubmissionOutcome::Accepted,
            )
            .await
            .expect("cycle closure acceptance");
    }
    let initiative = HierarchyPath::parse("P02/I01").expect("initiative");
    let review = store
        .next_action(&workspace_id, &initiative)
        .await
        .expect("initiative review");
    let context = checkout_lifecycle_action(&store, &repository, review.clone(), 807).await;

    let late_task = "P02/I01/S01/C01/T02";
    review_graph_storage::persist(
        &store,
        ReviewGraphMutation::new(
            workspace_id.clone(),
            "late-task-review",
            ReviewGraphFact::ReviewDecision(task_decision(
                "late-task-review-action",
                late_task,
                "late-task-review-receipt",
            )),
        )
        .expect("late task review mutation"),
    )
    .await
    .expect("late task review receipt");
    let connection = store.database.connect().expect("late action connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                action_id, workspace_id, project_path, target_path, generation, role,
                action_kind, lifecycle_stage, state, precedence, assignment_id,
                planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                last_sequence
             ) VALUES (?, ?, 'P02', ?, 1, 'reviewer', 'review', 'task_review',
                       'accepted', 1, NULL, NULL, NULL, NULL, 1)",
            vec![
                turso::Value::Text("late-task-review-action".into()),
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(late_task.into()),
            ],
        )
        .await
        .expect("late accepted task action");
    let before = durable_boundary_state(&store).await;

    let error = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![correction_finding(late_task, 1, "late task correction")],
    )
    .await
    .expect_err("a later task receipt cannot enter the frozen review basis");
    assert!(
        matches!(error, LifecycleError::InvalidReviewDecision(ref detail)
            if detail.contains("frozen prerequisite receipt closure")),
        "unexpected absent-basis error: {error}"
    );
    assert_eq!(durable_boundary_state(&store).await, before);
}

#[tokio::test]
async fn corrupted_multilevel_finding_absent_from_the_frozen_basis_rejects_restart_and_rebuild_without_projection_mutation()
 {
    let root = std::env::temp_dir().join(format!(
        "pisct-frozen-finding-corruption-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("corruption directory");
    let database_path = root.join("coordination.db");
    let store = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("coordination store");
    persist(
        &store,
        "accepted-task-one",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-one",
            "P01/I01/S01/C01/T01",
            "receipt-task-one",
        )),
    )
    .await;
    let task_one = prerequisite("P01/I01/S01/C01/T01", 1, "receipt-task-one");
    persist(
        &store,
        "cycle-action",
        ReviewGraphFact::ActionPrerequisites(
            ActionPrerequisitesFact::new(
                "P01/I01/S01/C01",
                1,
                "cycle-review",
                vec![task_one.clone()],
            )
            .expect("cycle prerequisites"),
        ),
    )
    .await;
    persist(
        &store,
        "accepted-cycle",
        ReviewGraphFact::ReviewDecision(accepted_boundary_decision(
            "cycle-review",
            "P01/I01/S01/C01",
            "receipt-cycle",
            vec![task_one],
        )),
    )
    .await;
    let cycle = prerequisite("P01/I01/S01/C01", 1, "receipt-cycle");
    persist(
        &store,
        "initiative-action",
        ReviewGraphFact::ActionPrerequisites(
            ActionPrerequisitesFact::new("P01/I01", 1, "initiative-review", vec![cycle.clone()])
                .expect("initiative prerequisites"),
        ),
    )
    .await;
    persist(
        &store,
        "accepted-task-two-after-freeze",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-two",
            "P01/I01/S01/C01/T02",
            "receipt-task-two",
        )),
    )
    .await;
    let valid = changes_requested_decision(
        "initiative-review",
        "P01/I01",
        "receipt-initiative-changes",
        vec![cycle.clone()],
        "P01/I01/S01/C01/T01",
    );
    persist(
        &store,
        "initiative-changes",
        ReviewGraphFact::ReviewDecision(valid),
    )
    .await;
    let before = review_graph_storage::projection_bytes(&store.database)
        .await
        .expect("projection bytes");

    let corrupt = ReviewGraphMutation::new(
        workspace(),
        "initiative-changes",
        ReviewGraphFact::ReviewDecision(changes_requested_decision(
            "initiative-review",
            "P01/I01",
            "receipt-initiative-changes",
            vec![cycle],
            "P01/I01/S01/C01/T02",
        )),
    )
    .expect("corrupt decision command");
    let command_json = corrupt.canonical_json().expect("canonical corrupt command");
    let command_digest = corrupt.digest().expect("corrupt command digest");
    let fact_json = serde_json::to_string(&corrupt.fact).expect("corrupt fact JSON");
    let connection = store.database.connect().expect("corruption connection");
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_review_graph_events_no_update;
             DROP TRIGGER coordination_review_graph_operation_receipts_no_update;",
        )
        .await
        .expect("drop immutable triggers");
    connection
        .sql_execute(
            "UPDATE coordination_review_graph_events
             SET command_digest = ?, command_json = ?, fact_json = ?
             WHERE workspace_id = ? AND request_key = 'initiative-changes'",
            vec![
                turso::Value::Text(command_digest.clone()),
                turso::Value::Text(command_json.clone()),
                turso::Value::Text(fact_json),
                turso::Value::Text(workspace().to_string()),
            ],
        )
        .await
        .expect("corrupt decision event");
    connection
        .sql_execute(
            "UPDATE coordination_review_graph_operation_receipts
             SET command_digest = ?, command_json = ?
             WHERE workspace_id = ? AND request_key = 'initiative-changes'",
            vec![
                turso::Value::Text(command_digest),
                turso::Value::Text(command_json),
                turso::Value::Text(workspace().to_string()),
            ],
        )
        .await
        .expect("corrupt decision operation receipt");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER coordination_review_graph_events_no_update
             BEFORE UPDATE ON coordination_review_graph_events
             BEGIN
                 SELECT RAISE(ABORT, 'coordination review graph events are append-only');
             END;
             CREATE TRIGGER coordination_review_graph_operation_receipts_no_update
             BEFORE UPDATE ON coordination_review_graph_operation_receipts
             BEGIN
                 SELECT RAISE(ABORT, 'coordination review graph operation receipts are immutable');
             END;",
        )
        .await
        .expect("restore immutable triggers");
    assert_eq!(
        review_graph_storage::projection_bytes(&store.database)
            .await
            .expect("projection after corruption"),
        before,
        "ledger corruption must not alter the projection"
    );

    let startup_error = CoordinationStore::open_isolated(&database_path)
        .await
        .expect_err("startup must reject the absent frozen finding target");
    assert!(
        startup_error
            .to_string()
            .contains("frozen prerequisite receipt closure"),
        "unexpected startup rejection: {startup_error}"
    );
    assert_eq!(
        review_graph_storage::projection_bytes(&store.database)
            .await
            .expect("projection after rejected startup"),
        before,
        "rejected startup must not mutate the projection"
    );
    let rebuild_error = store
        .rebuild_projections()
        .await
        .expect_err("rebuild must reject the absent frozen finding target");
    assert!(
        rebuild_error
            .to_string()
            .contains("frozen prerequisite receipt closure"),
        "unexpected rebuild rejection: {rebuild_error}"
    );
    assert_eq!(
        review_graph_storage::projection_bytes(&store.database)
            .await
            .expect("projection after rejected rebuild"),
        before,
        "rejected rebuild must not mutate the projection"
    );
    drop(store);
    std::fs::remove_dir_all(root).expect("corruption cleanup");
}

#[tokio::test]
async fn changes_requested_invalidates_only_descendant_and_ancestor_closure() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("coordination store");
    persist(
        &store,
        "task-one",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-one",
            "P01/I01/S01/C01/T01",
            "receipt-t01",
        )),
    )
    .await;
    persist(
        &store,
        "task-two",
        ReviewGraphFact::ReviewDecision(task_decision(
            "task-review-two",
            "P01/I01/S01/C02/T01",
            "receipt-sibling",
        )),
    )
    .await;

    let overbroad = ReviewInvalidationFact::new(
        "invalidation-one",
        "P01/I01/S01/C01/T01",
        1,
        "task-review-one",
        vec!["receipt-t01".into(), "receipt-sibling".into()],
        digest(b'b'),
    )
    .expect("syntactically valid overbroad invalidation");
    let error = review_graph_storage::persist(
        &store,
        ReviewGraphMutation::new(
            workspace(),
            "overbroad-invalidation",
            ReviewGraphFact::ReviewInvalidated(overbroad),
        )
        .expect("review mutation"),
    )
    .await
    .expect_err("an unaffected accepted sibling must retain its receipt");
    assert!(
        error
            .to_string()
            .contains("descendant and ancestor closure"),
        "unexpected invalidation-closure error: {error}"
    );
}

#[tokio::test]
async fn changes_requested_targets_only_exact_current_tasks() {
    let (store, workspace_id, _repository, _cycle, review, context, accepted) =
        lifecycle_boundary_fixture().await;
    let sibling_receipt = current_review_receipts(&store)
        .await
        .into_iter()
        .find(|(_, path, _, _)| path == "P02/I01/S01/C01/T02")
        .expect("accepted sibling receipt");
    let connection = store.database.connect().expect("closure connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id, target_path, lifecycle_stage
             FROM coordination_action_projection
             WHERE workspace_id = ? AND invalidated_sequence IS NULL
               AND lifecycle_stage IN (
                   'implementation', 'task_review', 'holistic_cycle_review',
                   'cycle_publication', 'cycle_cleanup', 'initiative_review',
                   'sprawl_review', 'project_finalization', 'project_review',
                   'generated_planning_snapshot', 'authorized_publication'
               )
             ORDER BY action_id",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("closure query");
    let mut expected_invalidated = std::collections::BTreeSet::new();
    let mut expected_reseeded = std::collections::BTreeSet::new();
    while let Some(row) = rows.next().await.expect("closure row") {
        let action_id = row.get::<String>(0).expect("closure action id");
        let target = row.get::<String>(1).expect("closure target");
        let stage = row.get::<String>(2).expect("closure stage");
        if target == "P02/I01/S01/C01/T01"
            || matches!(target.as_str(), "P02/I01/S01/C01" | "P02/I01" | "P02")
        {
            expected_invalidated.insert(action_id.clone());
            if stage != "task_review" {
                expected_reseeded.insert((target, stage));
            }
        }
    }

    let correction = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![correction_finding(
            "P02/I01/S01/C01/T01",
            accepted[0].1.generation,
            "targeted correction",
        )],
    )
    .await
    .expect("changes-requested boundary decision");
    assert_eq!(
        correction
            .invalidated_action_ids
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        expected_invalidated,
        "the action invalidation must equal T work/review plus the containing C/I/P chain"
    );
    let connection = store.database.connect().expect("reseed connection");
    let mut rows = connection
        .sql_query(
            "SELECT target_path, lifecycle_stage
             FROM coordination_action_projection
             WHERE action_id IN (SELECT value FROM json_each(?))
             ORDER BY target_path, lifecycle_stage",
            vec![turso::Value::Text(
                serde_json::to_string(&correction.reseeded_action_ids).expect("reseed IDs"),
            )],
        )
        .await
        .expect("reseed query");
    let mut observed_reseeded = std::collections::BTreeSet::new();
    while let Some(row) = rows.next().await.expect("reseed row") {
        observed_reseeded.insert((
            row.get::<String>(0).expect("reseed target"),
            row.get::<String>(1).expect("reseed stage"),
        ));
    }
    assert_eq!(observed_reseeded, expected_reseeded);

    let receipts = current_review_receipts(&store).await;
    let changes = receipts
        .iter()
        .find(|(_, path, disposition, _)| {
            path == "P02/I01/S01/C01" && disposition == "changes_requested"
        })
        .expect("durable changes-requested decision");
    assert_ne!(changes.3, "[]", "decision must bind finding identities");
    assert!(
        receipts.contains(&sibling_receipt),
        "unaffected accepted sibling identity and evidence must remain current"
    );

    let connection = store.database.connect().expect("action connection");
    for action in [&accepted[0].0, &accepted[0].1, &review] {
        let mut rows = connection
            .sql_query(
                "SELECT invalidated_sequence IS NOT NULL
                 FROM coordination_action_projection WHERE action_id = ?",
                vec![turso::Value::Text(action.action_id.clone())],
            )
            .await
            .expect("invalidation query");
        let invalidated = rows
            .next()
            .await
            .expect("invalidation row")
            .expect("action row")
            .get::<i64>(0)
            .expect("invalidation flag");
        assert_eq!(invalidated, 1, "target work/review lineage must invalidate");
    }
    for action in [&accepted[1].0, &accepted[1].1] {
        let mut rows = connection
            .sql_query(
                "SELECT invalidated_sequence IS NOT NULL
                 FROM coordination_action_projection WHERE action_id = ?",
                vec![turso::Value::Text(action.action_id.clone())],
            )
            .await
            .expect("sibling query");
        let invalidated = rows
            .next()
            .await
            .expect("sibling row")
            .expect("sibling action")
            .get::<i64>(0)
            .expect("sibling flag");
        assert_eq!(
            invalidated, 0,
            "unaffected sibling action must remain current"
        );
    }
}

#[tokio::test]
async fn boundary_changes_requested_retry_is_exact_and_changed_or_stale_is_atomic() {
    let (store, workspace_id, _repository, _cycle, review, context, accepted) =
        lifecycle_boundary_fixture().await;
    let finding = correction_finding(
        "P02/I01/S01/C01/T01",
        accepted[0].1.generation,
        "retry correction",
    );
    let first = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![finding.clone()],
    )
    .await
    .expect("first correction");
    let state = durable_boundary_state(&store).await;
    let exact = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![finding.clone()],
    )
    .await
    .expect("exact retry");
    assert_eq!(exact, first, "exact retry receipt must be byte-equivalent");
    assert_eq!(durable_boundary_state(&store).await, state);

    let mut changed = finding;
    changed.detail.push_str(" changed");
    assert!(matches!(
        submit_boundary_changes_requested(&store, &workspace_id, &review, &context, vec![changed],)
            .await,
        Err(LifecycleError::StaleContext)
    ));
    assert_eq!(durable_boundary_state(&store).await, state);

    let stale = super::domain::ContextDigest::parse(digest(b'f')).expect("stale context");
    assert!(matches!(
        submit_boundary_changes_requested(
            &store,
            &workspace_id,
            &review,
            &stale,
            vec![correction_finding(
                "P02/I01/S01/C01/T01",
                accepted[0].1.generation,
                "stale correction",
            )],
        )
        .await,
        Err(LifecycleError::StaleContext)
    ));
    assert_eq!(durable_boundary_state(&store).await, state);
}

#[tokio::test]
async fn boundary_changes_requested_before_commit_rolls_back_every_effect() {
    let (store, workspace_id, _repository, _cycle, review, context, accepted) =
        lifecycle_boundary_fixture().await;
    let before = durable_boundary_state(&store).await;
    let interrupted = with_interruption(
        MutationClassification::LifecycleAssignmentTransitioned,
        InterruptionPoint::BeforeCommit,
        submit_boundary_changes_requested(
            &store,
            &workspace_id,
            &review,
            &context,
            vec![correction_finding(
                "P02/I01/S01/C01/T01",
                accepted[0].1.generation,
                "rollback correction",
            )],
        ),
    )
    .await;
    assert!(interrupted.is_err(), "pre-commit interruption must surface");
    assert_eq!(durable_boundary_state(&store).await, before);

    submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![correction_finding(
            "P02/I01/S01/C01/T01",
            accepted[0].1.generation,
            "rollback correction",
        )],
    )
    .await
    .expect("clean retry after rollback");
}

#[tokio::test]
async fn boundary_changes_requested_full_rebuild_is_byte_equivalent() {
    let (store, workspace_id, _repository, _cycle, review, context, accepted) =
        lifecycle_boundary_fixture().await;
    let receipt = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![correction_finding(
            "P02/I01/S01/C01/T01",
            accepted[0].1.generation,
            "rebuild correction",
        )],
    )
    .await
    .expect("correction before rebuild");
    let before = durable_boundary_state(&store).await;
    store.rebuild_projections().await.expect("full rebuild");
    assert_eq!(durable_boundary_state(&store).await, before);
    assert_eq!(
        submit_boundary_changes_requested(
            &store,
            &workspace_id,
            &review,
            &context,
            vec![correction_finding(
                "P02/I01/S01/C01/T01",
                accepted[0].1.generation,
                "rebuild correction",
            )],
        )
        .await
        .expect("receipt-first retry after rebuild"),
        receipt
    );
}

#[tokio::test]
async fn boundary_changes_requested_file_restart_preserves_byte_equivalent_receipt() {
    let root =
        std::env::temp_dir().join(format!("pisct-boundary-restart-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("restart directory");
    let database_path = root.join("coordination.db");
    let (store, workspace_id, project, repository) =
        lifecycle_store_isolated_with_task_count(&database_path, 2).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task_one = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task one");
    let task_two = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("task two");
    let accepted_one = accept_task(&store, &workspace_id, &repository, &task_one, 451).await;
    accept_task(&store, &workspace_id, &repository, &task_two, 453).await;
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").expect("cycle");
    let review = store
        .next_action(&workspace_id, &cycle)
        .await
        .expect("cycle review");
    let context = checkout_lifecycle_action(&store, &repository, review.clone(), 455).await;
    let finding = correction_finding(
        "P02/I01/S01/C01/T01",
        accepted_one.1.generation,
        "restart correction",
    );
    let receipt = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![finding.clone()],
    )
    .await
    .expect("correction before restart");
    let before = durable_boundary_state(&store).await;
    drop(store);

    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("reopened coordination store");
    assert_eq!(durable_boundary_state(&reopened).await, before);
    assert_eq!(
        submit_boundary_changes_requested(
            &reopened,
            &workspace_id,
            &review,
            &context,
            vec![finding],
        )
        .await
        .expect("receipt-first retry after restart"),
        receipt
    );
    drop(reopened);
    drop(repository);
    std::fs::remove_dir_all(root).expect("restart cleanup");
}

#[tokio::test]
async fn boundary_changes_requested_rejects_corrupt_decision_finding_and_receipt() {
    for corruption in ["decision", "finding", "receipt"] {
        let (store, workspace_id, _repository, _cycle, review, context, accepted) =
            lifecycle_boundary_fixture().await;
        let finding = correction_finding(
            "P02/I01/S01/C01/T01",
            accepted[0].1.generation,
            &format!("{corruption} corruption"),
        );
        submit_boundary_changes_requested(
            &store,
            &workspace_id,
            &review,
            &context,
            vec![finding.clone()],
        )
        .await
        .expect("correction before corruption");
        let connection = store.database.connect().expect("corruption connection");
        match corruption {
            "decision" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_review_receipt_projection
                         SET evidence_id = 'corrupt-evidence'
                         WHERE disposition = 'changes_requested'",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .expect("corrupt decision projection");
            }
            "finding" => {
                connection
                    .sql_execute_batch(
                        "DROP TRIGGER coordination_review_graph_events_no_update;
                         UPDATE coordination_review_graph_events
                         SET fact_json = replace(fact_json, 'corruption detail', 'divergent detail')
                         WHERE kind = 'review_decision';",
                    )
                    .await
                    .expect("corrupt finding fact");
            }
            "receipt" => {
                connection
                    .sql_execute_batch(
                        "DROP TRIGGER coordination_review_graph_operation_receipts_no_update;
                         UPDATE coordination_review_graph_operation_receipts
                         SET result_json = '{}'
                         WHERE event_id IN (
                             SELECT event_id FROM coordination_review_graph_events
                             WHERE kind = 'review_decision' AND fact_json LIKE '%changes_requested%'
                         );",
                    )
                    .await
                    .expect("corrupt operation receipt");
            }
            _ => unreachable!(),
        }
        let error = submit_boundary_changes_requested(
            &store,
            &workspace_id,
            &review,
            &context,
            vec![finding],
        )
        .await
        .expect_err("corrupt persisted authority must fail closed");
        assert!(
            matches!(error, LifecycleError::Store(_) | LifecycleError::Corrupt(_)),
            "unexpected {corruption} error: {error}"
        );
    }
}

#[tokio::test]
async fn task_review_changes_requested_targets_the_exact_current_implementation() {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(1, false).await;
    accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
    let task = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task");
    let task_text = task.to_string();
    let implementation = store
        .next_action(&workspace_id, &task)
        .await
        .expect("implementation");
    let implementation_context = checkout_verified_lifecycle_action(
        &store,
        &workspace_id,
        &repository,
        implementation.clone(),
        701,
    )
    .await;
    store
        .transition_assignment(
            &workspace_id,
            &task,
            implementation.generation,
            &implementation_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("implementation completion");
    let review = store
        .next_action(&workspace_id, &task)
        .await
        .expect("task review");
    let review_context = checkout_lifecycle_action(&store, &repository, review.clone(), 702).await;

    let result = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &review_context,
        vec![correction_finding(
            &task_text,
            implementation.generation,
            "task correction",
        )],
    )
    .await
    .expect("task correction");

    assert!(
        result
            .invalidated_action_ids
            .contains(&implementation.action_id)
    );
    assert!(result.invalidated_action_ids.contains(&review.action_id));
    let replacement = store
        .next_action(&workspace_id, &task)
        .await
        .expect("replacement implementation");
    assert_eq!(replacement.action, StoredActionKind::Implement);
    assert!(result.reseeded_action_ids.contains(&replacement.action_id));
    assert!(current_review_receipts(&store).await.into_iter().any(
        |(receipt, path, disposition, finding_ids)| {
            receipt == result.review_receipt_id
                && path == task_text
                && disposition == "changes_requested"
                && !finding_ids.is_empty()
        }
    ));
}

#[tokio::test]
async fn boundary_changes_requested_keeps_independent_branch_progress_selectable() {
    let (store, workspace_id, _repository, _cycle, review, context, accepted) =
        lifecycle_boundary_fixture().await;
    let sibling_receipt = current_review_receipts(&store)
        .await
        .into_iter()
        .find(|(_, path, _, _)| path == "P02/I01/S01/C01/T02")
        .expect("sibling receipt");
    let result = submit_boundary_changes_requested(
        &store,
        &workspace_id,
        &review,
        &context,
        vec![correction_finding(
            "P02/I01/S01/C01/T01",
            accepted[0].1.generation,
            "independent correction",
        )],
    )
    .await
    .expect("targeted correction");
    assert!(
        current_review_receipts(&store)
            .await
            .contains(&sibling_receipt)
    );
    let replacement = store
        .next_action(
            &workspace_id,
            &HierarchyPath::parse("P02/I01/S01/C01/T01").expect("target task"),
        )
        .await
        .expect("targeted replacement remains selectable");
    assert_eq!(replacement.action, StoredActionKind::Implement);
    assert!(result.reseeded_action_ids.contains(&replacement.action_id));
    assert!(matches!(
        store
            .next_action(
                &workspace_id,
                &HierarchyPath::parse("P02/I01/S01/C01/T02").expect("sibling task"),
            )
            .await,
        Err(LifecycleError::NoEligibleAction(_))
    ));
}
