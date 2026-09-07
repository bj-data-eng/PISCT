use pisct_db::{DocumentBody, FactKey, FactTuple, InputFact, RelationName};
use tempfile::TempDir;

use super::*;
use crate::{StorageRecordLimit, identity::ProjectKey, path::ProjectPath};

impl Persistence {
    /// Checks an exact natural post-state identity without creating a receipt.
    async fn reconcile(&self, expected: &DomainState) -> Result<bool> {
        Ok(&self.load().await? == expected)
    }
}

async fn persistence() -> (TempDir, Persistence, DomainState) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(directory.path().join("core.db"))
        .await
        .expect("database opens");
    let (persistence, state) = Persistence::open(
        database,
        CoreLimits::default(),
        StorageRecordLimit::default(),
    )
    .await
    .expect("core opens");
    (directory, persistence, state)
}

#[tokio::test]
async fn initializes_and_reloads_one_exact_storage_contract() {
    let (_directory, persistence, state) = persistence().await;
    assert_eq!(persistence.load().await.expect("reload"), state);

    let incompatible = CoreLimits::new(
        4_095,
        128,
        512,
        8,
        1024 * 1024,
        1024 * 1024,
        128,
        1_024,
        64,
        64,
        64,
    )
    .expect("valid but incompatible limits");
    assert!(
        Persistence::open(
            persistence.database.clone(),
            incompatible,
            StorageRecordLimit::default(),
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn project_epoch_cas_and_exact_retry_reconcile_without_receipts() {
    let (_directory, persistence, initial) = persistence().await;
    let workspace = WorkspaceName::new("workspace").expect("workspace");
    let project = ProjectKey::new(workspace, "P01".parse::<ProjectPath>().expect("project"));

    let first_fact = AuthoritativeFact::new(
        Relation::ProjectState,
        [
            Value::Text("workspace".into()),
            Value::Text("P01".into()),
            Value::Tuple(Vec::new()),
            Value::Bool(false),
        ],
    )
    .expect("fact");
    let mut first = StateMutation::new();
    first.assert_fact(first_fact).expect("assertion");
    first.touch_workspace(project.workspace().clone());
    first.touch_project(project.clone());
    let first = persistence
        .commit(&initial, first)
        .await
        .expect("first commit")
        .into_state();

    let document = persistence
        .prepare_document(Value::Text("immutable planning body".into()))
        .expect("prepared document");
    let second_fact = AuthoritativeFact::new(
        Relation::PlanningDocument,
        [
            Value::Text("workspace".into()),
            Value::Text("P01/V01".into()),
            Value::U64(1),
            document.reference().to_value(),
        ],
    )
    .expect("fact");
    let mut second = StateMutation::new();
    second.assert_fact(second_fact).expect("assertion");
    second.create_document(document).expect("prepared document");
    second.touch_project(project.clone());

    let committed = persistence
        .commit(&first, second.clone())
        .await
        .expect("second commit");
    assert_eq!(committed.disposition(), CommitDisposition::Applied);
    assert_eq!(
        committed
            .state()
            .project_epoch(&project)
            .expect("epoch")
            .epoch(),
        2
    );

    let retried = persistence
        .commit(&first, second)
        .await
        .expect("exact retry reconciles");
    assert_eq!(retried.disposition(), CommitDisposition::Reconciled);
    assert_eq!(retried.state(), committed.state());
    assert!(
        persistence
            .reconcile(committed.state())
            .await
            .expect("reconcile")
    );
}

#[tokio::test]
async fn lost_commit_acknowledgement_reloads_the_exact_natural_post_state() {
    let (_directory, persistence, initial) = persistence().await;
    let workspace = WorkspaceName::new("workspace").expect("workspace");
    let mut mutation = StateMutation::new();
    mutation.touch_workspace(workspace);
    let committed = persistence
        .commit(&initial, mutation)
        .await
        .expect("authoritative commit");
    let proposed = committed.state().clone();

    // The database has committed `proposed`, but the caller observes the
    // same classification produced by a lost commit acknowledgement. The
    // natural post-state reload must recover success without a receipt or
    // a second write.
    let reconciled = persistence
        .reconcile_commit_after_kind(
            &initial,
            proposed.clone(),
            &persistence.preparation().write_batch(),
            DatabaseErrorKind::CommitOutcomeUnknown,
        )
        .await
        .expect("lost acknowledgement reconciles");
    assert_eq!(reconciled.disposition(), CommitDisposition::Reconciled);
    assert_eq!(reconciled.state(), &proposed);
    assert_eq!(persistence.load().await.expect("reload"), proposed);
}

#[tokio::test]
async fn workspace_epoch_can_guard_workspace_scoped_mutations() {
    let (_directory, persistence, initial) = persistence().await;
    let workspace = WorkspaceName::new("workspace").expect("workspace");

    let mut attach = StateMutation::new();
    attach.touch_workspace(workspace.clone());
    let attached = persistence
        .commit(&initial, attach)
        .await
        .expect("attachment commit")
        .into_state();
    assert_eq!(
        attached
            .workspace_epoch(&workspace)
            .expect("workspace epoch")
            .epoch(),
        1
    );

    let mut detach = StateMutation::new();
    detach.touch_workspace(workspace.clone());
    let detached = persistence
        .commit(&attached, detach)
        .await
        .expect("detachment commit")
        .into_state();
    assert_eq!(
        detached
            .workspace_epoch(&workspace)
            .expect("workspace epoch")
            .epoch(),
        2
    );
}

#[tokio::test]
async fn unknown_owned_relation_fails_closed_without_harming_foreign_facts() {
    let (_directory, persistence, _initial) = persistence().await;
    let mut foreign = persistence.preparation().write_batch();
    foreign
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new("foreign.v1.fact").expect("relation"),
                FactTuple::new(Value::Tuple(vec![Value::U64(1)]).encode()),
            ),
            None,
        ))
        .expect("foreign fact");
    persistence
        .database
        .apply(&foreign)
        .await
        .expect("foreign fact commits");
    persistence.load().await.expect("foreign namespace ignored");

    let mut unknown = persistence.preparation().write_batch();
    unknown
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new("pisct.core.v3.unknown").expect("relation"),
                FactTuple::new(Value::Tuple(vec![Value::U64(1)]).encode()),
            ),
            None,
        ))
        .expect("unknown fact");
    persistence
        .database
        .apply(&unknown)
        .await
        .expect("unknown raw fact commits");
    let error = persistence.load().await.expect_err("owned relation fails");
    assert_eq!(error.kind(), ErrorKind::CorruptState);
}

fn planning_fact(reference: DocumentReference) -> AuthoritativeFact {
    AuthoritativeFact::new(
        Relation::PlanningDocument,
        [
            Value::Text("workspace".into()),
            Value::Text("P01/V01".into()),
            Value::U64(1),
            reference.to_value(),
        ],
    )
    .expect("planning document reference")
}

#[tokio::test]
async fn encoded_storage_record_bound_is_exact_and_operational_on_reopen() {
    let (_directory, persistence, initial) = persistence().await;
    let value = Value::Text("a".repeat(4_096));
    // The limit counts the complete Value encoding, not its text payload.
    let encoded_bytes = value.encode().len();
    assert!(encoded_bytes > 4_096);
    let (bounded, reopened) = Persistence::open(
        persistence.database.clone(),
        CoreLimits::default(),
        StorageRecordLimit::new(encoded_bytes).expect("positive byte limit"),
    )
    .await
    .expect("operational limit is not persisted semantic configuration");
    assert_eq!(reopened, initial);

    let prepared = bounded
        .prepare_document(value.clone())
        .expect("exact N bytes");
    let reference = prepared.reference();
    let oversized = Value::Text("a".repeat(4_097));
    assert_eq!(oversized.encode().len(), encoded_bytes + 1);
    let error = bounded
        .prepare_document(oversized)
        .expect_err("N + 1 encoded bytes are rejected");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(error.phase(), Phase::Normalize);
    assert_eq!(
        bounded
            .load()
            .await
            .expect("failed prepare changes no state"),
        initial
    );

    let mut mutation = StateMutation::new();
    mutation
        .assert_fact(planning_fact(reference))
        .expect("assertion");
    mutation.create_document(prepared).expect("document");
    mutation.touch_workspace(WorkspaceName::new("workspace").expect("workspace"));
    let committed = bounded
        .commit(&initial, mutation)
        .await
        .expect("exact bound commit");
    assert_eq!(committed.state().document(reference), Some(&value));
    assert_eq!(
        bounded.load().await.expect("exact N bytes reload"),
        *committed.state()
    );

    let (_, wider_state) = Persistence::open(
        bounded.database.clone(),
        CoreLimits::default(),
        StorageRecordLimit::default(),
    )
    .await
    .expect("larger operational limit reopens the same storage family");
    assert_eq!(wider_state, *committed.state());
    let error = match Persistence::open(
        bounded.database.clone(),
        CoreLimits::default(),
        StorageRecordLimit::new(encoded_bytes - 1).expect("positive limit"),
    )
    .await
    {
        Ok(_) => panic!("stored N + 1 record must exceed the lower operational cap"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(error.phase(), Phase::Load);
    assert_eq!(
        bounded.load().await.expect("failed reopen preserves state"),
        wider_state
    );
}

#[tokio::test]
async fn oversized_stored_record_is_rejected_before_value_decoding() {
    let (_directory, persistence, _initial) = persistence().await;
    let raw = persistence
        .preparation()
        .prepare_document(DocumentBody::new(vec![0xff; 4_097]))
        .expect("opaque database body");
    let reference = DocumentReference::new(raw.document_id(), Revision::INITIAL);
    let mut batch = persistence.preparation().write_batch();
    batch.create_document(raw).expect("raw document");
    batch
        .assert_fact(planning_fact(reference).to_input_fact())
        .expect("reference");
    persistence
        .database
        .apply(&batch)
        .await
        .expect("opaque bytes stored");

    for (limit, expected) in [
        (4_096, ErrorKind::ResourceLimit),
        (4_097, ErrorKind::CorruptState),
    ] {
        let error = match Persistence::open(
            persistence.database.clone(),
            CoreLimits::default(),
            StorageRecordLimit::new(limit).expect("positive limit"),
        )
        .await
        {
            Ok(_) => panic!("malformed record must never open"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), expected);
        if expected == ErrorKind::ResourceLimit {
            assert_eq!(error.phase(), Phase::Load);
        }
    }
}

#[tokio::test]
async fn commit_checks_newly_referenced_historical_record_before_publishing_facts() {
    let (_directory, persistence, initial) = persistence().await;
    let raw = persistence
        .preparation()
        .prepare_document(DocumentBody::new(Value::Text("a".repeat(4_096)).encode()))
        .expect("historical body");
    let reference = DocumentReference::new(raw.document_id(), Revision::INITIAL);
    let mut batch = persistence.preparation().write_batch();
    batch.create_document(raw).expect("historical document");
    persistence
        .database
        .apply(&batch)
        .await
        .expect("unreferenced history stored");
    let (bounded, reopened) = Persistence::open(
        persistence.database.clone(),
        CoreLimits::default(),
        StorageRecordLimit::new(4_096).expect("positive limit"),
    )
    .await
    .expect("unreferenced storage does not enter the core projection");
    assert_eq!(reopened, initial);
    let before = bounded.database.input_facts().await.expect("before facts");

    let mut mutation = StateMutation::new();
    mutation
        .assert_fact(planning_fact(reference))
        .expect("reference");
    mutation.touch_workspace(WorkspaceName::new("workspace").expect("workspace"));
    let error = bounded
        .commit(&initial, mutation)
        .await
        .expect_err("oversized history cannot become authoritative");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(error.phase(), Phase::Load);
    assert_eq!(
        bounded.database.input_facts().await.expect("after facts"),
        before
    );
    assert_eq!(
        bounded.load().await.expect("failed commit preserves state"),
        initial
    );
    assert!(
        bounded
            .database
            .document(reference.document_id())
            .await
            .expect("history read")
            .is_some()
    );
}

#[tokio::test]
async fn epoch_revision_obeys_record_limit_before_atomic_commit() {
    let (_directory, persistence, initial) = persistence().await;
    let workspace = WorkspaceName::new("workspace").expect("workspace");
    let mut first = StateMutation::new();
    first.touch_workspace(workspace.clone());
    let first = persistence
        .commit(&initial, first)
        .await
        .expect("initial workspace")
        .into_state();
    let largest_current = first
        .cloned_documents()
        .values()
        .map(|value| value.encode().len())
        .max()
        .expect("storage contract exists");
    let (bounded, reopened) = Persistence::open(
        persistence.database.clone(),
        CoreLimits::default(),
        StorageRecordLimit::new(largest_current).expect("positive limit"),
    )
    .await
    .expect("every current record fits");
    assert_eq!(reopened, first);
    let marker = PlanningPurgeMarker::new(
        "P01".parse().expect("project"),
        "P01/I01/S01/C01/T01".parse().expect("deep purge target"),
        1,
        1,
    );
    let next_body = workspace_epoch_body_with_marker(&workspace, 2, Some(marker));
    assert!(
        next_body.encode().len() > largest_current,
        "purge marker makes the next encoded epoch exceed the existing-record bound"
    );
    let mut mutation = StateMutation::new();
    mutation.mark_workspace_purge(workspace, marker);
    let error = bounded
        .commit(&first, mutation)
        .await
        .expect_err("direct epoch revision is bounded");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(error.phase(), Phase::Normalize);
    assert_eq!(
        bounded
            .load()
            .await
            .expect("failed epoch revision preserves state"),
        first
    );
}
