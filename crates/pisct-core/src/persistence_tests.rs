use pisct_db::{FactKey, FactTuple, InputFact, RelationName};
use tempfile::TempDir;

use super::*;
use crate::{identity::ProjectKey, path::ProjectPath};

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
    let (persistence, state) = Persistence::open(database, CoreLimits::default())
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
        Persistence::open(persistence.database.clone(), incompatible)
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
            &WriteBatch::new(),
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
    let mut foreign = WriteBatch::new();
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

    let mut unknown = WriteBatch::new();
    unknown
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new("pisct.core.v1.unknown").expect("relation"),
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
