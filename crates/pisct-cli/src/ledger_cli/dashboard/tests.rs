use super::*;
use rustix::{
    io::Errno,
    process::{Pid, Signal, WaitOptions, kill_process, test_kill_process, waitpid},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;
use tokio::process::Command;

const WAIT: Duration = Duration::from_secs(5);

// This fixture is a separate process with the same pipe and lifecycle semantics
// that the launcher observes: success creates its own session then closes the
// acknowledgement pipe, while every mode remains the direct child.
const FIXTURE: &str = r#"
import json
import os
import sys
import time

mode, pid_path, direct_pid_path, arguments_path = sys.argv[1:5]
arguments = sys.argv[5:]

def publish(path, contents):
    temporary = f'{path}.{os.getpid()}.tmp'
    with open(temporary, 'w', encoding='utf-8') as file:
        file.write(contents)
    os.replace(temporary, path)

publish(direct_pid_path, str(os.getpid()))

if mode == 'valid':
    os.setsid()

publish(pid_path, str(os.getpid()))
publish(arguments_path, json.dumps(arguments))

if mode == 'malformed':
    sys.stdout.buffer.write(b'not-ready\n')
    sys.stdout.flush()
    os.close(1)
    time.sleep(60)
elif mode == 'oversize':
    sys.stdout.buffer.write(b'x' * 65)
    sys.stdout.flush()
    os.close(1)
    time.sleep(60)
elif mode == 'open':
    sys.stdout.buffer.write(b'PISCT-DASHBOARD-READY 1\n')
    sys.stdout.flush()
    time.sleep(60)
elif mode == 'timeout':
    time.sleep(60)
elif mode == 'exit':
    sys.exit(9)
elif mode == 'valid':
    sys.stdout.buffer.write(b'PISCT-DASHBOARD-READY 1\n')
    sys.stdout.flush()
    os.close(1)
    time.sleep(60)
else:
    raise RuntimeError('unknown fixture mode')
"#;

struct Fixture {
    _directory: TempDir,
    script: PathBuf,
    mode: &'static str,
    pid: PathBuf,
    direct_pid: PathBuf,
    arguments: PathBuf,
}

impl Fixture {
    fn new(mode: &'static str) -> Self {
        let directory = tempfile::tempdir().expect("private fixture directory");
        let script = directory.path().join("dashboard_fixture.py");
        let pid = directory.path().join("child.pid");
        let direct_pid = directory.path().join("direct-child.pid");
        let arguments = directory.path().join("arguments.json");
        fs::write(&script, FIXTURE).expect("write fixture script");
        Self {
            _directory: directory,
            script,
            mode,
            pid,
            direct_pid,
            arguments,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("python3");
        command
            .arg(&self.script)
            .arg(self.mode)
            .arg(&self.pid)
            .arg(&self.direct_pid)
            .arg(&self.arguments)
            .args([
                "--private-dashboard",
                "--registry",
                "/registry with spaces.db",
            ]);
        command
    }

    async fn pid(&self) -> Pid {
        let bytes = wait_for_file(&self.pid).await;
        let raw = std::str::from_utf8(&bytes)
            .expect("UTF-8 process identifier")
            .parse()
            .expect("numeric process identifier");
        Pid::from_raw(raw).expect("positive process identifier")
    }

    async fn arguments(&self) -> Vec<String> {
        serde_json::from_slice(&wait_for_file(&self.arguments).await)
            .expect("fixture arguments JSON")
    }

    async fn direct_pid(&self) -> Pid {
        let bytes = wait_for_file(&self.direct_pid).await;
        let raw = std::str::from_utf8(&bytes)
            .expect("UTF-8 direct process identifier")
            .parse()
            .expect("numeric direct process identifier");
        Pid::from_raw(raw).expect("positive direct process identifier")
    }

    async fn assert_launcher_reaped_direct_child(&self) {
        let direct = self.direct_pid().await;
        match waitpid(Some(direct), WaitOptions::NOHANG) {
            Err(Errno::CHILD) => {}
            Ok(Some((observed, _))) => {
                panic!("launcher left exited child {observed} for the test to reap")
            }
            Ok(None) => panic!("launcher left direct child {direct} running"),
            Err(error) => panic!("cannot inspect direct child {direct}: {error}"),
        }
    }

    async fn assert_dead(&self) {
        let pid = self.pid().await;
        assert!(
            test_kill_process(pid).is_err(),
            "fixture child {pid} survived launcher cleanup"
        );
    }

    async fn stop_and_reap_success_child(&self) {
        let pid = self.pid().await;
        if test_kill_process(pid).is_ok() {
            kill_process(pid, Signal::KILL).expect("stop successful fixture child");
        }
        match waitpid(Some(pid), WaitOptions::empty()) {
            Ok(Some((observed, _))) => assert_eq!(observed, pid),
            Err(Errno::CHILD) => {}
            Ok(None) => panic!("successful fixture child {pid} did not exit"),
            Err(error) => panic!("cannot reap successful fixture child {pid}: {error}"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let Ok(text) = fs::read_to_string(&self.pid) else {
            return;
        };
        let Ok(raw) = text.parse() else {
            return;
        };
        let Some(pid) = Pid::from_raw(raw) else {
            return;
        };
        if test_kill_process(pid).is_ok() {
            let _ = kill_process(pid, Signal::KILL);
            let _ = waitpid(Some(pid), WaitOptions::empty());
        }
    }
}

async fn wait_for_file(path: &Path) -> Vec<u8> {
    tokio::time::timeout(WAIT, async {
        loop {
            match fs::read(path) {
                Ok(bytes) => return bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(error) => panic!("cannot read {}: {error}", path.display()),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {}", path.display()))
}

#[tokio::test]
async fn exact_ready_frame_keeps_the_direct_detached_child_running_and_preserves_arguments() {
    let fixture = Fixture::new("valid");
    let mut command = fixture.command();

    launch(&mut command, std::future::pending::<io::Result<()>>())
        .await
        .expect("exact readiness frame is accepted");

    assert_eq!(
        fixture.arguments().await,
        vec![
            "--private-dashboard".to_owned(),
            "--registry".to_owned(),
            "/registry with spaces.db".to_owned(),
        ]
    );
    assert!(
        test_kill_process(fixture.pid().await).is_ok(),
        "the direct detached child must outlive launcher readiness"
    );
    fixture.stop_and_reap_success_child().await;
}

#[tokio::test]
async fn malformed_oversize_open_timeout_and_exit_frames_kill_and_reap_the_direct_child() {
    for mode in ["malformed", "oversize", "open", "timeout", "exit"] {
        let fixture = Fixture::new(mode);
        let mut command = fixture.command();
        let error = launch(&mut command, std::future::pending::<io::Result<()>>())
            .await
            .expect_err("invalid readiness must fail");

        assert!(
            error
                .message
                .contains("dashboard launch failed before session readiness"),
            "{mode}: {}",
            error.message
        );
        fixture.assert_dead().await;
        fixture.assert_launcher_reaped_direct_child().await;
    }
}

#[tokio::test]
async fn cancellation_success_kills_and_reaps_the_started_child() {
    let fixture = Fixture::new("timeout");
    let mut command = fixture.command();
    let cancellation = async {
        fixture.pid().await;
        Ok(())
    };

    let error = launch(&mut command, cancellation)
        .await
        .expect_err("received cancellation must fail launch");

    assert_eq!(
        error.message,
        "dashboard launch interrupted before session readiness"
    );
    fixture.assert_dead().await;
    fixture.assert_launcher_reaped_direct_child().await;
}

#[tokio::test]
async fn cancellation_monitor_failure_kills_and_reaps_the_started_child() {
    let fixture = Fixture::new("timeout");
    let mut command = fixture.command();
    let cancellation = async {
        fixture.pid().await;
        Err(io::Error::other("fixture cancellation monitor failed"))
    };

    let error = launch(&mut command, cancellation)
        .await
        .expect_err("cancellation monitor failure must fail launch");

    assert!(
        error
            .message
            .contains("cannot monitor dashboard launch cancellation")
    );
    fixture.assert_dead().await;
    fixture.assert_launcher_reaped_direct_child().await;
}
