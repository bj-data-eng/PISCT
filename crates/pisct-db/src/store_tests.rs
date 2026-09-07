use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    Database, DocumentBody, DocumentId, DocumentRevision, EntityAddress, EntityCreate, ErrorKind,
    FactKey, FactProvenance, FactTuple, InputFact, RelationName, Revision,
};

static NEXT_STORE_DATABASE: AtomicU64 = AtomicU64::new(1);

struct TestDatabaseFile(PathBuf);

impl TestDatabaseFile {
    fn new() -> Self {
        let sequence = NEXT_STORE_DATABASE.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "pisct-db-store-{}-{sequence}.db",
            std::process::id()
        )))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDatabaseFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        for suffix in ["-shm", "-wal", "-tshm", ".open.lock"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn fact(relation: &str, tuple: &[u8], provenance: Option<&[u8]>) -> InputFact {
    InputFact::new(
        FactKey::new(
            RelationName::new(relation).expect("test relation is nonempty"),
            FactTuple::new(tuple),
        ),
        provenance.map(FactProvenance::new),
    )
}

#[tokio::test]
async fn one_batch_round_trips_all_store_shapes() {
    let database = Database::in_memory().await.expect("database should open");
    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut batch = preparation.write_batch();
    batch
        .assert_fact(fact("member", &[1, 2], Some(&[3])))
        .expect("fact should enter batch");
    batch
        .create_document(
            preparation
                .prepare_document(DocumentBody::new(b"first".as_slice()))
                .expect("document identity should be available"),
        )
        .expect("document should enter batch");
    batch
        .create_entity(EntityCreate::new(EntityAddress::new(
            b"root/child".as_slice(),
        )))
        .expect("entity should enter batch");

    let result = database.apply(&batch).await.expect("batch should commit");
    assert_eq!(result.inserted_fact_count(), 1);
    assert_eq!(result.retracted_fact_count(), 0);
    assert_eq!(result.created_documents().len(), 1);
    assert_eq!(result.revised_documents().len(), 0);
    assert_eq!(result.created_entities().len(), 1);

    let document = &result.created_documents()[0];
    assert_eq!(document.revision(), Revision::INITIAL);
    assert_eq!(document.body().as_bytes(), b"first");
    assert_eq!(
        database
            .document(document.document_id())
            .await
            .expect("current document should load"),
        Some(document.clone())
    );
    assert_eq!(
        database
            .document_revision(document.document_id(), Revision::INITIAL)
            .await
            .expect("exact revision should load"),
        Some(document.clone())
    );

    let entity = &result.created_entities()[0];
    assert_eq!(entity.address().as_bytes(), b"root/child");
    assert_eq!(
        database
            .entity(entity.entity_id())
            .await
            .expect("entity should load"),
        Some(entity.clone())
    );
    assert_eq!(
        database
            .entity_by_address(entity.address())
            .await
            .expect("entity address should resolve"),
        Some(entity.clone())
    );

    let facts = database
        .input_facts()
        .await
        .expect("input facts should load");
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].key(),
        batch.asserted_facts().next().expect("fact").key()
    );
    assert_eq!(
        facts[0].provenance().map(FactProvenance::as_bytes),
        Some(&[3][..])
    );
}

#[tokio::test]
async fn typed_state_survives_file_reopen() {
    let file = TestDatabaseFile::new();
    let database = Database::open(file.path())
        .await
        .expect("database should open");
    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut batch = preparation.write_batch();
    batch
        .assert_fact(fact("member", &[1], Some(&[2])))
        .expect("fact should enter batch");
    batch
        .create_document(
            preparation
                .prepare_document(DocumentBody::new(b"body".as_slice()))
                .expect("document identity should be available"),
        )
        .expect("document should enter batch");
    batch
        .create_entity(EntityCreate::new(EntityAddress::new(
            b"stable-address".as_slice(),
        )))
        .expect("entity should enter batch");
    let committed = database.apply(&batch).await.expect("batch should commit");
    let document = committed.created_documents()[0].clone();
    let entity = committed.created_entities()[0].clone();
    drop(database);

    let reopened = Database::open(file.path())
        .await
        .expect("database should reopen");
    let facts = reopened.input_facts().await.expect("facts should reload");
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].key(),
        batch.asserted_facts().next().expect("fact").key()
    );
    assert_eq!(
        facts[0].provenance().map(FactProvenance::as_bytes),
        Some(&[2][..])
    );
    assert_eq!(
        reopened
            .document(document.document_id())
            .await
            .expect("document should reload"),
        Some(document)
    );
    assert_eq!(
        reopened
            .entity(entity.entity_id())
            .await
            .expect("entity should reload"),
        Some(entity)
    );
}

#[tokio::test]
async fn document_revision_compare_and_swap_preserves_history() {
    let database = Database::in_memory().await.expect("database should open");
    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut create = preparation.write_batch();
    create
        .create_document(
            preparation
                .prepare_document(DocumentBody::new(b"one".as_slice()))
                .expect("document identity should be available"),
        )
        .expect("document should enter batch");
    let document_id = database
        .apply(&create)
        .await
        .expect("document should be created")
        .created_documents()[0]
        .document_id();

    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut revise = preparation.write_batch();
    revise
        .revise_document(DocumentRevision::new(
            document_id,
            Revision::INITIAL,
            DocumentBody::new(b"two".as_slice()),
        ))
        .expect("revision should enter batch");
    let revision = database
        .apply(&revise)
        .await
        .expect("revision should commit");
    let second = &revision.revised_documents()[0];
    assert_eq!(second.revision().get(), 2);
    assert_eq!(second.body().as_bytes(), b"two");

    let stale = database
        .apply(&revise)
        .await
        .expect_err("the same expected revision must become stale");
    assert_eq!(stale.kind(), ErrorKind::Stale);

    let first = database
        .document_revision(document_id, Revision::INITIAL)
        .await
        .expect("history should load")
        .expect("initial revision should remain");
    assert_eq!(first.body().as_bytes(), b"one");
    assert_eq!(
        database
            .document(document_id)
            .await
            .expect("current revision should load")
            .expect("document should exist")
            .body()
            .as_bytes(),
        b"two"
    );
}

#[tokio::test]
async fn missing_document_revision_target_is_typed_and_atomic() {
    let database = Database::in_memory().await.expect("database should open");
    let missing = DocumentId::new(7).expect("positive test identity");
    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut batch = preparation.write_batch();
    batch
        .revise_document(DocumentRevision::new(
            missing,
            Revision::INITIAL,
            DocumentBody::new(b"never".as_slice()),
        ))
        .expect("revision should enter batch");

    let error = database
        .apply(&batch)
        .await
        .expect_err("missing document should reject the batch");
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert_eq!(
        database
            .document(missing)
            .await
            .expect("missing lookup should succeed"),
        None
    );
}

#[tokio::test]
async fn late_entity_conflict_rolls_back_prior_fact_and_document_changes() {
    let database = Database::in_memory().await.expect("database should open");
    let address = EntityAddress::new(b"taken".as_slice());
    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut seed = preparation.write_batch();
    seed.create_entity(EntityCreate::new(address.clone()))
        .expect("seed entity should enter batch");
    let existing = database
        .apply(&seed)
        .await
        .expect("seed entity should commit")
        .created_entities()[0]
        .clone();

    let preparation = database.prepare().await.expect("capture exact test basis");
    let mut rejected = preparation.write_batch();
    rejected
        .assert_fact(fact("edge", &[9], None))
        .expect("fact should enter batch");
    rejected
        .create_document(
            preparation
                .prepare_document(DocumentBody::new(b"rollback".as_slice()))
                .expect("document identity should be available"),
        )
        .expect("document should enter batch");
    rejected
        .create_entity(EntityCreate::new(address.clone()))
        .expect("one duplicate against storage is valid batch input");

    let error = database
        .apply(&rejected)
        .await
        .expect_err("stored address conflict should reject the batch");
    assert_eq!(error.kind(), ErrorKind::Conflict);
    assert!(
        database
            .input_facts()
            .await
            .expect("facts should load")
            .is_empty()
    );
    assert_eq!(document_count(&database).await, 0);
    assert_eq!(
        database
            .entity_by_address(&address)
            .await
            .expect("seed entity should resolve"),
        Some(existing)
    );
}

#[tokio::test]
async fn empty_batch_preserves_the_commit_revision() {
    let database = Database::in_memory().await.expect("database should open");
    let result = database
        .apply(
            &database
                .prepare()
                .await
                .expect("capture empty basis")
                .write_batch(),
        )
        .await
        .expect("empty batch should succeed");

    assert_eq!(result.inserted_fact_count(), 0);
    assert_eq!(result.retracted_fact_count(), 0);
    assert!(result.created_documents().is_empty());
    assert!(result.revised_documents().is_empty());
    assert!(result.created_entities().is_empty());
}

async fn document_count(database: &Database) -> i64 {
    database
        .read(async |transaction| {
            let mut values = transaction
                .query_map("SELECT COUNT(*) FROM pisct_db_documents", (), |row| {
                    row.get::<i64>(0)
                        .map_err(|error| crate::Error::backend("decode document count", error))
                })
                .await?;
            values
                .pop()
                .ok_or_else(|| crate::Error::invalid_schema("pisct_db_documents", "count missing"))
        })
        .await
        .expect("document count should load")
}
