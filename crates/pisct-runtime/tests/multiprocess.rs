use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fmt,
    future::Future,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use pisct_runtime::{
    AuthorityPath, Host, HostFactory, LeaderContext, Role, Runtime, RuntimeConfig, ServeExit,
    Session, ShutdownReason,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

const HELPER_GUARD: &str = "PISCT_RUNTIME_TEST_HELPER";
const CONTROL_ADDRESS: &str = "PISCT_RUNTIME_TEST_CONTROL";
const RUN_NONCE: &str = "PISCT_RUNTIME_TEST_NONCE";
const CHILD_ID: &str = "PISCT_RUNTIME_TEST_CHILD_ID";
const AUTHORITY_PATH: &str = "PISCT_RUNTIME_TEST_AUTHORITY";
const HOST_TOKEN: &str = "PISCT_RUNTIME_TEST_HOST_TOKEN";
const WATCHDOG: Duration = Duration::from_secs(30);

#[test]
fn multiprocess_election_matrix() {
    if env::var_os(HELPER_GUARD).is_some() {
        return;
    }

    for contenders in [1_usize, 2, 3, 17] {
        run_election_scenario(contenders);
    }
}

#[test]
fn abrupt_leader_loss_allows_fresh_replacement() {
    if env::var_os(HELPER_GUARD).is_some() {
        return;
    }

    let root = secure_tempdir();
    let authority = root.path().join("abrupt-runtime");
    let record = sidecar(&authority, ".runtime.json");
    let nonce = scenario_nonce("abrupt");
    let (events_tx, events_rx) = mpsc::channel();
    let mut children = spawn_contenders(3, &authority, &nonce, &events_tx);
    await_ready(&events_rx, &nonce, 3);
    send_all(&mut children, &format!("START {nonce}"));
    let established = await_established(&events_rx, &nonce, 3);
    let leader_id = established.leader_id;
    let old_record = std::fs::read(&record).expect("published record before abrupt loss");

    let killed = children
        .get_mut(&leader_id)
        .expect("identified leader child")
        .kill_and_wait();
    assert!(
        !killed.success(),
        "abruptly killed leader exited successfully"
    );
    assert_eq!(
        std::fs::read(&record).expect("stale record after abrupt loss"),
        old_record,
        "abrupt process loss must not rewrite discovery state"
    );

    let old_followers: BTreeSet<usize> = children
        .keys()
        .copied()
        .filter(|id| *id != leader_id)
        .collect();
    let mut terminated = BTreeSet::new();
    while terminated != old_followers {
        let event = receive_event(&events_rx);
        if old_followers.contains(&event.child_id) && event.kind == "TERMINAL" {
            terminated.insert(event.child_id);
        }
        assert_ne!(
            event.kind, "FACTORY",
            "an existing follower promoted after leader loss: {event:?}"
        );
    }
    for follower in &old_followers {
        let status = children.get_mut(follower).expect("old follower").wait();
        assert!(status.success(), "old follower {follower} helper failed");
    }

    let replacement_id = 100_usize;
    let replacement_token = host_token(replacement_id);
    let replacement = spawn_child(
        replacement_id,
        &authority,
        &nonce,
        &replacement_token,
        events_tx,
    );
    children.insert(replacement_id, replacement);
    await_ready(&events_rx, &nonce, 1);
    children
        .get_mut(&replacement_id)
        .expect("replacement child")
        .send(&format!("START {nonce}"));
    let replacement_established = await_established(&events_rx, &nonce, 1);
    assert_eq!(replacement_established.leader_id, replacement_id);
    assert_eq!(replacement_established.host_token, replacement_token);
    assert_ne!(
        std::fs::read(&record).expect("replacement record"),
        old_record,
        "replacement must publish a fresh generation"
    );

    children
        .get_mut(&replacement_id)
        .expect("replacement child")
        .send(&format!("FINISH {nonce}"));
    let done = await_kind_for(&events_rx, &nonce, "DONE", replacement_id);
    assert_eq!(done.fields.as_slice(), ["LEADER"]);
    assert!(
        children
            .get_mut(&replacement_id)
            .expect("replacement child")
            .wait()
            .success(),
        "replacement helper failed"
    );
    assert!(
        !record.exists(),
        "clean replacement shutdown left discovery state"
    );
}

#[test]
#[ignore = "spawned by the multiprocess tests"]
fn runtime_process_helper() {
    if env::var_os(HELPER_GUARD).is_none() {
        return;
    }
    if let Err(error) = helper_main() {
        panic!("runtime process helper failed: {error}");
    }
}

fn run_election_scenario(contenders: usize) {
    let root = secure_tempdir();
    let authority = root.path().join(format!("matrix-{contenders}"));
    let record = sidecar(&authority, ".runtime.json");
    let nonce = scenario_nonce(&format!("matrix-{contenders}"));
    let (events_tx, events_rx) = mpsc::channel();
    let mut children = spawn_contenders(contenders, &authority, &nonce, &events_tx);

    await_ready(&events_rx, &nonce, contenders);
    assert!(
        events_rx.try_recv().is_err(),
        "factory or session activity occurred before the start barrier"
    );
    send_all(&mut children, &format!("START {nonce}"));
    let established = await_established(&events_rx, &nonce, contenders);
    let leader_id = established.leader_id;
    let record_bytes = std::fs::read(&record).expect("published matrix record");

    let follower_ids: Vec<_> = children
        .keys()
        .copied()
        .filter(|id| *id != leader_id)
        .collect();
    for follower_id in follower_ids {
        children
            .get_mut(&follower_id)
            .expect("follower child")
            .send(&format!("FINISH {nonce}"));
        let done = await_kind_for(&events_rx, &nonce, "DONE", follower_id);
        assert_eq!(done.fields.as_slice(), ["FOLLOWER"]);
        assert!(
            children
                .get_mut(&follower_id)
                .expect("follower child")
                .wait()
                .success(),
            "follower {follower_id} helper failed"
        );
        assert_eq!(
            std::fs::read(&record).expect("leader record after follower exit"),
            record_bytes,
            "follower exit changed leader discovery state"
        );
        assert!(
            children
                .get_mut(&leader_id)
                .expect("leader child")
                .is_running(),
            "leader exited when a follower closed"
        );
    }

    children
        .get_mut(&leader_id)
        .expect("leader child")
        .send(&format!("FINISH {nonce}"));
    let done = await_kind_for(&events_rx, &nonce, "DONE", leader_id);
    assert_eq!(done.fields.as_slice(), ["LEADER"]);
    assert!(
        children
            .get_mut(&leader_id)
            .expect("leader child")
            .wait()
            .success(),
        "leader helper failed"
    );
    assert!(
        !record.exists(),
        "clean leader shutdown left discovery state"
    );
}

#[derive(Debug)]
struct Established {
    leader_id: usize,
    host_token: String,
}

fn await_established(receiver: &Receiver<Event>, nonce: &str, count: usize) -> Established {
    let mut factory: Option<(usize, String)> = None;
    let mut sessions = BTreeMap::new();
    while factory.is_none() || sessions.len() != count {
        let event = receive_event(receiver);
        assert_eq!(event.nonce, nonce, "event from a different scenario");
        match event.kind.as_str() {
            "FACTORY" => {
                assert!(factory.is_none(), "more than one factory opened: {event:?}");
                assert_eq!(event.fields.len(), 1, "malformed factory event");
                factory = Some((event.child_id, event.fields[0].clone()));
            }
            "SESSION" => {
                assert_eq!(event.fields.len(), 1, "malformed session event");
                assert!(
                    sessions
                        .insert(event.child_id, event.fields[0].clone())
                        .is_none(),
                    "duplicate session event for child {}",
                    event.child_id
                );
            }
            "TERMINAL" | "FAIL" | "DONE" => {
                panic!("contender terminated before establishment: {event:?}");
            }
            "READY" => panic!("unexpected duplicate ready event: {event:?}"),
            other => panic!("unknown helper event {other}: {event:?}"),
        }
    }
    let (leader_id, host_token) = factory.expect("one leader factory");
    assert_eq!(sessions.len(), count);
    assert!(
        sessions.values().all(|token| token == &host_token),
        "not every direct stream reached the elected host: {sessions:?}"
    );
    Established {
        leader_id,
        host_token,
    }
}

fn await_ready(receiver: &Receiver<Event>, nonce: &str, count: usize) {
    let mut ready = BTreeSet::new();
    while ready.len() != count {
        let event = receive_event(receiver);
        assert_eq!(event.nonce, nonce, "ready event from a different scenario");
        assert_eq!(event.kind, "READY", "activity preceded start: {event:?}");
        assert!(
            ready.insert(event.child_id),
            "duplicate ready event: {event:?}"
        );
    }
}

fn await_kind_for(receiver: &Receiver<Event>, nonce: &str, kind: &str, child_id: usize) -> Event {
    let event = receive_event(receiver);
    assert_eq!(event.nonce, nonce, "event from a different scenario");
    if event.kind == kind && event.child_id == child_id {
        return event;
    }
    if event.kind == "TERMINAL" || event.kind == "FAIL" {
        panic!("helper failed while awaiting {kind} for {child_id}: {event:?}");
    }
    panic!("unexpected event while awaiting {kind} for {child_id}: {event:?}");
}

fn receive_event(receiver: &Receiver<Event>) -> Event {
    receiver
        .recv_timeout(WATCHDOG)
        .unwrap_or_else(|error| panic!("timed out awaiting helper event: {error}"))
}

fn spawn_contenders(
    count: usize,
    authority: &Path,
    nonce: &str,
    events: &Sender<Event>,
) -> BTreeMap<usize, ChildGuard> {
    (0..count)
        .map(|child_id| {
            let token = host_token(child_id);
            (
                child_id,
                spawn_child(child_id, authority, nonce, &token, events.clone()),
            )
        })
        .collect()
}

fn spawn_child(
    child_id: usize,
    authority: &Path,
    nonce: &str,
    token: &str,
    events: Sender<Event>,
) -> ChildGuard {
    let listener =
        TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).expect("parent control listener");
    listener
        .set_nonblocking(false)
        .expect("blocking parent listener");
    let address = listener.local_addr().expect("control listener address");
    let executable = env::current_exe().expect("current integration-test executable");
    let child = Command::new(executable)
        .args([
            "--ignored",
            "--exact",
            "runtime_process_helper",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HELPER_GUARD, "1")
        .env(CONTROL_ADDRESS, address.to_string())
        .env(RUN_NONCE, nonce)
        .env(CHILD_ID, child_id.to_string())
        .env(AUTHORITY_PATH, authority.as_os_str())
        .env(HOST_TOKEN, token)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn runtime helper");
    listener.set_nonblocking(false).expect("blocking accept");
    let (control, peer) = listener.accept().expect("helper control connection");
    assert!(
        peer.ip().is_loopback(),
        "helper control peer was not loopback"
    );
    control.set_nodelay(true).expect("control TCP_NODELAY");
    let reader = control.try_clone().expect("clone helper control stream");
    let event_reader = thread::spawn(move || read_child_events(child_id, reader, events));
    ChildGuard {
        child: Some(child),
        control: Some(control),
        event_reader: Some(event_reader),
    }
}

fn read_child_events(child_id: usize, stream: TcpStream, events: Sender<Event>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|bytes| bytes != 0) {
        let event = Event::parse(line.trim_end()).unwrap_or_else(|error| {
            panic!("invalid event from helper {child_id}: {error}; line={line:?}")
        });
        assert_eq!(event.child_id, child_id, "helper claimed another child ID");
        if events.send(event).is_err() {
            break;
        }
        line.clear();
    }
}

fn send_all(children: &mut BTreeMap<usize, ChildGuard>, command: &str) {
    for child in children.values_mut() {
        child.send(command);
    }
}

struct ChildGuard {
    child: Option<Child>,
    control: Option<TcpStream>,
    event_reader: Option<thread::JoinHandle<()>>,
}

impl ChildGuard {
    fn send(&mut self, command: &str) {
        let control = self.control.as_mut().expect("live child control");
        writeln!(control, "{command}").expect("send child command");
        control.flush().expect("flush child command");
    }

    fn is_running(&mut self) -> bool {
        self.child
            .as_mut()
            .expect("child handle")
            .try_wait()
            .expect("inspect child status")
            .is_none()
    }

    fn kill_and_wait(&mut self) -> ExitStatus {
        let child = self.child.as_mut().expect("child handle");
        if child
            .try_wait()
            .expect("inspect child before kill")
            .is_none()
        {
            child.kill().expect("kill runtime helper");
        }
        self.wait()
    }

    fn wait(&mut self) -> ExitStatus {
        let status = self
            .child
            .take()
            .expect("child handle")
            .wait()
            .expect("wait for runtime helper");
        drop(self.control.take());
        if let Some(reader) = self.event_reader.take() {
            reader.join().expect("join helper event reader");
        }
        status
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.child = None;
        drop(self.control.take());
        if let Some(reader) = self.event_reader.take() {
            let _ = reader.join();
        }
    }
}

#[derive(Debug)]
struct Event {
    kind: String,
    nonce: String,
    child_id: usize,
    fields: Vec<String>,
}

impl Event {
    fn parse(line: &str) -> Result<Self, String> {
        if line.len() > 512 {
            return Err("event exceeds 512 bytes".into());
        }
        let mut words = line.split_ascii_whitespace();
        let kind = words.next().ok_or("missing event kind")?.to_owned();
        let nonce = words.next().ok_or("missing event nonce")?.to_owned();
        let child_id = words
            .next()
            .ok_or("missing child ID")?
            .parse()
            .map_err(|_| "invalid child ID")?;
        let fields = words.map(str::to_owned).collect();
        Ok(Self {
            kind,
            nonce,
            child_id,
            fields,
        })
    }
}

fn helper_main() -> Result<(), Box<dyn Error>> {
    let address: SocketAddr = required_env(CONTROL_ADDRESS)?.parse()?;
    let nonce = required_env(RUN_NONCE)?;
    let child_id: usize = required_env(CHILD_ID)?.parse()?;
    let authority = PathBuf::from(env::var_os(AUTHORITY_PATH).ok_or("missing authority path")?);
    let host_token = required_env(HOST_TOKEN)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(helper_async(
        address, nonce, child_id, authority, host_token,
    ))
}

async fn helper_async(
    address: SocketAddr,
    nonce: String,
    child_id: usize,
    authority: PathBuf,
    host_token: String,
) -> Result<(), Box<dyn Error>> {
    let control = tokio::net::TcpStream::connect(address).await?;
    control.set_nodelay(true)?;
    let (control_read, mut control_write) = control.into_split();
    let mut commands = tokio::io::BufReader::new(control_read);
    let (events_tx, mut events_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let event_writer = tokio::spawn(async move {
        while let Some(event) = events_rx.recv().await {
            control_write.write_all(event.as_bytes()).await?;
            control_write.write_all(b"\n").await?;
            control_write.flush().await?;
        }
        Ok::<(), std::io::Error>(())
    });
    send_event(&events_tx, "READY", &nonce, child_id, &[])?;
    expect_command(&mut commands, "START", &nonce).await?;

    let authority = AuthorityPath::new(authority)?;
    let factory = ReportingFactory {
        events: events_tx.clone(),
        nonce: nonce.clone(),
        child_id,
        host_token: host_token.clone(),
    };
    let runtime = Runtime::new(RuntimeConfig::new(authority), factory);
    let (runtime_stream, helper_stream) = tokio::io::duplex(256);
    let (runtime_read, runtime_write) = tokio::io::split(runtime_stream);
    let (helper_read, mut helper_write) = tokio::io::split(helper_stream);
    let mut helper_read = tokio::io::BufReader::new(helper_read);
    let serve = runtime.serve_io(runtime_read, runtime_write);
    tokio::pin!(serve);

    let mut greeting = String::new();
    tokio::select! {
        result = helper_read.read_line(&mut greeting) => {
            if result? == 0 {
                report_terminal(&events_tx, &nonce, child_id, serve.await)?;
                finish_event_writer(events_tx, event_writer).await?;
                return Ok(());
            }
        }
        result = &mut serve => {
            report_terminal(&events_tx, &nonce, child_id, result)?;
            finish_event_writer(events_tx, event_writer).await?;
            return Ok(());
        }
    }
    let observed = greeting
        .strip_prefix("HOST ")
        .and_then(|value| value.strip_suffix('\n'))
        .ok_or("invalid host greeting")?;
    send_event(&events_tx, "SESSION", &nonce, child_id, &[observed])?;

    let mut command = String::new();
    tokio::select! {
        result = commands.read_line(&mut command) => {
            if result? == 0 {
                return Err("controller closed before FINISH".into());
            }
            validate_command(&command, "FINISH", &nonce)?;
        }
        result = &mut serve => {
            report_terminal(&events_tx, &nonce, child_id, result)?;
            finish_event_writer(events_tx, event_writer).await?;
            return Ok(());
        }
    }
    helper_write.write_all(b"F").await?;
    helper_write.shutdown().await?;
    let result = serve.await;
    match result {
        Ok(exit) if exit.is_session_completed() => {
            let role = role_name(exit)?;
            send_event(&events_tx, "DONE", &nonce, child_id, &[role])?;
        }
        other => report_terminal(&events_tx, &nonce, child_id, other)?,
    }
    finish_event_writer(events_tx, event_writer).await
}

fn report_terminal(
    events: &tokio::sync::mpsc::UnboundedSender<String>,
    nonce: &str,
    child_id: usize,
    result: Result<ServeExit, pisct_runtime::ServeError>,
) -> Result<(), Box<dyn Error>> {
    let (kind, phase) = match result {
        Ok(exit) => (
            if exit.is_shutdown_requested() {
                "shutdown".to_owned()
            } else {
                "unexpected_exit".to_owned()
            },
            "none".to_owned(),
        ),
        Err(error) => (
            format!("{:?}", error.kind()),
            format!("{:?}", error.phase()),
        ),
    };
    send_event(events, "TERMINAL", nonce, child_id, &[&kind, &phase])
}

async fn finish_event_writer(
    events: tokio::sync::mpsc::UnboundedSender<String>,
    writer: tokio::task::JoinHandle<Result<(), std::io::Error>>,
) -> Result<(), Box<dyn Error>> {
    drop(events);
    writer.await??;
    Ok(())
}

fn role_name(exit: ServeExit) -> Result<&'static str, Box<dyn Error>> {
    match exit.role() {
        Some(Role::Leader) => Ok("LEADER"),
        Some(Role::Follower) => Ok("FOLLOWER"),
        None => Err("session completed without an elected role".into()),
    }
}

async fn expect_command(
    commands: &mut tokio::io::BufReader<tokio::net::tcp::OwnedReadHalf>,
    expected: &str,
    nonce: &str,
) -> Result<(), Box<dyn Error>> {
    let mut command = String::new();
    if commands.read_line(&mut command).await? == 0 {
        return Err("controller closed before command".into());
    }
    validate_command(&command, expected, nonce)
}

fn validate_command(command: &str, expected: &str, nonce: &str) -> Result<(), Box<dyn Error>> {
    let mut words = command.split_ascii_whitespace();
    if words.next() != Some(expected) || words.next() != Some(nonce) || words.next().is_some() {
        return Err(format!("invalid controller command: {command:?}").into());
    }
    Ok(())
}

fn send_event(
    events: &tokio::sync::mpsc::UnboundedSender<String>,
    kind: &str,
    nonce: &str,
    child_id: usize,
    fields: &[&str],
) -> Result<(), Box<dyn Error>> {
    let mut event = format!("{kind} {nonce} {child_id}");
    for field in fields {
        if field.bytes().any(|byte| byte.is_ascii_whitespace()) || field.len() > 128 {
            return Err("invalid helper event field".into());
        }
        event.push(' ');
        event.push_str(field);
    }
    events.send(event).map_err(|_| "event writer closed".into())
}

struct ReportingFactory {
    events: tokio::sync::mpsc::UnboundedSender<String>,
    nonce: String,
    child_id: usize,
    host_token: String,
}

impl HostFactory for ReportingFactory {
    type Host = ReportingHost;
    type Error = HelperHostError;

    fn open(
        self,
        _context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static {
        let reported = send_event(
            &self.events,
            "FACTORY",
            &self.nonce,
            self.child_id,
            &[&self.host_token],
        )
        .map_err(|error| HelperHostError(error.to_string()));
        async move {
            reported?;
            Ok(ReportingHost {
                host_token: self.host_token,
            })
        }
    }
}

struct ReportingHost {
    host_token: String,
}

impl Host for ReportingHost {
    type Error = HelperHostError;

    async fn serve_session(&self, session: Session) -> Result<(), Self::Error> {
        let (mut reader, mut writer, cancellation) = session.into_parts();
        writer
            .write_all(format!("HOST {}\n", self.host_token).as_bytes())
            .await
            .map_err(HelperHostError::from)?;
        writer.flush().await.map_err(HelperHostError::from)?;
        let mut finish = [0_u8; 1];
        tokio::select! {
            result = reader.read_exact(&mut finish) => {
                result.map_err(HelperHostError::from)?;
                if finish != *b"F" {
                    return Err(HelperHostError("invalid finish byte".into()));
                }
            }
            () = cancellation.cancelled() => {}
        }
        Ok(())
    }

    fn observe_peer_failure(&self, _error: Self::Error) {}

    fn shutdown(
        &mut self,
        _reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        std::future::ready(Ok(()))
    }
}

#[derive(Debug)]
struct HelperHostError(String);

impl fmt::Display for HelperHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for HelperHostError {}

impl From<std::io::Error> for HelperHostError {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

fn required_env(name: &str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|error| format!("missing {name}: {error}").into())
}

fn host_token(child_id: usize) -> String {
    format!("{:032x}", child_id + 1)
}

fn scenario_nonce(label: &str) -> String {
    format!("{}-{label}", std::process::id())
}

fn sidecar(base: &Path, suffix: &str) -> PathBuf {
    let mut value = base.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(not(windows))]
fn secure_tempdir() -> tempfile::TempDir {
    tempfile::tempdir().expect("secure temporary authority directory")
}

#[cfg(windows)]
fn secure_tempdir() -> tempfile::TempDir {
    let root = env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA for Windows authority test");
    tempfile::Builder::new()
        .prefix("pisct-runtime-test-")
        .tempdir_in(root)
        .expect("user-local temporary authority directory")
}
