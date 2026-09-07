use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_db::{
    BatchError, Database, DocumentBody, DocumentRevision, EntityAddress, EntityCreate, ErrorKind,
    FactKey, FactTuple, InputFact, ReadDatabase, RelationName, Revision,
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(1);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "pisct-db-snapshot-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).expect("unique fixture directory");
        Self(directory)
    }
    fn path(&self) -> PathBuf {
        self.0.join("state.db")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove this test's exact fixture directory");
    }
}

fn fact(value: &[u8]) -> InputFact {
    InputFact::new(
        FactKey::new(
            RelationName::new("example").expect("nonempty relation"),
            FactTuple::new(value),
        ),
        None,
    )
}

#[tokio::test]
async fn competing_preparation_rejects_before_any_fact_or_document_effect() {
    let fixture = Fixture::new();
    let first = Database::open(fixture.path()).await.expect("initialize");
    let second = Database::open_existing(fixture.path())
        .await
        .expect("second owner");
    let winner = first.prepare().await.expect("winner snapshot");
    let loser = second
        .prepare()
        .await
        .expect("same-position loser snapshot");
    assert_eq!(winner.snapshot().revision(), loser.snapshot().revision());
    let first_doc = winner
        .prepare_document(DocumentBody::new(b"winner".as_slice()))
        .expect("first allocation");
    let second_doc = loser
        .prepare_document(DocumentBody::new(b"loser".as_slice()))
        .expect("competing allocation");
    assert_eq!(first_doc.document_id(), second_doc.document_id());
    let mut winning_batch = winner.write_batch();
    winning_batch
        .create_document(first_doc.clone())
        .expect("winner document");
    winning_batch
        .assert_fact(fact(b"winner"))
        .expect("winner fact");
    first
        .apply(&winning_batch)
        .await
        .expect("first commit wins");
    let mut losing_batch = loser.write_batch();
    losing_batch
        .create_document(second_doc)
        .expect("loser document");
    losing_batch
        .assert_fact(fact(b"loser"))
        .expect("loser fact");
    let error = second
        .apply(&losing_batch)
        .await
        .expect_err("old snapshot cannot write any effects");
    assert_eq!(error.kind(), ErrorKind::Stale);
    let observed = second.snapshot().await.expect("fresh snapshot");
    assert_eq!(observed.input_facts(), &[fact(b"winner")]);
    assert_eq!(
        observed
            .document(first_doc.document_id())
            .expect("winning document")
            .body()
            .as_bytes(),
        b"winner"
    );
    assert_eq!(
        observed.revision().get(),
        winner.snapshot().revision().get() + 1
    );
    let retry = second
        .prepare()
        .await
        .expect("new invocation re-evaluates current state");
    assert!(
        retry
            .prepare_document(DocumentBody::new([]))
            .expect("fresh allocation")
            .document_id()
            > first_doc.document_id()
    );
}

#[tokio::test]
async fn preparation_cannot_be_mixed_or_applied_by_another_owner() {
    let fixture = Fixture::new();
    let owner = Database::open(fixture.path()).await.expect("initialize");
    let other = Database::open_existing(fixture.path())
        .await
        .expect("independent owner");
    let original = owner.prepare().await.expect("first preparation");
    let independent = owner
        .prepare()
        .await
        .expect("independent preparation at same revision");
    let document = original
        .prepare_document(DocumentBody::new([]))
        .expect("document");
    let mut mismatched = independent.write_batch();
    assert_eq!(
        mismatched.create_document(document.clone()),
        Err(BatchError::MixedPreparation)
    );
    let mut batch = original.write_batch();
    batch.create_document(document).expect("matching document");
    assert_eq!(
        other
            .apply(&batch)
            .await
            .expect_err("another owner cannot relabel preparation")
            .kind(),
        ErrorKind::Conflict
    );
    owner
        .clone()
        .apply(&batch)
        .await
        .expect("clones retain exact owner authority");
}

#[tokio::test]
async fn captured_facts_current_pointers_and_history_do_not_change_after_commit() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.path()).await.expect("initialize");
    let preparation = database.prepare().await.expect("initial preparation");
    let create = preparation
        .prepare_document(DocumentBody::new(b"before".as_slice()))
        .expect("allocate");
    let id = create.document_id();
    let mut batch = preparation.write_batch();
    batch.create_document(create).expect("document");
    batch.assert_fact(fact(b"before")).expect("fact");
    database.apply(&batch).await.expect("initial commit");
    let reader = ReadDatabase::open(fixture.path())
        .await
        .expect("query-only reader while writer is alive");
    let frozen = reader.snapshot().await.expect("capture immutable snapshot");
    let second = database.prepare().await.expect("second preparation");
    let mut update = second.write_batch();
    update
        .revise_document(DocumentRevision::new(
            id,
            Revision::INITIAL,
            DocumentBody::new(b"after".as_slice()),
        ))
        .expect("revision");
    update
        .retract_fact(fact(b"before").key().clone())
        .expect("retraction");
    update.assert_fact(fact(b"after")).expect("assertion");
    database.apply(&update).await.expect("second commit");
    assert_eq!(
        frozen
            .document(id)
            .expect("frozen current")
            .body()
            .as_bytes(),
        b"before"
    );
    assert_eq!(frozen.input_facts(), &[fact(b"before")]);
    let current = reader.snapshot().await.expect("fresh read");
    assert_eq!(
        current.document(id).expect("current").body().as_bytes(),
        b"after"
    );
    assert_eq!(current.input_facts(), &[fact(b"after")]);
    assert_eq!(
        current.document_revision(id, Revision::INITIAL),
        frozen.document(id)
    );
    assert_eq!(current.revision().get(), frozen.revision().get() + 1);
}

#[tokio::test]
async fn read_and_existing_write_open_do_not_create_missing_storage() {
    let fixture = Fixture::new();
    let path = fixture.0.join("absent").join("state.db");
    assert!(ReadDatabase::open(&path).await.is_err());
    assert!(Database::open_existing(&path).await.is_err());
    assert!(!path.parent().expect("nested parent").exists());
    assert!(
        std::fs::read_dir(&fixture.0)
            .expect("fixture directory")
            .next()
            .is_none()
    );
}

#[tokio::test]
async fn late_batch_failure_rolls_back_commit_revision_as_well_as_stores() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.path()).await.expect("initialize");
    let seed = database.prepare().await.expect("seed basis");
    let address = EntityAddress::new(b"already-present".as_slice());
    let mut batch = seed.write_batch();
    batch
        .create_entity(EntityCreate::new(address.clone()))
        .expect("entity");
    database.apply(&batch).await.expect("seed commit");
    let before = database.prepare().await.expect("before failed transition");
    let mut rejected = before.write_batch();
    rejected.assert_fact(fact(b"must-rollback")).expect("fact");
    rejected
        .create_entity(EntityCreate::new(address))
        .expect("duplicate checked against storage later");
    assert_eq!(
        database
            .apply(&rejected)
            .await
            .expect_err("stored duplicate")
            .kind(),
        ErrorKind::Conflict
    );
    let after = database.snapshot().await.expect("read after rollback");
    assert_eq!(after.revision(), before.snapshot().revision());
    assert_eq!(after.input_facts(), before.snapshot().input_facts());
    database
        .apply(&before.write_batch())
        .await
        .expect("original empty preparation remains valid after rollback");
    assert_eq!(
        database.snapshot().await.expect("after no-op").revision(),
        after.revision()
    );
}
