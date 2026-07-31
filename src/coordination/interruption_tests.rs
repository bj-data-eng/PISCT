use std::fmt::Debug;

use turso::{Builder, Value};

use super::{
    bootstrap_tests::{
        canonical_project_intent, initial_import_command, project_entry, strict_packet,
    },
    document_tests::interruption_document_command,
    domain::NormalizedCommand,
    git_tests::prove_git_interruption,
    role_tests::prove_lifecycle_interruption,
    store::CoordinationStore,
    transaction_boundary::{
        CleanupPredicate, InterruptionEffect, InterruptionPoint, MutationClassification,
        ReplayEquivalence, StoreSql as _, interruption_catalog, with_interruption,
    },
};

fn exact_retry_replay(point: InterruptionPoint) -> ReplayEquivalence {
    match point {
        InterruptionPoint::BeforeCommit => ReplayEquivalence::NoEffectThenSingleCommit,
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            ReplayEquivalence::ExactRetryReturnsDurableResult
        }
    }
}

fn assert_interrupted<T: Debug, E: Debug>(
    result: Result<T, E>,
    classification: MutationClassification,
) {
    let error = result.expect_err("the selected real owning operation must be interrupted");
    assert!(
        format!("{error:?}").contains("test-only mutation interruption"),
        "{classification:?} returned the wrong error: {error:?}"
    );
}

async fn schema_table_count(database: &turso::Database) -> usize {
    let connection = database.connect().expect("schema read connection");
    let mut rows = connection
        .sql_query(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            Vec::<Value>::new(),
        )
        .await
        .expect("schema table query");
    let mut count = 0;
    while rows.next().await.expect("schema table row").is_some() {
        count += 1;
    }
    count
}

async fn prove_initialize_schema(point: InterruptionPoint) -> ReplayEquivalence {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("in-memory database");
    assert_eq!(schema_table_count(&database).await, 0);
    assert_interrupted(
        with_interruption(
            MutationClassification::InitializeSchema,
            point,
            CoordinationStore::from_database(database.clone()),
        )
        .await,
        MutationClassification::InitializeSchema,
    );
    match point {
        InterruptionPoint::BeforeCommit => assert_eq!(schema_table_count(&database).await, 0),
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            assert!(schema_table_count(&database).await > 0)
        }
    }
    let store = CoordinationStore::from_database(database)
        .await
        .expect("initialize or validate after interruption");
    assert!(
        !store
            .schema_tables()
            .await
            .expect("schema readback")
            .is_empty()
    );
    exact_retry_replay(point)
}

async fn normalized_create_command() -> NormalizedCommand {
    let seed = CoordinationStore::open_memory().await.expect("seed store");
    seed.create(canonical_project_intent(
        "/workspace/interruption-normalized-create",
        "Project",
        0,
    ))
    .await
    .expect("seed normalized create command");
    serde_json::from_str(&seed.event_command(1).await.expect("seed event command"))
        .expect("normalized create command")
}

async fn command_case(
    classification: MutationClassification,
) -> (CoordinationStore, NormalizedCommand) {
    match classification {
        MutationClassification::CoordinationCreate => (
            CoordinationStore::open_memory()
                .await
                .expect("target store"),
            normalized_create_command().await,
        ),
        MutationClassification::CoordinationEditDocument
        | MutationClassification::CoordinationPublishRevision
        | MutationClassification::CoordinationPublishSnapshot
        | MutationClassification::CoordinationRecordFinding => {
            interruption_document_command(classification).await
        }
        MutationClassification::CoordinationBootstrapImport => {
            let command = initial_import_command(
                strict_packet("P01", vec![project_entry("P01")], Vec::new()),
                "/workspace/interruption-bootstrap-import",
            )
            .1;
            (
                CoordinationStore::open_memory()
                    .await
                    .expect("target store"),
                command,
            )
        }
        MutationClassification::InitializeSchema
        | MutationClassification::CreateHierarchy
        | MutationClassification::RebuildProjections
        | MutationClassification::LifecycleProjectStarted
        | MutationClassification::LifecycleAssignmentCheckedOut
        | MutationClassification::LifecycleAssignmentTransitioned
        | MutationClassification::LifecyclePlanningSnapshotProposed
        | MutationClassification::LifecyclePlanningSnapshotReturned
        | MutationClassification::LifecyclePlanningSnapshotAccepted
        | MutationClassification::LifecycleReturnedRetried
        | MutationClassification::LifecycleTransitioned
        | MutationClassification::LifecycleDependenciesEdited
        | MutationClassification::LifecycleAcceptedReopened
        | MutationClassification::LifecycleFindingResolved
        | MutationClassification::LifecycleVerificationRecorded
        | MutationClassification::LifecyclePurgeWorkspace
        | MutationClassification::GitRegisterWorktree
        | MutationClassification::GitCheckoutAssignment
        | MutationClassification::GitRegisterAndCheckoutAssignment
        | MutationClassification::GitReleaseCompletion
        | MutationClassification::GitReleaseCheckIn
        | MutationClassification::GitReleasePlanningRevision
        | MutationClassification::GitReleaseCoordinatorRecovery
        | MutationClassification::GitRecordSubmission
        | MutationClassification::GitPrepareGeneratedOperation
        | MutationClassification::GitAdvanceGeneratedOperation
        | MutationClassification::GitRecordReconciledGeneratedOperation
        | MutationClassification::GitCancelGeneratedOperation
        | MutationClassification::PublicationPreparePush
        | MutationClassification::PublicationPrepareFsck
        | MutationClassification::PublicationRegisterAttestation
        | MutationClassification::PublicationCancelAttestation
        | MutationClassification::PublicationSupersedeAttestations
        | MutationClassification::PublicationBeginAttempt
        | MutationClassification::PublicationMarkExternalApplied
        | MutationClassification::PublicationMarkKnownNoMutation
        | MutationClassification::PublicationRecord => {
            unreachable!("not a normalized coordination command")
        }
    }
}

async fn prove_coordination_command(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    let (store, command) = command_case(classification).await;
    let before_count = store.event_count().await.expect("event count before");
    let before_projection = store
        .planning_state_bytes()
        .await
        .expect("projection before");
    assert_interrupted(
        with_interruption(classification, point, store.execute(&command)).await,
        classification,
    );
    let interrupted_count = store.event_count().await.expect("interrupted event count");
    match point {
        InterruptionPoint::BeforeCommit => {
            assert_eq!(interrupted_count, before_count, "{classification:?}");
        }
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            assert_eq!(interrupted_count, before_count + 1, "{classification:?}");
        }
    }
    store.execute(&command).await.expect("exact command retry");
    assert_eq!(
        store.event_count().await.expect("retried event count"),
        before_count + 1,
        "{classification:?} exact retry must commit once"
    );
    let committed_projection = store
        .planning_state_bytes()
        .await
        .expect("committed projection");
    assert_ne!(
        committed_projection, before_projection,
        "{classification:?}"
    );
    store.rebuild_projections().await.expect("planning replay");
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("replayed projection"),
        committed_projection,
        "{classification:?} replay must be byte-equivalent"
    );
    exact_retry_replay(point)
}

async fn prove_create_hierarchy(point: InterruptionPoint) -> ReplayEquivalence {
    let store = CoordinationStore::open_memory().await.expect("store");
    let intent = canonical_project_intent("/workspace/interruption-create-hierarchy", "Project", 0);
    assert_interrupted(
        with_interruption(
            MutationClassification::CreateHierarchy,
            point,
            store.create(intent.clone()),
        )
        .await,
        MutationClassification::CreateHierarchy,
    );
    assert_eq!(
        store.event_count().await.expect("interrupted event count"),
        usize::from(point == InterruptionPoint::AfterCommitBeforeAcknowledge) as u64
    );
    let receipt = store.create(intent).await.expect("exact create retry");
    assert_eq!(receipt.path, "P01");
    assert_eq!(store.event_count().await.expect("retried event count"), 1);
    let committed = store
        .planning_state_bytes()
        .await
        .expect("committed projection");
    store.rebuild_projections().await.expect("planning replay");
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("replayed projection"),
        committed
    );
    exact_retry_replay(point)
}

async fn prove_rebuild_projections(point: InterruptionPoint) -> ReplayEquivalence {
    let store = CoordinationStore::open_memory().await.expect("store");
    store
        .create(canonical_project_intent(
            "/workspace/interruption-rebuild",
            "Project",
            0,
        ))
        .await
        .expect("seed project");
    let before = store
        .planning_state_bytes()
        .await
        .expect("projection before");
    assert_interrupted(
        with_interruption(
            MutationClassification::RebuildProjections,
            point,
            store.rebuild_projections(),
        )
        .await,
        MutationClassification::RebuildProjections,
    );
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("interrupted projection"),
        before
    );
    store.rebuild_projections().await.expect("rebuild retry");
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("retried projection"),
        before
    );
    assert_eq!(store.event_count().await.expect("connection reuse"), 1);
    exact_retry_replay(point)
}

async fn prove_store_interruption(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    match classification {
        MutationClassification::InitializeSchema => prove_initialize_schema(point).await,
        MutationClassification::CreateHierarchy => prove_create_hierarchy(point).await,
        MutationClassification::CoordinationCreate
        | MutationClassification::CoordinationEditDocument
        | MutationClassification::CoordinationPublishRevision
        | MutationClassification::CoordinationPublishSnapshot
        | MutationClassification::CoordinationRecordFinding
        | MutationClassification::CoordinationBootstrapImport => {
            prove_coordination_command(classification, point).await
        }
        MutationClassification::RebuildProjections => prove_rebuild_projections(point).await,
        MutationClassification::LifecycleProjectStarted
        | MutationClassification::LifecycleAssignmentCheckedOut
        | MutationClassification::LifecycleAssignmentTransitioned
        | MutationClassification::LifecyclePlanningSnapshotProposed
        | MutationClassification::LifecyclePlanningSnapshotReturned
        | MutationClassification::LifecyclePlanningSnapshotAccepted
        | MutationClassification::LifecycleReturnedRetried
        | MutationClassification::LifecycleTransitioned
        | MutationClassification::LifecycleDependenciesEdited
        | MutationClassification::LifecycleAcceptedReopened
        | MutationClassification::LifecycleFindingResolved
        | MutationClassification::LifecycleVerificationRecorded
        | MutationClassification::LifecyclePurgeWorkspace
        | MutationClassification::GitRegisterWorktree
        | MutationClassification::GitCheckoutAssignment
        | MutationClassification::GitRegisterAndCheckoutAssignment
        | MutationClassification::GitReleaseCompletion
        | MutationClassification::GitReleaseCheckIn
        | MutationClassification::GitReleasePlanningRevision
        | MutationClassification::GitReleaseCoordinatorRecovery
        | MutationClassification::GitRecordSubmission
        | MutationClassification::GitPrepareGeneratedOperation
        | MutationClassification::GitAdvanceGeneratedOperation
        | MutationClassification::GitRecordReconciledGeneratedOperation
        | MutationClassification::GitCancelGeneratedOperation
        | MutationClassification::PublicationPreparePush
        | MutationClassification::PublicationPrepareFsck
        | MutationClassification::PublicationRegisterAttestation
        | MutationClassification::PublicationCancelAttestation
        | MutationClassification::PublicationSupersedeAttestations
        | MutationClassification::PublicationBeginAttempt
        | MutationClassification::PublicationMarkExternalApplied
        | MutationClassification::PublicationMarkKnownNoMutation
        | MutationClassification::PublicationRecord => unreachable!("not store-owned"),
    }
}

#[tokio::test]
async fn p04_c02_t07_every_catalog_row_invokes_its_real_owning_operation() {
    for row in interruption_catalog() {
        assert!(matches!(row.cleanup, CleanupPredicate::ConnectionReusable));
        match row.point {
            InterruptionPoint::BeforeCommit => {
                assert_eq!(row.effect, InterruptionEffect::Rollback);
            }
            InterruptionPoint::AfterCommitBeforeAcknowledge => {
                assert_eq!(row.effect, InterruptionEffect::CompleteCommit);
                assert_ne!(
                    row.replay_equivalence,
                    ReplayEquivalence::NoEffectThenSingleCommit
                );
            }
        }
        let classification = MutationClassification::ALL
            .iter()
            .copied()
            .find(|classification| {
                classification.catalog_entry().classification_id == row.classification_id
            })
            .expect("catalog classification");
        assert_eq!(row.procedure, classification.procedure());
        match classification {
            MutationClassification::InitializeSchema
            | MutationClassification::CreateHierarchy
            | MutationClassification::CoordinationCreate
            | MutationClassification::CoordinationEditDocument
            | MutationClassification::CoordinationPublishRevision
            | MutationClassification::CoordinationPublishSnapshot
            | MutationClassification::CoordinationRecordFinding
            | MutationClassification::CoordinationBootstrapImport
            | MutationClassification::RebuildProjections => {
                let observed = prove_store_interruption(classification, row.point).await;
                assert_eq!(observed, row.replay_equivalence, "{classification:?}");
            }
            MutationClassification::LifecycleProjectStarted
            | MutationClassification::LifecycleAssignmentCheckedOut
            | MutationClassification::LifecycleAssignmentTransitioned
            | MutationClassification::LifecyclePlanningSnapshotProposed
            | MutationClassification::LifecyclePlanningSnapshotReturned
            | MutationClassification::LifecyclePlanningSnapshotAccepted
            | MutationClassification::LifecycleReturnedRetried
            | MutationClassification::LifecycleDependenciesEdited
            | MutationClassification::LifecycleAcceptedReopened
            | MutationClassification::LifecycleFindingResolved
            | MutationClassification::LifecycleVerificationRecorded
            | MutationClassification::LifecyclePurgeWorkspace => {
                let observed = prove_lifecycle_interruption(classification, row.point).await;
                assert_eq!(observed, row.replay_equivalence, "{classification:?}");
            }
            MutationClassification::GitRegisterWorktree
            | MutationClassification::GitCheckoutAssignment
            | MutationClassification::GitRegisterAndCheckoutAssignment
            | MutationClassification::GitReleaseCompletion
            | MutationClassification::GitReleaseCheckIn
            | MutationClassification::GitReleasePlanningRevision
            | MutationClassification::GitReleaseCoordinatorRecovery
            | MutationClassification::GitRecordSubmission
            | MutationClassification::GitPrepareGeneratedOperation
            | MutationClassification::GitAdvanceGeneratedOperation
            | MutationClassification::GitRecordReconciledGeneratedOperation
            | MutationClassification::GitCancelGeneratedOperation
            | MutationClassification::PublicationPreparePush
            | MutationClassification::PublicationPrepareFsck
            | MutationClassification::PublicationRegisterAttestation
            | MutationClassification::PublicationCancelAttestation
            | MutationClassification::PublicationSupersedeAttestations
            | MutationClassification::PublicationBeginAttempt
            | MutationClassification::PublicationMarkExternalApplied
            | MutationClassification::PublicationMarkKnownNoMutation
            | MutationClassification::PublicationRecord => {
                let observed = prove_git_interruption(classification, row.point).await;
                assert_eq!(observed, row.replay_equivalence, "{classification:?}");
            }
            MutationClassification::LifecycleTransitioned => {
                unreachable!("replay-only classifications have no catalog row")
            }
        }
    }
}

#[test]
fn p04_c02_t07_catalog_classification_lookup_is_unique() {
    for row in interruption_catalog() {
        assert_eq!(
            MutationClassification::ALL
                .iter()
                .filter(|classification| {
                    classification.catalog_entry().classification_id == row.classification_id
                })
                .count(),
            1,
            "{}",
            row.classification_id
        );
    }
}
