use super::transaction_boundary::StoreSql as _;

use turso::{Connection, Database, Value};

use super::{
    database_family::validate_relational_ledger_read_only,
    schema::{
        CANONICAL_SCHEMA_IDENTITY, CanonicalSchemaContract, ImmediatePredecessorSchemaContract,
        LegacyPredecessorSchemaContract, SchemaContract, install_v6_migration_additions,
        install_v7_migration_additions,
    },
    store::{
        CoordinationStoreError, validate_core_ledger_read_only,
        validate_specialized_receipts_read_only,
    },
    transaction_boundary::{MutationClassification, MutationProcedure, begin_mutation},
};

enum MigrationSource {
    ExactV6(ImmediatePredecessorSchemaContract),
    ExactV5 {
        legacy: LegacyPredecessorSchemaContract,
        intermediate: ImmediatePredecessorSchemaContract,
    },
}

impl MigrationSource {
    fn objects(&self) -> &[super::schema::SchemaObject] {
        match self {
            Self::ExactV6(contract) => contract.objects(),
            Self::ExactV5 { legacy, .. } => legacy.objects(),
        }
    }

    fn metadata(&self) -> Vec<(String, String)> {
        match self {
            Self::ExactV6(contract) => contract.metadata(),
            Self::ExactV5 { legacy, .. } => legacy.metadata(),
        }
    }

    async fn install_additions(
        &self,
        connection: &Connection,
    ) -> Result<(), CoordinationStoreError> {
        match self {
            Self::ExactV6(_) => install_v7_migration_additions(connection).await?,
            Self::ExactV5 { intermediate, .. } => {
                install_v6_migration_additions(connection).await?;
                if SchemaContract::read(connection).await?.as_slice() != intermediate.objects() {
                    return Err(CoordinationStoreError::SchemaMigrationResultMismatch);
                }
                install_v7_migration_additions(connection).await?;
            }
        }
        Ok(())
    }
}

pub(super) async fn migrate_canonical_v6(
    database: &Database,
) -> Result<(), CoordinationStoreError> {
    migrate(
        database,
        MigrationSource::ExactV6(ImmediatePredecessorSchemaContract::compiled().await?),
    )
    .await
}

pub(super) async fn migrate_canonical_v5(
    database: &Database,
) -> Result<(), CoordinationStoreError> {
    migrate(
        database,
        MigrationSource::ExactV5 {
            legacy: LegacyPredecessorSchemaContract::compiled().await?,
            intermediate: ImmediatePredecessorSchemaContract::compiled().await?,
        },
    )
    .await
}

async fn migrate(
    database: &Database,
    source: MigrationSource,
) -> Result<(), CoordinationStoreError> {
    let current = CanonicalSchemaContract::compiled().await?;
    let mut connection = database.connect()?;
    let transaction = begin_mutation(
        &mut connection,
        MutationProcedure::MigrateSchema,
        MutationClassification::MigrateSchema,
    )
    .await?;

    let result = migrate_in_transaction(&transaction, &source, &current).await;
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
    source: &MigrationSource,
    current: &CanonicalSchemaContract,
) -> Result<(), CoordinationStoreError> {
    let objects = SchemaContract::read(connection).await?;
    let metadata = read_metadata(connection).await?;

    if objects.as_slice() == current.objects() && metadata == current.metadata() {
        validate_migration_ledger(connection).await?;
        validate_zero_issue_cursors(connection).await?;
        return Ok(());
    }
    if objects.as_slice() != source.objects() || metadata != source.metadata() {
        return Err(CoordinationStoreError::SchemaMigrationSourceMismatch);
    }

    validate_migration_ledger(connection).await?;
    source.install_additions(connection).await?;
    if SchemaContract::read(connection).await?.as_slice() != current.objects() {
        return Err(CoordinationStoreError::SchemaMigrationResultMismatch);
    }

    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             SELECT workspace_id, 0
             FROM coordination_workspace_projection",
            Vec::<Value>::new(),
        )
        .await?;
    if inserted != workspace_count(connection).await? {
        return Err(CoordinationStoreError::SchemaMigrationIssueMetadataMismatch);
    }
    validate_zero_issue_cursors(connection).await?;

    let updated = connection
        .sql_execute(
            "UPDATE coordination_schema_metadata
             SET value = CASE key
                 WHEN 'schema_identity' THEN ?
                 WHEN 'schema_contract_digest' THEN ?
             END
             WHERE key IN ('schema_identity', 'schema_contract_digest')",
            vec![
                Value::Text(CANONICAL_SCHEMA_IDENTITY.to_owned()),
                Value::Text(current.digest().to_owned()),
            ],
        )
        .await?;
    if updated != 2 {
        return Err(CoordinationStoreError::SchemaMigrationMetadataMismatch);
    }

    if SchemaContract::read(connection).await?.as_slice() != current.objects()
        || read_metadata(connection).await? != current.metadata()
    {
        return Err(CoordinationStoreError::SchemaMigrationResultMismatch);
    }
    validate_migration_ledger(connection).await?;
    validate_zero_issue_cursors(connection).await
}

async fn validate_migration_ledger(connection: &Connection) -> Result<(), CoordinationStoreError> {
    validate_relational_ledger_read_only(connection).await?;
    validate_core_ledger_read_only(connection).await?;
    validate_specialized_receipts_read_only(connection).await
}

async fn workspace_count(connection: &Connection) -> Result<u64, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_workspace_projection",
            Vec::<Value>::new(),
        )
        .await?;
    let count = rows
        .next()
        .await?
        .ok_or(CoordinationStoreError::SchemaMigrationIssueMetadataMismatch)?
        .get::<i64>(0)?;
    u64::try_from(count).map_err(|_| CoordinationStoreError::SchemaMigrationIssueMetadataMismatch)
}

async fn validate_zero_issue_cursors(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1
             FROM coordination_workspace_projection workspace
             LEFT JOIN coordination_issue_metadata issue
               ON issue.workspace_id = workspace.workspace_id
             WHERE issue.workspace_id IS NULL OR issue.issue_cursor <> 0
             UNION ALL
             SELECT 1
             FROM coordination_issue_metadata issue
             LEFT JOIN coordination_workspace_projection workspace
               ON workspace.workspace_id = issue.workspace_id
             WHERE workspace.workspace_id IS NULL
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if rows.next().await?.is_some() {
        Err(CoordinationStoreError::SchemaMigrationIssueMetadataMismatch)
    } else {
        Ok(())
    }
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
