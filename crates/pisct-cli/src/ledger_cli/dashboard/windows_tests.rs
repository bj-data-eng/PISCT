use super::*;
use std::{fs, io, path::PathBuf};
use tokio::io::AsyncReadExt;

// A finite direct child publishes a file acknowledgement, then waits for an
// explicit release. It does not launch eframe or create grandchildren.
const FIXTURE: &str = r#"
import json
import os
import pathlib
import sys
import time

mode, ready, started, release = sys.argv[1:5]
pathlib.Path(started + '.args').write_text(json.dumps(sys.argv[5:]), encoding='utf-8')
pathlib.Path(started).write_text(str(os.getpid()), encoding='utf-8')
if mode == 'exit':
    sys.exit(9)
if mode in ('valid', 'malformed', 'oversize'):
    data = {'valid': b'PISCT-DASHBOARD-READY 1\n', 'malformed': b'bad\n', 'oversize': b'x' * 65}[mode]
    temporary = ready + '.pending'
    pathlib.Path(temporary).write_bytes(data)
    os.replace(temporary, ready)
deadline = time.monotonic() + 15
while not pathlib.Path(release).exists() and time.monotonic() < deadline:
    time.sleep(0.01)
"#;

fn python_executable() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").expect("Python fixture PATH"))
        .map(|directory| directory.join("python.exe"))
        .find(|candidate| candidate.is_file())
        .expect("installed Python executable")
}

struct Fixture {
    _directory: tempfile::TempDir,
    script: PathBuf,
    ready: PathBuf,
    started: PathBuf,
    release: PathBuf,
}

#[test]
fn readiness_is_published_as_an_exact_closed_file_without_overwriting() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ready");
    publish_windows_ready(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), READY_FRAME);
    assert!(publish_windows_ready(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), READY_FRAME);
    directory
        .close()
        .expect("readiness leaves no open file handles");
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let script = directory.path().join("launch fixture 🦀.py");
        fs::write(&script, FIXTURE).unwrap();
        Self {
            script,
            ready: directory.path().join("ready"),
            started: directory.path().join("started"),
            release: directory.path().join("release"),
            _directory: directory,
        }
    }

    fn command(&self, mode: &str) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(python_executable());
        command
            .arg(&self.script)
            .arg(mode)
            .arg(&self.ready)
            .arg(&self.started)
            .arg(&self.release)
            .args(["--registry", r"C:\registry with spaces 🦀.db"])
            .kill_on_drop(true);
        command
    }

    async fn started(&self) -> u32 {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Ok(text) = fs::read_to_string(&self.started)
                    && let Ok(pid) = text.parse()
                {
                    return pid;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("child did not publish its process identity")
    }

    async fn assert_stopped(&self) {
        let pid = self.started().await;
        let mut system = sysinfo::System::new();
        system.refresh_processes(
            sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]),
            true,
        );
        assert!(
            system.process(sysinfo::Pid::from_u32(pid)).is_none(),
            "child {pid} survived startup cleanup"
        );
    }
}

#[tokio::test]
async fn ready_file_releases_the_launcher_and_keeps_the_direct_child_alive() {
    let fixture = Fixture::new();
    let mut command = fixture.command("valid");
    let child = launch_windows(
        &mut command,
        &fixture.ready,
        std::future::pending::<io::Result<()>>(),
    )
    .await
    .expect("valid readiness must succeed");
    let arguments: Vec<String> =
        serde_json::from_slice(&fs::read(fixture.started.with_extension("args")).unwrap()).unwrap();
    assert_eq!(arguments, ["--registry", r"C:\registry with spaces 🦀.db"]);
    assert!(child.exit_code().unwrap().is_none());
    fs::write(&fixture.release, []).unwrap();
    assert_eq!(
        child.wait(Some(Duration::from_secs(5))).unwrap(),
        WaitOutcome::Signaled
    );
}

#[tokio::test]
async fn invalid_missing_and_exit_acknowledgements_stop_the_direct_child() {
    for mode in ["malformed", "oversize", "timeout", "exit"] {
        let fixture = Fixture::new();
        let mut command = fixture.command(mode);
        assert!(
            launch_windows(
                &mut command,
                &fixture.ready,
                std::future::pending::<io::Result<()>>()
            )
            .await
            .is_err(),
            "{mode}"
        );
        fixture.assert_stopped().await;
    }
}

#[tokio::test]
async fn cancellation_and_monitor_failure_stop_the_started_child() {
    for fail_monitor in [false, true] {
        let fixture = Fixture::new();
        let mut command = fixture.command("timeout");
        let cancelled = async {
            fixture.started().await;
            if fail_monitor {
                Err(io::Error::other("fixture monitor failure"))
            } else {
                Ok(())
            }
        };
        assert!(
            launch_windows(&mut command, &fixture.ready, cancelled)
                .await
                .is_err()
        );
        fixture.assert_stopped().await;
    }
}

#[test]
#[ignore = "child-process fixture invoked only by the pipe-inheritance test"]
fn captured_parent_fixture() {
    let root = PathBuf::from(std::env::var_os("PISCT_DASHBOARD_TEST_ROOT").expect("fixture root"));
    let ready = root.join("ready");
    let mut command = tokio::process::Command::new(python_executable());
    command
        .arg(root.join("launch fixture 🦀.py"))
        .arg("valid")
        .arg(&ready)
        .arg(root.join("started"))
        .arg(root.join("release"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let child = runtime
        .block_on(launch_windows(
            &mut command,
            &ready,
            std::future::pending::<io::Result<()>>(),
        ))
        .unwrap();
    drop(child);
}

#[tokio::test]
async fn detached_child_does_not_hold_its_exited_launchers_capture_pipe_open() {
    let fixture = Fixture::new();
    let mut parent = tokio::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "ledger_cli::dashboard::windows::tests::captured_parent_fixture",
            "--nocapture",
        ])
        .env("PISCT_DASHBOARD_TEST_ROOT", fixture._directory.path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdout = parent.stdout.take().unwrap();
    let mut captured = Vec::new();
    let exited = tokio::time::timeout(Duration::from_secs(5), parent.wait()).await;
    let child = Process::open(
        fixture.started().await,
        win_custody::ProcessAccess::Synchronize,
    )
    .expect("exact finite child handle");
    let eof_before_child_exit =
        tokio::time::timeout(Duration::from_secs(1), stdout.read_to_end(&mut captured)).await;
    // Always release the known finite child before asserting either outcome.
    fs::write(&fixture.release, []).unwrap();
    let eof_after_release =
        tokio::time::timeout(Duration::from_secs(5), stdout.read_to_end(&mut captured)).await;
    let stopped = child.wait(Some(Duration::from_secs(5)));
    assert!(
        exited.unwrap().unwrap().success(),
        "launcher fixture failed"
    );
    assert!(
        eof_after_release.is_ok(),
        "capture pipe did not close after fixture cleanup"
    );
    assert_eq!(
        stopped.unwrap(),
        WaitOutcome::Signaled,
        "finite child cleanup"
    );
    assert!(
        eof_before_child_exit.is_ok(),
        "detached child inherited the exited launcher's stdout pipe"
    );
}
