//! Concurrent explicit registration invocations preserve the exact registry guard.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command as ProcessCommand, Stdio},
    time::{Duration, Instant},
};

use pisct_db::ReadDatabase;
use pisct_host::{Application, ErrorKind, Registry};
use pisct_ledger::WorkspaceName;

const CHILD_DIRECTORY: &str = "PISCT_HOST_CONCURRENCY_DIRECTORY";
const CHILD_MODE: &str = "PISCT_HOST_CONCURRENCY_MODE";
const WAIT_LIMIT: Duration = Duration::from_secs(30);

fn name() -> WorkspaceName {
    WorkspaceName::new("alpha").unwrap()
}

fn application(directory: &Path) -> Application {
    Application::new(Registry::new(directory.join("registry.db")).unwrap())
}

struct OwnedChild(Option<Child>);

impl OwnedChild {
    fn spawn(directory: &Path, mode: &str) -> Self {
        Self(Some(
            ProcessCommand::new(std::env::current_exe().unwrap())
                .args(["--exact", "application_child", "--ignored", "--nocapture"])
                .env(CHILD_DIRECTORY, directory)
                .env(CHILD_MODE, mode)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ))
    }

    fn finish(mut self) {
        let deadline = Instant::now() + WAIT_LIMIT;
        while self.0.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "owned application child timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = self.0.take().unwrap().wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "application helper failed: {output:?}"
        );
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            child.wait().expect("reap only this fixture's process");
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
    while !path.is_file() {
        assert!(
            Instant::now() < deadline,
            "test barrier timed out: {path:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn concurrent_registration_keeps_one_guarded_directory_and_recovers_the_loser() {
    let directory = tempfile::tempdir().unwrap();
    let first = OwnedChild::spawn(directory.path(), "create-alpha");
    let second = OwnedChild::spawn(directory.path(), "create-beta");
    await_file(&directory.path().join("create-alpha.ready"));
    await_file(&directory.path().join("create-beta.ready"));
    publish(
        &directory.path().join("registration.go"),
        b"begin explicit invocations",
    );
    first.finish();
    second.finish();
    let application = application(directory.path());
    let current = application.list_workspaces().await.unwrap();
    assert_eq!(
        current.workspaces().len(),
        1,
        "same expected revision cannot publish two changes"
    );
    assert_eq!(current.revision().unwrap().get(), 1);
    let missing = if current.workspaces()[0].name().as_str() == "alpha" {
        "beta"
    } else {
        "alpha"
    };
    let missing = WorkspaceName::new(missing).unwrap();
    let path = application.registry().default_workspace_path(&missing);
    let before = match ReadDatabase::open(&path).await {
        Ok(database) => Some(database.snapshot().await.unwrap().revision()),
        Err(_) => None,
    };
    let recovered = application
        .create_workspace(missing.clone(), None, current.revision())
        .await
        .unwrap();
    assert_eq!(recovered.workspaces().len(), 2);
    assert_eq!(recovered.revision().unwrap().get(), 2);
    if let Some(before) = before {
        let after = ReadDatabase::open(&path)
            .await
            .unwrap()
            .snapshot()
            .await
            .unwrap();
        assert_eq!(
            after.revision(),
            before,
            "fully initialized loser is not reset on retry"
        );
    }
    for workspace in recovered.workspaces() {
        application
            .read_workspace(workspace.name())
            .await
            .unwrap()
            .shutdown()
            .await
            .unwrap();
    }
    let preserved = recovered
        .workspace(&name())
        .unwrap()
        .database()
        .to_path_buf();
    let mismatch = application
        .register_workspace(
            WorkspaceName::new("gamma").unwrap(),
            preserved,
            recovered.revision(),
        )
        .await
        .unwrap_err();
    assert_eq!(mismatch.kind(), ErrorKind::InvalidInput);
    assert_eq!(application.list_workspaces().await.unwrap(), recovered);
}

#[test]
#[ignore = "invoked only by the exact owning concurrency test"]
fn application_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let mode = std::env::var(CHILD_MODE).unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let application = application(&directory);
        let workspace = WorkspaceName::new(mode.strip_prefix("create-").unwrap()).unwrap();
        publish(&directory.join(format!("{mode}.ready")), b"ready");
        await_file(&directory.join("registration.go"));
        match application.create_workspace(workspace, None, None).await {
            Ok(_) => {}
            Err(error) => assert!(
                matches!(error.kind(), ErrorKind::Stale | ErrorKind::Contention),
                "unexpected concurrent creation failure: {error}"
            ),
        }
    });
}
