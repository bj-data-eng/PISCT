#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    os::{
        fd::OwnedFd,
        unix::{ffi::OsStringExt, process::CommandExt},
    },
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process};

const DEADLINE: Duration = Duration::from_secs(12);
const FIXTURE_WATCHDOG: Duration = Duration::from_secs(30);
const CLEANUP_DEADLINE: Duration = Duration::from_secs(5);
const FIXTURE_MODE: &str = "PISCT_PROCESS_TEST_MODE";
const CONTROL: &str = "PISCT_PROCESS_TEST_CONTROL";

#[test]
fn explicit_argv_environment_directory_streams_and_status_are_preserved() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("stdout");
    let errors = directory.path().join("stderr");
    let literal = "a b; $(touch should-not-exist)";
    let mut command = wrapper();
    command
        .args(["run", "--", "/bin/sh", "-c"])
        .arg("printf '%s\\n%s\\n' \"$1\" \"$PISCT_WRAPPER_TEST_VALUE\"; pwd; if read value; then exit 88; fi; printf 'stderr-proof' >&2; exit 17")
        .args(["fixture", literal])
        .env("PISCT_WRAPPER_TEST_VALUE", "inherited environment")
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(File::create(&output).unwrap())
        .stderr(File::create(&errors).unwrap());
    let mut process = OwnedChild::spawn(&mut command);
    assert_eq!(process.wait().code(), Some(17));
    assert_eq!(
        fs::read_to_string(output).unwrap(),
        format!(
            "{literal}\ninherited environment\n{}\n",
            directory.path().canonicalize().unwrap().display()
        )
    );
    assert_eq!(fs::read(errors).unwrap(), b"stderr-proof");
    assert!(!directory.path().join("should-not-exist").exists());
}

#[test]
fn non_utf8_command_arguments_are_not_lossily_converted() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("stdout");
    let bytes = vec![b'a', 0xff, b'z'];
    let mut command = wrapper();
    command
        .args([
            "run",
            "--",
            "/bin/sh",
            "-c",
            "printf '%s' \"$1\"",
            "fixture",
        ])
        .arg(OsString::from_vec(bytes.clone()))
        .stdout(File::create(&output).unwrap());
    assert!(OwnedChild::spawn(&mut command).wait().success());
    assert_eq!(fs::read(output).unwrap(), bytes);
}

#[test]
fn a_command_signal_is_returned_as_128_plus_signal() {
    let mut command = wrapper();
    command.args(["run", "--", "/bin/sh", "-c", "kill -TERM $$"]);
    assert_eq!(OwnedChild::spawn(&mut command).wait().code(), Some(143));
}

#[test]
fn inherited_ignored_child_signal_does_not_lose_the_command_status() {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "trap '' CHLD; exec \"$@\"", "fixture"])
        .arg(env!("CARGO_BIN_EXE_pisct-process"))
        .args([
            "run",
            "--grace-seconds",
            "0",
            "--",
            "/bin/sh",
            "-c",
            "exit 17",
        ]);
    assert_eq!(OwnedChild::spawn(&mut command).wait().code(), Some(17));
}

#[test]
fn invalid_limits_and_unknown_options_never_spawn_the_command() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("spawned");
    let cases = [
        vec!["--timeout-seconds", "0"],
        vec!["--timeout-seconds", "86401"],
        vec!["--timeout-seconds", "no"],
        vec!["--grace-seconds", "31"],
        vec!["--grace-seconds", "-1"],
        vec!["--unknown"],
    ];
    for arguments in cases {
        let mut command = wrapper();
        command.arg("run").args(&arguments).args([
            "--",
            "/bin/sh",
            "-c",
            "printf spawned > \"$1\"",
            "fixture",
        ]);
        command
            .arg(&marker)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        assert_eq!(
            OwnedChild::spawn(&mut command).wait().code(),
            Some(2),
            "invalid arguments {arguments:?}"
        );
        assert!(
            !marker.exists(),
            "invalid configuration invoked the command"
        );
    }
}

#[test]
fn help_and_version_succeed_without_a_command() {
    for option in ["--help", "--version"] {
        let mut command = wrapper();
        command.arg(option).stdout(Stdio::null());
        assert!(OwnedChild::spawn(&mut command).wait().success());
    }
}

#[test]
fn executable_lookup_failure_does_not_interpret_a_shell_expression() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = wrapper();
    command
        .args(["run", "--", "printf surprise > created-by-shell"])
        .current_dir(directory.path())
        .stderr(Stdio::null());
    assert_eq!(OwnedChild::spawn(&mut command).wait().code(), Some(125));
    assert!(!directory.path().join("created-by-shell").exists());
}

#[test]
fn normal_exit_cleans_grandchildren_even_when_standard_streams_are_closed() {
    let listener = ControlListener::new();
    let mut process = wrapped_fixture(&listener, "parent", 8, 0);
    let mut parent = listener.accept("parent");
    let mut grandchild = listener.accept("resident");
    parent.send("EXIT");
    assert!(process.wait().success());
    grandchild.expect_closed();
}

#[test]
fn timeout_escalates_for_a_term_ignoring_redirected_grandchild() {
    let listener = ControlListener::new();
    let mut process = wrapped_fixture(&listener, "ignoring-parent", 2, 1);
    let _parent = listener.accept("parent");
    let mut grandchild = listener.accept("resident");
    grandchild.ping();
    assert_eq!(process.wait().code(), Some(124));
    grandchild.expect_closed();
}

#[test]
fn interrupt_termination_and_hangup_cancel_owned_descendants() {
    for (signal, code) in [(Signal::INT, 130), (Signal::TERM, 143), (Signal::HUP, 129)] {
        let listener = ControlListener::new();
        let mut process = wrapped_fixture(&listener, "parent", 8, 0);
        let _parent = listener.accept("parent");
        let mut grandchild = listener.accept("resident");
        process.signal(signal);
        assert_eq!(process.wait().code(), Some(code), "{signal:?}");
        grandchild.expect_closed();
    }
}

#[test]
fn cancellation_allows_a_cooperative_term_handler_before_forced_cleanup() {
    let listener = ControlListener::new();
    let mut process = wrapped_fixture(&listener, "term-aware", 8, 1);
    let mut command = listener.accept("term-aware");
    process.signal(Signal::TERM);
    assert_eq!(process.wait().code(), Some(143));
    command.expect_line("TERM\n");
    command.expect_closed();
}

#[test]
fn original_caller_disappearance_cleans_its_wrapped_command() {
    let listener = ControlListener::new();
    let mut caller = OwnedChild::spawn(&mut fixture_command(&listener, "caller"));
    let mut caller_control = listener.accept("caller");
    let mut wrapper_output = listener.accept("wrapper-output");
    let mut command_control = listener.accept("resident");
    caller_control.send("EXIT");
    assert!(caller.wait().success());
    command_control.expect_closed();
    // The caller relinquishes this descriptor to the wrapper at spawn. EOF now
    // requires the orphan wrapper, not merely its command, to close its streams.
    wrapper_output.drain_until_closed();
}

#[test]
fn cancelling_one_wrapper_leaves_an_unrelated_owned_process_alive() {
    let unrelated_listener = ControlListener::new();
    let mut unrelated_command = fixture_command(&unrelated_listener, "resident");
    unrelated_command.process_group(0);
    let mut unrelated = OwnedChild::spawn(&mut unrelated_command);
    let mut unrelated_peer = unrelated_listener.accept("resident");

    let listener = ControlListener::new();
    let mut process = wrapped_fixture(&listener, "parent", 8, 0);
    let _parent = listener.accept("parent");
    let mut grandchild = listener.accept("resident");
    process.signal(Signal::TERM);
    assert_eq!(process.wait().code(), Some(143));
    grandchild.expect_closed();
    unrelated_peer.ping();
    unrelated_peer.send("STOP");
    assert!(unrelated.wait().success());
}

// This helper is executed as a separate real process. Each control read has a
// watchdog; failed test assertions also close peers, so a failed wrapper cannot
// strand fixture processes. No PID recorded by a fixture is ever used to kill it.
#[test]
#[ignore = "subprocess fixture, invoked explicitly by the CLI tests"]
fn process_fixture() {
    let Ok(mode) = env::var(FIXTURE_MODE) else {
        return;
    };
    let control = env::var(CONTROL).unwrap();
    let stream = TcpStream::connect(&control).unwrap();
    stream.set_read_timeout(Some(FIXTURE_WATCHDOG)).unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    match mode.as_str() {
        "resident" => {
            writeln!(writer, "resident").unwrap();
            fixture_loop(&mut reader, &mut writer);
        }
        "term-aware" => {
            term_aware_fixture(&mut reader, &mut writer);
        }
        "parent" | "ignoring-parent" => {
            writeln!(writer, "parent").unwrap();
            let mut command = raw_fixture_command("resident", &control);
            if mode == "ignoring-parent" {
                let arguments: Vec<_> = command.get_args().map(ToOwned::to_owned).collect();
                let executable = command.get_program().to_owned();
                command = Command::new("/bin/sh");
                command
                    .args(["-c", "trap '' TERM; exec \"$@\"", "fixture"])
                    .arg(executable)
                    .args(arguments)
                    .env(FIXTURE_MODE, "resident")
                    .env(CONTROL, &control);
            }
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut descendant = OwnedChild::spawn(&mut command);
            if fixture_loop(&mut reader, &mut writer) == FixtureEnd::Exit {
                // Intentionally orphan the child to exercise normal-exit cleanup.
                descendant.child.take();
            }
        }
        "caller" => {
            writeln!(writer, "caller").unwrap();
            let mut completion = TcpStream::connect(&control).unwrap();
            writeln!(completion, "wrapper-output").unwrap();
            let completion: OwnedFd = completion.into();
            let mut command = wrapper();
            command.args([
                "run",
                "--timeout-seconds",
                "8",
                "--grace-seconds",
                "0",
                "--",
            ]);
            append_fixture(&mut command, "resident", &control);
            command
                .stdout(Stdio::null())
                .stderr(Stdio::from(completion));
            let mut wrapper = OwnedChild::spawn(&mut command);
            if fixture_loop(&mut reader, &mut writer) == FixtureEnd::Exit {
                wrapper.child.take();
            }
        }
        other => panic!("unknown fixture mode {other}"),
    }
}

fn term_aware_fixture(reader: &mut BufReader<TcpStream>, writer: &mut TcpStream) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
        reader.get_ref().set_nonblocking(true).unwrap();
        writeln!(writer, "term-aware").unwrap();
        let watchdog = tokio::time::sleep(FIXTURE_WATCHDOG);
        tokio::pin!(watchdog);
        let mut interval = tokio::time::interval(Duration::from_millis(10));
        let mut control = String::new();
        loop {
            tokio::select! {
                _ = terminate.recv() => {
                    let _ = writeln!(writer, "TERM");
                    return;
                }
                _ = &mut watchdog => return,
                _ = interval.tick() => {
                    match reader.read_line(&mut control) {
                        Ok(0) => return,
                        Ok(_) if control.ends_with('\n') => return,
                        Ok(_) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(_) => return,
                    }
                }
            }
        }
    });
}

#[derive(PartialEq)]
enum FixtureEnd {
    Stop,
    Exit,
}

fn fixture_loop(reader: &mut BufReader<TcpStream>, writer: &mut TcpStream) -> FixtureEnd {
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return FixtureEnd::Stop,
            Ok(_) => match line.trim() {
                "PING" => {
                    if writeln!(writer, "PONG").is_err() {
                        return FixtureEnd::Stop;
                    }
                }
                "EXIT" => return FixtureEnd::Exit,
                _ => return FixtureEnd::Stop,
            },
        }
    }
}

fn wrapper() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pisct-process"))
}

fn append_fixture(command: &mut Command, mode: &str, control: &str) {
    command
        .arg(env::current_exe().unwrap())
        .args(["--exact", "process_fixture", "--ignored", "--nocapture"])
        .env(FIXTURE_MODE, mode)
        .env(CONTROL, control)
        .stdin(Stdio::null());
}

fn raw_fixture_command(mode: &str, control: &str) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", "process_fixture", "--ignored", "--nocapture"])
        .env(FIXTURE_MODE, mode)
        .env(CONTROL, control)
        .stdin(Stdio::null());
    command
}

fn fixture_command(listener: &ControlListener, mode: &str) -> Command {
    let mut command = raw_fixture_command(mode, &listener.address());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn wrapped_fixture(listener: &ControlListener, mode: &str, timeout: u32, grace: u32) -> OwnedChild {
    let mut command = wrapper();
    command.args([
        "run",
        "--timeout-seconds",
        &timeout.to_string(),
        "--grace-seconds",
        &grace.to_string(),
        "--",
    ]);
    append_fixture(&mut command, mode, &listener.address());
    command.stdout(Stdio::null());
    OwnedChild::spawn_with_diagnostics(&mut command)
}

struct OwnedChild {
    child: Option<Child>,
    diagnostics: Option<tempfile::NamedTempFile>,
}

impl OwnedChild {
    fn spawn(command: &mut Command) -> Self {
        Self {
            child: Some(command.spawn().expect("spawn real test child")),
            diagnostics: None,
        }
    }

    fn spawn_with_diagnostics(command: &mut Command) -> Self {
        let diagnostics = tempfile::NamedTempFile::new().unwrap();
        command.stderr(diagnostics.reopen().unwrap());
        let child = command.spawn().expect("spawn real test child");
        Self {
            child: Some(child),
            diagnostics: Some(diagnostics),
        }
    }

    fn diagnostics(&self) -> String {
        let Some(diagnostics) = &self.diagnostics else {
            return String::new();
        };
        let mut bytes = Vec::new();
        diagnostics
            .reopen()
            .unwrap()
            .take(65_536)
            .read_to_end(&mut bytes)
            .unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn signal(&mut self, signal: Signal) {
        let child = self.child.as_mut().unwrap();
        assert!(
            child.try_wait().unwrap().is_none(),
            "child exited before signal"
        );
        // An unreaped direct-child handle pins this PID; no stale PID is signalled.
        let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
        kill_process(pid, signal).unwrap();
    }

    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() {
                self.child.take();
                if !status.success() && self.diagnostics.is_some() {
                    eprintln!("wrapper {status}: {}", self.diagnostics());
                }
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "child did not exit within {DEADLINE:?}: {}",
                self.diagnostics()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct ControlListener(TcpListener);

impl ControlListener {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn address(&self) -> String {
        self.0.local_addr().unwrap().to_string()
    }

    fn accept(&self, expected: &str) -> Peer {
        let deadline = Instant::now() + DEADLINE;
        loop {
            match self.0.accept() {
                Ok((stream, _)) => {
                    // Darwin can inherit the listener's nonblocking mode; the
                    // protocol uses bounded blocking reads after admission.
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(DEADLINE)).unwrap();
                    stream.set_write_timeout(Some(DEADLINE)).unwrap();
                    let mut peer = Peer {
                        writer: stream.try_clone().unwrap(),
                        reader: BufReader::new(stream),
                    };
                    let mut greeting = String::new();
                    peer.reader.read_line(&mut greeting).unwrap();
                    assert_eq!(greeting.trim(), expected);
                    return peer;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "no {expected} fixture connected");
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("accept fixture: {error}"),
            }
        }
    }
}

struct Peer {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Peer {
    fn send(&mut self, command: &str) {
        writeln!(self.writer, "{command}").unwrap();
    }

    fn ping(&mut self) {
        self.send("PING");
        self.expect_line("PONG\n");
    }

    fn expect_line(&mut self, expected: &str) {
        let mut response = String::new();
        self.reader.read_line(&mut response).unwrap();
        assert_eq!(response, expected);
    }

    fn expect_closed(&mut self) {
        let trailing = self.drain_until_closed();
        assert!(
            trailing.is_empty(),
            "unexpected fixture response {trailing:?}"
        );
    }

    fn drain_until_closed(&mut self) -> Vec<u8> {
        self.reader
            .get_ref()
            .set_read_timeout(Some(CLEANUP_DEADLINE))
            .unwrap();
        let mut trailing = Vec::new();
        self.reader
            .by_ref()
            .take(65_537)
            .read_to_end(&mut trailing)
            .expect("owned fixture must exit before watchdog");
        assert!(
            trailing.len() <= 65_536,
            "wrapper diagnostics exceeded test bound"
        );
        trailing
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = writeln!(self.writer, "STOP");
        let _ = self.writer.shutdown(Shutdown::Write);
        let _ = self
            .reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(2)));
        let mut remaining = Vec::new();
        let _ = self
            .reader
            .by_ref()
            .take(65_536)
            .read_to_end(&mut remaining);
        let _ = self.writer.shutdown(Shutdown::Both);
    }
}
