use std::{fs, path::PathBuf};

use uuid::Uuid;

use super::{
    domain::WorkspaceId,
    review_graph::{
        ActionPrerequisitesFact, BoundaryReviewBasis, CycleMaterializationFact,
        MaterializationPredecessor, ReviewDecisionFact, ReviewDisposition, ReviewGraphFact,
        ReviewGraphMutation, ReviewInvalidationFact, ReviewPrerequisite,
    },
    review_graph_storage, sha256,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption},
};

fn digest(seed: &str) -> String {
    sha256::digest_hex(seed.as_bytes())
}

fn prerequisite(path: &str, generation: u64, receipt_id: &str) -> ReviewPrerequisite {
    ReviewPrerequisite::new(path, generation, receipt_id).expect("review prerequisite")
}

fn accepted_task(
    workspace_id: &WorkspaceId,
    request_key: &str,
    path: &str,
    receipt_id: &str,
) -> ReviewGraphMutation {
    let basis =
        BoundaryReviewBasis::freeze(path, 1, Vec::new(), digest("git")).expect("task basis");
    ReviewGraphMutation::new(
        workspace_id.clone(),
        request_key,
        ReviewGraphFact::ReviewDecision(
            ReviewDecisionFact::new(
                "task-review-action",
                basis,
                ReviewDisposition::Accepted,
                receipt_id,
                "review-evidence",
                Vec::new(),
            )
            .expect("accepted task review"),
        ),
    )
    .expect("review mutation")
}

async fn seed_exact_graph(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    suffix: &str,
) -> Vec<u8> {
    for (request, path, receipt) in [
        (
            format!("{suffix}-task-01"),
            "P01/I01/S01/C01/T01",
            "receipt-t01",
        ),
        (
            format!("{suffix}-task-02"),
            "P01/I01/S01/C01/T02",
            "receipt-t02",
        ),
    ] {
        review_graph_storage::persist(store, accepted_task(workspace_id, &request, path, receipt))
            .await
            .expect("accepted task review persisted");
    }

    let prerequisites = vec![
        prerequisite("P01/I01/S01/C01/T01", 1, "receipt-t01"),
        prerequisite("P01/I01/S01/C01/T02", 1, "receipt-t02"),
    ];
    let action = ActionPrerequisitesFact::new(
        "P01/I01/S01/C01",
        1,
        "cycle-review-action",
        prerequisites.clone(),
    )
    .expect("cycle action prerequisites");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("{suffix}-cycle-action"),
            ReviewGraphFact::ActionPrerequisites(action),
        )
        .expect("action mutation"),
    )
    .await
    .expect("action prerequisites persisted");

    let basis =
        BoundaryReviewBasis::freeze("P01/I01/S01/C01", 1, prerequisites, digest("cycle-git"))
            .expect("cycle review basis");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("{suffix}-cycle-review"),
            ReviewGraphFact::ReviewDecision(
                ReviewDecisionFact::new(
                    "cycle-review-action",
                    basis,
                    ReviewDisposition::Accepted,
                    "receipt-c01",
                    "cycle-review-evidence",
                    Vec::new(),
                )
                .expect("cycle review decision"),
            ),
        )
        .expect("cycle review mutation"),
    )
    .await
    .expect("cycle review persisted");

    let materialization = CycleMaterializationFact::new(
        "materialization-receipt",
        "P01/I01/S01/C02",
        1,
        "P01/I01/S01",
        4,
        digest("sequence"),
        vec![
            MaterializationPredecessor::new(
                "P01/I01/S01/C01",
                1,
                "publication-receipt",
                digest("publication-git"),
            )
            .expect("predecessor"),
        ],
        digest("available"),
        9,
    )
    .expect("materialization fact");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("{suffix}-materialize"),
            ReviewGraphFact::CycleMaterialized(materialization),
        )
        .expect("materialization mutation"),
    )
    .await
    .expect("materialization persisted");

    let invalidation = ReviewInvalidationFact::new(
        "invalidation-t02",
        "P01/I01/S01/C01/T02",
        1,
        "task-review-action",
        vec!["receipt-t02".to_owned()],
        digest("changed-task"),
    )
    .expect("invalidation lineage");
    review_graph_storage::persist(
        store,
        ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("{suffix}-invalidate"),
            ReviewGraphFact::ReviewInvalidated(invalidation),
        )
        .expect("invalidation mutation"),
    )
    .await
    .expect("invalidation lineage persisted");

    review_graph_storage::projection_bytes(&store.database)
        .await
        .expect("review projection bytes")
}

#[tokio::test]
async fn review_graph_replays_exact_prerequisites_and_receipts() {
    let database = FileBackedDatabase::new("replay");
    let workspace_id = WorkspaceId::generate();
    let before = {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("fresh exact catalog");
        let before = seed_exact_graph(&store, &workspace_id, "replay").await;
        review_graph_storage::validate_read_only(&store.database.connect().unwrap())
            .await
            .expect("live graph validates");
        store
            .rebuild_projections()
            .await
            .expect("projection rebuild");
        assert_eq!(
            review_graph_storage::projection_bytes(&store.database)
                .await
                .expect("rebuilt projection"),
            before,
            "rebuild must use the same deterministic reducer as live apply"
        );
        before
    };

    let reopened = CoordinationStore::open_isolated(database.path())
        .await
        .expect("exact graph restarts");
    assert_eq!(
        review_graph_storage::projection_bytes(&reopened.database)
            .await
            .expect("restart projection"),
        before
    );

    let retry = accepted_task(
        &workspace_id,
        "replay-task-01",
        "P01/I01/S01/C01/T01",
        "receipt-t01",
    );
    let first = review_graph_storage::persist(&reopened, retry.clone())
        .await
        .expect("exact retry");
    let second = review_graph_storage::persist(&reopened, retry)
        .await
        .expect("repeated exact retry");
    assert_eq!(
        serde_json::to_vec(&first).unwrap(),
        serde_json::to_vec(&second).unwrap(),
        "semantic retry receipts must be byte-exact"
    );
}

#[tokio::test]
async fn review_graph_rejects_missing_extra_or_divergent_rows() {
    for (label, corruption) in [
        (
            "missing",
            "DELETE FROM coordination_review_receipt_projection WHERE receipt_id = 'receipt-c01'",
        ),
        (
            "extra",
            "INSERT INTO coordination_action_prerequisite_projection (workspace_id, action_path, action_generation, action_id, prerequisite_path, prerequisite_generation, prerequisite_receipt_id, last_event_sequence) SELECT workspace_id, action_path, action_generation, action_id, 'P01/I01/S01/C01/T99', 1, 'receipt-extra', last_event_sequence FROM coordination_action_prerequisite_projection LIMIT 1",
        ),
        (
            "divergent",
            "UPDATE coordination_boundary_review_basis_projection SET git_evidence_digest = 'sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd'",
        ),
    ] {
        let store = CoordinationStore::open_memory_isolated()
            .await
            .expect("fresh exact catalog");
        let workspace_id = WorkspaceId::generate();
        seed_exact_graph(&store, &workspace_id, label).await;
        store
            .execute_test_sql(corruption)
            .await
            .expect("projection corruption fixture");
        let error = review_graph_storage::validate_read_only(&store.database.connect().unwrap())
            .await
            .expect_err("missing, extra, or divergent projection rows fail closed");
        assert!(matches!(
            error,
            CoordinationStoreError::CorruptLedger { .. }
        ));
    }

    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("fresh exact catalog");
    let workspace_id = WorkspaceId::generate();
    let first = accepted_task(
        &workspace_id,
        "changed-retry",
        "P01/I01/S01/C01/T01",
        "receipt-one",
    );
    review_graph_storage::persist(&store, first)
        .await
        .expect("first receipt");
    let changed = accepted_task(
        &workspace_id,
        "changed-retry",
        "P01/I01/S01/C01/T01",
        "receipt-changed",
    );
    assert!(matches!(
        review_graph_storage::persist(&store, changed).await,
        Err(CoordinationStoreError::ReviewGraphIdempotencyConflict { .. })
    ));

    assert!(
        ActionPrerequisitesFact::new("P01/I01/S01/C01", u64::MAX, "overflow", Vec::new(),).is_err()
    );

    let before_overflow = review_graph_storage::workspace_row_count(&store.database, &workspace_id)
        .await
        .expect("row count before overflow");
    let oversized_ids = (0..4_096)
        .map(|index| format!("receipt-{index:04}-{}", "a".repeat(240)))
        .collect();
    let oversized = ReviewInvalidationFact::new(
        "overflow-invalidation",
        "P01/I01/S01/C01/T01",
        1,
        "overflow-action",
        oversized_ids,
        digest("overflow"),
    )
    .expect("bounded row count can still exceed the response byte budget");
    assert!(
        review_graph_storage::persist(
            &store,
            ReviewGraphMutation::new(
                workspace_id.clone(),
                "overflow-result",
                ReviewGraphFact::ReviewInvalidated(oversized),
            )
            .expect("oversized result mutation"),
        )
        .await
        .is_err()
    );
    assert_eq!(
        review_graph_storage::workspace_row_count(&store.database, &workspace_id)
            .await
            .expect("row count after overflow"),
        before_overflow,
        "response overflow must publish no event, receipt, or projection row"
    );
}

#[tokio::test]
async fn review_graph_purge_is_atomic_and_workspace_isolated() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("fresh exact catalog");
    let first = WorkspaceId::generate();
    let second = WorkspaceId::generate();
    let first_bytes = seed_exact_graph(&store, &first, "first").await;
    seed_exact_graph(&store, &second, "second").await;

    let interrupted = with_interruption(
        MutationClassification::LifecyclePurgeWorkspace,
        InterruptionPoint::BeforeCommit,
        store.purge_workspace(&first),
    )
    .await;
    assert!(interrupted.is_err(), "interrupted purge must roll back");
    assert_eq!(
        review_graph_storage::workspace_projection_bytes(&store.database, &first)
            .await
            .expect("first projection after rollback"),
        first_bytes
    );

    store.purge_workspace(&first).await.expect("atomic purge");
    assert_eq!(
        review_graph_storage::workspace_row_count(&store.database, &first)
            .await
            .expect("first workspace count"),
        0
    );
    assert!(
        review_graph_storage::workspace_row_count(&store.database, &second)
            .await
            .expect("second workspace count")
            > 0,
        "purge must preserve another workspace"
    );

    let before_commit = with_interruption(
        MutationClassification::LifecycleReviewGraphMutation,
        InterruptionPoint::BeforeCommit,
        review_graph_storage::persist(
            &store,
            accepted_task(
                &first,
                "before-commit",
                "P01/I01/S01/C01/T03",
                "receipt-before-commit",
            ),
        ),
    )
    .await;
    assert!(before_commit.is_err());
    assert_eq!(
        review_graph_storage::workspace_row_count(&store.database, &first)
            .await
            .expect("rolled-back review graph row count"),
        0,
        "pre-commit interruption must roll back event, receipt, and projection"
    );

    let interrupted_mutation = with_interruption(
        MutationClassification::LifecycleReviewGraphMutation,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
        review_graph_storage::persist(
            &store,
            accepted_task(
                &first,
                "after-commit",
                "P01/I01/S01/C01/T03",
                "receipt-after-commit",
            ),
        ),
    )
    .await;
    assert!(interrupted_mutation.is_err());
    review_graph_storage::persist(
        &store,
        accepted_task(
            &first,
            "after-commit",
            "P01/I01/S01/C01/T03",
            "receipt-after-commit",
        ),
    )
    .await
    .expect("receipt-first retry after lost acknowledgement");

    let left = review_graph_storage::persist(
        &store,
        accepted_task(
            &first,
            "concurrent-left",
            "P01/I01/S01/C01/T04",
            "receipt-left",
        ),
    );
    let right = review_graph_storage::persist(
        &store,
        accepted_task(
            &second,
            "concurrent-right",
            "P01/I01/S01/C01/T04",
            "receipt-right",
        ),
    );
    let (left, right) = tokio::join!(left, right);
    left.expect("left concurrent writer");
    right.expect("right concurrent writer");
    review_graph_storage::validate_read_only(&store.database.connect().unwrap())
        .await
        .expect("concurrent graph validates");
}

struct FileBackedDatabase {
    root: PathBuf,
}

impl FileBackedDatabase {
    fn new(label: &str) -> Self {
        Self {
            root: std::env::temp_dir()
                .join(format!("surgeist-review-graph-{label}-{}", Uuid::now_v7())),
        }
    }

    fn path(&self) -> PathBuf {
        self.root.join("coordination.db")
    }
}

impl Drop for FileBackedDatabase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
