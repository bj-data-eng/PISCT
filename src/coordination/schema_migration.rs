use super::transaction_boundary::StoreSql as _;

use turso::{Connection, Database, Value};

use super::{
    schema::{
        CURRENT_SCHEMA_IDENTITY, CurrentSchemaContract, PredecessorSchemaContract, SchemaContract,
        install_v6_migration_additions,
    },
    store::CoordinationStoreError,
    transaction_boundary::{MutationClassification, MutationProcedure, begin_mutation},
};

pub(super) async fn migrate_canonical_v5(
    database: &Database,
) -> Result<(), CoordinationStoreError> {
    let predecessor = PredecessorSchemaContract::compiled().await?;
    let current = CurrentSchemaContract::compiled().await?;
    let mut connection = database.connect()?;
    let transaction = begin_mutation(
        &mut connection,
        MutationProcedure::MigrateSchema,
        MutationClassification::MigrateSchema,
    )
    .await?;

    let result = migrate_in_transaction(&transaction, &predecessor, &current).await;
    match result {
        Ok(()) => transaction.commit().await.map_err(Into::into),
        Err(error) => match transaction.rollback().await {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(rollback_error.into()),
        },
    }
}

async fn migrate_in_transaction(
    connection: &Connection,
    predecessor: &PredecessorSchemaContract,
    current: &CurrentSchemaContract,
) -> Result<(), CoordinationStoreError> {
    let objects = SchemaContract::read(connection).await?;
    let metadata = read_metadata(connection).await?;

    if objects.as_slice() == current.objects() && metadata == current.metadata() {
        return Ok(());
    }
    if objects.as_slice() != predecessor.objects() || metadata != predecessor.metadata() {
        return Err(CoordinationStoreError::SchemaMigrationSourceMismatch);
    }

    install_v6_migration_additions(connection).await?;
    if SchemaContract::read(connection).await?.as_slice() != current.objects() {
        return Err(CoordinationStoreError::SchemaMigrationResultMismatch);
    }

    let updated = connection
        .sql_execute(
            "UPDATE coordination_schema_metadata
             SET value = CASE key
                 WHEN 'schema_identity' THEN ?
                 WHEN 'schema_contract_digest' THEN ?
             END
             WHERE key IN ('schema_identity', 'schema_contract_digest')",
            vec![
                Value::Text(CURRENT_SCHEMA_IDENTITY.to_owned()),
                Value::Text(current.digest().to_owned()),
            ],
        )
        .await?;
    if updated != 2 {
        return Err(CoordinationStoreError::SchemaMigrationMetadataMismatch);
    }
    Ok(())
}

async fn read_metadata(
    connection: &Connection,
) -> Result<Vec<(String, String)>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT key, value
             FROM coordination_schema_metadata
             ORDER BY key",
            Vec::<Value>::new(),
        )
        .await?;
    let mut metadata = Vec::new();
    while let Some(row) = rows.next().await? {
        metadata.push((row.get::<String>(0)?, row.get::<String>(1)?));
    }
    Ok(metadata)
}
