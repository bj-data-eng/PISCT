use std::time::Duration;

use pisct_db::{
    Database, DocumentBody, DocumentId, FactKey, FactTuple, InputFact, RelationName, Revision,
};
use pisct_ledger::{ErrorKind, LedgerConfig, LedgerLimits, LedgerOwner, Phase, ServeExit};
use pisct_state_machine::Value;

// The v1 storage contract uses these exact field names, order, and scalar values.
const DEFAULT_V1_LIMITS: &str = concat!(
    r#"{"max_ledgers_per_workspace":4096,"max_defects_per_ledger":1000000,"#,
    r#""max_columns_per_ledger":256,"max_batch_mutations":1024,"#,
    r#""max_document_bytes":4194304,"max_page_size":1024,"mailbox_capacity":64}"#,
);

fn limits_with_capacity(capacity: usize) -> Result<LedgerLimits, pisct_ledger::BuildError> {
    LedgerLimits::new(4096, 1_000_000, 256, 1024, 4 * 1024 * 1024, 1024, capacity)
}

fn limits_json_with_capacity(capacity: usize) -> String {
    DEFAULT_V1_LIMITS.replace(
        "\"mailbox_capacity\":64",
        &format!("\"mailbox_capacity\":{capacity}"),
    )
}

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary database directory");
    let database = Database::open(directory.path().join("capacity.db"))
        .await
        .expect("database opens");
    (directory, database)
}

async fn seed_v1_contract(database: &Database, json: &str) -> DocumentId {
    let body = DocumentBody::new(
        Value::Record {
            type_name: "pisct.ledger.storage-contract.v1".to_owned(),
            fields: vec![Value::Bytes(json.as_bytes().to_vec())],
        }
        .encode(),
    );
    let preparation = database.prepare().await.expect("preparation");
    let document = preparation
        .prepare_document(body)
        .expect("contract prepared");
    let id = document.document_id();
    let fact = InputFact::new(
        FactKey::new(
            RelationName::new("pisct.ledger.v1.storage_contract").expect("contract relation"),
            FactTuple::new(
                Value::Tuple(vec![Value::Tuple(vec![
                    Value::U64(u64::try_from(id.get()).expect("positive document ID")),
                    Value::U64(1),
                ])])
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

#[test]
fn zero_mailbox_capacity_is_rejected_at_construction() {
    assert!(limits_with_capacity(0).is_err());
}

#[test]
fn capacity_above_tokio_maximum_is_rejected_at_construction() {
    assert!(limits_with_capacity(tokio::sync::Semaphore::MAX_PERMITS + 1).is_err());
}

#[test]
fn usize_maximum_mailbox_capacity_is_rejected_at_construction() {
    assert!(limits_with_capacity(usize::MAX).is_err());
}

#[test]
fn invalid_mailbox_capacities_are_rejected_during_deserialization() {
    for capacity in [0, tokio::sync::Semaphore::MAX_PERMITS + 1, usize::MAX] {
        assert!(
            serde_json::from_str::<LedgerLimits>(&limits_json_with_capacity(capacity)).is_err(),
            "deserialization accepted mailbox capacity {capacity}"
        );
    }
}

#[test]
fn zero_semantic_limits_are_rejected_during_deserialization() {
    for field in [
        "max_ledgers_per_workspace",
        "max_defects_per_ledger",
        "max_columns_per_ledger",
        "max_batch_mutations",
        "max_document_bytes",
        "max_page_size",
    ] {
        let mut json: serde_json::Value =
            serde_json::from_str(DEFAULT_V1_LIMITS).expect("historical JSON");
        json[field] = serde_json::json!(0);
        assert!(
            serde_json::from_value::<LedgerLimits>(json).is_err(),
            "deserialization accepted zero {field}"
        );
    }
}

#[test]
fn missing_duplicate_and_unknown_limit_fields_are_rejected() {
    let mut missing: serde_json::Value =
        serde_json::from_str(DEFAULT_V1_LIMITS).expect("historical JSON");
    missing
        .as_object_mut()
        .expect("limits object")
        .remove("mailbox_capacity");
    assert!(serde_json::from_value::<LedgerLimits>(missing).is_err());

    for extra in ["\"mailbox_capacity\":64", "\"unrecognized_limit\":1"] {
        let json = format!(
            "{},{extra}}}",
            &DEFAULT_V1_LIMITS[..DEFAULT_V1_LIMITS.len() - 1]
        );
        assert!(serde_json::from_str::<LedgerLimits>(&json).is_err());
    }
}

#[test]
fn valid_v1_limits_keep_exact_canonical_json_bytes() {
    let decoded: LedgerLimits = serde_json::from_str(DEFAULT_V1_LIMITS).expect("valid v1 limits");
    assert_eq!(decoded, LedgerLimits::default());
    assert_eq!(
        serde_json::to_string(&decoded).expect("canonical JSON"),
        DEFAULT_V1_LIMITS
    );
}

#[test]
fn semantic_limits_are_not_capped_by_the_mailbox_admission_bound() {
    let limits = LedgerLimits::new(
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        usize::MAX,
        1,
    )
    .expect("positive semantic limits retain their existing range");
    let encoded = serde_json::to_vec(&limits).expect("limits serialize");
    assert_eq!(
        serde_json::from_slice::<LedgerLimits>(&encoded).expect("limits deserialize"),
        limits
    );
}

#[tokio::test]
async fn maximum_mailbox_capacity_opens_and_shuts_down_without_panicking() {
    let maximum = tokio::sync::Semaphore::MAX_PERMITS;
    let limits = limits_with_capacity(maximum).expect("Tokio's maximum is admissible");
    let decoded: LedgerLimits = serde_json::from_str(&limits_json_with_capacity(maximum))
        .expect("maximum capacity deserializes");
    assert_eq!(decoded, limits);
    assert_eq!(limits.mailbox_capacity(), maximum);
    let (_directory, database) = database().await;
    let owner = LedgerOwner::open(
        database,
        LedgerConfig::new(limits).expect("valid configuration"),
    )
    .await
    .expect("maximum capacity owner opens");
    owner.shutdown().request();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), owner.run())
            .await
            .expect("requested shutdown completes within five seconds")
            .expect("owner shuts down"),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn valid_historical_v1_contract_opens_without_rewriting_storage() {
    let (_directory, database) = database().await;
    let id = seed_v1_contract(&database, DEFAULT_V1_LIMITS).await;
    let facts = database.input_facts().await.expect("initial facts");
    let document = database.document(id).await.expect("initial document");
    let owner = LedgerOwner::open(database.clone(), LedgerConfig::default())
        .await
        .expect("historical v1 contract opens");
    owner.shutdown().request();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), owner.run())
            .await
            .expect("requested shutdown completes within five seconds")
            .expect("owner shuts down"),
        ServeExit::ShutdownRequested
    );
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
async fn invalid_historical_mailbox_contract_is_corrupt_without_rewriting_storage() {
    for capacity in [0, tokio::sync::Semaphore::MAX_PERMITS + 1, usize::MAX] {
        let (_directory, database) = database().await;
        let id = seed_v1_contract(&database, &limits_json_with_capacity(capacity)).await;
        let facts = database.input_facts().await.expect("initial facts");
        let document = database.document(id).await.expect("initial document");
        let error = match LedgerOwner::open(database.clone(), LedgerConfig::default()).await {
            Ok(_) => panic!("invalid historical capacity {capacity} must not open"),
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
        assert_eq!(error.kind(), ErrorKind::CorruptState);
    }
}
