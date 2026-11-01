#![cfg(windows)]
#![forbid(unsafe_code)]

use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use send_ctrlc::{Interruptible, InterruptibleCommand};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const DEADLINE: Duration = Duration::from_secs(15);
const MODE: &str = "PISCT_WINDOWS_PROCESS_FIXTURE";
const CONTROL: &str = "PISCT_WINDOWS_PROCESS_CONTROL";

#[test]
fn windows_command_returns_its_native_exit_status() {
    for code in [0_u32, 17, 259, 0xc000_0005] {
        let mut command = wrapper();
        command.args(["run", "--"]);
        append_fixture(&mut command, "exit", "");
        command.env("PISCT_WINDOWS_EXIT", code.to_string());
        let status = OwnedChild::spawn(&mut command).wait();
        assert_eq!(status.code().map(|value| value as u32), Some(code));
    }
}

#[test]
fn windows_arguments_environment_directory_and_streams_are_preserved() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("stdout");
    let errors = directory.path().join("stderr");
    let mut command = wrapper();
    command.args(["run", "--"]);
    append_fixture(&mut command, "arguments", "");
    command.args(["--", "two words", "", "quote\"slash\\", "a&b|c"]);
    command
        .env("PISCT_WINDOWS_VALUE", "inherited environment")
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(fs::File::create(&output).unwrap())
        .stderr(fs::File::create(&errors).unwrap());
    assert!(OwnedChild::spawn(&mut command).wait().success());
    let stdout = fs::read_to_string(output).unwrap();
    assert!(stdout.contains("arguments-ok"), "{stdout}");
    assert!(fs::read_to_string(errors).unwrap().contains("stderr-proof"));
}

#[test]
fn windows_normal_exit_cleans_redirected_grandchildren() {
    let listener = Listener::new();
    let mut process = wrapped_fixture(&listener, "parent", 10);
    let mut parent = listener.accept("parent");
    let mut descendant = listener.accept("resident");
    parent.send("EXIT");
    assert!(process.wait().success());
    descendant.expect_closed();
}

#[test]
fn windows_timeout_cleans_redirected_descendants() {
    let listener = Listener::new();
    let mut process = wrapped_fixture(&listener, "parent", 2);
    let _parent = listener.accept("parent");
    let mut descendant = listener.accept("resident");
    assert_eq!(process.wait().code(), Some(124));
    descendant.expect_closed();
}

#[test]
fn windows_console_break_cancels_and_cleans_redirected_descendants() {
    let listener = Listener::new();
    let mut command = wrapper();
    command.args([
        "run",
        "--timeout-seconds",
        "10",
        "--grace-seconds",
        "0",
        "--",
    ]);
    append_fixture(&mut command, "parent", &listener.address());
    command.stdout(Stdio::null());
    let mut process = InterruptibleOwner(command.spawn_interruptible().unwrap());
    let _parent = listener.accept("parent");
    let mut descendant = listener.accept("resident");
    // Target this unreaped child's private console process group, never the
    // harness or unrelated console processes. Ctrl+Break is the targetable event.
    process.0.terminate().expect("send console Ctrl+Break");
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(status) = process.0.try_wait().unwrap() {
            assert_eq!(status.code(), Some(130));
            break;
        }
        assert!(
            Instant::now() < deadline,
            "interrupted wrapper did not exit"
        );
        thread::sleep(Duration::from_millis(10));
    }
    descendant.expect_closed();
}

#[test]
fn windows_killed_wrapper_closes_its_job_and_leaves_unrelated_process_alive() {
    let unrelated_listener = Listener::new();
    let mut unrelated = OwnedChild::spawn(&mut fixture(&unrelated_listener, "resident"));
    let mut unrelated_peer = unrelated_listener.accept("resident");
    let listener = Listener::new();
    let mut wrapper = wrapped_fixture(&listener, "parent", 10);
    let _parent = listener.accept("parent");
    let mut descendant = listener.accept("resident");
    wrapper.child.as_mut().unwrap().kill().unwrap();
    wrapper.wait();
    descendant.expect_closed();
    unrelated_peer.send("PING");
    unrelated_peer.expect_line("PONG\n");
    unrelated_peer.send("STOP");
    assert!(unrelated.wait().success());
}

#[test]
fn windows_killed_wrapper_cleans_a_burst_of_nested_command_admissions() {
    let listener = Listener::new();
    let mut process = wrapped_fixture(&listener, "burst-parent", 10);
    let _parent = listener.accept("parent");
    let mut descendants: Vec<_> = (0..8).map(|_| listener.accept("resident")).collect();
    process.child.as_mut().unwrap().kill().unwrap();
    process.wait();
    for descendant in &mut descendants {
        descendant.expect_closed();
    }
}

#[test]
fn windows_caller_disappearance_cleans_the_wrapped_command() {
    let listener = Listener::new();
    let mut caller = OwnedChild::spawn(&mut fixture(&listener, "caller"));
    let mut caller_peer = listener.accept("caller");
    let wrapper_pid = Pid::from_u32(caller_peer.read_line().trim().parse().unwrap());
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[wrapper_pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    // The caller still owns its unreaped child here, pinning this identity while
    // sysinfo acquires the process handle used for subsequent observations.
    assert!(system.process(wrapper_pid).is_some());
    let mut descendant = listener.accept("resident");
    caller_peer.send("EXIT");
    assert!(caller.wait().success());
    descendant.expect_closed();
    let deadline = Instant::now() + DEADLINE;
    loop {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[wrapper_pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        let Some(wrapper) = system.process(wrapper_pid) else {
            break;
        };
        if Instant::now() >= deadline {
            // Only this observed, originally pinned owned process is eligible
            // for emergency cleanup; no name or global process sweep is used.
            assert!(wrapper.kill(), "stop owned lingering wrapper");
            wrapper.wait();
            panic!("wrapper remained alive after caller-loss cleanup");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn windows_nested_wrappers_clean_their_command() {
    let mut command = wrapper();
    command
        .args(["run", "--"])
        .arg(env!("CARGO_BIN_EXE_pisct"))
        .args(["run", "--"]);
    append_fixture(&mut command, "exit", "");
    command.env("PISCT_WINDOWS_EXIT", "17");
    assert_eq!(OwnedChild::spawn(&mut command).wait().code(), Some(17));
}

#[test]
fn windows_invalid_configuration_never_starts_the_command() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("started");
    let mut command = wrapper();
    command.args(["run", "--timeout-seconds", "0", "--"]);
    append_fixture(&mut command, "marker", "");
    command
        .env("PISCT_WINDOWS_MARKER", &marker)
        .stderr(Stdio::null());
    assert_eq!(OwnedChild::spawn(&mut command).wait().code(), Some(2));
    assert!(!marker.exists());
}

#[test]
#[ignore = "real subprocess fixture, invoked by the Windows supervision tests"]
fn windows_process_fixture() {
    let Ok(mode) = env::var(MODE) else { return };
    if mode == "exit" {
        // Preserve the full DWORD bit pattern through Rust's process edge.
        std::process::exit(
            env::var("PISCT_WINDOWS_EXIT")
                .unwrap()
                .parse::<u32>()
                .unwrap() as i32,
        );
    }
    if mode == "marker" {
        fs::write(env::var_os("PISCT_WINDOWS_MARKER").unwrap(), "started").unwrap();
        return;
    }
    if mode == "arguments" {
        let args: Vec<_> = env::args().skip_while(|arg| arg != "--").skip(1).collect();
        assert_eq!(args, ["two words", "", "quote\"slash\\", "a&b|c"]);
        assert_eq!(
            env::var("PISCT_WINDOWS_VALUE").unwrap(),
            "inherited environment"
        );
        assert!(env::current_dir().unwrap().join("stdout").exists());
        assert_eq!(std::io::stdin().read(&mut [0_u8]).unwrap(), 0);
        println!("arguments-ok");
        eprintln!("stderr-proof");
        return;
    }
    let address = env::var(CONTROL).unwrap();
    let stream = TcpStream::connect(&address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    writeln!(
        writer,
        "{}",
        if mode == "parent" || mode == "burst-parent" {
            "parent"
        } else {
            &mode
        }
    )
    .unwrap();
    let mut owned = Vec::new();
    if mode == "parent" {
        owned.push(OwnedChild::spawn(&mut fixture_address(
            &address, "resident",
        )));
    } else if mode == "caller" || mode == "burst-parent" {
        let count = if mode == "burst-parent" { 8 } else { 1 };
        for _ in 0..count {
            let mut command = wrapper();
            command.args([
                "run",
                "--timeout-seconds",
                "10",
                "--grace-seconds",
                "0",
                "--",
            ]);
            append_fixture(&mut command, "resident", &address);
            let child = OwnedChild::spawn(&mut command);
            if mode == "caller" {
                writeln!(writer, "{}", child.child.as_ref().unwrap().id()).unwrap();
            }
            owned.push(child);
        }
    }
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => match line.trim() {
                "PING" => {
                    if writeln!(writer, "PONG").is_err() {
                        return;
                    }
                }
                "EXIT" => {
                    for child in &mut owned {
                        child.child.take();
                    }
                    return;
                }
                _ => return,
            },
        }
    }
}

fn wrapper() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pisct"))
}

fn append_fixture(command: &mut Command, mode: &str, address: &str) {
    command
        .arg(env::current_exe().unwrap())
        .args([
            "--exact",
            "windows_process_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env(MODE, mode)
        .env(CONTROL, address);
}

fn fixture(listener: &Listener, mode: &str) -> Command {
    fixture_address(&listener.address(), mode)
}

fn fixture_address(address: &str, mode: &str) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "windows_process_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env(MODE, mode)
        .env(CONTROL, address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn wrapped_fixture(listener: &Listener, mode: &str, timeout: u32) -> OwnedChild {
    let mut command = wrapper();
    command.args([
        "run",
        "--timeout-seconds",
        &timeout.to_string(),
        "--grace-seconds",
        "0",
        "--",
    ]);
    append_fixture(&mut command, mode, &listener.address());
    command.stdout(Stdio::null());
    OwnedChild::spawn(&mut command)
}

struct OwnedChild {
    child: Option<Child>,
}

struct InterruptibleOwner(send_ctrlc::InterruptibleChild);
impl Drop for InterruptibleOwner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl OwnedChild {
    fn spawn(command: &mut Command) -> Self {
        Self {
            child: Some(command.spawn().unwrap()),
        }
    }
    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() {
                self.child.take();
                return status;
            }
            assert!(Instant::now() < deadline, "owned process did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Listener(TcpListener);
impl Listener {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }
    fn address(&self) -> String {
        self.0.local_addr().unwrap().to_string()
    }
    fn accept(&self, greeting: &str) -> Peer {
        let deadline = Instant::now() + DEADLINE;
        loop {
            match self.0.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(DEADLINE)).unwrap();
                    let mut peer = Peer {
                        writer: stream.try_clone().unwrap(),
                        reader: BufReader::new(stream),
                    };
                    peer.expect_line(&format!("{greeting}\n"));
                    return peer;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "no {greeting} connection");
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
    fn send(&mut self, line: &str) {
        writeln!(self.writer, "{line}").unwrap();
    }
    fn expect_line(&mut self, expected: &str) {
        assert_eq!(self.read_line(), expected);
    }
    fn read_line(&mut self) -> String {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        line
    }
    fn expect_closed(&mut self) {
        self.reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let closed = self.reader.by_ref().take(1024).read_to_end(&mut bytes);
        // Windows reports TerminateJobObject/kill-on-close socket teardown as
        // WSAECONNRESET. Both FIN and reset prove the fixture endpoint closed;
        // timeout and every other I/O failure remain test failures.
        match closed {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
            Err(error) => {
                panic!("descendant must close its socket before fixture watchdog: {error}")
            }
        }
        assert!(bytes.is_empty());
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = writeln!(self.writer, "STOP");
        let _ = self.writer.shutdown(Shutdown::Both);
    }
}
