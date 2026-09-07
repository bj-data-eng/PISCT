//! Startup admission is an OS-owned, nonblocking gate, not a command lock.
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_db::{Database, ErrorKind};

static NEXT: AtomicU64 = AtomicU64::new(1);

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
    let lock = options.open(path).unwrap();
    lock.try_lock()
        .expect("the independent fixture owns admission");
    lock
}

#[tokio::test]
async fn held_opening_lock_rejects_creation_before_database_mutation() {
    let fixture = Fixture::new();
    let lock = hold_new_lock(&fixture.lock());
    let error = Database::open(fixture.database())
        .await
        .expect_err("startup cannot proceed while another descriptor owns admission");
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
    drop(lock);
}
