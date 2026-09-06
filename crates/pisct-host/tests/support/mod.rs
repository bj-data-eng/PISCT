#![allow(
    dead_code,
    reason = "each integration test uses a focused harness subset"
)]

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const IO_TIMEOUT: Duration = Duration::from_secs(15);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

pub fn modern_meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {
            "name": "pisct-host-integration",
            "version": "1.0.0"
        }
    })
}

pub fn command_request(command: &impl Serialize) -> Value {
    let wire = serde_json::to_value(command).expect("command serializes");
    wire.get("request")
        .cloned()
        .expect("core command has request content")
}

pub fn query_request(query: &impl Serialize) -> Value {
    let wire = serde_json::to_value(query).expect("query serializes");
    wire.get("request")
        .cloned()
        .expect("core query has request content")
}

pub fn ledger_input(command_or_query: &impl Serialize) -> Value {
    let wire = serde_json::to_value(command_or_query).expect("ledger envelope serializes");
    wire.get("input")
        .cloned()
        .expect("ledger envelope has input content")
}

pub fn structured(response: &Value) -> &Value {
    assert_eq!(response["result"]["resultType"], "complete", "{response}");
    assert_eq!(response["result"]["isError"], false, "{response}");
    response["result"]
        .get("structuredContent")
        .expect("tool response has structured content")
}

pub fn structured_error(response: &Value) -> &Value {
    assert_eq!(response["result"]["resultType"], "complete", "{response}");
    assert_eq!(response["result"]["isError"], true, "{response}");
    response["result"]
        .get("structuredContent")
        .expect("tool failure has structured content")
}

pub fn domain_value(response: &Value) -> Value {
    structured(response)["value"].clone()
}

pub fn inspect_value(response: &Value, kind: &str) -> Value {
    // Some fixtures also extract kind/value-shaped mutation acknowledgements.
    // Only actual inspect operations cross this read-only client seam.
    if matches!(
        structured(response)["op"].as_str(),
        Some("status" | "read" | "preview")
    ) {
        let _: pisct_host::inspection::Response =
            serde_json::from_value(structured(response).clone())
                .expect("host inspection response decodes through its public received view");
    }
    let value = domain_value(response);
    assert_eq!(value["kind"], kind, "{response}");
    value["value"].clone()
}

/// These test acknowledgements deliberately consume only public compact identities.
#[derive(Deserialize)]
pub struct PublicationAck {
    epoch: pisct_core::ProjectEpoch,
    candidate: pisct_core::CandidateReference,
    pub read: Value,
}

impl PublicationAck {
    pub const fn epoch(&self) -> pisct_core::ProjectEpoch {
        self.epoch
    }
    pub const fn candidate(&self) -> pisct_core::CandidateReference {
        self.candidate
    }
}

#[derive(Deserialize)]
pub struct RoleAddress {
    pub workspace: pisct_core::WorkspaceName,
    pub attempt: pisct_core::RoleAttemptPath,
}

#[derive(Deserialize)]
pub struct RoleAck {
    epoch: pisct_core::ProjectEpoch,
    pub role: RoleAddress,
}

impl RoleAck {
    pub const fn epoch(&self) -> pisct_core::ProjectEpoch {
        self.epoch
    }
}

pub fn plan_call<T: DeserializeOwned>(
    host: &mut HostProcess,
    op: &str,
    command: &pisct_core::Command,
) -> T {
    let response = host.call("plan", json!({"op":op,"request":command_request(command)}));
    serde_json::from_value(domain_value(&response)).expect("direct typed plan result")
}

pub fn checkout_call(host: &mut HostProcess, command: &pisct_core::Command) -> RoleAck {
    let response = host.call(
        "action",
        json!({"op":"checkout_role","request":command_request(command)}),
    );
    serde_json::from_value(domain_value(&response)).expect("compact role checkout")
}

pub fn role_call(host: &mut HostProcess, input: &pisct_core::SubmitRole) -> RoleAck {
    use pisct_core::RoleSubmission;
    let role =
        json!({"workspace":input.project().workspace(),"attempt":input.submission().attempt()});
    let epoch = input.epoch();
    let response = if let RoleSubmission::Returned(returned) = input.submission() {
        host.call("action", json!({"op":"return_role","request":{"role":role,"epoch":epoch,"reason":returned.reason()}}))
    } else {
        let (kind, value) = match input.submission() {
            RoleSubmission::Implementation(value) => (
                "implementation",
                json!({"status":value.status(),"verification":value.verification()}),
            ),
            RoleSubmission::Review(value) => (
                "review",
                json!({"verdict":value.verdict(),"findings":value.findings()}),
            ),
            RoleSubmission::ArchitecturalReview(value) => (
                "architectural_review",
                json!({"verdict":value.verdict(),"findings":value.findings()}),
            ),
            RoleSubmission::Adjudication(value) => (
                "adjudication",
                json!({"finding":value.finding(),"verdict":value.verdict()}),
            ),
            RoleSubmission::Returned(_) => unreachable!("returns use their dedicated operation"),
        };
        host.call("action", json!({"op":"submit_role","request":{"role":role,"epoch":epoch,"outcome":{"kind":kind,"value":value}}}))
    };
    serde_json::from_value(domain_value(&response)).expect("compact role completion")
}

pub fn inspect_call(host: &mut HostProcess, op: &str, kind: &str, target: Value) -> Value {
    let response = host.call(
        "inspect",
        json!({"op":op,"request":{"selector":{"kind":kind,"target":target}}}),
    );
    inspect_value(&response, kind)
}

pub fn ledger_created(
    response: &Value,
) -> (
    pisct_ledger::LedgerRevisionPath,
    pisct_ledger::WorkspaceGuard,
) {
    let value = domain_value(response);
    assert_eq!(structured(response)["op"], "create");
    (
        serde_json::from_value(value["ledger"].clone()).expect("created ledger identity"),
        serde_json::from_value(value["guard"].clone()).expect("created workspace guard"),
    )
}

pub fn ledger_applied(
    response: &Value,
) -> (
    pisct_ledger::LedgerRevisionPath,
    Vec<pisct_ledger::DefectRevisionPath>,
    pisct_ledger::WorkspaceGuard,
) {
    let value = domain_value(response);
    assert_eq!(structured(response)["op"], "apply_batch");
    (
        serde_json::from_value(value["ledger"].clone()).expect("batch ledger identity"),
        serde_json::from_value(value["defects"].clone()).expect("batch row identities"),
        serde_json::from_value(value["guard"].clone()).expect("batch workspace guard"),
    )
}

pub struct HostProcess {
    child: Child,
    input: Option<ChildStdin>,
    output: mpsc::Receiver<Result<Value, String>>,
    output_thread: Option<thread::JoinHandle<()>>,
    stderr: Arc<Mutex<String>>,
    stderr_thread: Option<thread::JoinHandle<()>>,
    next_id: u64,
}

impl HostProcess {
    pub fn spawn(state: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pisct-host"))
            .arg("serve")
            .arg("--state")
            .arg(state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn pisct-host");
        let input = child.stdin.take().expect("child stdin");
        let output = child.stdout.take().expect("child stdout");
        let stderr_pipe = child.stderr.take().expect("child stderr");

        let (sender, receiver) = mpsc::channel();
        let output_thread = thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let parsed = line
                    .map_err(|error| format!("read host stdout: {error}"))
                    .and_then(|line| {
                        serde_json::from_str(&line)
                            .map_err(|error| format!("invalid host JSON `{line}`: {error}"))
                    });
                if sender.send(parsed).is_err() {
                    break;
                }
            }
        });

        let stderr = Arc::new(Mutex::new(String::new()));
        let captured = Arc::clone(&stderr);
        let stderr_thread = thread::spawn(move || {
            let mut text = String::new();
            let _ = BufReader::new(stderr_pipe).read_to_string(&mut text);
            *captured
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = text;
        });

        Self {
            child,
            input: Some(input),
            output: receiver,
            output_thread: Some(output_thread),
            stderr,
            stderr_thread: Some(stderr_thread),
            next_id: 1,
        }
    }

    pub fn discover(&mut self) -> Value {
        self.request("server/discover", json!({}))
    }

    pub fn list_tools(&mut self) -> Value {
        self.request("tools/list", json!({}))
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": arguments}))
    }

    pub fn begin_call(&mut self, tool: &str, arguments: Value) -> u64 {
        let id = self.allocate_id();
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": with_meta(json!({"name": tool, "arguments": arguments}))
        }));
        id
    }

    pub fn cancel(&mut self, id: u64) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": id}
        }));
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.allocate_id();
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": with_meta(params)
        }));
        let response = self.receive();
        assert_eq!(response["id"], id, "unexpected response: {response}");
        response
    }

    pub fn receive(&self) -> Value {
        self.output
            .recv_timeout(IO_TIMEOUT)
            .unwrap_or_else(|error| {
                panic!(
                    "host response timed out ({error}); stderr: {}",
                    self.stderr()
                )
            })
            .unwrap_or_else(|error| {
                panic!("host output failed: {error}; stderr: {}", self.stderr())
            })
    }

    pub fn expect_no_response(&self, duration: Duration) {
        match self.output.recv_timeout(duration) {
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                panic!("host output closed; stderr: {}", self.stderr())
            }
            Ok(response) => panic!(
                "cancelled call emitted a response: {:?}; stderr: {}",
                response,
                self.stderr()
            ),
        }
    }

    pub fn close_input_and_wait(mut self) {
        drop(self.input.take());
        self.wait_for_success();
    }

    pub fn wait_for_success(&mut self) {
        let deadline = Instant::now() + EXIT_TIMEOUT;
        loop {
            match self.child.try_wait().expect("poll pisct-host") {
                Some(status) => {
                    self.join_readers();
                    assert!(
                        status.success(),
                        "pisct-host exited {status}; stderr: {}",
                        self.stderr()
                    );
                    return;
                }
                None if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                None => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    self.join_readers();
                    panic!("pisct-host did not stop; stderr: {}", self.stderr());
                }
            }
        }
    }

    pub fn stderr(&self) -> String {
        self.stderr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn send(&mut self, value: Value) {
        let input = self.input.as_mut().expect("host input remains open");
        serde_json::to_writer(&mut *input, &value).expect("write host request");
        input.write_all(b"\n").expect("write request delimiter");
        input.flush().expect("flush host request");
    }

    fn join_readers(&mut self) {
        if let Some(thread) = self.output_thread.take() {
            thread.join().expect("stdout reader thread");
        }
        if let Some(thread) = self.stderr_thread.take() {
            thread.join().expect("stderr reader thread");
        }
    }
}

impl Drop for HostProcess {
    fn drop(&mut self) {
        drop(self.input.take());
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.join_readers();
    }
}

pub fn wait_for_runtime_record(host: &mut HostProcess, state: &Path) {
    let record = runtime_record(state);
    let deadline = Instant::now() + IO_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(status) = host.child.try_wait().expect("poll host startup") {
            host.join_readers();
            panic!(
                "host exited {status} before publishing runtime discovery at {}; stderr: {}",
                record.display(),
                host.stderr()
            );
        }
        if fs::metadata(&record).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = host.child.kill();
    let _ = host.child.wait();
    host.join_readers();
    panic!(
        "runtime discovery record was not published at {}; stderr: {}",
        record.display(),
        host.stderr()
    );
}

pub fn runtime_record(state: &Path) -> PathBuf {
    PathBuf::from(format!("{}.runtime.json", state.display()))
}

fn with_meta(mut params: Value) -> Value {
    params
        .as_object_mut()
        .expect("request params are an object")
        .insert("_meta".to_owned(), modern_meta());
    params
}
