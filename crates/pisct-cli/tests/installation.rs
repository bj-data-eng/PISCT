#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process};

// The CLI now links the application; the unoptimized fixture grew from ~0.6 MiB
// to 117 MiB. A serial real-install journey measured 18.59s (15.32s user CPU).
// Avoid N concurrent copies/hashes of that build artifact. The explicit
// concurrent-hook test still launches its own four cooperating installers.
static INSTALLATION_RESOURCES: Mutex<()> = Mutex::new(());
fn operation_deadline() -> Duration {
    // Add a bounded allowance for the measured debug workload, not a production
    // hook performance claim. Optimized release hooks retain their own 10s gate.
    let bytes = fs::metadata(env!("CARGO_BIN_EXE_pisct")).unwrap().len();
    Duration::from_secs(15 + bytes.div_ceil(8 * 1024 * 1024).min(105))
}
const POLL: Duration = Duration::from_millis(10);

struct Fixture {
    _resources: MutexGuard<'static, ()>,
    directory: tempfile::TempDir,
    home: PathBuf,
    bundle: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let resources = INSTALLATION_RESOURCES
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let directory = tempfile::tempdir().expect("isolated installation fixture");
        let home = directory
            .path()
            .canonicalize()
            .unwrap()
            .join("home with spaces");
        fs::create_dir(&home).unwrap();
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        let bundle = directory.path().join("bundle with spaces");
        fs::create_dir(&bundle).unwrap();
        for name in ["pisct", "pisct-dashboard"] {
            fs::copy(env!("CARGO_BIN_EXE_pisct"), bundle.join(name)).unwrap();
        }
        Self {
            _resources: resources,
            directory,
            home,
            bundle,
        }
    }

    fn bin(&self) -> PathBuf {
        self.home.join(".local/bin")
    }

    fn target(&self) -> PathBuf {
        self.bin().join("pisct")
    }

    fn state(&self) -> PathBuf {
        self.home.join(".local/state/pisct")
    }

    fn command(&self, executable: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(executable);
        command
            .env("HOME", &self.home)
            .env_remove("XDG_STATE_HOME")
            .env("PATH", self.bin())
            .current_dir(self.directory.path())
            .stdin(Stdio::null());
        command
    }

    fn cli(&self) -> Command {
        self.command(self.bundle.join("pisct"))
    }

    fn run(&self, args: &[&str]) -> Output {
        self.execute(self.cli().args(args))
    }

    fn execute(&self, command: &mut Command) -> Output {
        Running::spawn(command, operation_deadline()).wait()
    }

    fn assert_installed(&self) {
        let metadata = fs::symlink_metadata(self.target()).expect("installed executable");
        assert!(metadata.is_file());
        assert_eq!(metadata.nlink(), 1);
        assert_eq!(metadata.mode() & 0o777, 0o755);
        assert_eq!(
            fs::read(self.target()).unwrap(),
            fs::read(env!("CARGO_BIN_EXE_pisct")).unwrap()
        );
        let version = self.execute(self.command(self.target()).arg("--version"));
        assert_success(&version);
        assert_eq!(
            version.stdout,
            format!("pisct {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
        );
        let receipt = fs::read(self.state().join("ownership.json")).expect("ownership receipt");
        let _: serde_json::Value = serde_json::from_slice(&receipt).expect("JSON receipt");
    }

    fn assert_removed(&self) {
        assert!(!self.target().exists());
        assert!(!self.bin().join("pisct-dashboard").exists());
        assert!(!self.state().join("ownership.json").exists());
        assert!(self.state().join("install.lock").is_file());
    }

    fn write(&self, relative: &str, contents: &[u8]) -> PathBuf {
        let path = self.home.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }
}

// File-backed output cannot fill a pipe while the exact child is awaited.
struct Running {
    child: Option<Child>,
    stdout: tempfile::NamedTempFile,
    stderr: tempfile::NamedTempFile,
    started: Instant,
    limit: Duration,
}

impl Running {
    fn spawn(command: &mut Command, limit: Duration) -> Self {
        Self::spawn_with_stdout(command, limit, None)
    }

    fn spawn_with_stdout(
        command: &mut Command,
        limit: Duration,
        redirected_stdout: Option<Stdio>,
    ) -> Self {
        let stdout = tempfile::NamedTempFile::new().unwrap();
        let stderr = tempfile::NamedTempFile::new().unwrap();
        let child = command
            .stdout(redirected_stdout.unwrap_or_else(|| stdout.reopen().unwrap().into()))
            .stderr(stderr.reopen().unwrap())
            .spawn()
            .expect("spawn isolated CLI");
        Self {
            child: Some(child),
            stdout,
            stderr,
            started: Instant::now(),
            limit,
        }
    }

    fn assert_running(&mut self) {
        let status = self.child.as_mut().unwrap().try_wait().unwrap();
        assert!(
            status.is_none(),
            "owned command exited before release: status={status:?}, elapsed={:?}, stdout={:?}, stderr={:?}",
            self.started.elapsed(),
            fs::read(self.stdout.path()),
            fs::read(self.stderr.path())
        );
    }

    fn wait(mut self) -> Output {
        loop {
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() {
                self.child.take();
                return Output {
                    status,
                    stdout: fs::read(self.stdout.path()).unwrap(),
                    stderr: fs::read(self.stderr.path()).unwrap(),
                };
            }
            assert!(
                self.started.elapsed() < self.limit,
                "CLI remained running after {:?}; stdout={:?}, stderr={:?}",
                self.started.elapsed(),
                fs::read(self.stdout.path()),
                fs::read(self.stderr.path())
            );
            thread::sleep(POLL);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        // A wrapper gets the opportunity to reap its group after a failed test.
        if let Ok(raw_pid) = i32::try_from(child.id())
            && let Some(pid) = Pid::from_raw(raw_pid)
        {
            let _ = kill_process(pid, Signal::TERM);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(POLL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[derive(Debug, PartialEq, Eq)]
struct FileState {
    bytes: Vec<u8>,
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    symlink: Option<PathBuf>,
}

impl FileState {
    fn read(path: &Path) -> Self {
        let metadata = fs::symlink_metadata(path).unwrap();
        Self {
            bytes: fs::read(path).unwrap(),
            device: metadata.dev(),
            inode: metadata.ino(),
            mode: metadata.mode(),
            links: metadata.nlink(),
            symlink: metadata
                .file_type()
                .is_symlink()
                .then(|| fs::read_link(path).unwrap()),
        }
    }
}

fn assert_success(output: &Output) {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

fn assert_rejected(output: &Output) {
    assert!(!output.status.success(), "{output:?}");
    assert!(
        !output.stderr.is_empty(),
        "failure needs an actionable diagnostic: {output:?}"
    );
}

#[test]
fn bundled_dashboard_is_installed_and_removed_with_the_cli() {
    let fixture = Fixture::new();
    let bundle = fixture.directory.path().join("pair bundle with spaces");
    fs::create_dir(&bundle).unwrap();
    // A real native executable is sufficient for the installer's passive file
    // checks. Package validation separately establishes component identity.
    for name in ["pisct", "pisct-dashboard"] {
        fs::copy(env!("CARGO_BIN_EXE_pisct"), bundle.join(name)).unwrap();
    }
    assert_success(
        &fixture.execute(
            fixture
                .command(bundle.join("pisct"))
                .args(["self", "install"]),
        ),
    );
    fixture.assert_installed();
    let dashboard = fixture.bin().join("pisct-dashboard");
    assert_eq!(
        fs::read(&dashboard).expect("the companion must be installed, not ignored"),
        fs::read(bundle.join("pisct-dashboard")).unwrap(),
    );
    let metadata = fs::symlink_metadata(&dashboard).unwrap();
    assert!(metadata.is_file());
    assert_eq!(metadata.nlink(), 1);
    assert_eq!(metadata.mode() & 0o777, 0o755);
    let before = FileState::read(&dashboard);
    assert_success(
        &fixture.execute(
            fixture
                .command(bundle.join("pisct"))
                .args(["self", "install"]),
        ),
    );
    assert_eq!(FileState::read(&dashboard), before);
    assert_success(
        &fixture.execute(
            fixture
                .command(fixture.target())
                .args(["self", "uninstall"]),
        ),
    );
    fixture.assert_removed();
    assert!(!dashboard.exists());
}

#[test]
fn installation_and_identical_repeat_preserve_unrelated_files_and_installed_inode() {
    let fixture = Fixture::new();
    let other_paths = [
        ".profile",
        ".zprofile",
        ".zshrc",
        ".codex/config.toml",
        ".config/codex/config.toml",
        ".local/bin/other-tool",
        ".local/state/other-tool/record",
        ".local/state/pisct/unrelated",
    ];
    let preserved: Vec<_> = other_paths
        .iter()
        .map(|path| {
            let path = fixture.write(path, b"unrelated bytes\n");
            let before = FileState::read(&path);
            (path, before)
        })
        .collect();

    assert_success(&fixture.run(&["self", "install"]));
    fixture.assert_installed();
    let installed = FileState::read(&fixture.target());
    assert_success(&fixture.run(&["self", "install"]));
    assert_eq!(FileState::read(&fixture.target()), installed);
    assert_success(
        &fixture.execute(
            fixture
                .command(fixture.target())
                .args(["self", "uninstall"]),
        ),
    );
    fixture.assert_removed();
    assert_success(&fixture.run(&["self", "uninstall"]));
    fixture.assert_removed();
    for (path, before) in preserved {
        assert_eq!(
            FileState::read(&path),
            before,
            "unrelated file changed: {path:?}"
        );
    }
}

#[test]
fn lost_installation_acknowledgement_allows_an_unchanged_retry_without_replacement() {
    use std::os::{fd::OwnedFd, unix::net::UnixStream};

    let fixture = Fixture::new();
    let (writer, reader) = UnixStream::pair().expect("create acknowledgement channel");
    // Shutdown also closes any peer descriptor inherited during another test's
    // concurrent spawn, making the output failure independent of descriptor timing.
    reader
        .shutdown(std::net::Shutdown::Both)
        .expect("close acknowledgement reader");
    drop(reader);
    let writer: OwnedFd = writer.into();
    let output = Running::spawn_with_stdout(
        fixture.cli().args(["self", "install"]),
        operation_deadline(),
        Some(Stdio::from(writer)),
    )
    .wait();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_rejected(&output);
    fixture.assert_installed();

    let installed = FileState::read(&fixture.target());
    assert_success(&fixture.run(&["self", "install"]));
    assert_eq!(FileState::read(&fixture.target()), installed);
}

#[test]
fn missing_relative_or_nonexistent_home_is_rejected_before_creating_state() {
    for home in [
        None,
        Some(PathBuf::from("relative-home")),
        Some(PathBuf::from("")),
    ] {
        let fixture = Fixture::new();
        let mut command = fixture.cli();
        command.args(["self", "install"]).env_remove("HOME");
        if let Some(home) = home {
            command.env("HOME", home);
        }
        assert_rejected(&fixture.execute(&mut command));
        assert_eq!(fs::read_dir(&fixture.home).unwrap().count(), 0);
        assert!(!fixture.directory.path().join("relative-home").exists());
    }
    let fixture = Fixture::new();
    let absent = fixture.directory.path().join("absent-home");
    assert_rejected(&fixture.execute(fixture.cli().args(["self", "install"]).env("HOME", &absent)));
    assert!(!absent.exists());
}

#[test]
fn relative_state_is_rejected_and_absolute_state_override_is_respected() {
    let fixture = Fixture::new();
    assert_rejected(
        &fixture.execute(
            fixture
                .cli()
                .args(["self", "install"])
                .env("XDG_STATE_HOME", "relative-state"),
        ),
    );
    assert_eq!(fs::read_dir(&fixture.home).unwrap().count(), 0);
    assert!(!fixture.directory.path().join("relative-state").exists());

    let state = fixture
        .directory
        .path()
        .canonicalize()
        .unwrap()
        .join("state with spaces");
    assert_success(
        &fixture.execute(
            fixture
                .cli()
                .args(["self", "install"])
                .env("XDG_STATE_HOME", &state),
        ),
    );
    assert!(state.join("pisct/ownership.json").is_file());
    assert!(!fixture.state().exists());
    assert_success(
        &fixture.execute(
            fixture
                .cli()
                .args(["self", "uninstall"])
                .env("XDG_STATE_HOME", &state),
        ),
    );
    assert!(!fixture.target().exists());
    assert!(!state.join("pisct/ownership.json").exists());
}

#[test]
fn unknown_regular_and_identical_native_targets_are_never_adopted_or_removed() {
    for identical_native in [false, true] {
        let fixture = Fixture::new();
        let target = fixture.write(".local/bin/pisct", b"foreign executable");
        if identical_native {
            fs::copy(env!("CARGO_BIN_EXE_pisct"), &target).unwrap();
        }
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        let before = FileState::read(&target);
        for action in ["install", "uninstall"] {
            assert_rejected(&fixture.run(&["self", action]));
            assert_eq!(FileState::read(&target), before);
            assert!(!fixture.state().join("ownership.json").exists());
        }
    }
}

#[test]
fn symlink_and_hardlink_targets_preserve_the_foreign_file_and_link() {
    for symbolic in [false, true] {
        let fixture = Fixture::new();
        let foreign = fixture.write("foreign", b"foreign bytes");
        fs::create_dir_all(fixture.bin()).unwrap();
        if symbolic {
            symlink(&foreign, fixture.target()).unwrap();
        } else {
            fs::hard_link(&foreign, fixture.target()).unwrap();
        }
        let foreign_before = FileState::read(&foreign);
        let target_before = FileState::read(&fixture.target());
        for action in ["install", "uninstall"] {
            assert_rejected(&fixture.run(&["self", action]));
            assert_eq!(FileState::read(&foreign), foreign_before);
            assert_eq!(FileState::read(&fixture.target()), target_before);
        }
    }
}

#[test]
fn a_symlinked_installation_directory_does_not_redirect_writes() {
    let fixture = Fixture::new();
    let foreign = fixture.directory.path().join("foreign-directory");
    fs::create_dir(&foreign).unwrap();
    symlink(&foreign, fixture.home.join(".local")).unwrap();
    assert_rejected(&fixture.run(&["self", "install"]));
    assert_eq!(fs::read_dir(foreign).unwrap().count(), 0);
    assert_eq!(
        fs::read_link(fixture.home.join(".local")).unwrap(),
        fixture.directory.path().join("foreign-directory")
    );
}

#[test]
fn an_external_replacement_with_identical_bytes_is_preserved() {
    let fixture = Fixture::new();
    assert_success(&fixture.run(&["self", "install"]));
    let owned_inode = fs::metadata(fixture.target()).unwrap().ino();
    let replacement = fixture.home.join("replacement");
    fs::copy(fixture.target(), &replacement).unwrap();
    fs::rename(&replacement, fixture.target()).unwrap();
    assert_ne!(fs::metadata(fixture.target()).unwrap().ino(), owned_inode);
    let replaced = FileState::read(&fixture.target());
    let receipt = FileState::read(&fixture.state().join("ownership.json"));
    for action in ["install", "uninstall"] {
        assert_rejected(&fixture.run(&["self", action]));
        assert_eq!(FileState::read(&fixture.target()), replaced);
        assert_eq!(
            FileState::read(&fixture.state().join("ownership.json")),
            receipt
        );
    }
}

#[test]
fn missing_path_reports_direct_invocation_without_failing_a_completed_install() {
    let fixture = Fixture::new();
    let output = fixture.execute(
        fixture
            .cli()
            .args(["self", "install", "--hook"])
            .env_remove("PATH"),
    );
    assert_success(&output);
    fixture.assert_installed();
    let notice = String::from_utf8(output.stdout).unwrap();
    assert!(notice.contains("PATH"), "{notice}");
    assert!(
        notice.contains(fixture.target().to_str().unwrap()),
        "{notice}"
    );
    assert!(notice.contains("directly"), "{notice}");
}

#[test]
fn a_shadowing_executable_is_reported_but_never_probed() {
    let fixture = Fixture::new();
    let shadow_directory = fixture.directory.path().join("shadow bin");
    fs::create_dir(&shadow_directory).unwrap();
    let shadow = shadow_directory.join("pisct");
    fs::write(
        &shadow,
        b"#!/bin/sh\nprintf probed > \"$PISCT_PROBE_MARKER\"\nexit 77\n",
    )
    .unwrap();
    fs::set_permissions(&shadow, fs::Permissions::from_mode(0o755)).unwrap();
    let marker = fixture.directory.path().join("probe-marker");
    let before = FileState::read(&shadow);
    let path = std::env::join_paths([&shadow_directory, &fixture.bin()]).unwrap();
    let output = fixture.execute(
        fixture
            .cli()
            .args(["self", "install", "--hook"])
            .env("PATH", path)
            .env("PISCT_PROBE_MARKER", &marker),
    );
    assert_success(&output);
    fixture.assert_installed();
    let notice = String::from_utf8(output.stdout).unwrap();
    assert!(notice.contains("PATH"), "{notice}");
    assert!(notice.contains(shadow.to_str().unwrap()), "{notice}");
    assert!(
        notice.contains(fixture.target().to_str().unwrap()),
        "{notice}"
    );
    assert!(
        !marker.exists(),
        "PATH inspection executed the shadowing program"
    );
    assert_eq!(FileState::read(&shadow), before);
}

#[test]
fn malformed_self_arguments_create_no_files() {
    let fixture = Fixture::new();
    for args in [
        vec!["self"],
        vec!["self", "unknown"],
        vec!["self", "install", "extra"],
        vec!["self", "install", "--hook", "--hook"],
        vec!["self", "uninstall", "--hook"],
        vec!["self", "uninstall", "extra"],
        vec!["self", "install", "--path", "/unused"],
    ] {
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_eq!(fs::read_dir(&fixture.home).unwrap().count(), 0, "{args:?}");
    }
}

#[test]
fn a_non_utf8_self_option_is_rejected_before_creating_files() {
    let fixture = Fixture::new();
    let argument = OsString::from_vec(vec![b'-', b'-', 0xff]);
    let output = fixture.execute(fixture.cli().args(["self", "install"]).arg(argument));
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(fs::read_dir(&fixture.home).unwrap().count(), 0);
}

struct DeclaredHook {
    command: String,
    timeout: Duration,
    plugin: PathBuf,
}

impl DeclaredHook {
    fn new(fixture: &Fixture) -> Self {
        // The declared hook is a distributed product artifact. Its real shell
        // consumer exercises quoting and CLI dispatch after structured loading.
        let hooks: serde_json::Value =
            serde_json::from_str(include_str!("../../../hooks/hooks.json")).unwrap();
        let sessions = hooks["hooks"]["SessionStart"]
            .as_array()
            .expect("session hooks");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["matcher"], "^(startup|resume|clear)$");
        let commands = sessions[0]["hooks"].as_array().unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["type"], "command");
        let command = commands[0]["command"].as_str().unwrap().to_owned();
        let timeout = Duration::from_secs(commands[0]["timeout"].as_u64().unwrap());
        assert_eq!(timeout, Duration::from_secs(10));
        let plugin = fixture
            .directory
            .path()
            .canonicalize()
            .unwrap()
            .join("plugin root with spaces");
        fs::create_dir_all(plugin.join("bin")).unwrap();
        fs::copy(env!("CARGO_BIN_EXE_pisct"), plugin.join("bin/pisct")).unwrap();
        fs::copy(
            env!("CARGO_BIN_EXE_pisct"),
            plugin.join("bin/pisct-dashboard"),
        )
        .unwrap();
        Self {
            command,
            timeout,
            plugin,
        }
    }

    fn start(&self, fixture: &Fixture) -> Running {
        Running::spawn(
            fixture
                .command("/bin/sh")
                .args(["-c", &self.command])
                .env("PLUGIN_ROOT", &self.plugin),
            self.timeout.max(operation_deadline()),
        )
    }
}

#[test]
fn the_declared_hook_installs_from_a_spaced_plugin_path_and_repeats_quietly() {
    let fixture = Fixture::new();
    let hook = DeclaredHook::new(&fixture);
    assert_success(&hook.start(&fixture).wait());
    fixture.assert_installed();
    let installed = FileState::read(&fixture.target());
    let repeated = hook.start(&fixture).wait();
    assert_success(&repeated);
    assert!(repeated.stdout.is_empty(), "{repeated:?}");
    assert_eq!(FileState::read(&fixture.target()), installed);
    assert_success(
        &fixture.execute(
            fixture
                .command(fixture.target())
                .args(["self", "uninstall"]),
        ),
    );
    fixture.assert_removed();
}

#[test]
fn concurrent_declared_hooks_converge_on_one_usable_installation() {
    let fixture = Fixture::new();
    let hook = DeclaredHook::new(&fixture);
    let processes: Vec<_> = (0..4).map(|_| hook.start(&fixture)).collect();
    let mut contended = 0;
    for process in processes {
        let result = process.wait();
        if result.status.success() {
            assert_success(&result);
        } else {
            // Bounded lock contention is an explicit supported retry outcome,
            // not a promise that four unoptimized installs queue until success.
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            assert!(
                String::from_utf8_lossy(&result.stderr)
                    .contains("another installer holds install.lock"),
                "{result:?}"
            );
            contended += 1;
        }
    }
    for _ in 0..contended {
        assert_success(&hook.start(&fixture).wait());
    }
    fixture.assert_installed();
    let mut files: Vec<_> = fs::read_dir(fixture.bin())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    files.sort();
    assert_eq!(
        files,
        [OsString::from("pisct"), OsString::from("pisct-dashboard")]
    );
    let repeated = hook.start(&fixture).wait();
    assert_success(&repeated);
    assert!(repeated.stdout.is_empty(), "{repeated:?}");
    assert_success(&fixture.run(&["self", "uninstall"]));
    fixture.assert_removed();
}

#[test]
fn an_owned_running_command_survives_uninstall_and_reinstall_until_released() {
    let fixture = Fixture::new();
    assert_success(&fixture.run(&["self", "install"]));
    let ready = fixture.directory.path().join("ready");
    let release = fixture.directory.path().join("release");
    let completed = fixture.directory.path().join("completed");
    let mut command = fixture.command(fixture.target());
    let command_lifetime = operation_deadline() * 3;
    command.args(["run", "--timeout-seconds", &command_lifetime.as_secs().to_string(), "--grace-seconds", "0", "--", "/bin/sh", "-c",
        "printf ready > \"$1\"; while [ ! -f \"$2\" ]; do /bin/sleep 0.01; done; printf completed > \"$3\"", "fixture"])
        .arg(&ready).arg(&release).arg(&completed);
    let mut running = Running::spawn(&mut command, command_lifetime);
    let started = Instant::now();
    while !ready.exists() {
        running.assert_running();
        assert!(
            started.elapsed() < operation_deadline(),
            "no readiness file after {:?}",
            started.elapsed()
        );
        thread::sleep(POLL);
    }
    assert_success(&fixture.run(&["self", "uninstall"]));
    fixture.assert_removed();
    assert_success(&fixture.run(&["self", "install"]));
    fixture.assert_installed();
    running.assert_running();
    assert!(!completed.exists());
    fs::write(release, b"release").unwrap();
    assert_success(&running.wait());
    assert_eq!(fs::read(completed).unwrap(), b"completed");
}
