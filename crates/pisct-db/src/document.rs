use std::collections::BTreeMap;

use turso::Row;

use crate::{
    DocumentBody, DocumentCreate, DocumentId, DocumentRecord, DocumentRevision, Error, Result,
    Revision,
    transaction::{Deferred, Immediate},
};

const DOCUMENTS: &str = "pisct_db_documents";
const DOCUMENT_REVISIONS: &str = "pisct_db_document_revisions";

pub(crate) async fn load_current_pointers(
    transaction: &Deferred<'_>,
) -> Result<BTreeMap<DocumentId, Revision>> {
    transaction
        .query_map(
            "SELECT id, current_revision FROM pisct_db_documents ORDER BY id",
            (),
            decode_document_identity,
        )
        .await
        .map(|rows| rows.into_iter().collect())
}

pub(crate) async fn load_all_revisions(
    transaction: &Deferred<'_>,
) -> Result<BTreeMap<(DocumentId, Revision), DocumentRecord>> {
    transaction.query_map("SELECT document_id, revision, body FROM pisct_db_document_revisions ORDER BY document_id, revision", (), decode_document_record).await.map(|rows| rows.into_iter().map(|record| ((record.document_id(), record.revision()), record)).collect())
}

pub(crate) async fn create(
    transaction: &Immediate<'_>,
    create: &DocumentCreate,
) -> Result<DocumentRecord> {
    let document_id = create.document_id();
    let identities = transaction
        .query_map(
            "INSERT INTO pisct_db_documents (id, current_revision)
             VALUES (?1, ?2)
             ON CONFLICT (id) DO NOTHING
             RETURNING id, current_revision",
            (document_id.get(), Revision::INITIAL.get()),
            decode_document_identity,
        )
        .await?;
    if identities.is_empty() {
        return reconcile_existing_create(transaction, create).await;
    }
    let (document_id, revision) = exactly_one(identities, DOCUMENTS, "insert")?;
    if revision != Revision::INITIAL {
        return Err(Error::invalid_schema(
            DOCUMENTS,
            format!(
                "new document {document_id} has revision {revision}, expected {}",
                Revision::INITIAL
            ),
        ));
    }

    insert_revision(
        transaction,
        document_id,
        Revision::INITIAL,
        create.body().as_bytes(),
    )
    .await
}

pub(crate) async fn next_identity(transaction: &Deferred<'_>) -> Result<Option<DocumentId>> {
    let bounds = transaction
        .query_map(
            "SELECT MIN(id), MAX(id) FROM pisct_db_documents",
            (),
            |row| {
                let minimum = row
                    .get::<Option<i64>>(0)
                    .map_err(|error| Error::backend("decode minimum document identity", error))?;
                let maximum = row
                    .get::<Option<i64>>(1)
                    .map_err(|error| Error::backend("decode maximum document identity", error))?;
                Ok((minimum, maximum))
            },
        )
        .await?;
    let (minimum, maximum) = exactly_one(bounds, DOCUMENTS, "identity bounds")?;
    match (minimum, maximum) {
        (None, None) => Ok(Some(
            DocumentId::new(1).expect("one is a positive identity"),
        )),
        (Some(minimum), Some(maximum)) => {
            DocumentId::new(minimum)
                .ok_or_else(|| Error::invalid_stored_identity("document id", minimum))?;
            let Some(next) = maximum.checked_add(1) else {
                return Ok(None);
            };
            DocumentId::new(next)
                .map(Some)
                .ok_or_else(|| Error::invalid_stored_identity("document id", maximum))
        }
        _ => Err(Error::invalid_schema(
            DOCUMENTS,
            "minimum and maximum document identities disagree on emptiness",
        )),
    }
}

async fn reconcile_existing_create(
    transaction: &Immediate<'_>,
    create: &DocumentCreate,
) -> Result<DocumentRecord> {
    let document_id = create.document_id();
    let records = transaction
        .query_map(
            "SELECT document_id, revision, body
             FROM pisct_db_document_revisions
             WHERE document_id = ?1 AND revision = ?2",
            (document_id.get(), Revision::INITIAL.get()),
            decode_document_record,
        )
        .await?;
    let Some(initial) = at_most_one(records, DOCUMENT_REVISIONS, "create reconciliation")? else {
        return Err(Error::invalid_schema(
            DOCUMENTS,
            format!("document {document_id} has no initial revision"),
        ));
    };
    if initial.body() == create.body() {
        Ok(initial)
    } else {
        Err(Error::document_identity_exists(document_id))
    }
}

pub(crate) async fn revise(
    transaction: &Immediate<'_>,
    change: &DocumentRevision,
) -> Result<DocumentRecord> {
    let document_id = change.document_id();
    let expected = change.expected_revision();
    let actual = current_revision_for_write(transaction, document_id)
        .await?
        .ok_or_else(|| Error::document_not_found(document_id))?;
    if actual != expected {
        return Err(Error::stale_document_revision(
            document_id,
            expected,
            actual,
        ));
    }
    let next = expected
        .checked_next()
        .ok_or_else(|| Error::revision_exhausted(document_id))?;

    let updated = transaction
        .query_map(
            "UPDATE pisct_db_documents
             SET current_revision = ?1
             WHERE id = ?2 AND current_revision = ?3
             RETURNING id, current_revision",
            (next.get(), document_id.get(), expected.get()),
            decode_document_identity,
        )
        .await?;
    if updated.is_empty() {
        return classify_failed_compare_and_swap(transaction, document_id, expected).await;
    }
    let (updated_id, updated_revision) = exactly_one(updated, DOCUMENTS, "revision update")?;
    if updated_id != document_id || updated_revision != next {
        return Err(Error::invalid_schema(
            DOCUMENTS,
            format!(
                "revision update for document {document_id} returned document {updated_id} at revision {updated_revision}"
            ),
        ));
    }

    insert_revision(transaction, document_id, next, change.body().as_bytes()).await
}

pub(crate) async fn load_current(
    transaction: &Deferred<'_>,
    document_id: DocumentId,
) -> Result<Option<DocumentRecord>> {
    let identities = transaction
        .query_map(
            "SELECT id, current_revision
             FROM pisct_db_documents
             WHERE id = ?1",
            (document_id.get(),),
            decode_document_identity,
        )
        .await?;
    let Some((stored_id, revision)) = at_most_one(identities, DOCUMENTS, "current lookup")? else {
        return Ok(None);
    };

    match load_revision(transaction, stored_id, revision).await? {
        Some(record) => Ok(Some(record)),
        None => Err(Error::invalid_schema(
            DOCUMENTS,
            format!("document {stored_id} points to missing revision {revision}"),
        )),
    }
}

pub(crate) async fn load_revision(
    transaction: &Deferred<'_>,
    document_id: DocumentId,
    revision: Revision,
) -> Result<Option<DocumentRecord>> {
    let records = transaction
        .query_map(
            "SELECT document_id, revision, body
             FROM pisct_db_document_revisions
             WHERE document_id = ?1 AND revision = ?2",
            (document_id.get(), revision.get()),
            decode_document_record,
        )
        .await?;
    at_most_one(records, DOCUMENT_REVISIONS, "exact revision lookup")
}

async fn insert_revision(
    transaction: &Immediate<'_>,
    document_id: DocumentId,
    revision: Revision,
    body: &[u8],
) -> Result<DocumentRecord> {
    let records = transaction
        .query_map(
            "INSERT INTO pisct_db_document_revisions (document_id, revision, body)
             VALUES (?1, ?2, ?3)
             RETURNING document_id, revision, body",
            (document_id.get(), revision.get(), body),
            decode_document_record,
        )
        .await?;
    exactly_one(records, DOCUMENT_REVISIONS, "insert")
}

async fn current_revision_for_write(
    transaction: &Immediate<'_>,
    document_id: DocumentId,
) -> Result<Option<Revision>> {
    let revisions = transaction
        .query_map(
            "SELECT current_revision
             FROM pisct_db_documents
             WHERE id = ?1",
            (document_id.get(),),
            |row| decode_revision(row, 0),
        )
        .await?;
    at_most_one(revisions, DOCUMENTS, "current revision lookup")
}

async fn classify_failed_compare_and_swap(
    transaction: &Immediate<'_>,
    document_id: DocumentId,
    expected: Revision,
) -> Result<DocumentRecord> {
    match current_revision_for_write(transaction, document_id).await? {
        Some(actual) => Err(Error::stale_document_revision(
            document_id,
            expected,
            actual,
        )),
        None => Err(Error::document_not_found(document_id)),
    }
}

fn decode_document_identity(row: &Row) -> Result<(DocumentId, Revision)> {
    let raw_document_id = row
        .get::<i64>(0)
        .map_err(|error| Error::backend("decode document identity", error))?;
    let document_id = DocumentId::new(raw_document_id)
        .ok_or_else(|| Error::invalid_stored_identity("document id", raw_document_id))?;
    Ok((document_id, decode_revision(row, 1)?))
}

fn decode_document_record(row: &Row) -> Result<DocumentRecord> {
    let (document_id, revision) = decode_document_identity(row)?;
    let body = row
        .get::<Vec<u8>>(2)
        .map_err(|error| Error::backend("decode document body", error))?;
    Ok(DocumentRecord::new(
        document_id,
        revision,
        DocumentBody::new(body),
    ))
}

fn decode_revision(row: &Row, column: usize) -> Result<Revision> {
    let raw_revision = row
        .get::<i64>(column)
        .map_err(|error| Error::backend("decode document revision", error))?;
    Revision::new(raw_revision)
        .ok_or_else(|| Error::invalid_stored_identity("document revision", raw_revision))
}

fn exactly_one<T>(values: Vec<T>, object: &'static str, operation: &'static str) -> Result<T> {
    match values.len() {
        1 => values
            .into_iter()
            .next()
            .ok_or_else(|| Error::invalid_schema(object, format!("{operation} returned no row"))),
        count => Err(Error::invalid_schema(
            object,
            format!("{operation} returned {count} rows, expected one"),
        )),
    }
}

fn at_most_one<T>(
    values: Vec<T>,
    object: &'static str,
    operation: &'static str,
) -> Result<Option<T>> {
    if values.len() > 1 {
        return Err(Error::invalid_schema(
            object,
            format!(
                "{operation} returned {} rows, expected at most one",
                values.len()
            ),
        ));
    }
    Ok(values.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Database, DocumentBody, ErrorKind};

    fn body(bytes: &[u8]) -> DocumentBody {
        DocumentBody::new(bytes)
    }

    #[tokio::test]
    async fn revision_compare_and_swap_preserves_immutable_history() {
        let database = Database::in_memory().await.expect("database should open");
        let prepared = database
            .prepare()
            .await
            .expect("capture test preparation")
            .prepare_document(body(b"initial"))
            .expect("document identity should be available");
        let created = database
            .write(async |transaction| create(transaction, &prepared).await)
            .await
            .expect("document should be created");
        assert_eq!(created.revision(), Revision::INITIAL);

        let revised = database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(
                        created.document_id(),
                        Revision::INITIAL,
                        body(b"revised"),
                    ),
                )
                .await
            })
            .await
            .expect("current revision should advance");
        assert_eq!(revised.revision().get(), 2);
        assert_eq!(revised.body().as_bytes(), b"revised");

        let (current, initial) = database
            .read(async |transaction| {
                Ok((
                    load_current(transaction, created.document_id()).await?,
                    load_revision(transaction, created.document_id(), Revision::INITIAL).await?,
                ))
            })
            .await
            .expect("documents should load");
        assert_eq!(current, Some(revised));
        assert_eq!(initial, Some(created));
    }

    #[tokio::test]
    async fn exact_create_retry_reads_initial_history_but_changed_body_conflicts() {
        let database = Database::in_memory().await.expect("database should open");
        let prepared = database
            .prepare()
            .await
            .expect("capture test preparation")
            .prepare_document(body(b"initial"))
            .expect("document identity should be available");
        let created = database
            .write(async |transaction| create(transaction, &prepared).await)
            .await
            .expect("document should be created");
        database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(
                        created.document_id(),
                        Revision::INITIAL,
                        body(b"current"),
                    ),
                )
                .await
            })
            .await
            .expect("document should advance");

        let retried = database
            .write(async |transaction| create(transaction, &prepared).await)
            .await
            .expect("an exact create retry should resolve to immutable revision one");
        assert_eq!(retried, created);
        assert_eq!(
            database
                .document(prepared.document_id())
                .await
                .expect("current document should load")
                .expect("document should exist")
                .body()
                .as_bytes(),
            b"current"
        );

        let mut conflicting = prepared.clone();
        conflicting.replace_fixture_body(body(b"different"));
        let error = database
            .write(async |transaction| create(transaction, &conflicting).await)
            .await
            .expect_err("the same identity cannot acquire a different initial body");
        assert_eq!(error.kind(), ErrorKind::Conflict);
    }

    #[tokio::test]
    async fn revision_rejects_missing_stale_and_exhausted_targets() {
        let database = Database::in_memory().await.expect("database should open");
        let missing_id = DocumentId::new(404).expect("test id is positive");
        let missing = database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(missing_id, Revision::INITIAL, body(b"missing")),
                )
                .await
            })
            .await
            .expect_err("missing document should be rejected");
        assert_eq!(missing.kind(), ErrorKind::NotFound);

        let prepared = database
            .prepare()
            .await
            .expect("capture test preparation")
            .prepare_document(body(b"one"))
            .expect("document identity should be available");
        let created = database
            .write(async |transaction| create(transaction, &prepared).await)
            .await
            .expect("document should be created");
        database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(created.document_id(), Revision::INITIAL, body(b"two")),
                )
                .await
            })
            .await
            .expect("first revision should succeed");
        let stale = database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(
                        created.document_id(),
                        Revision::INITIAL,
                        body(b"stale"),
                    ),
                )
                .await
            })
            .await
            .expect_err("stale revision should be rejected");
        assert_eq!(stale.kind(), ErrorKind::Stale);

        let maximum = Revision::new(i64::MAX).expect("maximum revision is positive");
        let maximum_id = DocumentId::new(500).expect("test id is positive");
        database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_documents (id, current_revision) VALUES (?1, ?2)",
                        (maximum_id.get(), maximum.get()),
                    )
                    .await?;
                transaction
                    .execute(
                        "INSERT INTO pisct_db_document_revisions (document_id, revision, body)
                         VALUES (?1, ?2, ?3)",
                        (maximum_id.get(), maximum.get(), b"maximum".as_slice()),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect("maximum revision fixture should be stored");
        let exhausted = database
            .write(async |transaction| {
                revise(
                    transaction,
                    &DocumentRevision::new(maximum_id, maximum, body(b"overflow")),
                )
                .await
            })
            .await
            .expect_err("maximum revision should not wrap");
        assert_eq!(exhausted.kind(), ErrorKind::Exhausted);
    }
}
