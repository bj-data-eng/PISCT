use std::collections::BTreeMap;

use turso::Row;

use crate::{
    EntityAddress, EntityCreate, EntityId, EntityRecord, Error, Result,
    transaction::{Deferred, Immediate},
};

const ENTITIES: &str = "pisct_db_entities";

pub(crate) async fn load_all(
    transaction: &Deferred<'_>,
) -> Result<BTreeMap<EntityId, EntityRecord>> {
    transaction
        .query_map(
            "SELECT id, address FROM pisct_db_entities ORDER BY id",
            (),
            decode_entity_record,
        )
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|record| (record.entity_id(), record))
                .collect()
        })
}

pub(crate) async fn create(
    transaction: &Immediate<'_>,
    create: &EntityCreate,
) -> Result<EntityRecord> {
    if let Some(entity_id) = id_for_address_write(transaction, create.address()).await? {
        return Err(Error::entity_address_exists(
            create.address().clone(),
            entity_id,
        ));
    }

    let records = transaction
        .query_map(
            "INSERT INTO pisct_db_entities (address)
             VALUES (?1)
             RETURNING id, address",
            (create.address().as_bytes(),),
            decode_entity_record,
        )
        .await?;
    exactly_one(records, "insert")
}

pub(crate) async fn load_by_id(
    transaction: &Deferred<'_>,
    entity_id: EntityId,
) -> Result<Option<EntityRecord>> {
    let records = transaction
        .query_map(
            "SELECT id, address
             FROM pisct_db_entities
             WHERE id = ?1",
            (entity_id.get(),),
            decode_entity_record,
        )
        .await?;
    at_most_one(records, "identity lookup")
}

pub(crate) async fn load_by_address(
    transaction: &Deferred<'_>,
    address: &EntityAddress,
) -> Result<Option<EntityRecord>> {
    let records = transaction
        .query_map(
            "SELECT id, address
             FROM pisct_db_entities
             WHERE address = ?1",
            (address.as_bytes(),),
            decode_entity_record,
        )
        .await?;
    at_most_one(records, "address lookup")
}

async fn id_for_address_write(
    transaction: &Immediate<'_>,
    address: &EntityAddress,
) -> Result<Option<EntityId>> {
    let identities = transaction
        .query_map(
            "SELECT id
             FROM pisct_db_entities
             WHERE address = ?1",
            (address.as_bytes(),),
            |row| decode_entity_id(row, 0),
        )
        .await?;
    at_most_one(identities, "address conflict lookup")
}

fn decode_entity_record(row: &Row) -> Result<EntityRecord> {
    let entity_id = decode_entity_id(row, 0)?;
    let address = row
        .get::<Vec<u8>>(1)
        .map_err(|error| Error::backend("decode entity address", error))?;
    Ok(EntityRecord::new(entity_id, EntityAddress::new(address)))
}

fn decode_entity_id(row: &Row, column: usize) -> Result<EntityId> {
    let raw_entity_id = row
        .get::<i64>(column)
        .map_err(|error| Error::backend("decode entity identity", error))?;
    EntityId::new(raw_entity_id)
        .ok_or_else(|| Error::invalid_stored_identity("entity id", raw_entity_id))
}

fn exactly_one<T>(values: Vec<T>, operation: &'static str) -> Result<T> {
    match values.len() {
        1 => values
            .into_iter()
            .next()
            .ok_or_else(|| Error::invalid_schema(ENTITIES, format!("{operation} returned no row"))),
        count => Err(Error::invalid_schema(
            ENTITIES,
            format!("{operation} returned {count} rows, expected one"),
        )),
    }
}

fn at_most_one<T>(values: Vec<T>, operation: &'static str) -> Result<Option<T>> {
    if values.len() > 1 {
        return Err(Error::invalid_schema(
            ENTITIES,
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
    use crate::{Database, ErrorKind};

    #[tokio::test]
    async fn entity_addresses_are_exact_unique_and_load_by_either_key() {
        let database = Database::in_memory().await.expect("database should open");
        let address = EntityAddress::new([0, 255, 0].as_slice());
        let created = database
            .write(async |transaction| {
                create(transaction, &EntityCreate::new(address.clone())).await
            })
            .await
            .expect("entity should be created");

        let (by_id, by_address) = database
            .read(async |transaction| {
                Ok((
                    load_by_id(transaction, created.entity_id()).await?,
                    load_by_address(transaction, &address).await?,
                ))
            })
            .await
            .expect("entity should load");
        assert_eq!(by_id, Some(created.clone()));
        assert_eq!(by_address, Some(created.clone()));

        let duplicate = database
            .write(async |transaction| {
                create(transaction, &EntityCreate::new(address.clone())).await
            })
            .await
            .expect_err("duplicate exact address should be rejected");
        assert_eq!(duplicate.kind(), ErrorKind::Conflict);
        match duplicate {
            Error::EntityAddressExists {
                address: conflicting,
                entity_id,
            } => {
                assert_eq!(conflicting, address);
                assert_eq!(entity_id, created.entity_id());
            }
            other => panic!("unexpected duplicate error: {other}"),
        }
    }

    #[tokio::test]
    async fn invalid_stored_entity_identity_is_rejected_at_the_boundary() {
        let database = Database::in_memory().await.expect("database should open");
        let address = EntityAddress::new(b"invalid-id".as_slice());
        database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_entities (id, address) VALUES (?1, ?2)",
                        (-1_i64, address.as_bytes()),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect("negative storage fixture should be accepted by SQLite");

        let error = database
            .read(async |transaction| load_by_address(transaction, &address).await)
            .await
            .expect_err("invalid stored identity should be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidSchema);
    }
}
