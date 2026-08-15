use std::collections::{BTreeMap, BTreeSet};

use turso::Value;

use super::{
    direct_reopen_storage,
    domain::{WorkspaceId, WorkspaceProvenanceKey},
    lifecycle::LifecycleError,
    path::HierarchyPath,
    review_graph_storage,
    role::direct_reopen_contract::{CoordinatorReopenRequest, CoordinatorReopenResult},
    role_tests::{
        PolicyRepository, complete_project, lifecycle_store_with_task_count_and_dependencies,
    },
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

async fn completed_fixture(
    task_count: usize,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    WorkspaceProvenanceKey,
) {
    let (store, workspace, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(task_count, false).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let identity = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    let actor = store
        .workspace_for_repository(&identity.to_string_lossy())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime")
        .provenance_key()
        .clone();
    (store, workspace, project, repository, actor)
}

async fn document_generations(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> BTreeMap<String, u64> {
    let connection = store.database.connect().expect("generation connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity.canonical_path,
                    COALESCE(
                        (
                            SELECT reopened.document_generation
                            FROM coordination_direct_reopen_document_projection AS reopened
                            WHERE reopened.workspace_id = entity.workspace_id
                              AND reopened.path = entity.canonical_path
                            ORDER BY reopened.last_event_sequence DESC LIMIT 1
                        ),
                        (
                            SELECT MAX(review.review_generation)
                            FROM coordination_review_receipt_projection AS review
                            WHERE review.workspace_id = entity.workspace_id
                              AND review.review_path = entity.canonical_path
                              AND review.disposition = 'accepted' AND review.current = 1
                        ),
                        0
                    )
             FROM coordination_entity_projection AS entity
             WHERE entity.workspace_id = ? AND entity.archived = 0
             ORDER BY entity.canonical_path",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("generation query");
    let mut generations = BTreeMap::new();
    while let Some(row) = rows.next().await.expect("generation row") {
        generations.insert(
            row.get::<String>(0).expect("generation path"),
            u64::try_from(row.get::<i64>(1).expect("generation value"))
                .expect("nonnegative generation"),
        );
    }
    generations
}

async fn reopen(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    actor: &WorkspaceProvenanceKey,
    path: &str,
    generation: u64,
    reason: &str,
) -> CoordinatorReopenResult {
    store
        .direct_reopen(
            actor,
            workspace,
            CoordinatorReopenRequest {
                path: path.to_owned(),
                expected_generation: generation,
                reason: reason.to_owned(),
            },
        )
        .await
        .expect("direct reopen")
}

async fn current_review_receipt(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> (String, String, i64) {
    let connection = store.database.connect().expect("review connection");
    let mut rows = connection
        .sql_query(
            "SELECT receipt.receipt_id, receipt.action_id, action.generation
             FROM coordination_review_receipt_projection AS receipt
             JOIN coordination_action_projection AS action
               ON action.workspace_id = receipt.workspace_id
              AND action.action_id = receipt.action_id
             WHERE receipt.workspace_id = ? AND receipt.review_path = ?
               AND receipt.disposition = 'accepted' AND receipt.current = 1
               AND action.invalidated_sequence IS NULL
             LIMIT 2",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("review query");
    let row = rows
        .next()
        .await
        .expect("review row read")
        .expect("current review receipt");
    let result = (
        row.get::<String>(0).expect("receipt identity"),
        row.get::<String>(1).expect("action identity"),
        row.get::<i64>(2).expect("action generation"),
    );
    assert!(
        rows.next().await.expect("review uniqueness").is_none(),
        "current review receipt must be unique"
    );
    result
}

async fn durable_state(store: &CoordinationStore, workspace: &WorkspaceId) -> Vec<u8> {
    let connection = store.database.connect().expect("reopen connection");
    serde_json::to_vec(&serde_json::json!({
        "role": String::from_utf8(store.role_projection_bytes().await.expect("role bytes"))
            .expect("role UTF-8"),
        "review": String::from_utf8(
            review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review bytes")
        )
        .expect("review UTF-8"),
        "reopen": String::from_utf8(
            direct_reopen_storage::projection_bytes(&connection)
                .await
                .expect("reopen bytes")
        )
        .expect("reopen UTF-8"),
        "documents": document_generations(store, workspace).await,
    }))
    .expect("durable state")
}

async fn assert_exact_action_currentness(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    result: &CoordinatorReopenResult,
) -> BTreeSet<String> {
    assert_eq!(
        result.invalidated_reviews.len(),
        result.reseeded_actions.len(),
        "every invalidated action must have one fresh replacement"
    );
    let connection = store.database.connect().expect("action connection");
    let mut stages = BTreeSet::new();
    for row in &result.invalidated_reviews {
        let mut actions = connection
            .sql_query(
                "SELECT lifecycle_stage, state FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ?
                   AND invalidated_sequence IS NOT NULL LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("invalidated action query");
        let action = actions
            .next()
            .await
            .expect("invalidated action row")
            .expect("invalidated action");
        stages.insert(action.get::<String>(0).expect("lifecycle stage"));
        assert_eq!(action.get::<String>(1).expect("returned state"), "returned");
        assert!(
            actions
                .next()
                .await
                .expect("invalidated action uniqueness")
                .is_none()
        );
        if let Some(receipt_id) = &row.receipt_id {
            let mut receipts = connection
                .sql_query(
                    "SELECT current FROM coordination_review_receipt_projection
                     WHERE workspace_id = ? AND receipt_id = ? LIMIT 2",
                    vec![
                        Value::Text(workspace.to_string()),
                        Value::Text(receipt_id.clone()),
                    ],
                )
                .await
                .expect("invalidated receipt query");
            assert_eq!(
                receipts
                    .next()
                    .await
                    .expect("invalidated receipt row")
                    .expect("invalidated receipt")
                    .get::<i64>(0)
                    .expect("receipt currentness"),
                0
            );
            assert!(
                receipts
                    .next()
                    .await
                    .expect("invalidated receipt uniqueness")
                    .is_none()
            );
        }
    }
    for row in &result.reseeded_actions {
        let mut actions = connection
            .sql_query(
                "SELECT state, generation FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ?
                   AND invalidated_sequence IS NULL LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("reseeded action query");
        let action = actions
            .next()
            .await
            .expect("reseeded action row")
            .expect("reseeded action");
        assert_eq!(action.get::<String>(0).expect("pending state"), "pending");
        assert_eq!(
            u64::try_from(action.get::<i64>(1).expect("action generation"))
                .expect("nonnegative action generation"),
            row.action_generation
        );
        assert!(
            actions
                .next()
                .await
                .expect("reseeded action uniqueness")
                .is_none()
        );
        let mut prerequisites = connection
            .sql_query(
                "SELECT prerequisite_receipt_id
                 FROM coordination_action_prerequisite_projection
                 WHERE workspace_id = ? AND action_path = ?
                   AND action_generation = ? AND action_id = ?
                 ORDER BY prerequisite_receipt_id",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(row.path.clone()),
                    Value::Integer(
                        i64::try_from(row.action_generation).expect("SQL action generation"),
                    ),
                    Value::Text(row.action_id.clone()),
                ],
            )
            .await
            .expect("reseeded prerequisite query");
        let mut waits_for = Vec::new();
        while let Some(prerequisite) = prerequisites
            .next()
            .await
            .expect("reseeded prerequisite row")
        {
            waits_for.push(
                prerequisite
                    .get::<String>(0)
                    .expect("prerequisite receipt identity"),
            );
        }
        assert_eq!(waits_for, row.waits_for);
    }
    stages
}

pub(super) mod scope {
    use super::*;

    #[tokio::test]
    async fn direct_pict_reopen_advances_only_selected_generation() {
        for selected in ["P02", "P02/I01", "P02/I01/S01/C01", "P02/I01/S01/C01/T01"] {
            let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
            let before = document_generations(&store, &workspace).await;
            let generation = before[selected];

            let result = reopen(
                &store,
                &workspace,
                &actor,
                selected,
                generation,
                "reuse the selected closed generation",
            )
            .await;

            assert_eq!(result.path, selected);
            assert_eq!(result.from_generation, generation);
            assert_eq!(result.to_generation, generation + 1);
            let after = document_generations(&store, &workspace).await;
            for (path, prior) in before {
                assert_eq!(
                    after[&path],
                    prior + u64::from(path == selected),
                    "only the selected document generation may advance for {selected}"
                );
            }
            assert!(
                result
                    .opened_reconciliation
                    .iter()
                    .all(|opened| after[&opened.path] == opened.document_generation),
                "ancestor reconciliation must retain its document generations"
            );
            let stages = assert_exact_action_currentness(&store, &workspace, &result).await;
            assert!(
                stages.contains("generated_planning_snapshot")
                    && stages.contains("authorized_publication"),
                "project generation and publication currentness must be invalidated"
            );
        }
    }

    #[tokio::test]
    async fn direct_task_reopen_preserves_unaffected_sibling_receipts() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let generation = document_generations(&store, &workspace).await[selected];

        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            generation,
            "reuse one task without repeating its sibling",
        )
        .await;

        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "unaffected sibling review evidence must retain exact identity"
        );
        assert!(
            result
                .invalidated_reviews
                .iter()
                .all(|row| row.path != sibling),
            "the sibling action and receipt must not join the selected closure"
        );
        assert!(result.retained_sibling_receipt_count >= 1);
    }
}

pub(super) mod atomicity {
    use super::*;

    #[tokio::test]
    async fn reopen_retry_rollback_and_concurrent_sibling_progress_are_atomic() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let generation = document_generations(&store, &workspace).await[selected];
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let request = CoordinatorReopenRequest {
            path: selected.to_owned(),
            expected_generation: generation,
            reason: "serialize retry rollback and sibling currentness".into(),
        };
        let before = durable_state(&store, &workspace).await;

        let interrupted = with_interruption(
            MutationClassification::LifecycleDirectReopen,
            InterruptionPoint::BeforeCommit,
            store.direct_reopen(&actor, &workspace, request.clone()),
        )
        .await;
        assert!(interrupted.is_err(), "pre-commit interruption must surface");
        assert_eq!(durable_state(&store, &workspace).await, before);
        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before
        );

        let first = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("clean reopen after rollback");
        let committed = durable_state(&store, &workspace).await;
        let retry = store
            .direct_reopen(&actor, &workspace, request)
            .await
            .expect("exact receipt-first retry");
        assert_eq!(retry, first, "exact retry must be byte-equivalent");
        assert_eq!(durable_state(&store, &workspace).await, committed);
        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "serialized sibling progress/currentness must remain untouched"
        );
    }

    #[tokio::test]
    async fn changed_stale_conflicting_and_oversized_reopen_requests_write_nothing() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
        let first_path = "P02/I01/S01/C01/T01";
        let second_path = "P02/I01/S01/C01/T02";
        let generations = document_generations(&store, &workspace).await;
        let before = durable_state(&store, &workspace).await;

        let stale = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: first_path.into(),
                    expected_generation: generations[first_path] + 1,
                    reason: "stale generation".into(),
                },
            )
            .await;
        assert!(matches!(
            stale,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::StaleGeneration
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, before);

        let oversized = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: first_path.into(),
                    expected_generation: generations[first_path],
                    reason: "x".repeat(2_049),
                },
            )
            .await;
        assert!(matches!(oversized, Err(LifecycleError::Reopen(_))));
        assert_eq!(durable_state(&store, &workspace).await, before);

        let original = CoordinatorReopenRequest {
            path: first_path.into(),
            expected_generation: generations[first_path],
            reason: "first normalized receipt".into(),
        };
        store
            .direct_reopen(&actor, &workspace, original.clone())
            .await
            .expect("first reopen");
        let committed = durable_state(&store, &workspace).await;

        let changed = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    reason: "changed occupied retry".into(),
                    ..original
                },
            )
            .await;
        assert!(matches!(changed, Err(LifecycleError::ReplayConflict)));
        assert_eq!(durable_state(&store, &workspace).await, committed);

        let conflicting = store
            .direct_reopen(
                &actor,
                &workspace,
                CoordinatorReopenRequest {
                    path: second_path.into(),
                    expected_generation: generations[second_path],
                    reason: "conflicting sibling reconciliation".into(),
                },
            )
            .await;
        assert!(matches!(
            conflicting,
            Err(LifecycleError::Reopen(
                super::super::reopen_contracts::ReopenModelError::ReopenUnavailable
            ))
        ));
        assert_eq!(durable_state(&store, &workspace).await, committed);
    }

    #[tokio::test]
    async fn commit_before_ack_recovers_the_original_complete_receipt() {
        let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
        let path = "P02/I01/S01/C01/T01";
        let request = CoordinatorReopenRequest {
            path: path.into(),
            expected_generation: document_generations(&store, &workspace).await[path],
            reason: "recover committed receipt after lost acknowledgement".into(),
        };
        let before = durable_state(&store, &workspace).await;

        let interrupted = with_interruption(
            MutationClassification::LifecycleDirectReopen,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            store.direct_reopen(&actor, &workspace, request.clone()),
        )
        .await;
        assert!(interrupted.is_err(), "lost acknowledgement must surface");
        let committed = durable_state(&store, &workspace).await;
        assert_ne!(
            committed, before,
            "the immediate transaction must be committed"
        );

        let recovered = store
            .direct_reopen(&actor, &workspace, request.clone())
            .await
            .expect("receipt-first recovery");
        let exact = store
            .direct_reopen(&actor, &workspace, request)
            .await
            .expect("byte-exact retry");
        assert_eq!(recovered, exact);
        assert_eq!(durable_state(&store, &workspace).await, committed);
        store
            .rebuild_projections()
            .await
            .expect("direct lifecycle rebuild");
        assert_eq!(
            durable_state(&store, &workspace).await,
            committed,
            "rebuild must replay the same selected closure"
        );
    }
}
