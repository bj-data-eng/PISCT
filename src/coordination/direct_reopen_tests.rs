use std::collections::{BTreeMap, BTreeSet};

use turso::Value;

use super::{
    direct_reopen_storage,
    domain::{WorkspaceId, WorkspaceProvenanceKey},
    lifecycle::{LifecycleError, StoredActionKind},
    path::HierarchyPath,
    review_graph::{
        BoundaryReviewBasis, ReviewDecisionFact, ReviewDisposition, ReviewGraphFact,
        ReviewGraphMutation,
    },
    review_graph_storage,
    role::direct_reopen_contract::{CoordinatorReopenRequest, CoordinatorReopenResult},
    role_tests::{
        PolicyRepository, complete_project, lifecycle_store_isolated_with_task_count,
        lifecycle_store_with_task_count_and_dependencies,
    },
    sha256,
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
        .unwrap_or_else(|| panic!("current review receipt for {path}"));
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

async fn action_prerequisites(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    action_id: &str,
) -> (u64, Vec<(String, String)>) {
    let connection = store.database.connect().expect("prerequisite connection");
    let mut set_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_action_prerequisite_set_projection
             WHERE workspace_id = ? AND action_id = ?",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .expect("prerequisite set count query");
    let set_count = u64::try_from(
        set_rows
            .next()
            .await
            .expect("prerequisite set count row")
            .expect("prerequisite set count")
            .get::<i64>(0)
            .expect("prerequisite set count value"),
    )
    .expect("nonnegative prerequisite set count");
    let mut rows = connection
        .sql_query(
            "SELECT prerequisite_path, prerequisite_receipt_id
             FROM coordination_action_prerequisite_projection
             WHERE workspace_id = ? AND action_id = ?
             ORDER BY prerequisite_path",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .expect("prerequisite query");
    let mut prerequisites = Vec::new();
    while let Some(row) = rows.next().await.expect("prerequisite row") {
        prerequisites.push((
            row.get::<String>(0).expect("prerequisite path"),
            row.get::<String>(1).expect("prerequisite receipt"),
        ));
    }
    (set_count, prerequisites)
}

async fn accept_reseeded_review(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    action_id: &str,
    ordinal: usize,
) -> String {
    let connection = store
        .database
        .connect()
        .expect("reseeded review connection");
    let action = super::lifecycle::read_action(&connection, action_id)
        .await
        .expect("reseeded review action");
    assert_eq!(action.action, StoredActionKind::Review);
    let prerequisites = super::lifecycle::freeze_action_prerequisites(&connection, &action)
        .await
        .expect("fresh reconciliation prerequisites");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace.clone(),
            format!("direct-reopen-checkout-{ordinal}"),
            ReviewGraphFact::ActionPrerequisites(prerequisites.clone()),
        )
        .expect("reseeded checkout mutation"),
    )
    .await
    .expect("persist fresh reconciliation prerequisites");
    let basis = BoundaryReviewBasis::freeze(
        action.target_path.to_string(),
        action.generation,
        prerequisites.prerequisites,
        sha256::digest_hex(format!("reconciliation-git-{ordinal}").as_bytes()),
    )
    .expect("fresh reconciliation basis");
    let receipt_id = sha256::digest_hex(
        format!("reconciliation-receipt:{ordinal}:{}", action.action_id).as_bytes(),
    );
    let decision = ReviewDecisionFact::new(
        action.action_id,
        basis,
        ReviewDisposition::Accepted,
        receipt_id.clone(),
        sha256::digest_hex(format!("reconciliation-evidence-{ordinal}").as_bytes()),
        Vec::new(),
    )
    .expect("fresh reconciliation decision");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace.clone(),
            format!("direct-reopen-accept-{ordinal}"),
            ReviewGraphFact::ReviewDecision(decision),
        )
        .expect("reseeded acceptance mutation"),
    )
    .await
    .expect("persist fresh reconciliation acceptance");
    receipt_id
}

async fn reseeded_review_action_id(
    store: &CoordinationStore,
    result: &CoordinatorReopenResult,
    path: &str,
) -> String {
    let connection = store
        .database
        .connect()
        .expect("reseeded action connection");
    let mut matches = Vec::new();
    for row in result
        .reseeded_actions
        .iter()
        .filter(|row| row.path == path)
    {
        let action = super::lifecycle::read_action(&connection, &row.action_id)
            .await
            .expect("reseeded action");
        if action.action == StoredActionKind::Review {
            matches.push(row.action_id.clone());
        }
    }
    assert_eq!(matches.len(), 1, "one reseeded review action for {path}");
    matches.pop().expect("reseeded review action identity")
}

async fn corrupt_direct_reopen_replacement_event(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    corruption: &str,
) {
    let connection = store.database.connect().expect("corruption connection");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("drop immutable-event update trigger");
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("direct reopen event query");
    let mut payload = serde_json::from_str::<serde_json::Value>(
        &rows
            .next()
            .await
            .expect("direct reopen event row")
            .expect("direct reopen event")
            .get::<String>(0)
            .expect("direct reopen payload"),
    )
    .expect("direct reopen payload JSON");
    assert!(
        rows.next()
            .await
            .expect("direct reopen event uniqueness")
            .is_none()
    );
    let replacements = payload["replacement_actions"]
        .as_array_mut()
        .expect("replacement action array");
    assert!(replacements.len() >= 2);
    match corruption {
        "omission" => {
            replacements.pop();
        }
        "duplicate" => replacements[1] = replacements[0].clone(),
        "later_state" => replacements[0]["state"] = serde_json::json!("accepted"),
        "substitution" => replacements[0]["precedence"] = serde_json::json!(4_096),
        _ => unreachable!("closed event corruption"),
    }
    connection
        .sql_execute(
            "UPDATE coordination_role_events SET payload_json = ?
             WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
            vec![
                Value::Text(serde_json::to_string(&payload).expect("corrupt payload JSON")),
                Value::Text(workspace.to_string()),
            ],
        )
        .await
        .expect("corrupt direct reopen event");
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

    #[tokio::test]
    async fn reopened_task_recloses_with_fresh_ordered_ancestor_receipts_once() {
        let root = std::env::temp_dir().join(format!(
            "surgeist-agent-direct-reopen-reclosure-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("reclosure test directory");
        let database_path = root.join("coordination.db");
        let (store, workspace, project, repository) =
            lifecycle_store_isolated_with_task_count(&database_path, 2).await;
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
        let selected = "P02/I01/S01/C01/T01";
        let sibling = "P02/I01/S01/C01/T02";
        let cycle = "P02/I01/S01/C01";
        let initiative = "P02/I01";
        let project_path = "P02";
        let selected_before = current_review_receipt(&store, &workspace, selected).await;
        let sibling_before = current_review_receipt(&store, &workspace, sibling).await;
        let cycle_before = current_review_receipt(&store, &workspace, cycle).await;
        let initiative_before = current_review_receipt(&store, &workspace, initiative).await;
        let project_before = current_review_receipt(&store, &workspace, project_path).await;

        let result = reopen(
            &store,
            &workspace,
            &actor,
            selected,
            document_generations(&store, &workspace).await[selected],
            "reconcile one changed task through fresh ancestor receipts",
        )
        .await;

        for action in &result.reseeded_actions {
            assert_eq!(
                action_prerequisites(&store, &workspace, &action.action_id).await,
                (0, Vec::new()),
                "a pending replacement must not freeze invalidated receipt authority"
            );
        }

        let selected_action = reseeded_review_action_id(&store, &result, selected).await;
        let cycle_action = reseeded_review_action_id(&store, &result, cycle).await;
        let initiative_action = reseeded_review_action_id(&store, &result, initiative).await;
        let project_action = reseeded_review_action_id(&store, &result, project_path).await;
        let selected_receipt =
            accept_reseeded_review(&store, &workspace, &selected_action, 1).await;
        let cycle_receipt = accept_reseeded_review(&store, &workspace, &cycle_action, 2).await;
        let initiative_receipt =
            accept_reseeded_review(&store, &workspace, &initiative_action, 3).await;
        let project_receipt = accept_reseeded_review(&store, &workspace, &project_action, 4).await;

        assert_eq!(
            current_review_receipt(&store, &workspace, sibling).await,
            sibling_before,
            "the unaffected sibling must retain its exact accepted receipt"
        );

        let selected_after = current_review_receipt(&store, &workspace, selected).await;
        let cycle_after = current_review_receipt(&store, &workspace, cycle).await;
        let initiative_after = current_review_receipt(&store, &workspace, initiative).await;
        let project_after = current_review_receipt(&store, &workspace, project_path).await;
        assert_eq!(selected_after.0, selected_receipt);
        assert_eq!(cycle_after.0, cycle_receipt);
        assert_eq!(initiative_after.0, initiative_receipt);
        assert_eq!(project_after.0, project_receipt);
        for (prior, fresh) in [
            (&selected_before, &selected_after),
            (&cycle_before, &cycle_after),
            (&initiative_before, &initiative_after),
            (&project_before, &project_after),
        ] {
            assert_ne!(
                prior.0, fresh.0,
                "reconciliation must issue a fresh receipt"
            );
        }
        assert_eq!(
            action_prerequisites(&store, &workspace, &selected_after.1).await,
            (1, Vec::new()),
            "task review freezes its empty prerequisite closure exactly once"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &cycle_after.1).await,
            (
                1,
                vec![
                    (selected.into(), selected_after.0.clone()),
                    (sibling.into(), sibling_before.0.clone()),
                ],
            ),
            "cycle review freezes fresh changed-task and retained-sibling receipts in path order"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &initiative_after.1).await,
            (1, vec![(cycle.into(), cycle_after.0.clone())]),
            "initiative review freezes only the fresh cycle receipt"
        );
        assert_eq!(
            action_prerequisites(&store, &workspace, &project_after.1).await,
            (1, vec![(initiative.into(), initiative_after.0.clone())]),
            "project review freezes only the fresh initiative receipt"
        );

        direct_reopen_storage::validate_read_only(
            &store.database.connect().expect("validation connection"),
        )
        .await
        .expect("later authorized lifecycle state validates against reopen history");
        let committed = durable_state(&store, &workspace).await;
        drop(store);

        let reopened = CoordinationStore::open_isolated(&database_path)
            .await
            .expect("reopen after fresh reconciliation");
        assert_eq!(durable_state(&reopened, &workspace).await, committed);
        reopened
            .rebuild_projections()
            .await
            .expect("full rebuild after fresh reconciliation");
        assert_eq!(durable_state(&reopened, &workspace).await, committed);
        drop(reopened);
        drop(repository);
        std::fs::remove_dir_all(root).expect("remove reclosure test directory");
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
    async fn direct_reopen_event_rejects_reseed_omission_duplicate_substitution_or_later_state() {
        for corruption in ["omission", "duplicate", "substitution", "later_state"] {
            let (store, workspace, _project, _repository, actor) = completed_fixture(1).await;
            let selected = "P02/I01/S01/C01/T01";
            reopen(
                &store,
                &workspace,
                &actor,
                selected,
                document_generations(&store, &workspace).await[selected],
                "retain exact event-point replacement authority",
            )
            .await;
            let before_reopen = direct_reopen_storage::projection_bytes(
                &store
                    .database
                    .connect()
                    .expect("reopen projection connection"),
            )
            .await
            .expect("reopen projection bytes");
            let before_review = review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("review projection bytes");
            corrupt_direct_reopen_replacement_event(&store, &workspace, corruption).await;

            let error = direct_reopen_storage::validate_read_only(
                &store.database.connect().expect("validation connection"),
            )
            .await
            .expect_err("corrupt event-point reseed authority must fail closed");
            assert!(
                error.to_string().contains("direct reopen event-point"),
                "unexpected {corruption} error: {error}"
            );
            assert_eq!(
                direct_reopen_storage::projection_bytes(
                    &store
                        .database
                        .connect()
                        .expect("reopen projection connection"),
                )
                .await
                .expect("reopen projection bytes"),
                before_reopen
            );
            assert_eq!(
                review_graph_storage::projection_bytes(&store.database)
                    .await
                    .expect("review projection bytes"),
                before_review
            );
        }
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
