use crate::{
    Error, Result,
    model::{FactKey, FactProvenance, FactTuple, InputFact, RelationName},
    transaction::{Deferred, Immediate},
};

pub(crate) async fn load_all(transaction: &Deferred<'_>) -> Result<Vec<InputFact>> {
    let mut facts = transaction
        .query_map(
            "SELECT relations.id, relations.name, facts.id, facts.tuple, facts.provenance
             FROM pisct_db_facts AS facts
             LEFT JOIN pisct_db_relations AS relations ON relations.id = facts.relation_id
             ORDER BY relations.name, facts.tuple",
            (),
            |row| {
                positive_identity(
                    "pisct_db_relations.id",
                    row.get::<Option<i64>>(0)
                        .map_err(|error| Error::backend("decode fact relation identity", error))?
                        .ok_or_else(|| {
                            Error::invalid_schema(
                                "pisct_db_facts.relation_id",
                                "stored fact has no relation row",
                            )
                        })?,
                )?;
                let relation_name = row
                    .get::<Option<String>>(1)
                    .map_err(|error| Error::backend("decode fact relation name", error))?
                    .ok_or_else(|| {
                        Error::invalid_schema(
                            "pisct_db_facts.relation_id",
                            "stored fact has no relation name",
                        )
                    })?;
                let relation = RelationName::new(relation_name).map_err(|_| {
                    Error::invalid_schema(
                        "pisct_db_relations.name",
                        "stored relation name is empty",
                    )
                })?;
                positive_identity(
                    "pisct_db_facts.id",
                    row.get::<i64>(2)
                        .map_err(|error| Error::backend("decode fact identity", error))?,
                )?;
                let tuple = row
                    .get::<Vec<u8>>(3)
                    .map_err(|error| Error::backend("decode fact tuple", error))?;
                let provenance = row
                    .get::<Option<Vec<u8>>>(4)
                    .map_err(|error| Error::backend("decode fact provenance", error))?;

                Ok(InputFact::new(
                    FactKey::new(relation, FactTuple::new(tuple)),
                    provenance.map(FactProvenance::new),
                ))
            },
        )
        .await?;
    facts.sort_unstable();
    Ok(facts)
}

pub(crate) async fn apply_assertion(transaction: &Immediate<'_>, fact: &InputFact) -> Result<u64> {
    let relation_id = ensure_relation(transaction, fact.key().relation()).await?;
    let inserted = transaction
        .execute(
            "INSERT INTO pisct_db_facts (relation_id, tuple, provenance)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (relation_id, tuple) DO NOTHING",
            (
                relation_id,
                fact.key().tuple().as_bytes(),
                fact.provenance().map(FactProvenance::as_bytes),
            ),
        )
        .await?;
    require_at_most_one_change("pisct_db_facts assertion", inserted)?;
    if inserted == 1 {
        positive_identity("pisct_db_facts.id", transaction.last_insert_rowid())?;
        return Ok(1);
    }

    let Some(stored_provenance) =
        find_fact_provenance(transaction, relation_id, fact.key()).await?
    else {
        return Err(Error::invalid_schema(
            "pisct_db_facts",
            "conflicting fact row disappeared inside an immediate transaction",
        ));
    };
    if stored_provenance.as_deref() == fact.provenance().map(FactProvenance::as_bytes) {
        Ok(0)
    } else {
        Err(Error::stored_fact_provenance_conflict(fact.key().clone()))
    }
}

pub(crate) async fn apply_assertions<'fact>(
    transaction: &Immediate<'_>,
    facts: impl IntoIterator<Item = &'fact InputFact>,
) -> Result<u64> {
    let mut inserted = 0;
    for fact in facts {
        inserted += apply_assertion(transaction, fact).await?;
    }
    Ok(inserted)
}

pub(crate) async fn apply_retraction(transaction: &Immediate<'_>, key: &FactKey) -> Result<u64> {
    let Some(relation_id) = find_relation(transaction, key.relation()).await? else {
        return Ok(0);
    };
    let retracted = transaction
        .execute(
            "DELETE FROM pisct_db_facts WHERE relation_id = ?1 AND tuple = ?2",
            (relation_id, key.tuple().as_bytes()),
        )
        .await?;
    require_at_most_one_change("pisct_db_facts retraction", retracted)?;
    Ok(retracted)
}

pub(crate) async fn apply_retractions<'key>(
    transaction: &Immediate<'_>,
    keys: impl IntoIterator<Item = &'key FactKey>,
) -> Result<u64> {
    let mut retracted = 0;
    for key in keys {
        retracted += apply_retraction(transaction, key).await?;
    }
    Ok(retracted)
}

async fn ensure_relation(transaction: &Immediate<'_>, relation: &RelationName) -> Result<i64> {
    if let Some(relation_id) = find_relation(transaction, relation).await? {
        return Ok(relation_id);
    }

    let inserted = transaction
        .execute(
            "INSERT INTO pisct_db_relations (name) VALUES (?1)",
            [relation.as_str()],
        )
        .await?;
    if inserted != 1 {
        return Err(Error::invalid_schema(
            "pisct_db_relations",
            format!("one relation insert changed {inserted} rows"),
        ));
    }
    positive_identity("pisct_db_relations.id", transaction.last_insert_rowid())
}

async fn find_relation(
    transaction: &Immediate<'_>,
    relation: &RelationName,
) -> Result<Option<i64>> {
    let relation_ids = transaction
        .query_map(
            "SELECT id FROM pisct_db_relations WHERE name = ?1",
            [relation.as_str()],
            |row| {
                positive_identity(
                    "pisct_db_relations.id",
                    row.get::<i64>(0)
                        .map_err(|error| Error::backend("decode relation identity", error))?,
                )
            },
        )
        .await?;
    one_optional(
        relation_ids,
        "pisct_db_relations",
        "relation name resolved to multiple rows",
    )
}

async fn find_fact_provenance(
    transaction: &Immediate<'_>,
    relation_id: i64,
    key: &FactKey,
) -> Result<Option<Option<Vec<u8>>>> {
    let rows = transaction
        .query_map(
            "SELECT id, provenance FROM pisct_db_facts
             WHERE relation_id = ?1 AND tuple = ?2",
            (relation_id, key.tuple().as_bytes()),
            |row| {
                positive_identity(
                    "pisct_db_facts.id",
                    row.get::<i64>(0)
                        .map_err(|error| Error::backend("decode fact identity", error))?,
                )?;
                row.get::<Option<Vec<u8>>>(1)
                    .map_err(|error| Error::backend("decode fact provenance", error))
            },
        )
        .await?;
    one_optional(rows, "pisct_db_facts", "fact key resolved to multiple rows")
}

fn positive_identity(object: &'static str, value: i64) -> Result<i64> {
    if value > 0 {
        Ok(value)
    } else {
        Err(Error::invalid_stored_identity(object, value))
    }
}

fn one_optional<T>(
    mut values: Vec<T>,
    object: &'static str,
    multiple_reason: &'static str,
) -> Result<Option<T>> {
    if values.len() > 1 {
        return Err(Error::invalid_schema(object, multiple_reason));
    }
    Ok(values.pop())
}

fn require_at_most_one_change(object: &'static str, changed: u64) -> Result<()> {
    if changed <= 1 {
        Ok(())
    } else {
        Err(Error::invalid_schema(
            object,
            format!("one keyed operation changed {changed} rows"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Database, ErrorKind};

    fn relation(value: &str) -> RelationName {
        RelationName::new(value).expect("test relation is nonempty")
    }

    fn key(relation_name: &str, tuple: &[u8]) -> FactKey {
        FactKey::new(relation(relation_name), FactTuple::new(tuple))
    }

    fn fact(relation_name: &str, tuple: &[u8], provenance: Option<&[u8]>) -> InputFact {
        InputFact::new(
            key(relation_name, tuple),
            provenance.map(FactProvenance::new),
        )
    }

    async fn stored_facts(database: &Database) -> Vec<InputFact> {
        database
            .read(async |transaction| load_all(transaction).await)
            .await
            .expect("facts should load")
    }

    #[tokio::test]
    async fn empty_store_loads_as_an_empty_set() {
        let database = Database::in_memory().await.expect("database should open");

        assert!(stored_facts(&database).await.is_empty());
    }

    #[tokio::test]
    async fn assertions_round_trip_in_fact_key_order_with_exact_provenance() {
        let database = Database::in_memory().await.expect("database should open");
        let facts = [
            fact("z", &[0], None),
            fact("a", &[2], Some(&[])),
            fact("a", &[1], Some(&[9, 8])),
        ];

        let inserted = database
            .write(async |transaction| apply_assertions(transaction, &facts).await)
            .await
            .expect("facts should be asserted");
        assert_eq!(inserted, 3);

        let loaded = stored_facts(&database).await;
        assert_eq!(
            loaded
                .iter()
                .map(|fact| (
                    fact.key().relation().as_str(),
                    fact.key().tuple().as_bytes(),
                    fact.provenance().map(FactProvenance::as_bytes),
                ))
                .collect::<Vec<_>>(),
            vec![
                ("a", &[1][..], Some(&[9, 8][..])),
                ("a", &[2][..], Some(&[][..])),
                ("z", &[0][..], None),
            ]
        );
    }

    #[tokio::test]
    async fn identical_assertion_is_a_no_op_but_different_provenance_conflicts() {
        let database = Database::in_memory().await.expect("database should open");
        let original = fact("edge", &[1], Some(&[2]));
        database
            .write(async |transaction| apply_assertion(transaction, &original).await)
            .await
            .expect("original fact should be asserted");

        let duplicate = database
            .write(async |transaction| apply_assertion(transaction, &original).await)
            .await
            .expect("identical assertion should succeed");
        assert_eq!(duplicate, 0);

        let conflict = database
            .write(async |transaction| {
                apply_assertion(transaction, &fact("edge", &[1], Some(&[3]))).await
            })
            .await
            .expect_err("different provenance should conflict");
        assert_eq!(conflict.kind(), ErrorKind::Conflict);
        assert!(matches!(
            conflict,
            Error::StoredFactProvenanceConflict { key: stored_key }
                if stored_key == key("edge", &[1])
        ));
        assert_eq!(
            stored_facts(&database).await[0]
                .provenance()
                .map(FactProvenance::as_bytes),
            Some(&[2][..])
        );
    }

    #[tokio::test]
    async fn retractions_delete_existing_facts_and_ignore_missing_keys() {
        let database = Database::in_memory().await.expect("database should open");
        let facts = [fact("edge", &[1], None), fact("edge", &[2], None)];
        database
            .write(async |transaction| apply_assertions(transaction, &facts).await)
            .await
            .expect("facts should be asserted");

        let keys = [key("absent-relation", &[1]), key("edge", &[1])];
        let retracted = database
            .write(async |transaction| apply_retractions(transaction, &keys).await)
            .await
            .expect("retractions should succeed");
        assert_eq!(retracted, 1);
        assert_eq!(
            stored_facts(&database).await,
            vec![fact("edge", &[2], None)]
        );
    }

    #[tokio::test]
    async fn invalid_stored_relation_identity_fails_closed() {
        let database = Database::in_memory().await.expect("database should open");
        database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_relations (id, name) VALUES (0, 'edge')",
                        (),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect("corrupt fixture should be installed");

        let error = database
            .write(async |transaction| {
                apply_assertion(transaction, &fact("edge", &[1], None)).await
            })
            .await
            .expect_err("nonpositive relation identity should be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidSchema);
    }

    #[tokio::test]
    async fn invalid_stored_fact_identity_fails_closed_on_load_and_reassertion() {
        let database = Database::in_memory().await.expect("database should open");
        database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_relations (id, name) VALUES (1, 'edge')",
                        (),
                    )
                    .await?;
                transaction
                    .execute(
                        "INSERT INTO pisct_db_facts (id, relation_id, tuple) VALUES (0, 1, x'01')",
                        (),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect("corrupt fixture should be installed");

        let load_error = database
            .read(async |transaction| load_all(transaction).await)
            .await
            .expect_err("nonpositive fact identity should fail load");
        assert_eq!(load_error.kind(), ErrorKind::InvalidSchema);

        let assertion_error = database
            .write(async |transaction| {
                apply_assertion(transaction, &fact("edge", &[1], None)).await
            })
            .await
            .expect_err("nonpositive fact identity should fail reassertion");
        assert_eq!(assertion_error.kind(), ErrorKind::InvalidSchema);
    }
}
