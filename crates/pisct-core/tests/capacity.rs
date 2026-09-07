use std::time::Duration;

use pisct_core::{CoreConfig, CoreLimits, CoreOwner, ErrorKind, Phase, ServeExit};
use pisct_db::{
    Database, DocumentBody, DocumentId, FactKey, FactTuple, InputFact, RelationName, Revision,
};
use pisct_git::{GitLimits, GitRuntime};
use pisct_state_machine::Value;

// Core v3 fixes the family version followed by eleven limits in this order.
fn v3_contract(capacity: u64) -> DocumentBody {
    DocumentBody::new(
        Value::Record {
            type_name: "pisct.core.v3.storage_contract".to_owned(),
            fields: [
                3, 4096, 128, 512, 8, 1048576, 1048576, 128, 1024, 64, 64, capacity,
            ]
            .into_iter()
            .map(Value::U64)
            .collect(),
        }
        .encode(),
    )
}

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary database directory");
    let database = Database::open(directory.path().join("capacity.db"))
        .await
        .expect("database opens");
    (directory, database)
}

async fn seed_v3_contract(database: &Database, capacity: u64) -> DocumentId {
    let preparation = database
        .prepare()
        .await
        .expect("capture exact fixture basis");
    let document = preparation
        .prepare_document(v3_contract(capacity))
        .expect("historical document");
    let id = document.document_id();
    let fact = InputFact::new(
        FactKey::new(
            RelationName::new("pisct.core.v3.storage_contract").expect("contract relation"),
            FactTuple::new(
                Value::Tuple(vec![Value::Record {
                    type_name: "pisct.core.v3.document_ref".to_owned(),
                    fields: vec![Value::I64(id.get()), Value::I64(1)],
                }])
                .encode(),
            ),
        ),
        None,
    );
    let mut batch = preparation.write_batch();
    batch.create_document(document).expect("contract document");
    batch.assert_fact(fact).expect("contract fact");
    database
        .apply(&batch)
        .await
        .expect("historical contract stored");
    id
}

async fn stop(owner: CoreOwner) {
    owner.shutdown().cancel();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), owner.run())
            .await
            .expect("requested shutdown completes within five seconds")
            .expect("owner shuts down"),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn capacity_tokio_maximum_opens_and_shuts_down_without_panicking() {
    let maximum = tokio::sync::Semaphore::MAX_PERMITS;
    let limits = CoreLimits::new(
        4096, 128, 512, 8, 1048576, 1048576, 128, 1024, 64, 64, maximum,
    )
    .expect("Tokio's maximum is admissible");
    assert_eq!(limits.mailbox_capacity(), maximum);
    let encoded = serde_json::to_vec(&limits).expect("maximum serializes");
    assert_eq!(
        serde_json::from_slice::<CoreLimits>(&encoded).expect("maximum deserializes"),
        limits
    );
    let (_directory, database) = database().await;
    let owner = CoreOwner::open(
        database,
        GitRuntime::new(GitLimits::default()).expect("passive Git runtime"),
        CoreConfig::new(limits).expect("valid configuration"),
    )
    .await
    .expect("maximum capacity owner opens");
    stop(owner).await;
}

#[tokio::test]
async fn capacity_default_initialization_preserves_exact_v3_contract_bytes() {
    let (_directory, database) = database().await;
    let owner = CoreOwner::open(
        database.clone(),
        GitRuntime::new(GitLimits::default()).expect("passive Git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("default owner opens");
    stop(owner).await;
    let facts = database.input_facts().await.expect("contract facts");
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].key().relation().as_str(),
        "pisct.core.v3.storage_contract"
    );
    let tuple = Value::decode(facts[0].key().tuple().as_bytes()).expect("contract tuple");
    let Value::Tuple(fields) = tuple else {
        panic!("contract fact must be a tuple")
    };
    let [Value::Record { type_name, fields }] = fields.as_slice() else {
        panic!("contract document reference")
    };
    assert_eq!(type_name, "pisct.core.v3.document_ref");
    let [Value::I64(id), Value::I64(1)] = fields.as_slice() else {
        panic!("initial document identity")
    };
    let document = database
        .document(DocumentId::new(*id).expect("document ID"))
        .await
        .expect("contract document loads")
        .expect("contract exists");
    assert_eq!(document.body().as_bytes(), v3_contract(64).as_bytes());
}

#[tokio::test]
async fn capacity_valid_historical_v3_contract_opens_without_rewriting_storage() {
    let (_directory, database) = database().await;
    let id = seed_v3_contract(&database, 64).await;
    let facts = database.input_facts().await.expect("initial facts");
    let document = database.document(id).await.expect("initial document");
    let owner = CoreOwner::open(
        database.clone(),
        GitRuntime::new(GitLimits::default()).expect("passive Git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("historical contract opens");
    stop(owner).await;
    assert_eq!(
        database.input_facts().await.expect("unchanged facts"),
        facts
    );
    assert_eq!(
        database.document(id).await.expect("unchanged document"),
        document
    );
    assert!(
        database
            .document_revision(id, Revision::new(2).expect("second revision"))
            .await
            .expect("revision lookup")
            .is_none()
    );
}

#[tokio::test]
async fn capacity_invalid_historical_v3_contract_fails_without_rewriting_storage() {
    for capacity in [0, tokio::sync::Semaphore::MAX_PERMITS + 1, usize::MAX] {
        let (_directory, database) = database().await;
        let id = seed_v3_contract(
            &database,
            u64::try_from(capacity).expect("supported usize width"),
        )
        .await;
        let facts = database.input_facts().await.expect("initial facts");
        let document = database.document(id).await.expect("initial document");
        let error = match CoreOwner::open(
            database.clone(),
            GitRuntime::new(GitLimits::default()).expect("passive Git runtime"),
            CoreConfig::default(),
        )
        .await
        {
            Ok(_) => panic!("invalid historical mailbox capacity must not open"),
            Err(error) => error,
        };
        assert_eq!(
            database.input_facts().await.expect("unchanged facts"),
            facts
        );
        assert_eq!(
            database.document(id).await.expect("unchanged document"),
            document
        );
        assert!(
            database
                .document_revision(id, Revision::new(2).expect("second revision"))
                .await
                .expect("revision lookup")
                .is_none()
        );
        assert_eq!(error.phase(), Phase::Load);
        assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
    }
}
