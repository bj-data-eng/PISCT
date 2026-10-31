use super::*;
use std::{fs, io, path::PathBuf};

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
        let mut command = tokio::process::Command::new("python");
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
    let mut child = launch_windows(
        &mut command,
        &fixture.ready,
        std::future::pending::<io::Result<()>>(),
    )
    .await
    .expect("valid readiness must succeed");
    let arguments: Vec<String> =
        serde_json::from_slice(&fs::read(fixture.started.with_extension("args")).unwrap()).unwrap();
    assert_eq!(arguments, ["--registry", r"C:\registry with spaces 🦀.db"]);
    assert!(child.try_wait().unwrap().is_none());
    fs::write(&fixture.release, []).unwrap();
    tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .unwrap()
        .unwrap();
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
