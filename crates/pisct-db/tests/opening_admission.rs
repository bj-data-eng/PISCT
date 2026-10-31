//! Startup admission is an OS-owned, nonblocking gate, not a command lock.
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use pisct_db::{
    Database, DocumentBody, ErrorKind, FactKey, FactTuple, InputFact, ReadDatabase, RelationName,
};

static NEXT: AtomicU64 = AtomicU64::new(1);
const CHILD_DIRECTORY: &str = "PISCT_OPENING_CHILD_DIRECTORY";
const CHILD_MODE: &str = "PISCT_OPENING_CHILD_MODE";
const WAIT_LIMIT: Duration = Duration::from_secs(30);
const REOPEN_ROUNDS: usize = 16;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "pisct-db-opening-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }

    fn database(&self) -> PathBuf {
        self.0.join("state.db")
    }

    fn lock(&self) -> PathBuf {
        self.0.join("state.db.open.lock")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove only the owned fixture directory");
    }
}

fn hold_new_lock(path: &Path) -> File {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.access_mode(0xc004_0000);
    }
    let lock = options.open(path).unwrap();
    #[cfg(windows)]
    {
        use windows_permissions::{
            LocalBox, SecurityDescriptor,
            constants::{SeObjectType, SecurityInformation},
            utilities::current_process_sid,
            wrappers,
        };
        let descriptor: LocalBox<SecurityDescriptor> = format!(
            "D:P(A;;FA;;;{})(A;;FA;;;SY)(A;;FA;;;BA)",
            current_process_sid().unwrap()
        )
        .parse()
        .unwrap();
        let mut handle = lock.try_clone().unwrap();
        wrappers::SetSecurityInfo(
            &mut handle,
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
            None,
            None,
            descriptor.dacl(),
            None,
        )
        .unwrap();
    }
    lock.try_lock()
        .expect("the independent fixture owns admission");
    lock
}

fn hold_existing_lock(path: &Path) -> File {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    lock.try_lock()
        .expect("completed startup released admission");
    lock
}

fn release_lock(lock: File) {
    // Concurrent helpers can briefly inherit this descriptor before exec.
    lock.unlock()
        .expect("release the fixture admission explicitly");
    drop(lock);
}

fn fact() -> InputFact {
    InputFact::new(
        FactKey::new(
            RelationName::new("test.opening").unwrap(),
            FactTuple::new(b"retained-handles".as_slice()),
        ),
        None,
    )
}

async fn rejected_startups(path: &Path, expected: ErrorKind) {
    assert_eq!(Database::open(path).await.unwrap_err().kind(), expected);
    assert_eq!(
        Database::open_existing(path).await.unwrap_err().kind(),
        expected
    );
    assert_eq!(ReadDatabase::open(path).await.unwrap_err().kind(), expected);
}

fn publish_barrier(path: &Path, contents: &[u8]) {
    let stage = path.with_extension("staging");
    fs::write(&stage, contents).unwrap();
    fs::rename(stage, path).unwrap();
}

fn await_barrier(path: &Path) {
    let started = Instant::now();
    // These files are explicit process handshakes. Elapsed time is only a
    // diagnostic bound; each poll observes the actual barrier afresh.
    while !path.is_file() {
        assert!(
            started.elapsed() < WAIT_LIMIT,
            "barrier {path:?} still absent after {:?}",
            started.elapsed()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct OwnedChild(Option<Child>);

impl OwnedChild {
    fn spawn(fixture: &Fixture, mode: &str) -> Self {
        Self(Some(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "opening_child", "--ignored", "--nocapture"])
                .env(CHILD_DIRECTORY, &fixture.0)
                .env(CHILD_MODE, mode)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ))
    }

    fn finish(mut self) {
        let started = Instant::now();
        while self.0.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(
                started.elapsed() < WAIT_LIMIT,
                "child did not exit after {:?}",
                started.elapsed()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = self.0.take().unwrap().wait_with_output().unwrap();
        assert!(output.status.success(), "opening helper failed: {output:?}");
    }

    fn terminate_and_reap(mut self) {
        let mut child = self.0.take().unwrap();
        child
            .kill()
            .expect("abruptly terminate only the fixture gate owner");
        let output = child.wait_with_output().unwrap();
        assert!(
            !output.status.success(),
            "abrupt termination is part of this scenario"
        );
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
                .expect("reap this exact helper on all assertion paths");
        }
    }
}

fn assert_pending<F: std::future::Future>(future: std::pin::Pin<&mut F>) {
    use std::task::{Context, Waker};
    assert!(
        future
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending(),
        "contended admission must yield while waiting for its owner"
    );
}

#[tokio::test]
async fn each_open_waits_for_admission_then_succeeds_after_release() {
    for mode in 0..3 {
        let fixture = Fixture::new();
        drop(Database::open(fixture.database()).await.unwrap());
        let lock = hold_existing_lock(&fixture.lock());
        let mut opening = Box::pin(async {
            match mode {
                0 => {
                    drop(Database::open(fixture.database()).await?);
                }
                1 => {
                    drop(Database::open_existing(fixture.database()).await?);
                }
                _ => {
                    drop(ReadDatabase::open(fixture.database()).await?);
                }
            }
            Ok::<_, pisct_db::Error>(())
        });
        assert_pending(opening.as_mut());
        release_lock(lock);
        tokio::time::timeout(WAIT_LIMIT, opening)
            .await
            .unwrap()
            .unwrap();
        release_lock(hold_existing_lock(&fixture.lock()));
    }
}

#[tokio::test]
async fn cancelling_admission_wait_preserves_owner_and_creates_no_database() {
    let fixture = Fixture::new();
    let lock = hold_new_lock(&fixture.lock());
    let mut opening = Box::pin(Database::open(fixture.database()));
    assert_pending(opening.as_mut());
    drop(opening);
    assert!(!fixture.database().exists());
    let contender = OpenOptions::new()
        .read(true)
        .write(true)
        .open(fixture.lock())
        .unwrap();
    assert!(matches!(
        contender.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    release_lock(lock);
    contender.try_lock().unwrap();
    release_lock(contender);
    drop(Database::open(fixture.database()).await.unwrap());
}

#[tokio::test(start_paused = true)]
async fn held_opening_lock_rejects_creation_before_database_mutation() {
    let fixture = Fixture::new();
    let lock = hold_new_lock(&fixture.lock());
    let started = tokio::time::Instant::now();
    let error = Database::open(fixture.database())
        .await
        .expect_err("startup cannot proceed while another descriptor owns admission");
    assert_eq!(started.elapsed(), Duration::from_secs(1));
    assert_eq!(error.kind(), ErrorKind::Contention);
    assert!(
        !fixture.database().exists(),
        "backend creation did not begin"
    );
    let entries = fs::read_dir(&fixture.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(
        entries,
        ["state.db.open.lock"],
        "no database or WAL sidecars created"
    );
    assert_eq!(lock.metadata().unwrap().len(), 0);
    release_lock(lock);
}

#[tokio::test]
async fn admission_excludes_startup_only_and_unchanged_requests_can_retry() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.database()).await.unwrap();
    let reader = ReadDatabase::open(fixture.database()).await.unwrap();
    let lock = hold_existing_lock(&fixture.lock());
    assert_eq!(lock.metadata().unwrap().len(), 0);
    rejected_startups(&fixture.database(), ErrorKind::Contention).await;

    // Admission is not retained by established DB handles and does not cover
    // ordinary snapshots or short write transactions.
    let preparation = database.prepare().await.unwrap();
    let document = preparation
        .prepare_document(DocumentBody::new(b"visible".as_slice()))
        .unwrap();
    let id = document.document_id();
    let mut batch = preparation.write_batch();
    batch.assert_fact(fact()).unwrap();
    batch.create_document(document).unwrap();
    database.apply(&batch).await.unwrap();
    let observed = reader.snapshot().await.unwrap();
    assert_eq!(observed.input_facts(), &[fact()]);
    assert_eq!(observed.document(id).unwrap().body().as_bytes(), b"visible");
    let other = Database::open(fixture.0.join("independent.db"))
        .await
        .unwrap();
    assert_eq!(other.snapshot().await.unwrap().revision().get(), 0);
    drop(other);
    release_lock(lock);

    let retried_writer = Database::open_existing(fixture.database()).await.unwrap();
    let retried_reader = ReadDatabase::open(fixture.database()).await.unwrap();
    assert_eq!(
        retried_writer.snapshot().await.unwrap().revision(),
        observed.revision()
    );
    assert_eq!(
        retried_reader.snapshot().await.unwrap().input_facts(),
        &[fact()]
    );
    let again = hold_existing_lock(&fixture.lock());
    assert_eq!(
        again.metadata().unwrap().len(),
        0,
        "the empty lock file remains stable"
    );
    release_lock(again);
}

#[tokio::test]
async fn schema_probe_failure_releases_the_same_persistent_opening_lock() {
    let fixture = Fixture::new();
    // An empty existing SQLite file has application_id=0. Existing-only opens
    // must reject its absent PISCT schema instead of initializing or repairing it.
    fs::write(fixture.database(), []).unwrap();
    let original = hold_new_lock(&fixture.lock());
    original.unlock().unwrap();

    let error = Database::open_existing(fixture.database())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ForeignDatabase);
    let admitted = hold_existing_lock(&fixture.lock());
    assert_eq!(admitted.metadata().unwrap().len(), 0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let before = original.metadata().unwrap();
        let after = admitted.metadata().unwrap();
        assert_eq!((after.dev(), after.ino()), (before.dev(), before.ino()));
    }
    release_lock(admitted);

    let error = ReadDatabase::open(fixture.database()).await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ForeignDatabase);
    let admitted = hold_existing_lock(&fixture.lock());
    assert_eq!(admitted.metadata().unwrap().len(), 0);
    release_lock(admitted);
    drop(original);
}

#[test]
fn kernel_releases_admission_after_abrupt_process_exit() {
    let fixture = Fixture::new();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    drop(
        runtime
            .block_on(Database::open(fixture.database()))
            .unwrap(),
    );
    let child = OwnedChild::spawn(&fixture, "hold");
    await_barrier(&fixture.0.join("owner.ready"));
    runtime.block_on(rejected_startups(
        &fixture.database(),
        ErrorKind::Contention,
    ));
    child.terminate_and_reap();

    // No lock-file deletion, stale PID cleanup, or persisted recovery marker.
    assert!(fixture.lock().is_file());
    let admitted = hold_existing_lock(&fixture.lock());
    release_lock(admitted);
    let database = runtime
        .block_on(Database::open_existing(fixture.database()))
        .unwrap();
    let snapshot = runtime.block_on(database.snapshot()).unwrap();
    assert_eq!(snapshot.revision().get(), 0);
    assert!(snapshot.input_facts().is_empty());
}

#[test]
fn last_close_and_competing_reopens_allow_explicit_retries_without_corruption() {
    let fixture = Fixture::new();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let database = Database::open(fixture.database()).await.unwrap();
        let mut batch = database.prepare().await.unwrap().write_batch();
        batch.assert_fact(fact()).unwrap();
        database.apply(&batch).await.unwrap();
    });
    let reader = OwnedChild::spawn(&fixture, "reader");
    let writer = OwnedChild::spawn(&fixture, "writer");
    await_barrier(&fixture.0.join("reader.ready"));
    await_barrier(&fixture.0.join("writer.ready"));
    let mut successes = 0;
    let mut contentions = 0;
    for round in 0..REOPEN_ROUNDS {
        publish_barrier(
            &fixture.0.join(format!("round-{round}.go")),
            b"open then close",
        );
        for mode in ["reader", "writer"] {
            let result = fixture.0.join(format!("{mode}-{round}.done"));
            await_barrier(&result);
            match fs::read(&result).unwrap().as_slice() {
                b"opened" => successes += 1,
                b"contention" => contentions += 1,
                other => panic!("unexpected child outcome: {other:?}"),
            }
        }
        // Both child handles are dropped before their done barriers. This is a
        // new, explicitly authorized invocation, not a hidden authority retry.
        let snapshot = runtime.block_on(async {
            ReadDatabase::open(fixture.database())
                .await
                .unwrap()
                .snapshot()
                .await
                .unwrap()
        });
        assert_eq!(snapshot.input_facts(), &[fact()]);
        assert_eq!(snapshot.revision().get(), 1);
    }
    reader.finish();
    writer.finish();
    assert_eq!(successes + contentions, 2 * REOPEN_ROUNDS);
    assert!(
        successes > 0,
        "the explicit process invocations include successful reads"
    );
    eprintln!("{successes} successful process opens; {contentions} explicit contention results");
}

#[tokio::test]
async fn nonempty_and_directory_lock_targets_are_rejected_without_replacement() {
    for directory_target in [false, true] {
        let fixture = Fixture::new();
        drop(Database::open(fixture.database()).await.unwrap());
        fs::remove_file(fixture.lock()).unwrap();
        if directory_target {
            fs::create_dir(fixture.lock()).unwrap();
            fs::write(fixture.lock().join("unrelated"), b"preserved").unwrap();
        } else {
            fs::write(fixture.lock(), b"not an opening gate").unwrap();
        }
        let before = fs::read(fixture.database()).unwrap();
        rejected_startups(&fixture.database(), ErrorKind::InvalidPath).await;
        assert_eq!(fs::read(fixture.database()).unwrap(), before);
        if directory_target {
            assert_eq!(
                fs::read(fixture.lock().join("unrelated")).unwrap(),
                b"preserved"
            );
        } else {
            assert_eq!(fs::read(fixture.lock()).unwrap(), b"not an opening gate");
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn redirected_linked_and_insecure_lock_targets_are_preserved_and_rejected() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    for attack in ["symlink", "hardlink", "permissions"] {
        let fixture = Fixture::new();
        drop(Database::open(fixture.database()).await.unwrap());
        let original_metadata = fs::metadata(fixture.lock()).unwrap();
        assert_eq!(original_metadata.mode() & 0o777, 0o600);
        assert_eq!(original_metadata.nlink(), 1);
        let unrelated = fixture.0.join("unrelated-file");
        let file = hold_new_lock(&unrelated);
        release_lock(file);
        match attack {
            "symlink" => {
                fs::remove_file(fixture.lock()).unwrap();
                symlink(&unrelated, fixture.lock()).unwrap();
            }
            "hardlink" => {
                fs::remove_file(fixture.lock()).unwrap();
                fs::hard_link(&unrelated, fixture.lock()).unwrap();
            }
            "permissions" => {
                fs::set_permissions(fixture.lock(), fs::Permissions::from_mode(0o666)).unwrap()
            }
            _ => unreachable!(),
        }
        let lock_before = fs::symlink_metadata(fixture.lock()).unwrap();
        let unrelated_before = fs::metadata(&unrelated).unwrap();
        let database_before = fs::read(fixture.database()).unwrap();
        rejected_startups(&fixture.database(), ErrorKind::InvalidPath).await;
        let lock_after = fs::symlink_metadata(fixture.lock()).unwrap();
        let unrelated_after = fs::metadata(&unrelated).unwrap();
        assert_eq!(
            (
                lock_after.dev(),
                lock_after.ino(),
                lock_after.mode(),
                lock_after.nlink()
            ),
            (
                lock_before.dev(),
                lock_before.ino(),
                lock_before.mode(),
                lock_before.nlink()
            )
        );
        assert_eq!(
            (
                unrelated_after.dev(),
                unrelated_after.ino(),
                unrelated_after.len()
            ),
            (
                unrelated_before.dev(),
                unrelated_before.ino(),
                unrelated_before.len()
            )
        );
        assert_eq!(fs::read(fixture.database()).unwrap(), database_before);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn parent_aliases_share_admission_and_main_file_hardlinks_cannot_bypass_it() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let fixture = Fixture::new();
    drop(Database::open(fixture.database()).await.unwrap());
    let alias_parent = fixture.0.join("parent-alias");
    symlink(&fixture.0, &alias_parent).unwrap();
    let lock = hold_existing_lock(&fixture.lock());
    rejected_startups(&alias_parent.join("state.db"), ErrorKind::Contention).await;
    release_lock(lock);
    let alias_read = ReadDatabase::open(alias_parent.join("state.db"))
        .await
        .unwrap();
    assert_eq!(alias_read.snapshot().await.unwrap().revision().get(), 0);
    drop(alias_read);

    let hardlink = fixture.0.join("second-name.db");
    fs::hard_link(fixture.database(), &hardlink).unwrap();
    let before = fs::metadata(fixture.database()).unwrap();
    let bytes = fs::read(fixture.database()).unwrap();
    rejected_startups(&hardlink, ErrorKind::InvalidPath).await;
    rejected_startups(&fixture.database(), ErrorKind::InvalidPath).await;
    let after = fs::metadata(&hardlink).unwrap();
    assert_eq!(
        (after.dev(), after.ino(), after.nlink()),
        (before.dev(), before.ino(), before.nlink())
    );
    assert_eq!(fs::read(fixture.database()).unwrap(), bytes);
    assert_eq!(fs::read(&hardlink).unwrap(), bytes);
    assert!(!fixture.0.join("second-name.db.open.lock").exists());
}

#[test]
#[ignore = "invoked only by the owning opening-admission test"]
fn opening_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let mode = std::env::var(CHILD_MODE).unwrap();
    if mode == "hold" {
        let lock = hold_existing_lock(&directory.join("state.db.open.lock"));
        publish_barrier(&directory.join("owner.ready"), b"OS admission is held");
        await_barrier(&directory.join("owner.release"));
        release_lock(lock);
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    publish_barrier(
        &directory.join(format!("{mode}.ready")),
        b"ready for explicit invocations",
    );
    for round in 0..REOPEN_ROUNDS {
        await_barrier(&directory.join(format!("round-{round}.go")));
        let result = runtime.block_on(async {
            match mode.as_str() {
                "reader" => {
                    ReadDatabase::open(directory.join("state.db"))
                        .await?
                        .snapshot()
                        .await
                }
                "writer" => {
                    Database::open_existing(directory.join("state.db"))
                        .await?
                        .snapshot()
                        .await
                }
                _ => panic!("unknown fixture mode"),
            }
        });
        let outcome = match result {
            Ok(snapshot) => {
                assert_eq!(snapshot.input_facts(), &[fact()]);
                assert_eq!(snapshot.revision().get(), 1);
                b"opened".as_slice()
            }
            Err(error) if error.kind() == ErrorKind::Contention => b"contention".as_slice(),
            Err(error) => panic!("unexpected last-close/reopen outcome: {error:?}"),
        };
        publish_barrier(&directory.join(format!("{mode}-{round}.done")), outcome);
    }
}
