use std::{
    collections::BTreeMap,
    fmt,
    io::{BufRead, BufReader, Read, Write},
    process::{ChildStderr, ChildStdin, ChildStdout},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::{Value, json};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_DIAGNOSTIC_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureClass {
    Protocol,
    JsonRpc,
    McpTool,
    Process,
    Timeout,
    Harness,
}

#[derive(Debug, Clone)]
pub(crate) struct HarnessError {
    pub(crate) class: FailureClass,
    pub(crate) detail: String,
    pub(crate) response: Option<Value>,
    stderr: String,
    last_message: Option<String>,
}

impl HarnessError {
    pub(super) fn new(class: FailureClass, detail: impl Into<String>) -> Self {
        Self {
            class,
            detail: detail.into(),
            response: None,
            stderr: String::new(),
            last_message: None,
        }
    }

    fn with_response(mut self, response: Value) -> Self {
        self.response = Some(response);
        self
    }

    fn with_diagnostics(mut self, diagnostics: &Diagnostics) -> Self {
        self.stderr.clone_from(&diagnostics.stderr);
        self.last_message.clone_from(&diagnostics.last_message);
        self
    }
}

impl fmt::Display for HarnessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {}", self.class, self.detail)?;
        if let Some(message) = &self.last_message {
            write!(formatter, "\nlast MCP message: {message}")?;
        }
        if !self.stderr.is_empty() {
            write!(formatter, "\nserver stderr:\n{}", self.stderr)?;
        }
        Ok(())
    }
}

impl std::error::Error for HarnessError {}

#[derive(Debug, Clone, Default)]
struct Diagnostics {
    stderr: String,
    last_message: Option<String>,
}

type PendingSender = SyncSender<Result<Value, HarnessError>>;

#[derive(Debug)]
struct ClientState {
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<BTreeMap<u64, PendingSender>>,
    unsolicited: Mutex<Receiver<Result<Value, HarnessError>>>,
    next_id: AtomicU64,
    diagnostics: Arc<Mutex<Diagnostics>>,
}

#[derive(Debug, Clone)]
pub(crate) struct McpClient {
    state: Arc<ClientState>,
}

impl McpClient {
    pub(crate) fn initialize(&self) -> Result<Value, HarnessError> {
        let initialized = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {
                    "name": "surgeist-rust-conformance",
                    "version": "1.0.0"
                }
            }),
        )?;
        self.notify("notifications/initialized", json!({}))?;
        Ok(initialized)
    }

    pub(crate) fn request(&self, method: &str, params: Value) -> Result<Value, HarnessError> {
        let id = self.state.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::sync_channel(1);
        self.state
            .pending
            .lock()
            .expect("pending requests lock")
            .insert(id, sender);
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        if let Err(error) = self.write_json(&request) {
            self.state
                .pending
                .lock()
                .expect("pending requests lock")
                .remove(&id);
            return Err(error);
        }
        let response = match receiver.recv_timeout(REQUEST_TIMEOUT) {
            Ok(response) => response?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.state
                    .pending
                    .lock()
                    .expect("pending requests lock")
                    .remove(&id);
                return Err(self.error(
                    FailureClass::Timeout,
                    format!("{method} request {id} exceeded {REQUEST_TIMEOUT:?}"),
                ));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(self.error(
                    FailureClass::Process,
                    format!("{method} request {id} lost its response channel"),
                ));
            }
        };
        if let Some(error) = response.get("error") {
            return Err(self
                .error(
                    FailureClass::JsonRpc,
                    format!("{method} returned JSON-RPC error {error}"),
                )
                .with_response(response));
        }
        response.get("result").cloned().ok_or_else(|| {
            self.error(
                FailureClass::Protocol,
                format!("{method} response omitted result and error"),
            )
            .with_response(response)
        })
    }

    pub(crate) fn notify(&self, method: &str, params: Value) -> Result<(), HarnessError> {
        self.write_json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
    }

    pub(crate) fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        caller_metadata: Option<Value>,
    ) -> Result<Value, HarnessError> {
        let mut params = json!({
            "name": name,
            "arguments": arguments
        });
        if let Some(metadata) = caller_metadata {
            params
                .as_object_mut()
                .expect("tool params object")
                .insert("_meta".into(), metadata);
        }
        let result = self.request("tools/call", params)?;
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .is_some_and(|is_error| is_error)
        {
            return Err(self
                .error(
                    FailureClass::McpTool,
                    format!("{name} returned an MCP tool error"),
                )
                .with_response(result));
        }
        Ok(result)
    }

    pub(crate) fn send_raw_for_response(&self, line: &str) -> Result<Value, HarnessError> {
        self.write_line(line)?;
        match self
            .state
            .unsolicited
            .lock()
            .expect("unsolicited response lock")
            .recv_timeout(REQUEST_TIMEOUT)
        {
            Ok(response) => response,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(self.error(
                FailureClass::Timeout,
                format!("raw request exceeded {REQUEST_TIMEOUT:?}"),
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(self.error(FailureClass::Process, "raw response channel disconnected"))
            }
        }
    }

    fn write_json(&self, value: &Value) -> Result<(), HarnessError> {
        self.write_line(&value.to_string())
    }

    fn write_line(&self, line: &str) -> Result<(), HarnessError> {
        let mut guard = self.state.stdin.lock().expect("MCP stdin lock");
        let stdin = guard.as_mut().ok_or_else(|| {
            self.error(
                FailureClass::Process,
                "MCP stdin is closed and cannot accept another request",
            )
        })?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush())
            .map_err(|error| {
                self.error(
                    FailureClass::Process,
                    format!("failed to write MCP request: {error}"),
                )
            })
    }

    pub(super) fn close_stdin(&self) {
        self.state.stdin.lock().expect("MCP stdin lock").take();
    }

    pub(super) fn error(&self, class: FailureClass, detail: impl Into<String>) -> HarnessError {
        let diagnostics = self
            .state
            .diagnostics
            .lock()
            .expect("diagnostics lock")
            .clone();
        HarnessError::new(class, detail).with_diagnostics(&diagnostics)
    }
}

#[derive(Debug)]
pub(super) struct ClientTransport {
    pub(super) client: McpClient,
    pub(super) stdout_thread: JoinHandle<()>,
    pub(super) stderr_thread: JoinHandle<()>,
}

pub(super) fn start_client_transport(
    stdin: ChildStdin,
    stdout: ChildStdout,
    stderr: ChildStderr,
) -> ClientTransport {
    let (unsolicited_sender, unsolicited) = mpsc::sync_channel(16);
    let diagnostics = Arc::new(Mutex::new(Diagnostics::default()));
    let state = Arc::new(ClientState {
        stdin: Mutex::new(Some(stdin)),
        pending: Mutex::new(BTreeMap::new()),
        unsolicited: Mutex::new(unsolicited),
        next_id: AtomicU64::new(1),
        diagnostics: Arc::clone(&diagnostics),
    });
    let stdout_thread = spawn_stdout_reader(
        stdout,
        Arc::clone(&state),
        unsolicited_sender,
        Arc::clone(&diagnostics),
    );
    let stderr_thread = spawn_stderr_reader(stderr, diagnostics);
    ClientTransport {
        client: McpClient { state },
        stdout_thread,
        stderr_thread,
    }
}

pub(crate) fn parse_protocol_line(line: &str) -> Result<Value, HarnessError> {
    let value = serde_json::from_str::<Value>(line).map_err(|error| {
        HarnessError::new(
            FailureClass::Protocol,
            format!("stdout contained non-JSON protocol data: {error}"),
        )
    })?;
    let object = value.as_object().ok_or_else(|| {
        HarnessError::new(
            FailureClass::Protocol,
            "stdout JSON-RPC message is not an object",
        )
    })?;
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            "stdout message omitted jsonrpc 2.0",
        ));
    }
    if !object.contains_key("id") && !object.contains_key("method") && !object.contains_key("error")
    {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            "stdout message has no response ID, notification method, or protocol error",
        ));
    }
    Ok(value)
}

fn spawn_stdout_reader(
    stdout: impl Read + Send + 'static,
    state: Arc<ClientState>,
    unsolicited: SyncSender<Result<Value, HarnessError>>,
    diagnostics: Arc<Mutex<Diagnostics>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let response = line
                .map_err(|error| {
                    HarnessError::new(
                        FailureClass::Process,
                        format!("failed to read MCP stdout: {error}"),
                    )
                })
                .and_then(|line| parse_protocol_line(&line));
            match response {
                Ok(response) => {
                    diagnostics.lock().expect("diagnostics lock").last_message =
                        Some(bounded_json(&response));
                    if let Some(id) = response.get("id").and_then(Value::as_u64)
                        && let Some(sender) = state
                            .pending
                            .lock()
                            .expect("pending requests lock")
                            .remove(&id)
                    {
                        let _ = sender.send(Ok(response));
                        continue;
                    }
                    let _ = unsolicited.send(Ok(response));
                }
                Err(error) => {
                    fail_pending(&state, error.clone());
                    let _ = unsolicited.send(Err(error));
                    return;
                }
            }
        }
        fail_pending(
            &state,
            HarnessError::new(FailureClass::Process, "MCP stdout closed"),
        );
    })
}

fn spawn_stderr_reader(
    stderr: impl Read + Send + 'static,
    diagnostics: Arc<Mutex<Diagnostics>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let reader = BufReader::new(stderr);
        for line in reader.lines() {
            let Ok(line) = line else {
                return;
            };
            let mut diagnostics = diagnostics.lock().expect("diagnostics lock");
            if diagnostics.stderr.len() >= MAX_DIAGNOSTIC_BYTES {
                continue;
            }
            append_bounded(&mut diagnostics.stderr, &line);
            if diagnostics.stderr.len() < MAX_DIAGNOSTIC_BYTES {
                diagnostics.stderr.push('\n');
            }
        }
    })
}

fn fail_pending(state: &ClientState, error: HarnessError) {
    let pending = std::mem::take(&mut *state.pending.lock().expect("pending requests lock"));
    for sender in pending.into_values() {
        let _ = sender.send(Err(error.clone()));
    }
}

fn bounded_json(value: &Value) -> String {
    const TRUNCATED: &str = "\n<truncated>";

    let encoded = value.to_string();
    let mut bounded = String::with_capacity(encoded.len().min(MAX_DIAGNOSTIC_BYTES));
    append_bounded(&mut bounded, &encoded);
    if bounded.len() < encoded.len() {
        while bounded.len() + TRUNCATED.len() > MAX_DIAGNOSTIC_BYTES {
            bounded.pop();
        }
        bounded.push_str(TRUNCATED);
    }
    bounded
}

fn append_bounded(output: &mut String, input: &str) {
    for character in input.chars() {
        if output.len() + character.len_utf8() > MAX_DIAGNOSTIC_BYTES {
            break;
        }
        output.push(character);
    }
}
