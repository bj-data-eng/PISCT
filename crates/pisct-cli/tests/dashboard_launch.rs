#![forbid(unsafe_code)]

#[cfg(unix)]
mod unix {
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};
    use std::{
        env,
        ffi::{OsStr, OsString},
        fs::{self, File, OpenOptions},
        io::{self, Write},
        path::{Path, PathBuf},
        process::{Command, ExitCode, Output},
        thread,
        time::{Duration, Instant},
    };

    const PROTOCOL_FRAME: &[u8] = b"PISCT-DASHBOARD-PROTOCOL 1\n";
    const READY_FRAME: &[u8] = b"PISCT-DASHBOARD-READY 1\n";
    const WAIT: Duration = Duration::from_secs(5);

    pub fn main() -> ExitCode {
        if env::args_os().len() > 1 {
            return fake_dashboard(env::args_os().skip(1).collect());
        }
        let tests: &[(&str, fn())] = &[
            (
                "compatible_protocol_ignores_display_version_and_detaches",
                compatible_protocol_ignores_display_version_and_detaches,
            ),
            (
                "supervised_launcher_releases_its_group_but_dashboard_survives",
                supervised_launcher_releases_its_group_but_dashboard_survives,
            ),
            (
                "protocol_probe_rejects_invalid_responses",
                protocol_probe_rejects_invalid_responses,
            ),
            (
                "pre_acknowledgement_failures_terminate_the_exact_child",
                pre_acknowledgement_failures_terminate_the_exact_child,
            ),
            (
                "help_describes_session_readiness_without_foreground",
                help_describes_session_readiness_without_foreground,
            ),
        ];
        let mut failed = false;
        for (name, test) in tests {
            match std::panic::catch_unwind(*test) {
                Ok(()) => println!("test {name} ... ok"),
                Err(_) => {
                    eprintln!("test {name} ... FAILED");
                    failed = true;
                }
            }
        }
        if failed {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }

    struct Fixture {
        root: tempfile::TempDir,
        launcher: PathBuf,
        companion: PathBuf,
        registry: PathBuf,
        record: PathBuf,
        pid: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("private test directory");
            let launcher = root.path().join("pisct");
            let companion = root.path().join("pisct-dashboard");
            fs::copy(env!("CARGO_BIN_EXE_pisct"), &launcher).expect("copy candidate launcher");
            fs::copy(env::current_exe().expect("test executable"), &companion)
                .expect("copy fake companion");
            Self {
                registry: root.path().join("registry with spaces.db"),
                record: root.path().join("observed-registry"),
                pid: root.path().join("dashboard.pid"),
                root,
                launcher,
                companion,
            }
        }

        fn command(&self, mode: &str) -> Command {
            let mut command = Command::new(&self.launcher);
            command
                .args([
                    OsStr::new("--registry"),
                    self.registry.as_os_str(),
                    OsStr::new("dashboard"),
                ])
                .env("PISCT_FAKE_MODE", mode)
                .env("PISCT_FAKE_RECORD", &self.record)
                .env("PISCT_FAKE_PID", &self.pid)
                .env_remove("PISCT_REGISTRY")
                .env_remove("XDG_DATA_HOME")
                .env_remove("LOCALAPPDATA");
            command
        }

        fn supervised_command(&self) -> Command {
            let mut command = Command::new(env!("CARGO_BIN_EXE_pisct"));
            command
                .args(["run", "--timeout-seconds", "5", "--"])
                .arg(&self.launcher)
                .arg("--registry")
                .arg(&self.registry)
                .arg("dashboard")
                .env("PISCT_FAKE_MODE", "success")
                .env("PISCT_FAKE_RECORD", &self.record)
                .env("PISCT_FAKE_PID", &self.pid)
                .env_remove("PISCT_REGISTRY")
                .env_remove("XDG_DATA_HOME")
                .env_remove("LOCALAPPDATA");
            command
        }

        fn pid(&self) -> Pid {
            let bytes = wait_for_file(&self.pid);
            let raw = std::str::from_utf8(&bytes)
                .expect("UTF-8 pid")
                .parse()
                .expect("numeric pid");
            Pid::from_raw(raw).expect("positive pid")
        }

        fn stop(&self) {
            let Ok(bytes) = fs::read(&self.pid) else {
                return;
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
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
                wait_for_dead(pid);
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.stop();
            let _ = &self.root;
            let _ = &self.companion;
        }
    }

    fn compatible_protocol_ignores_display_version_and_detaches() {
        let fixture = Fixture::new();
        let started = Instant::now();
        let output = fixture.command("success").output().expect("launch command");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "session-ready fake should return the prompt within five seconds"
        );
        assert_success(&output);
        assert_eq!(output.stdout, b"Dashboard launched.\n");
        assert_eq!(
            wait_for_file(&fixture.record),
            fixture.registry.as_os_str().as_encoded_bytes()
        );
        assert!(
            test_kill_process(fixture.pid()).is_ok(),
            "dashboard did not survive launcher exit"
        );
        fixture.stop();
    }

    fn supervised_launcher_releases_its_group_but_dashboard_survives() {
        let fixture = Fixture::new();
        let output = fixture
            .supervised_command()
            .output()
            .expect("supervised launch command");
        assert_success(&output);
        assert_eq!(
            wait_for_file(&fixture.record),
            fixture.registry.as_os_str().as_encoded_bytes()
        );
        assert!(
            test_kill_process(fixture.pid()).is_ok(),
            "detached dashboard did not survive wrapper cleanup"
        );
        fixture.stop();
    }

    fn protocol_probe_rejects_invalid_responses() {
        for mode in [
            "probe-mismatch",
            "probe-malformed",
            "probe-oversized",
            "probe-failure",
            "probe-timeout",
        ] {
            let fixture = Fixture::new();
            let output = fixture.command(mode).output().expect("protocol failure");
            assert!(!output.status.success(), "{mode} unexpectedly succeeded");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("dashboard launcher protocol"),
                "{mode}: {stderr}"
            );
            assert!(!fixture.pid.exists(), "{mode} launched the dashboard");
        }
    }

    fn pre_acknowledgement_failures_terminate_the_exact_child() {
        for mode in [
            "launch-failure",
            "ack-malformed",
            "ack-oversized",
            "ack-open",
            "ack-timeout",
        ] {
            let fixture = Fixture::new();
            let output = fixture.command(mode).output().expect("launch failure");
            assert!(!output.status.success(), "{mode} unexpectedly succeeded");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("before session readiness"),
                "{mode}: {stderr}"
            );
            let pid = fixture.pid();
            wait_for_dead(pid);
            assert!(
                test_kill_process(pid).is_err(),
                "{mode} child remains alive"
            );
        }
    }

    fn help_describes_session_readiness_without_foreground() {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(["dashboard", "--help"])
            .output()
            .expect("dashboard help");
        assert_success(&output);
        let stdout = String::from_utf8(output.stdout).expect("UTF-8 help");
        assert!(stdout.contains("independent session"), "{stdout}");
        assert!(
            stdout.contains("does not prove the window has rendered"),
            "{stdout}"
        );
        assert!(!stdout.contains("foreground"), "{stdout}");
    }

    fn assert_success(output: &Output) {
        assert!(
            output.status.success(),
            "status {:?}; stdout={}; stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn wait_for_file(path: &Path) -> Vec<u8> {
        let started = Instant::now();
        loop {
            match fs::read(path) {
                Ok(bytes) => return bytes,
                Err(error)
                    if error.kind() == io::ErrorKind::NotFound && started.elapsed() < WAIT =>
                {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!(
                    "cannot read {} after {:?}: {error}",
                    path.display(),
                    started.elapsed()
                ),
            }
        }
    }

    fn wait_for_dead(pid: Pid) {
        let started = Instant::now();
        while test_kill_process(pid).is_ok() {
            assert!(
                started.elapsed() < WAIT,
                "pid {pid} remains alive after {WAIT:?}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn fake_dashboard(arguments: Vec<OsString>) -> ExitCode {
        let mode = env::var("PISCT_FAKE_MODE").unwrap_or_else(|_| "success".to_owned());
        if arguments == [OsString::from("--launcher-protocol")] {
            return fake_probe(&mode);
        }
        if arguments == [OsString::from("--version")] {
            println!("pisct-dashboard 99.9.9");
            return ExitCode::SUCCESS;
        }
        let [private, revision, registry_flag, registry] = arguments.as_slice() else {
            return ExitCode::from(2);
        };
        if private != "--private-launch" || revision != "1" || registry_flag != "--registry" {
            return ExitCode::from(2);
        }
        let record = PathBuf::from(env::var_os("PISCT_FAKE_RECORD").expect("record path"));
        let pid_file = PathBuf::from(env::var_os("PISCT_FAKE_PID").expect("pid path"));
        fs::write(record, registry.as_encoded_bytes()).expect("record registry");
        fs::write(pid_file, std::process::id().to_string()).expect("record pid");
        if mode == "launch-failure" {
            return ExitCode::from(9);
        }
        rustix::process::setsid().expect("create independent fake session");
        let mut acknowledgement = File::from(
            rustix::io::dup(rustix::stdio::stdout()).expect("duplicate acknowledgement descriptor"),
        );
        let null = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")
            .expect("open /dev/null");
        rustix::stdio::dup2_stdin(&null).expect("detach stdin");
        rustix::stdio::dup2_stdout(&null).expect("detach stdout");
        rustix::stdio::dup2_stderr(&null).expect("detach stderr");
        match mode.as_str() {
            "success" => {
                acknowledgement.write_all(READY_FRAME).expect("ready frame");
                acknowledgement.flush().expect("flush ready frame");
                drop(acknowledgement);
            }
            "ack-malformed" => {
                acknowledgement
                    .write_all(b"not-ready\n")
                    .expect("malformed frame");
                acknowledgement.flush().expect("flush malformed frame");
            }
            "ack-oversized" => {
                acknowledgement
                    .write_all(&vec![b'x'; 300])
                    .expect("oversized frame");
                acknowledgement.flush().expect("flush oversized frame");
            }
            "ack-open" => {
                acknowledgement.write_all(READY_FRAME).expect("ready frame");
                acknowledgement.flush().expect("flush ready frame");
            }
            "ack-timeout" => {}
            _ => return ExitCode::from(2),
        }
        loop {
            thread::park_timeout(Duration::from_secs(60));
        }
    }

    fn fake_probe(mode: &str) -> ExitCode {
        match mode {
            "probe-mismatch" => print_bytes(b"PISCT-DASHBOARD-PROTOCOL 2\n"),
            "probe-malformed" => print_bytes(b"not-a-protocol\n"),
            "probe-oversized" => print_bytes(&vec![b'x'; 300]),
            "probe-failure" => return ExitCode::from(7),
            "probe-timeout" => thread::park_timeout(Duration::from_secs(10)),
            _ => print_bytes(PROTOCOL_FRAME),
        }
        ExitCode::SUCCESS
    }

    fn print_bytes(bytes: &[u8]) {
        let mut stdout = io::stdout().lock();
        stdout.write_all(bytes).expect("probe response");
        stdout.flush().expect("flush probe response");
    }
}

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    unix::main()
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("dashboard detached launch is supported only on Unix");
    std::process::ExitCode::FAILURE
}
