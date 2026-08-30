use std::{fmt, path::Path, sync::Arc};

use tokio::sync::Mutex;
use turso::{Builder, Connection, Database as TursoDatabase};

use crate::{
    Error, Result,
    schema::{enable_foreign_keys, initialize, probe},
    transaction::{Deferred, Immediate},
};

/// A cloneable handle to one retained local database connection.
#[derive(Clone)]
pub struct Database {
    inner: Arc<Inner>,
}

struct Inner {
    // Retain the database owner as well as its one connection. V1 retries
    // Turso's lazy rollback on that connection; the owner also leaves a
    // reconnect boundary available without reopening the file.
    _backend: TursoDatabase,
    connection: Mutex<Connection>,
}

impl Database {
    /// Opens or creates a file-backed PISCT database.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let Some(path) = path.to_str() else {
            return Err(Error::InvalidPath(path.to_path_buf()));
        };
        if path.is_empty() || path == ":memory:" {
            return Err(Error::InvalidPath(Path::new(path).to_path_buf()));
        }
        if let Some(parent) = Path::new(path)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|source| Error::CreateDirectory {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        Self::open_backend(path).await
    }

    async fn open_backend(path: &str) -> Result<Self> {
        let backend = Builder::new_local(path)
            .build()
            .await
            .map_err(|error| Error::backend("open local database", error))?;
        let connection = backend
            .connect()
            .map_err(|error| Error::backend("connect local database", error))?;
        enable_foreign_keys(&connection).await?;
        let database = Self {
            inner: Arc::new(Inner {
                _backend: backend,
                connection: Mutex::new(connection),
            }),
        };
        database
            .write(async |transaction| initialize(transaction).await)
            .await?;
        database
            .read(async |transaction| probe(transaction).await)
            .await?;
        Ok(database)
    }

    #[cfg(test)]
    pub(crate) async fn in_memory() -> Result<Self> {
        Self::open_backend(":memory:").await
    }

    pub(crate) async fn read<T, F>(&self, operation: F) -> Result<T>
    where
        F: for<'transaction> AsyncFnOnce(&'transaction Deferred<'_>) -> Result<T>,
    {
        let mut connection = self.inner.connection.lock().await;
        let transaction = Deferred::begin(&mut connection).await?;
        match operation(&transaction).await {
            Ok(value) => {
                transaction.commit().await?;
                Ok(value)
            }
            Err(error) => Err(transaction.rollback(error).await),
        }
    }

    pub(crate) async fn write<T, F>(&self, operation: F) -> Result<T>
    where
        F: for<'transaction> AsyncFnOnce(&'transaction Immediate<'_>) -> Result<T>,
    {
        let mut connection = self.inner.connection.lock().await;
        let transaction = Immediate::begin(&mut connection).await?;
        match operation(&transaction).await {
            Ok(value) => {
                transaction.commit().await?;
                Ok(value)
            }
            Err(error) => Err(transaction.rollback(error).await),
        }
    }
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Database")
            .field("backend", &"local")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
    };

    use tokio::sync::Notify;

    use super::*;
    use crate::{
        ErrorKind,
        schema::{APPLICATION_ID, SCHEMA_VERSION},
    };

    static NEXT_TEST_DATABASE: AtomicU64 = AtomicU64::new(1);

    struct TestDatabaseFile(PathBuf);

    struct TestDatabaseDirectory(PathBuf);

    impl TestDatabaseFile {
        fn new(label: &str) -> Self {
            let sequence = NEXT_TEST_DATABASE.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!(
                "pisct-db-{label}-{}-{sequence}.db",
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
            for suffix in ["-shm", "-wal"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    impl TestDatabaseDirectory {
        fn new(label: &str) -> Self {
            let sequence = NEXT_TEST_DATABASE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "pisct-db-dir-{label}-{}-{sequence}",
                std::process::id()
            ));
            std::fs::create_dir(&path).expect("unique test directory should be created");
            Self(path)
        }

        fn nested_database(&self) -> PathBuf {
            self.0.join("one").join("two").join("database.db")
        }
    }

    impl Drop for TestDatabaseDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn opens_and_clones_one_initialized_database() {
        let database = Database::in_memory().await.expect("database should open");
        let clone = database.clone();

        let version = clone
            .read(async |transaction| {
                let mut rows = transaction
                    .query_map("SELECT schema_version FROM pisct_db_metadata", (), |row| {
                        row.get::<i64>(0)
                            .map_err(|error| Error::backend("decode metadata in test", error))
                    })
                    .await?;
                rows.pop().ok_or_else(|| {
                    Error::invalid_schema("pisct_db_metadata", "metadata row missing in test")
                })
            })
            .await
            .expect("read should succeed");

        assert_eq!(version, i64::from(SCHEMA_VERSION));
    }

    #[tokio::test]
    async fn reopens_a_file_backed_database_after_structural_validation() {
        let file = TestDatabaseFile::new("reopen");
        let database = Database::open(file.path())
            .await
            .expect("new database should open");
        drop(database);

        let reopened = Database::open(file.path())
            .await
            .expect("current database should reopen");
        assert_eq!(relation_count(&reopened).await, 0);
    }

    #[tokio::test]
    async fn creates_missing_parent_directories_for_a_new_database() {
        let directory = TestDatabaseDirectory::new("nested");
        let nested = directory.nested_database();

        let database = Database::open(&nested)
            .await
            .expect("nested database should open");

        assert!(nested.is_file());
        assert_eq!(relation_count(&database).await, 0);
    }

    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture intentionally creates a database outside the pisct-db contract"
    )]
    async fn rejects_an_unmarked_database_instead_of_claiming_it() {
        let file = TestDatabaseFile::new("foreign");
        with_raw_database(file.path(), async |connection| {
            connection
                .execute("CREATE TABLE existing_data (id INTEGER PRIMARY KEY)", ())
                .await
                .expect("foreign fixture should be created");
        })
        .await;

        let error = Database::open(file.path())
            .await
            .expect_err("foreign database should be rejected");
        assert_eq!(error.kind(), ErrorKind::ForeignDatabase);
    }

    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture intentionally writes an unsupported schema marker"
    )]
    async fn rejects_an_unsupported_schema_version_without_migrating() {
        let file = TestDatabaseFile::new("unsupported");
        drop(
            Database::open(file.path())
                .await
                .expect("fixture database should open"),
        );
        with_raw_database(file.path(), async |connection| {
            connection
                .execute("PRAGMA user_version = 2", ())
                .await
                .expect("fixture version should change");
        })
        .await;

        let error = Database::open(file.path())
            .await
            .expect_err("newer database should be rejected");
        assert_eq!(error.kind(), ErrorKind::UnsupportedVersion);
    }

    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture intentionally corrupts the schema outside the guarded boundary"
    )]
    async fn rejects_structural_schema_drift_even_when_markers_match() {
        let file = TestDatabaseFile::new("drift");
        drop(
            Database::open(file.path())
                .await
                .expect("fixture database should open"),
        );
        with_raw_database(file.path(), async |connection| {
            connection
                .execute_batch(
                    "DROP TABLE pisct_db_entities;
                     CREATE TABLE pisct_db_entities (
                         id INTEGER PRIMARY KEY,
                         address TEXT NOT NULL UNIQUE
                     ) STRICT;",
                )
                .await
                .expect("fixture schema should change");
        })
        .await;

        let error = Database::open(file.path())
            .await
            .expect_err("schema drift should be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidSchema);
    }

    #[tokio::test]
    async fn enforces_foreign_keys_on_the_retained_connection() {
        let database = Database::in_memory().await.expect("database should open");
        let error = database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_facts (relation_id, tuple) VALUES (404, x'01')",
                        (),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect_err("orphan fact should be rejected");
        assert_eq!(error.kind(), ErrorKind::Backend);
    }

    #[tokio::test]
    async fn rolls_back_a_failed_write_explicitly() {
        let database = Database::in_memory().await.expect("database should open");
        let error = database
            .write(async |transaction| {
                transaction
                    .execute(
                        "INSERT INTO pisct_db_relations (name) VALUES ('discarded')",
                        (),
                    )
                    .await?;
                Err::<(), _>(Error::invalid_schema("test", "force rollback"))
            })
            .await
            .expect_err("operation error should be returned");
        assert_eq!(error.kind(), ErrorKind::InvalidSchema);

        let count = relation_count(&database).await;
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn cancellation_is_lazily_rolled_back_on_the_retained_connection() {
        let database = Database::in_memory().await.expect("database should open");
        let entered = Arc::new(Notify::new());
        let task_database = database.clone();
        let task_entered = Arc::clone(&entered);
        let task = tokio::spawn(async move {
            task_database
                .write(async |transaction| {
                    transaction
                        .execute(
                            "INSERT INTO pisct_db_relations (name) VALUES ('cancelled')",
                            (),
                        )
                        .await?;
                    task_entered.notify_one();
                    pending::<()>().await;
                    Ok(())
                })
                .await
        });

        entered.notified().await;
        task.abort();
        let _ = task.await;

        let count = relation_count(&database).await;
        assert_eq!(count, 0);
    }

    async fn relation_count(database: &Database) -> i64 {
        database
            .read(async |transaction| {
                let mut rows = transaction
                    .query_map("SELECT COUNT(*) FROM pisct_db_relations", (), |row| {
                        row.get::<i64>(0)
                            .map_err(|source| Error::backend("decode count in test", source))
                    })
                    .await?;
                rows.pop().ok_or_else(|| {
                    Error::invalid_schema("pisct_db_relations", "count row missing in test")
                })
            })
            .await
            .expect("count should succeed")
    }

    async fn with_raw_database<F>(path: &Path, operation: F)
    where
        F: for<'connection> AsyncFnOnce(&'connection Connection),
    {
        let path = path.to_str().expect("test path should be UTF-8");
        let backend = Builder::new_local(path)
            .build()
            .await
            .expect("raw test database should open");
        let connection = backend.connect().expect("raw test database should connect");
        operation(&connection).await;
        drop(connection);
        drop(backend);
    }

    #[test]
    fn application_marker_is_compact_and_not_a_digest() {
        assert_eq!(APPLICATION_ID, 0x5044_4243);
    }
}
