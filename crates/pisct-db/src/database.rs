use std::{fmt, path::Path, sync::Arc};

use tokio::sync::Mutex;
use turso::{Builder, Connection, Database as TursoDatabase};

use crate::{
    DocumentId, DocumentRecord, EntityAddress, EntityId, EntityRecord, Error, InputFact,
    Preparation, Result, Revision, Snapshot, WriteBatch, WriteResult, document, entity, fact,
    opening::OpeningGuard,
    schema::{advance_commit_revision, enable_foreign_keys, initialize, probe},
    transaction::{Deferred, Immediate},
};

/// A cloneable local write capability. Independent processes may open the same
/// file; only short SQL write transactions acquire the native writer lock.
#[derive(Clone)]
pub struct Database {
    inner: Arc<Inner>,
}

struct Inner {
    _backend: TursoDatabase,
    connection: Mutex<Connection>,
    identity: Arc<()>,
}

/// An existing database's query-only capability, with no initialization,
/// allocation, or write entry point. Native WAL sidecars may still be managed
/// by Turso while reading.
#[derive(Clone)]
pub struct ReadDatabase {
    inner: Arc<Inner>,
}

impl Database {
    /// Opens or creates a file-backed PISCT database for one owner session.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        validate_native_path(path)?;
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
        Self::open_backend(path, true).await
    }

    /// Opens an existing regular database without creating directories or
    /// initializing an absent storage schema.
    pub async fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let path = existing_path(path.as_ref())?;
        Self::open_backend(path, false).await
    }

    /// Captures coherent authority and a shared document allocator, releasing
    /// the read transaction before returning to domain preparation.
    pub async fn prepare(&self) -> Result<Preparation> {
        let snapshot = self.snapshot().await?;
        Ok(Preparation::new(snapshot, self.inner.identity.clone()))
    }

    /// Captures facts, all immutable documents/current pointers, and entities
    /// in one read transaction. No backend cursor escapes.
    pub async fn snapshot(&self) -> Result<Snapshot> {
        self.read(async |transaction| Snapshot::capture(transaction).await)
            .await
    }

    /// Applies one normalized cross-store change atomically.
    ///
    /// The borrowed batch remains available to the caller if commit outcome is
    /// unknown and domain-specific reconciliation is required.
    pub async fn apply(&self, batch: &WriteBatch) -> Result<WriteResult> {
        if !batch.binding().belongs_to(&self.inner.identity) {
            return Err(Error::ForeignPreparation);
        }

        self.write(async |transaction| {
            advance_commit_revision(transaction, batch.binding().revision(), !batch.is_empty())
                .await?;
            let inserted_fact_count =
                fact::apply_assertions(transaction, batch.asserted_facts()).await?;
            let retracted_fact_count =
                fact::apply_retractions(transaction, batch.retracted_fact_keys()).await?;

            let mut created_documents = Vec::with_capacity(batch.document_creates().len());
            for create in batch.document_creates() {
                created_documents.push(document::create(transaction, create).await?);
            }

            let mut revised_documents = Vec::with_capacity(batch.document_revisions().len());
            for revision in batch.document_revisions() {
                revised_documents.push(document::revise(transaction, revision).await?);
            }

            let mut created_entities = Vec::with_capacity(batch.entity_creates().len());
            for create in batch.entity_creates() {
                created_entities.push(entity::create(transaction, create).await?);
            }

            Ok(WriteResult::new(
                inserted_fact_count,
                retracted_fact_count,
                created_documents,
                revised_documents,
                created_entities,
            ))
        })
        .await
    }

    /// Loads the complete authoritative input-fact set.
    pub async fn input_facts(&self) -> Result<Vec<InputFact>> {
        self.read(async |transaction| fact::load_all(transaction).await)
            .await
    }

    /// Loads a document at its current immutable revision.
    pub async fn document(&self, document_id: DocumentId) -> Result<Option<DocumentRecord>> {
        self.read(async |transaction| document::load_current(transaction, document_id).await)
            .await
    }

    /// Loads one exact immutable document revision.
    pub async fn document_revision(
        &self,
        document_id: DocumentId,
        revision: Revision,
    ) -> Result<Option<DocumentRecord>> {
        self.read(async |transaction| {
            document::load_revision(transaction, document_id, revision).await
        })
        .await
    }

    /// Loads an entity by its database-local identity.
    pub async fn entity(&self, entity_id: EntityId) -> Result<Option<EntityRecord>> {
        self.read(async |transaction| entity::load_by_id(transaction, entity_id).await)
            .await
    }

    /// Loads an entity by its exact adapter-owned structural address.
    pub async fn entity_by_address(&self, address: &EntityAddress) -> Result<Option<EntityRecord>> {
        self.read(async |transaction| entity::load_by_address(transaction, address).await)
            .await
    }

    async fn open_backend(path: &str, create: bool) -> Result<Self> {
        // Retain admission introduced for Turso pre.8's shared-mapping startup
        // race. Dependency upgrades do not remove this contract. Serialize only
        // startup, never owner work or
        // database transactions after this function returns. Bind before the
        // backend future so cancellation drops backend state before admission.
        let opening_guard = if path == ":memory:" {
            None
        } else {
            Some(OpeningGuard::acquire_with_wait(Path::new(path)).await?)
        };
        let builder = Builder::new_local(path);
        #[cfg(windows)]
        let builder = if path == ":memory:" {
            builder
        } else {
            builder.with_io(turso::IoBackend::IOCP)
        };
        let backend = builder
            .experimental_multiprocess_wal(path != ":memory:")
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
                identity: Arc::new(()),
            }),
        };
        if create {
            database
                .write(async |transaction| initialize(transaction).await)
                .await?;
        }
        database
            .read(async |transaction| probe(transaction).await)
            .await?;
        if let Some(opening_guard) = opening_guard {
            opening_guard.release()?;
        }
        database
            .read(async |transaction| document::next_identity(transaction).await)
            .await?;
        Ok(database)
    }

    #[cfg(test)]
    pub(crate) async fn in_memory() -> Result<Self> {
        Self::open_backend(":memory:", true).await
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

impl ReadDatabase {
    /// Opens only an already-present regular database, validating its storage
    /// family without initialization. Missing files are never created.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let database = Database::open_existing(path).await?;
        Ok(Self {
            inner: database.inner,
        })
    }

    /// Captures one immutable, fully coherent storage view.
    pub async fn snapshot(&self) -> Result<Snapshot> {
        let mut connection = self.inner.connection.lock().await;
        let transaction = Deferred::begin(&mut connection).await?;
        match Snapshot::capture(&transaction).await {
            Ok(snapshot) => {
                transaction.commit().await?;
                Ok(snapshot)
            }
            Err(error) => Err(transaction.rollback(error).await),
        }
    }
}

impl fmt::Debug for ReadDatabase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReadDatabase")
            .field("backend", &"local")
            .finish_non_exhaustive()
    }
}

fn validate_native_path(path: &Path) -> Result<()> {
    #[cfg(windows)]
    if path.components().any(|part| {
        matches!(part,
        std::path::Component::Prefix(prefix) if !matches!(prefix.kind(),
            std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    }) {
        return Err(Error::InvalidPath(path.to_path_buf()));
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

fn existing_path(path: &Path) -> Result<&str> {
    validate_native_path(path)?;
    let metadata = std::fs::symlink_metadata(path).map_err(|source| Error::OpenFile {
        path: path.to_path_buf(),
        source,
    })?;
    if !metadata.file_type().is_file() {
        return Err(Error::InvalidPath(path.to_path_buf()));
    }
    path.to_str()
        .filter(|path| !path.is_empty() && *path != ":memory:")
        .ok_or_else(|| Error::InvalidPath(path.to_path_buf()))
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
        collections::BTreeSet,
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
        DocumentBody, EntityCreate, ErrorKind,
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
            for suffix in ["-shm", "-wal", "-tshm", ".open.lock"] {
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
    async fn native_write_contention_does_not_block_readers_and_allows_unchanged_retry() {
        use std::time::Duration;

        let file = TestDatabaseFile::new("native-contention");
        let owner = Database::open(file.path()).await.expect("initialize");
        let contender = Database::open_existing(file.path())
            .await
            .expect("contender");
        let reader = ReadDatabase::open(file.path())
            .await
            .expect("read capability");
        let preparation = contender.prepare().await.expect("capture contender state");
        let mut batch = preparation.write_batch();
        batch
            .create_entity(EntityCreate::new(EntityAddress::new(
                b"after-contention".as_slice(),
            )))
            .expect("batch");
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let owned_entered = entered.clone();
        let owned_release = release.clone();
        let holder = tokio::spawn(async move {
            owner
                .write(async |_transaction| {
                    owned_entered.notify_one();
                    owned_release.notified().await;
                    Ok(())
                })
                .await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .expect("writer entered native transaction");
        let read = tokio::time::timeout(Duration::from_secs(5), reader.snapshot())
            .await
            .expect("reader completes while writer lock remains held")
            .expect("read succeeds");
        assert_eq!(read.revision(), preparation.snapshot().revision());
        let outcome = tokio::time::timeout(Duration::from_secs(5), contender.apply(&batch))
            .await
            .expect("native contention returns without indefinite waiting");
        release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), holder)
            .await
            .expect("release exact holder task")
            .expect("join holder")
            .expect("holder commit");
        assert_eq!(
            outcome
                .expect_err("another writer owns the short transaction")
                .kind(),
            ErrorKind::Contention
        );
        contender
            .apply(&batch)
            .await
            .expect("unchanged request succeeds after proven no-commit contention");
    }

    #[tokio::test]
    async fn maximum_commit_revision_rejects_writes_without_wrapping_or_partial_effects() {
        let database = Database::in_memory().await.expect("initialize");
        database
            .write(async |transaction| {
                transaction
                    .execute(
                        "UPDATE pisct_db_metadata SET commit_revision = ?1",
                        (i64::MAX,),
                    )
                    .await?;
                Ok(())
            })
            .await
            .expect("maximum-revision fixture");
        let preparation = database
            .prepare()
            .await
            .expect("maximum is a valid captured revision");
        let mut batch = preparation.write_batch();
        batch
            .create_entity(EntityCreate::new(EntityAddress::new(
                b"must-not-exist".as_slice(),
            )))
            .expect("batch");
        assert_eq!(
            database
                .apply(&batch)
                .await
                .expect_err("revision cannot wrap")
                .kind(),
            ErrorKind::Exhausted
        );
        let after = database.snapshot().await.expect("read retained state");
        assert_eq!(after.revision(), preparation.snapshot().revision());
        assert!(
            after
                .entity_by_address(&EntityAddress::new(b"must-not-exist".as_slice()))
                .is_none()
        );
        database
            .apply(&preparation.write_batch())
            .await
            .expect("empty guarded write does not need a next revision");
    }

    #[tokio::test]
    async fn deferred_capability_rejects_mutation_and_the_next_write_recovers() {
        let database = Database::in_memory().await.expect("database should open");
        let error = database
            .read(async |transaction| {
                transaction
                    .query_map(
                        "INSERT INTO pisct_db_entities (address) VALUES (?1) RETURNING id",
                        (b"forbidden".as_slice(),),
                        |row| {
                            row.get::<i64>(0)
                                .map_err(|error| Error::backend("decode forbidden insert", error))
                        },
                    )
                    .await
                    .map(|_| ())
            })
            .await
            .expect_err("query-only enforcement must reject mutation through the query API");
        assert_eq!(error.kind(), ErrorKind::Backend);

        let mut batch = database
            .prepare()
            .await
            .expect("capture write basis")
            .write_batch();
        batch
            .create_entity(EntityCreate::new(EntityAddress::new(b"allowed".as_slice())))
            .expect("entity should enter batch");
        let result = database
            .apply(&batch)
            .await
            .expect("the next immediate transaction should restore write capability");
        assert_eq!(result.created_entities().len(), 1);

        let second_error = database
            .read(async |transaction| {
                transaction
                    .query_map("DELETE FROM pisct_db_entities RETURNING id", (), |row| {
                        row.get::<i64>(0)
                            .map_err(|error| Error::backend("decode forbidden delete", error))
                    })
                    .await
                    .map(|_| ())
            })
            .await
            .expect_err("a read after a write must restore query-only enforcement");
        assert_eq!(second_error.kind(), ErrorKind::Backend);
        assert_eq!(
            database
                .entity_by_address(&EntityAddress::new(b"allowed".as_slice()))
                .await
                .expect("entity lookup should succeed"),
            Some(result.created_entities()[0].clone())
        );
    }

    #[tokio::test]
    async fn clones_allocate_unique_monotonic_document_identities() {
        let database = Database::in_memory().await.expect("database should open");
        let preparation = database
            .prepare()
            .await
            .expect("capture shared preparation");
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let clone = preparation.clone();
            tasks.push(tokio::spawn(async move {
                (0..64)
                    .map(|_| {
                        clone
                            .prepare_document(DocumentBody::new([]))
                            .expect("identity should be available")
                            .document_id()
                            .get()
                    })
                    .collect::<Vec<_>>()
            }));
        }

        let mut identities = BTreeSet::new();
        for task in tasks {
            identities.extend(task.await.expect("allocator task should complete"));
        }
        assert_eq!(identities.len(), 256);
        assert_eq!(identities.first().copied(), Some(1));
        assert_eq!(identities.last().copied(), Some(256));
    }

    #[tokio::test]
    async fn reopen_advances_past_committed_ids_and_reuses_only_abandoned_ids() {
        let file = TestDatabaseFile::new("document-allocator-reopen");
        let database = Database::open(file.path())
            .await
            .expect("database should open");
        let preparation = database.prepare().await.expect("capture allocation basis");
        let committed = preparation
            .prepare_document(DocumentBody::new(b"committed".as_slice()))
            .expect("first identity should be available");
        let mut batch = preparation.write_batch();
        batch
            .create_document(committed.clone())
            .expect("document should enter batch");
        database
            .apply(&batch)
            .await
            .expect("document should commit");
        let abandoned = preparation
            .prepare_document(DocumentBody::new(b"abandoned".as_slice()))
            .expect("second identity should be available");
        assert_eq!(abandoned.document_id().get(), 2);
        drop(database);

        let reopened = Database::open(file.path())
            .await
            .expect("database should reopen");
        let next = reopened
            .prepare()
            .await
            .expect("capture reopened basis")
            .prepare_document(DocumentBody::new(b"next".as_slice()))
            .expect("abandoned identity may be reused by the new owner session");
        assert_eq!(committed.document_id().get(), 1);
        assert_eq!(next.document_id(), abandoned.document_id());
    }

    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture intentionally seeds the maximum document identity"
    )]
    async fn maximum_stored_document_identity_exhausts_without_wrapping() {
        let file = TestDatabaseFile::new("document-allocator-exhausted");
        drop(
            Database::open(file.path())
                .await
                .expect("fixture database should open"),
        );
        with_raw_database(file.path(), async |connection| {
            connection
                .execute_batch(
                    "INSERT INTO pisct_db_documents (id, current_revision)
                     VALUES (9223372036854775807, 1);
                     INSERT INTO pisct_db_document_revisions (document_id, revision, body)
                     VALUES (9223372036854775807, 1, x'00');",
                )
                .await
                .expect("maximum identity fixture should be created");
        })
        .await;

        let database = Database::open(file.path())
            .await
            .expect("maximum identity is structurally valid");
        let error = database
            .prepare()
            .await
            .expect("capture exhausted basis")
            .prepare_document(DocumentBody::new(b"impossible".as_slice()))
            .expect_err("allocator must not wrap past the maximum identity");
        assert_eq!(error.kind(), ErrorKind::Exhausted);
    }

    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture intentionally seeds a nonpositive stored identity"
    )]
    async fn nonpositive_stored_document_identity_blocks_allocator_initialization() {
        let file = TestDatabaseFile::new("document-allocator-invalid");
        drop(
            Database::open(file.path())
                .await
                .expect("fixture database should open"),
        );
        with_raw_database(file.path(), async |connection| {
            connection
                .execute_batch(
                    "INSERT INTO pisct_db_documents (id, current_revision) VALUES (-1, 1);
                     INSERT INTO pisct_db_document_revisions (document_id, revision, body)
                     VALUES (-1, 1, x'00');",
                )
                .await
                .expect("invalid identity fixture should be created");
        })
        .await;

        let error = Database::open(file.path())
            .await
            .expect_err("allocator initialization must reject the invalid identity");
        assert_eq!(error.kind(), ErrorKind::InvalidSchema);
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
                .execute("PRAGMA user_version = 999", ())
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
