use std::collections::BTreeSet;

use turso::Connection;

use crate::{
    DatabaseRevision, Error, Result,
    transaction::{Deferred, Immediate},
};

pub(crate) const APPLICATION_ID: i64 = 1_346_650_691; // ASCII "PDBC".
pub(crate) const SCHEMA_VERSION: u32 = 2;

const TABLE_NAMES: &[&str] = &[
    "pisct_db_metadata",
    "pisct_db_relations",
    "pisct_db_facts",
    "pisct_db_documents",
    "pisct_db_document_revisions",
    "pisct_db_entities",
];

const SCHEMA: &str = "
CREATE TABLE pisct_db_metadata (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    schema_version INTEGER NOT NULL CHECK (schema_version = 2),
    commit_revision INTEGER NOT NULL CHECK (commit_revision >= 0)
) STRICT;
INSERT INTO pisct_db_metadata (singleton, schema_version, commit_revision) VALUES (1, 2, 0);

CREATE TABLE pisct_db_relations (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(name) > 0)
) STRICT;

CREATE TABLE pisct_db_facts (
    id INTEGER PRIMARY KEY,
    relation_id INTEGER NOT NULL
        REFERENCES pisct_db_relations(id) ON DELETE RESTRICT,
    tuple BLOB NOT NULL,
    provenance BLOB,
    UNIQUE (relation_id, tuple)
) STRICT;

CREATE TABLE pisct_db_documents (
    id INTEGER PRIMARY KEY,
    current_revision INTEGER NOT NULL CHECK (current_revision > 0)
) STRICT;

CREATE TABLE pisct_db_document_revisions (
    document_id INTEGER NOT NULL
        REFERENCES pisct_db_documents(id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL CHECK (revision > 0),
    body BLOB NOT NULL,
    PRIMARY KEY (document_id, revision)
) STRICT;

CREATE TABLE pisct_db_entities (
    id INTEGER PRIMARY KEY,
    address BLOB NOT NULL UNIQUE
) STRICT;
";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Column {
    name: String,
    declared_type: String,
    not_null: bool,
    primary_key: bool,
}

#[derive(Clone, Copy)]
struct ExpectedColumn {
    name: &'static str,
    declared_type: &'static str,
    not_null: bool,
    primary_key: bool,
}

const EXPECTED_COLUMNS: &[(&str, &[ExpectedColumn])] = &[
    (
        "pisct_db_metadata",
        &[
            ExpectedColumn::new("singleton", "INTEGER", false, true),
            ExpectedColumn::new("schema_version", "INTEGER", true, false),
            ExpectedColumn::new("commit_revision", "INTEGER", true, false),
        ],
    ),
    (
        "pisct_db_relations",
        &[
            ExpectedColumn::new("id", "INTEGER", false, true),
            ExpectedColumn::new("name", "TEXT", true, false),
        ],
    ),
    (
        "pisct_db_facts",
        &[
            ExpectedColumn::new("id", "INTEGER", false, true),
            ExpectedColumn::new("relation_id", "INTEGER", true, false),
            ExpectedColumn::new("tuple", "BLOB", true, false),
            ExpectedColumn::new("provenance", "BLOB", false, false),
        ],
    ),
    (
        "pisct_db_documents",
        &[
            ExpectedColumn::new("id", "INTEGER", false, true),
            ExpectedColumn::new("current_revision", "INTEGER", true, false),
        ],
    ),
    (
        "pisct_db_document_revisions",
        &[
            ExpectedColumn::new("document_id", "INTEGER", true, true),
            ExpectedColumn::new("revision", "INTEGER", true, true),
            ExpectedColumn::new("body", "BLOB", true, false),
        ],
    ),
    (
        "pisct_db_entities",
        &[
            ExpectedColumn::new("id", "INTEGER", false, true),
            ExpectedColumn::new("address", "BLOB", true, false),
        ],
    ),
];

const EXPECTED_UNIQUE_KEYS: &[(&str, &[&[&str]])] = &[
    ("pisct_db_metadata", &[]),
    ("pisct_db_relations", &[&["name"]]),
    ("pisct_db_facts", &[&["relation_id", "tuple"]]),
    (
        "pisct_db_document_revisions",
        &[&["document_id", "revision"]],
    ),
    ("pisct_db_documents", &[]),
    ("pisct_db_entities", &[&["address"]]),
];

impl ExpectedColumn {
    const fn new(
        name: &'static str,
        declared_type: &'static str,
        not_null: bool,
        primary_key: bool,
    ) -> Self {
        Self {
            name,
            declared_type,
            not_null,
            primary_key,
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "connection-local foreign-key enforcement must be enabled before any transaction"
)]
pub(crate) async fn enable_foreign_keys(connection: &Connection) -> Result<()> {
    connection
        .execute("PRAGMA foreign_keys = ON", ())
        .await
        .map_err(|error| Error::backend("enable foreign-key enforcement", error))?;
    let mut rows = connection
        .query("PRAGMA foreign_keys", ())
        .await
        .map_err(|error| Error::backend("read foreign-key enforcement", error))?;
    let row = rows
        .next()
        .await
        .map_err(|error| Error::backend("read foreign-key enforcement row", error))?
        .ok_or_else(|| Error::invalid_schema("foreign_keys", "pragma returned no row"))?;
    let enabled = row
        .get::<i64>(0)
        .map_err(|error| Error::backend("decode foreign-key enforcement", error))?;
    if rows
        .next()
        .await
        .map_err(|error| Error::backend("read trailing foreign-key pragma row", error))?
        .is_some()
    {
        return Err(Error::invalid_schema(
            "foreign_keys",
            "pragma returned more than one row",
        ));
    }
    if enabled != 1 {
        return Err(Error::invalid_schema(
            "foreign_keys",
            format!("foreign-key enforcement remained {enabled}"),
        ));
    }
    Ok(())
}

pub(crate) async fn initialize(transaction: &Immediate<'_>) -> Result<()> {
    let application_id = pragma_integer_write(transaction, "application_id").await?;
    let version = pragma_integer_write(transaction, "user_version").await?;
    let tables = table_names_write(transaction).await?;

    if application_id == 0 && version == 0 && tables.is_empty() {
        install(transaction).await?;
    } else {
        if application_id != APPLICATION_ID {
            return Err(Error::ForeignDatabase {
                found_application_id: application_id,
            });
        }
        if version != i64::from(SCHEMA_VERSION) {
            return Err(Error::UnsupportedVersion {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
    }
    Ok(())
}

async fn install(transaction: &Immediate<'_>) -> Result<()> {
    transaction.execute_batch(SCHEMA).await?;
    transaction
        .execute(format!("PRAGMA application_id = {APPLICATION_ID}"), ())
        .await?;
    transaction
        .execute(format!("PRAGMA user_version = {SCHEMA_VERSION}"), ())
        .await?;
    Ok(())
}

pub(crate) async fn probe(transaction: &Deferred<'_>) -> Result<()> {
    let application_id = pragma_integer(transaction, "application_id").await?;
    if application_id != APPLICATION_ID {
        return Err(Error::ForeignDatabase {
            found_application_id: application_id,
        });
    }

    let version = pragma_integer(transaction, "user_version").await?;
    if version != i64::from(SCHEMA_VERSION) {
        return Err(Error::UnsupportedVersion {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }

    let found_tables = table_names(transaction).await?;
    let expected_tables = TABLE_NAMES
        .iter()
        .copied()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if found_tables != expected_tables {
        return Err(Error::invalid_schema(
            "tables",
            format!("expected {expected_tables:?}, found {found_tables:?}"),
        ));
    }

    reject_views_triggers_and_explicit_indexes(transaction).await?;
    for (table, expected) in EXPECTED_COLUMNS {
        probe_columns(transaction, table, expected).await?;
    }
    for (table, expected) in EXPECTED_UNIQUE_KEYS {
        probe_unique_keys(transaction, table, expected).await?;
    }
    probe_foreign_keys(transaction).await?;
    probe_metadata(transaction).await
}

async fn pragma_integer(transaction: &Deferred<'_>, name: &'static str) -> Result<i64> {
    one_integer(
        transaction
            .query_map(format!("PRAGMA {name}"), (), |row| {
                row.get::<i64>(0)
                    .map_err(|error| Error::backend("decode database marker", error))
            })
            .await?,
        name,
    )
}

async fn pragma_integer_write(transaction: &Immediate<'_>, name: &'static str) -> Result<i64> {
    one_integer(
        transaction
            .query_map(format!("PRAGMA {name}"), (), |row| {
                row.get::<i64>(0)
                    .map_err(|error| Error::backend("decode database marker", error))
            })
            .await?,
        name,
    )
}

fn one_integer(mut values: Vec<i64>, object: &'static str) -> Result<i64> {
    if values.len() != 1 {
        return Err(Error::invalid_schema(
            object,
            format!("expected one marker row, found {}", values.len()),
        ));
    }
    Ok(values.pop().expect("length was checked"))
}

async fn table_names(transaction: &Deferred<'_>) -> Result<BTreeSet<String>> {
    transaction
        .query_map(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            (),
            |row| {
                row.get::<String>(0)
                    .map_err(|error| Error::backend("decode schema table name", error))
            },
        )
        .await
        .map(|names| names.into_iter().collect())
}

async fn table_names_write(transaction: &Immediate<'_>) -> Result<BTreeSet<String>> {
    transaction
        .query_map(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            (),
            |row| {
                row.get::<String>(0)
                    .map_err(|error| Error::backend("decode schema table name", error))
            },
        )
        .await
        .map(|names| names.into_iter().collect())
}

async fn reject_views_triggers_and_explicit_indexes(transaction: &Deferred<'_>) -> Result<()> {
    let rows = transaction
        .query_map(
            "SELECT type, name FROM sqlite_schema
             WHERE (type = 'view' OR type = 'trigger' OR (type = 'index' AND sql IS NOT NULL))
               AND name NOT LIKE 'sqlite_%'
            ORDER BY type, name",
            (),
            |row| {
                Ok((
                    row.get::<String>(0)
                        .map_err(|error| Error::backend("decode schema object type", error))?,
                    row.get::<String>(1)
                        .map_err(|error| Error::backend("decode schema object name", error))?,
                ))
            },
        )
        .await?;
    if let Some((object_type, name)) = rows.into_iter().next() {
        return Err(Error::invalid_schema(
            name,
            format!("unexpected {object_type}"),
        ));
    }
    Ok(())
}

async fn probe_columns(
    transaction: &Deferred<'_>,
    table: &str,
    expected: &[ExpectedColumn],
) -> Result<()> {
    let found = transaction
        .query_map(
            format!("PRAGMA table_info({})", quote_identifier(table)),
            (),
            |row| {
                Ok(Column {
                    name: row
                        .get::<String>(1)
                        .map_err(|error| Error::backend("decode column name", error))?,
                    declared_type: row
                        .get::<String>(2)
                        .map_err(|error| Error::backend("decode column type", error))?,
                    not_null: row
                        .get::<i64>(3)
                        .map_err(|error| Error::backend("decode column nullability", error))?
                        != 0,
                    primary_key: row
                        .get::<i64>(5)
                        .map_err(|error| Error::backend("decode primary-key flag", error))?
                        != 0,
                })
            },
        )
        .await?;
    let expected = expected
        .iter()
        .map(|column| Column {
            name: column.name.to_owned(),
            declared_type: column.declared_type.to_owned(),
            not_null: column.not_null,
            primary_key: column.primary_key,
        })
        .collect::<Vec<_>>();
    if found != expected {
        return Err(Error::invalid_schema(
            table,
            format!("expected columns {expected:?}, found {found:?}"),
        ));
    }
    Ok(())
}

async fn probe_unique_keys(
    transaction: &Deferred<'_>,
    table: &str,
    expected: &[&[&str]],
) -> Result<()> {
    let rows = transaction
        .query_map(
            format!("PRAGMA index_list({})", quote_identifier(table)),
            (),
            |row| {
                Ok((
                    row.get::<String>(1)
                        .map_err(|error| Error::backend("decode unique-key name", error))?,
                    row.get::<i64>(2)
                        .map_err(|error| Error::backend("decode unique-key flag", error))?
                        != 0,
                ))
            },
        )
        .await?;
    let mut found = Vec::new();
    for (index_name, unique) in rows {
        if !unique {
            continue;
        }
        found.push(index_columns(transaction, &index_name).await?);
    }
    found.sort();
    let mut expected = expected
        .iter()
        .map(|columns| columns.iter().map(|column| (*column).to_owned()).collect())
        .collect::<Vec<Vec<String>>>();
    expected.sort();
    if found != expected {
        return Err(Error::invalid_schema(
            table,
            format!("expected unique keys {expected:?}, found {found:?}"),
        ));
    }
    Ok(())
}

async fn index_columns(transaction: &Deferred<'_>, index_name: &str) -> Result<Vec<String>> {
    transaction
        .query_map(
            format!("PRAGMA index_info({})", quote_identifier(index_name)),
            (),
            |row| {
                row.get::<String>(2)
                    .map_err(|error| Error::backend("decode unique-key column", error))
            },
        )
        .await
}

async fn probe_foreign_keys(transaction: &Deferred<'_>) -> Result<()> {
    probe_table_foreign_keys(
        transaction,
        "pisct_db_facts",
        &[("relation_id", "pisct_db_relations", "id")],
    )
    .await?;
    probe_table_foreign_keys(
        transaction,
        "pisct_db_document_revisions",
        &[("document_id", "pisct_db_documents", "id")],
    )
    .await?;
    for table in [
        "pisct_db_metadata",
        "pisct_db_relations",
        "pisct_db_documents",
        "pisct_db_entities",
    ] {
        probe_table_foreign_keys(transaction, table, &[]).await?;
    }
    Ok(())
}

async fn probe_table_foreign_keys(
    transaction: &Deferred<'_>,
    table: &str,
    expected: &[(&str, &str, &str)],
) -> Result<()> {
    let found = transaction
        .query_map(
            format!("PRAGMA foreign_key_list({})", quote_identifier(table)),
            (),
            |row| {
                Ok((
                    row.get::<String>(3)
                        .map_err(|error| Error::backend("decode foreign-key column", error))?,
                    row.get::<String>(2)
                        .map_err(|error| Error::backend("decode foreign-key table", error))?,
                    row.get::<String>(4)
                        .map_err(|error| Error::backend("decode foreign-key target", error))?,
                ))
            },
        )
        .await?;
    let expected = expected
        .iter()
        .map(|(from, target, to)| ((*from).to_owned(), (*target).to_owned(), (*to).to_owned()))
        .collect::<Vec<_>>();
    if found != expected {
        return Err(Error::invalid_schema(
            table,
            format!("expected foreign keys {expected:?}, found {found:?}"),
        ));
    }
    Ok(())
}

async fn probe_metadata(transaction: &Deferred<'_>) -> Result<()> {
    let rows = transaction
        .query_map(
            "SELECT singleton, schema_version FROM pisct_db_metadata",
            (),
            |row| {
                Ok((
                    row.get::<i64>(0)
                        .map_err(|error| Error::backend("decode metadata singleton", error))?,
                    row.get::<i64>(1)
                        .map_err(|error| Error::backend("decode metadata version", error))?,
                ))
            },
        )
        .await?;
    let [(singleton, version)] = rows.as_slice() else {
        return Err(Error::invalid_schema(
            "pisct_db_metadata",
            format!("expected one metadata row, found {}", rows.len()),
        ));
    };
    if *singleton != 1 || *version != i64::from(SCHEMA_VERSION) {
        return Err(Error::invalid_schema(
            "pisct_db_metadata",
            format!("expected row (1, {SCHEMA_VERSION}), found ({singleton}, {version})"),
        ));
    }
    commit_revision(transaction).await?;
    Ok(())
}

pub(crate) async fn commit_revision(transaction: &Deferred<'_>) -> Result<DatabaseRevision> {
    let revisions = transaction
        .query_map(
            "SELECT commit_revision FROM pisct_db_metadata WHERE singleton = 1",
            (),
            |row| {
                row.get::<i64>(0)
                    .map_err(|error| Error::backend("decode database commit revision", error))
            },
        )
        .await?;
    DatabaseRevision::decode(one_integer(revisions, "commit_revision")?)
}

/// Called before any batch effects while the immediate writer transaction is
/// held. The revision update rolls back together with every later batch error.
pub(crate) async fn advance_commit_revision(
    transaction: &Immediate<'_>,
    expected: DatabaseRevision,
    advance: bool,
) -> Result<()> {
    let revisions = transaction
        .query_map(
            "SELECT commit_revision FROM pisct_db_metadata WHERE singleton = 1",
            (),
            |row| {
                row.get::<i64>(0)
                    .map_err(|error| Error::backend("decode write commit revision", error))
            },
        )
        .await?;
    let actual = DatabaseRevision::decode(one_integer(revisions, "commit_revision")?)?;
    if actual != expected {
        return Err(Error::StaleSnapshot { expected, actual });
    }
    if advance {
        let next = expected.next()?;
        let changed = transaction.execute("UPDATE pisct_db_metadata SET commit_revision = ?1 WHERE singleton = 1 AND commit_revision = ?2", (next.get(), expected.get())).await?;
        if changed != 1 {
            return Err(Error::invalid_schema(
                "commit_revision",
                "guarded revision update did not affect exactly one row",
            ));
        }
    }
    Ok(())
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
