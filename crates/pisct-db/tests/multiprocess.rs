use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use pisct_db::{Database, EntityAddress, EntityCreate};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(1);
const CHILD_PATH: &str = "PISCT_DB_TEST_CHILD_PATH";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "pisct-db-multiprocess-{}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("unique fixture directory");
        Self(directory)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove only this test's fixture directory");
    }
}

#[test]
fn independently_opened_process_commits_while_another_connection_is_retained() {
    let fixture = Fixture::new();
    let path = fixture.0.join("state.db");
    let runtime = tokio::runtime::Runtime::new().expect("test runtime");
    let retained = runtime
        .block_on(Database::open(&path))
        .expect("initialize retained database owner");

    let mut child = Command::new(std::env::current_exe().expect("current test executable"))
        .args([
            "--exact",
            "child_commits_entity",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD_PATH, &path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn exact test child");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if child.try_wait().expect("observe exact child").is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child
                .kill()
                .expect("terminate only the timed-out test child");
            let output = child.wait_with_output().expect("reap timed-out test child");
            panic!("child did not finish within 15 seconds: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().expect("reap completed child");
    assert!(
        output.status.success(),
        "an independent writer must open and commit while the first connection remains alive; stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let observed = runtime
        .block_on(retained.entity_by_address(&EntityAddress::new(b"child-written".as_slice())))
        .expect("read newly committed entity through retained connection");
    assert!(
        observed.is_some(),
        "retained readers observe the child's commit"
    );
    drop(retained);
}

#[test]
#[ignore = "invoked only by the owning multiprocess test"]
fn child_commits_entity() {
    let path = std::env::var_os(CHILD_PATH).expect("parent supplies exact fixture path");
    tokio::runtime::Runtime::new()
        .expect("child test runtime")
        .block_on(async {
            let database = Database::open(PathBuf::from(path))
                .await
                .expect("independent writer opens existing database");
            let mut batch = database
                .prepare()
                .await
                .expect("capture writer snapshot")
                .write_batch();
            batch
                .create_entity(EntityCreate::new(EntityAddress::new(
                    b"child-written".as_slice(),
                )))
                .expect("valid child write");
            database.apply(&batch).await.expect("commit child entity");
        });
}
