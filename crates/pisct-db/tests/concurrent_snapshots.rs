//! Real processes share the database, never a Rust owner or allocation mutex.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use pisct_db::{
    Database, DocumentBody, DocumentId, ErrorKind, FactKey, FactTuple, InputFact, ReadDatabase,
    RelationName, Revision, Snapshot,
};

const CHILD_DIRECTORY: &str = "PISCT_DB_CONCURRENCY_DIRECTORY";
const CHILD_LABEL: &str = "PISCT_DB_CONCURRENCY_LABEL";
const WAIT_LIMIT: Duration = Duration::from_secs(30);
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pisct-db-concurrency-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove only the owned fixture");
    }
}

struct OwnedChild(Option<Child>);

impl OwnedChild {
    fn spawn(directory: &Path, label: &str) -> Self {
        Self(Some(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "prepared_writer_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env(CHILD_DIRECTORY, directory)
                .env(CHILD_LABEL, label)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn the exact test helper"),
        ))
    }

    fn exited(&mut self) -> bool {
        self.0.as_mut().unwrap().try_wait().unwrap().is_some()
    }

    fn await_ready(&mut self, path: &Path) {
        let deadline = Instant::now() + WAIT_LIMIT;
        while !path.is_file() {
            if self.exited() {
                let output = self.0.take().unwrap().wait_with_output().unwrap();
                panic!("child exited before {path:?}: {output:?}");
            }
            assert!(Instant::now() < deadline, "barrier timed out: {path:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(mut self) {
        let deadline = Instant::now() + WAIT_LIMIT;
        while !self.exited() {
            assert!(Instant::now() < deadline, "owned child timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = self.0.take().unwrap().wait_with_output().unwrap();
        assert!(output.status.success(), "test helper failed: {output:?}");
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            child
                .wait()
                .expect("reap this exact child even after an assertion fails");
        }
    }
}

fn publish(path: &Path, bytes: impl AsRef<[u8]>) {
    let stage = path.with_extension("stage");
    fs::write(&stage, bytes).unwrap();
    fs::rename(stage, path).unwrap();
}

fn await_file(path: &Path) {
    let deadline = Instant::now() + WAIT_LIMIT;
    // The fixture files are explicit process barriers, not completion-by-delay.
    while !path.is_file() {
        assert!(Instant::now() < deadline, "barrier timed out: {path:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn fact(label: &str, id: DocumentId) -> InputFact {
    InputFact::new(
        FactKey::new(
            RelationName::new("test.atomic_document").unwrap(),
            FactTuple::new(format!("{label}:{}", id.get()).into_bytes()),
        ),
        None,
    )
}

fn assert_coherent(snapshot: &Snapshot) {
    for row in snapshot.input_facts() {
        let encoded = std::str::from_utf8(row.key().tuple().as_bytes()).unwrap();
        let (label, id) = encoded.split_once(':').unwrap();
        let id = DocumentId::new(id.parse().unwrap()).unwrap();
        let current = snapshot
            .document(id)
            .expect("fact's document exists in same snapshot");
        let exact = snapshot.document_revision(id, Revision::INITIAL).unwrap();
        assert_eq!(current, exact);
        assert_eq!(current.body().as_bytes(), label.as_bytes());
    }
    assert_eq!(
        snapshot.revision().get() as usize,
        snapshot.input_facts().len()
    );
}

#[test]
fn independent_preparations_compete_atomically_without_retaining_read_locks() {
    let fixture = Fixture::new();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let database = runtime
        .block_on(Database::open(fixture.0.join("state.db")))
        .unwrap();
    let reader = runtime
        .block_on(ReadDatabase::open(fixture.0.join("state.db")))
        .unwrap();
    let mut first = OwnedChild::spawn(&fixture.0, "first");
    // This case races prepared commits, not bootstrap admission. Establish
    // each connection first; both preparations remain alive at commit.go.
    first.await_ready(&fixture.0.join("first.ready"));
    let mut second = OwnedChild::spawn(&fixture.0, "second");
    second.await_ready(&fixture.0.join("second.ready"));
    let first_basis = fs::read_to_string(fixture.0.join("first.ready")).unwrap();
    let second_basis = fs::read_to_string(fixture.0.join("second.ready")).unwrap();
    assert_eq!(
        first_basis, second_basis,
        "same revision and competing document ID"
    );

    // Both children are alive holding fully prepared writes. They have released
    // their snapshot transactions: independent reads and preparation complete.
    let frozen = runtime.block_on(reader.snapshot()).unwrap();
    assert_coherent(&frozen);
    assert!(frozen.input_facts().is_empty());
    let unrelated = runtime.block_on(database.prepare()).unwrap();
    assert_eq!(unrelated.snapshot().revision(), frozen.revision());
    publish(
        &fixture.0.join("commit.go"),
        b"commit the captured preparation",
    );

    let deadline = Instant::now() + WAIT_LIMIT;
    let mut observed = 0;
    while !(first.exited() && second.exited()) {
        assert!(
            Instant::now() < deadline,
            "simultaneous writers did not finish"
        );
        match runtime.block_on(reader.snapshot()) {
            Ok(snapshot) => {
                assert_coherent(&snapshot);
                observed += 1;
            }
            Err(error) => assert_eq!(error.kind(), ErrorKind::Contention),
        }
    }
    first.finish();
    second.finish();
    let outcomes = [
        fs::read_to_string(fixture.0.join("first.result")).unwrap(),
        fs::read_to_string(fixture.0.join("second.result")).unwrap(),
    ];
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| result.as_str() == "committed")
            .count(),
        1
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| matches!(result.as_str(), "stale" | "contention"))
            .count(),
        1
    );
    let snapshot = runtime.block_on(reader.snapshot()).unwrap();
    assert_coherent(&snapshot);
    assert_eq!(snapshot.input_facts().len(), 1, "losing fact never appears");
    let winner = if outcomes[0] == "committed" {
        "first"
    } else {
        "second"
    };
    let (_, id) = first_basis.trim().split_once(':').unwrap();
    let id = DocumentId::new(id.parse().unwrap()).unwrap();
    assert_eq!(snapshot.input_facts(), &[fact(winner, id)]);
    assert_eq!(
        snapshot.document(id).unwrap().body().as_bytes(),
        winner.as_bytes()
    );
    assert!(
        frozen.input_facts().is_empty(),
        "captured readers remain immutable"
    );
    assert_eq!(frozen.revision().get(), 0);
    eprintln!("coherent snapshots sampled during competing commits: {observed}");
    drop(reader);
    drop(database);
}

#[test]
#[ignore = "invoked only by the owning multiprocess acceptance test"]
fn prepared_writer_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let label = std::env::var(CHILD_LABEL).unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let database = Database::open_existing(directory.join("state.db"))
            .await
            .unwrap();
        let preparation = database.prepare().await.unwrap();
        let document = preparation
            .prepare_document(DocumentBody::new(label.as_bytes()))
            .unwrap();
        let id = document.document_id();
        let mut batch = preparation.write_batch();
        batch.create_document(document).unwrap();
        batch.assert_fact(fact(&label, id)).unwrap();
        publish(
            &directory.join(format!("{label}.ready")),
            format!("{}:{}", preparation.snapshot().revision().get(), id.get()),
        );
        await_file(&directory.join("commit.go"));
        let result = match database.apply(&batch).await {
            Ok(_) => "committed",
            Err(error) if error.kind() == ErrorKind::Stale => "stale",
            Err(error) if error.kind() == ErrorKind::Contention => "contention",
            Err(error) => panic!("unexpected competing write result: {error}"),
        };
        publish(&directory.join(format!("{label}.result")), result);
    });
}
