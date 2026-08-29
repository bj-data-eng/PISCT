use std::{
    collections::BTreeMap,
    io::{BufReader, Read, Write},
    process::{ChildStderr, ChildStdin, ChildStdout},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{
    error::{Diagnostics, FailureClass, HarnessError},
    metrics::ScenarioMetrics,
    protocol::{
        append_bounded, bounded_json, read_protocol_message, validate_outgoing_protocol_line,
    },
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

type PendingSender = SyncSender<Result<ReceivedResponse, HarnessError>>;

#[derive(Debug)]
struct ReceivedResponse {
    value: Value,
    arrived_at: Instant,
}

#[derive(Debug)]
struct ClientState {
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<BTreeMap<u64, PendingSender>>,
    unsolicited: Mutex<Receiver<Result<Value, HarnessError>>>,
    next_id: AtomicU64,
    diagnostics: Arc<Mutex<Diagnostics>>,
    terminal_error: Mutex<Option<HarnessError>>,
    request_timeout: Duration,
    metrics: ScenarioMetrics,
    spawned_at: Instant,
    startup_recorded: AtomicBool,
    tool_call_sequence: Mutex<Vec<String>>,
}

#[derive(Debug, Clone)]
pub(crate) struct McpClient {
    state: Arc<ClientState>,
}

#[derive(Debug)]
pub(crate) struct PendingRequest {
    id: u64,
    method: String,
    raw_request: Value,
    receiver: Receiver<Result<ReceivedResponse, HarnessError>>,
    started_at: Instant,
    write_completed_at: Instant,
}

#[derive(Debug)]
pub(crate) struct PendingToolCall {
    name: String,
    arguments: Value,
    request: PendingRequest,
}

#[derive(Debug)]
pub(crate) struct Timed<T> {
    pub(crate) value: T,
    pub(crate) elapsed: Duration,
    pub(crate) control_elapsed: Duration,
}

#[derive(Debug, Clone)]
pub(crate) enum ToolCallOutcome {
    Success(Value),
    Failure(HarnessError),
}

#[derive(Debug)]
struct TransportReceiptProvenance;

#[derive(Debug)]
pub(crate) struct ToolCallWireRecord {
    request_method: String,
    tool_name: String,
    arguments: Value,
    raw_request: Value,
    raw_response: Value,
    outcome: ToolCallOutcome,
    _transport_provenance: TransportReceiptProvenance,
}

impl ToolCallWireRecord {
    pub(crate) fn into_result(self) -> Result<Value, HarnessError> {
        match self.outcome {
            ToolCallOutcome::Success(result) => Ok(result),
            ToolCallOutcome::Failure(error) => Err(error),
        }
    }

    pub(crate) fn request_method(&self) -> &str {
        &self.request_method
    }

    pub(crate) fn tool_name(&self) -> &str {
        &self.tool_name
    }

    pub(crate) const fn arguments(&self) -> &Value {
        &self.arguments
    }

    pub(crate) const fn outcome(&self) -> &ToolCallOutcome {
        &self.outcome
    }

    pub(crate) const fn raw_request(&self) -> &Value {
        &self.raw_request
    }

    pub(crate) const fn raw_response(&self) -> &Value {
        &self.raw_response
    }

    /// Return the MCP result or JSON-RPC error payload carried by the exact
    /// transport response. The raw wrapper remains available separately for
    /// framing checks and evidence hashing.
    pub(crate) fn normalized_response(&self) -> &Value {
        self.raw_response
            .get("result")
            .or_else(|| self.raw_response.get("error"))
            .unwrap_or(&self.raw_response)
    }
}

impl McpClient {
    pub(super) fn tool_call_sequence(&self) -> Vec<String> {
        self.state
            .tool_call_sequence
            .lock()
            .expect("tool call sequence lock")
            .clone()
    }

    pub(crate) fn discover(&self) -> Result<Value, HarnessError> {
        let discovery = self.request("server/discover", json!({}))?;
        if !self.state.startup_recorded.swap(true, Ordering::Relaxed) {
            self.state
                .metrics
                .record_startup(self.state.spawned_at.elapsed());
        }
        Ok(discovery)
    }

    pub(crate) fn request(&self, method: &str, params: Value) -> Result<Value, HarnessError> {
        let pending = self.begin_request(method, params)?;
        self.finish_request(pending)
    }

    pub(crate) fn begin_request(
        &self,
        method: &str,
        mut params: Value,
    ) -> Result<PendingRequest, HarnessError> {
        self.require_open_transport()?;
        let params = params.as_object_mut().ok_or_else(|| {
            self.error(
                FailureClass::Harness,
                format!("{method} request params must be an object"),
            )
        })?;
        let custom_meta = params.remove("_meta").unwrap_or_else(|| json!({}));
        let custom_meta = custom_meta.as_object().ok_or_else(|| {
            self.error(
                FailureClass::Harness,
                format!("{method} request _meta must be an object"),
            )
        })?;
        let mut request_meta = custom_meta.clone();
        request_meta.insert(
            "io.modelcontextprotocol/protocolVersion".into(),
            Value::String("2026-07-28".into()),
        );
        request_meta.insert(
            "io.modelcontextprotocol/clientCapabilities".into(),
            json!({}),
        );
        request_meta.insert(
            "io.modelcontextprotocol/clientInfo".into(),
            json!({
                "name": "pisct-rust-conformance",
                "version": "1.0.0"
            }),
        );
        params.insert("_meta".into(), Value::Object(request_meta));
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
        let started_at = Instant::now();
        if let Err(error) = self.write_json(&request) {
            self.state
                .pending
                .lock()
                .expect("pending requests lock")
                .remove(&id);
            return Err(error);
        }
        let write_completed_at = Instant::now();
        self.state.metrics.request_started();
        Ok(PendingRequest {
            id,
            method: method.to_owned(),
            raw_request: request,
            receiver,
            started_at,
            write_completed_at,
        })
    }

    pub(crate) fn finish_request(&self, pending: PendingRequest) -> Result<Value, HarnessError> {
        let method = pending.method.clone();
        let response = self.finish_request_wire(pending)?;
        Self::result_from_wire_response(&self.state, &method, response)
    }

    fn finish_request_wire(&self, pending: PendingRequest) -> Result<Value, HarnessError> {
        self.finish_request_wire_timed(pending, self.state.request_timeout)
            .map(|timed| timed.value)
    }

    fn finish_request_wire_timed(
        &self,
        pending: PendingRequest,
        timeout: Duration,
    ) -> Result<Timed<Value>, HarnessError> {
        let PendingRequest {
            id,
            method,
            raw_request: _,
            receiver,
            started_at,
            write_completed_at,
        } = pending;
        let remaining = timeout.saturating_sub(started_at.elapsed());
        let response = match self.await_response(
            &receiver,
            remaining,
            format!("{method} request {id} exceeded {timeout:?}"),
            format!("{method} request {id} lost its response channel"),
        ) {
            Ok(response) => response,
            Err(error) => {
                self.state.metrics.request_failed(started_at.elapsed());
                self.state
                    .pending
                    .lock()
                    .expect("pending requests lock")
                    .remove(&id);
                return Err(error);
            }
        };
        let elapsed = response.arrived_at.saturating_duration_since(started_at);
        let control_elapsed = response
            .arrived_at
            .saturating_duration_since(write_completed_at);
        self.state
            .metrics
            .request_completed(elapsed, control_elapsed);
        Ok(Timed {
            value: response.value,
            elapsed,
            control_elapsed,
        })
    }

    fn result_from_wire_response(
        state: &ClientState,
        method: &str,
        response: Value,
    ) -> Result<Value, HarnessError> {
        let error = |class, detail| {
            let diagnostics = state.diagnostics.lock().expect("diagnostics lock").clone();
            HarnessError::new(class, detail).with_diagnostics(&diagnostics)
        };
        if let Some(payload) = response.get("error") {
            return Err(error(
                FailureClass::JsonRpc,
                format!("{method} returned JSON-RPC error {payload}"),
            )
            .with_response(response));
        }
        response.get("result").cloned().ok_or_else(|| {
            error(
                FailureClass::Protocol,
                format!("{method} response omitted result and error"),
            )
            .with_response(response)
        })
    }

    pub(crate) fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        caller_metadata: Option<Value>,
    ) -> Result<Value, HarnessError> {
        let pending = self.begin_tool_call(name, arguments, caller_metadata)?;
        self.finish_tool_call(pending)
    }

    pub(crate) fn begin_tool_call(
        &self,
        name: &str,
        arguments: Value,
        caller_metadata: Option<Value>,
    ) -> Result<PendingToolCall, HarnessError> {
        let mut params = json!({
            "name": name,
            "arguments": arguments.clone()
        });
        if let Some(metadata) = caller_metadata {
            params
                .as_object_mut()
                .expect("tool params object")
                .insert("_meta".into(), metadata);
        }
        self.begin_admitted_tool_call(name, arguments, params)
    }

    fn begin_admitted_tool_call(
        &self,
        name: &str,
        arguments: Value,
        params: Value,
    ) -> Result<PendingToolCall, HarnessError> {
        let request = self.begin_request("tools/call", params)?;
        self.state.metrics.record_tool_call();
        self.state
            .tool_call_sequence
            .lock()
            .expect("tool call sequence lock")
            .push(name.to_owned());
        Ok(PendingToolCall {
            name: name.to_owned(),
            arguments,
            request,
        })
    }

    pub(crate) fn finish_tool_call(&self, pending: PendingToolCall) -> Result<Value, HarnessError> {
        self.finish_tool_call_recorded(pending)?.into_result()
    }

    pub(crate) fn call_tool_recorded(
        &self,
        name: &str,
        arguments: Value,
        caller_metadata: Option<Value>,
    ) -> Result<ToolCallWireRecord, HarnessError> {
        let pending = self.begin_tool_call(name, arguments, caller_metadata)?;
        self.finish_tool_call_recorded(pending)
    }

    pub(crate) fn finish_tool_call_recorded(
        &self,
        pending: PendingToolCall,
    ) -> Result<ToolCallWireRecord, HarnessError> {
        self.finish_tool_call_recorded_with_deadline(pending, self.state.request_timeout)
            .map(|timed| timed.value)
    }

    pub(crate) fn finish_tool_call_recorded_with_deadline(
        &self,
        pending: PendingToolCall,
        timeout: Duration,
    ) -> Result<Timed<ToolCallWireRecord>, HarnessError> {
        let PendingToolCall {
            name,
            arguments,
            request,
        } = pending;
        let method = request.method.clone();
        let raw_request = request.raw_request.clone();
        let timed = self.finish_request_wire_timed(request, timeout)?;
        let raw_response = timed.value;
        let outcome =
            match Self::result_from_wire_response(&self.state, &method, raw_response.clone()) {
                Ok(result)
                    if result.get("resultType").and_then(Value::as_str) != Some("complete") =>
                {
                    ToolCallOutcome::Failure(
                        self.error(
                            FailureClass::Protocol,
                            format!("{name} tool result omitted resultType=complete"),
                        )
                        .with_response(result),
                    )
                }
                Ok(result) => match result.get("isError").and_then(Value::as_bool) {
                    Some(true) => ToolCallOutcome::Failure(
                        self.error(
                            FailureClass::McpTool,
                            format!("{name} returned an MCP tool error"),
                        )
                        .with_response(result),
                    ),
                    Some(false) => ToolCallOutcome::Success(result),
                    None => ToolCallOutcome::Failure(
                        self.error(
                            FailureClass::Protocol,
                            format!("{name} tool result omitted its boolean isError marker"),
                        )
                        .with_response(result),
                    ),
                },
                Err(error) => ToolCallOutcome::Failure(error),
            };
        Ok(Timed {
            value: ToolCallWireRecord {
                request_method: method,
                tool_name: name,
                arguments,
                raw_request,
                raw_response,
                outcome,
                _transport_provenance: TransportReceiptProvenance,
            },
            elapsed: timed.elapsed,
            control_elapsed: timed.control_elapsed,
        })
    }

    pub(crate) fn cancel_tool_call(
        &self,
        pending: &PendingToolCall,
        reason: &str,
    ) -> Result<Instant, HarnessError> {
        let notification_started = Instant::now();
        self.send_raw_notification(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {
                "requestId": pending.request.id,
                "reason": reason
            }
        }))?;
        Ok(notification_started)
    }

    pub(crate) fn discard_cancelled_tool_call(
        &self,
        pending: PendingToolCall,
    ) -> Result<(), HarnessError> {
        let PendingToolCall { name, request, .. } = pending;
        let mut requests = self.state.pending.lock().expect("pending requests lock");
        match request.receiver.try_recv() {
            Ok(Ok(response)) => {
                return Err(self
                    .error(
                        FailureClass::Protocol,
                        format!(
                            "cancelled {name} request {} produced a response instead of suppressing it",
                            request.id
                        ),
                    )
                    .with_response(response.value));
            }
            Ok(Err(error)) => return Err(error),
            Err(TryRecvError::Disconnected) => {
                return Err(self.error(
                    FailureClass::Process,
                    format!(
                        "cancelled {name} request {} lost its pending response channel",
                        request.id
                    ),
                ));
            }
            Err(TryRecvError::Empty) => {}
        }
        if requests.remove(&request.id).is_none() {
            return Err(self.error(
                FailureClass::Protocol,
                format!(
                    "cancelled {name} request {} left the pending map before explicit retirement",
                    request.id
                ),
            ));
        }
        drop(requests);
        self.state.metrics.request_abandoned();
        Ok(())
    }

    pub(crate) fn send_raw_for_response(&self, line: &str) -> Result<Value, HarnessError> {
        self.write_line(line)?;
        self.state.metrics.record_request();
        let receiver = self
            .state
            .unsolicited
            .lock()
            .expect("unsolicited response lock");
        self.await_response(
            &receiver,
            self.state.request_timeout,
            format!("raw request exceeded {:?}", self.state.request_timeout),
            "raw response channel disconnected",
        )
    }

    pub(crate) fn send_raw_notification(&self, notification: &Value) -> Result<(), HarnessError> {
        self.write_line(&notification.to_string())?;
        self.state.metrics.record_request();
        Ok(())
    }

    fn write_json(&self, value: &Value) -> Result<(), HarnessError> {
        self.write_line(&value.to_string())
    }

    fn write_line(&self, line: &str) -> Result<(), HarnessError> {
        self.require_open_transport()?;
        validate_outgoing_protocol_line(line)
            .map_err(|error| self.error(error.class, error.detail))?;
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
            })?;
        self.state
            .metrics
            .record_sent_bytes(line.len().saturating_add(1));
        Ok(())
    }

    pub(super) fn close_stdin(&self) {
        self.state.stdin.lock().expect("MCP stdin lock").take();
    }

    pub(super) fn error(&self, class: FailureClass, detail: impl Into<String>) -> HarnessError {
        let diagnostics = self.diagnostics_snapshot();
        HarnessError::new(class, detail).with_diagnostics(&diagnostics)
    }

    pub(super) fn diagnostics_snapshot(&self) -> Diagnostics {
        self.state
            .diagnostics
            .lock()
            .expect("diagnostics lock")
            .clone()
    }

    fn require_open_transport(&self) -> Result<(), HarnessError> {
        if let Some(error) = self.terminal_error() {
            return Err(error);
        }
        Ok(())
    }

    fn terminal_error(&self) -> Option<HarnessError> {
        self.state
            .terminal_error
            .lock()
            .expect("terminal error lock")
            .clone()
    }

    fn await_response<T>(
        &self,
        receiver: &Receiver<Result<T, HarnessError>>,
        timeout: Duration,
        timeout_detail: impl Into<String>,
        disconnected_detail: impl Into<String>,
    ) -> Result<T, HarnessError> {
        match receiver.recv_timeout(timeout) {
            Ok(response) => response,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(self
                .terminal_error()
                .unwrap_or_else(|| self.error(FailureClass::Timeout, timeout_detail))),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(self
                .terminal_error()
                .unwrap_or_else(|| self.error(FailureClass::Process, disconnected_detail))),
        }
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
    metrics: ScenarioMetrics,
    spawned_at: Instant,
) -> ClientTransport {
    let (unsolicited_sender, unsolicited) = mpsc::sync_channel(16);
    let diagnostics = Arc::new(Mutex::new(Diagnostics::default()));
    let state = Arc::new(ClientState {
        stdin: Mutex::new(Some(stdin)),
        pending: Mutex::new(BTreeMap::new()),
        unsolicited: Mutex::new(unsolicited),
        next_id: AtomicU64::new(1),
        diagnostics: Arc::clone(&diagnostics),
        terminal_error: Mutex::new(None),
        request_timeout: REQUEST_TIMEOUT,
        metrics,
        spawned_at,
        startup_recorded: AtomicBool::new(false),
        tool_call_sequence: Mutex::new(Vec::new()),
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

fn spawn_stdout_reader(
    stdout: impl Read + Send + 'static,
    state: Arc<ClientState>,
    unsolicited: SyncSender<Result<Value, HarnessError>>,
    diagnostics: Arc<Mutex<Diagnostics>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            match read_protocol_message(&mut reader) {
                Ok(None) => break,
                Ok(Some((response, wire_bytes))) => {
                    let arrived_at = Instant::now();
                    state.metrics.record_received_bytes(wire_bytes);
                    diagnostics.lock().expect("diagnostics lock").last_message =
                        Some(bounded_json(&response));
                    if let Err(error) =
                        route_response(&state.pending, &unsolicited, response, arrived_at)
                    {
                        terminate_transport(&state, &unsolicited, error, &diagnostics);
                        return;
                    }
                }
                Err(error) => {
                    terminate_transport(&state, &unsolicited, error, &diagnostics);
                    return;
                }
            }
        }
        terminate_transport(
            &state,
            &unsolicited,
            HarnessError::new(FailureClass::Process, "MCP stdout closed"),
            &diagnostics,
        );
    })
}

fn spawn_stderr_reader(
    stderr: impl Read + Send + 'static,
    diagnostics: Arc<Mutex<Diagnostics>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buffer = [0_u8; 4096];
        loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) => return,
                Ok(count) => count,
                Err(error) => {
                    let mut diagnostics = diagnostics.lock().expect("diagnostics lock");
                    append_bounded(
                        &mut diagnostics.stderr,
                        &format!("failed to read MCP stderr: {error}"),
                    );
                    return;
                }
            };
            let mut diagnostics = diagnostics.lock().expect("diagnostics lock");
            let chunk = String::from_utf8_lossy(
                buffer
                    .get(..count)
                    .expect("read count remains inside the stderr buffer"),
            );
            append_bounded(&mut diagnostics.stderr, &chunk);
        }
    })
}

fn route_response(
    pending: &Mutex<BTreeMap<u64, PendingSender>>,
    unsolicited: &SyncSender<Result<Value, HarnessError>>,
    response: Value,
    arrived_at: Instant,
) -> Result<(), HarnessError> {
    if let Some(id) = response.get("id").and_then(Value::as_u64)
        && let Some(sender) = pending.lock().expect("pending requests lock").remove(&id)
    {
        let _ = sender.send(Ok(ReceivedResponse {
            value: response,
            arrived_at,
        }));
        return Ok(());
    }
    unsolicited.try_send(Ok(response)).map_err(|error| {
        let detail = match error {
            TrySendError::Full(_) => "unsolicited MCP response queue exceeded its bound",
            TrySendError::Disconnected(_) => "unsolicited MCP response receiver disconnected",
        };
        HarnessError::new(FailureClass::Protocol, detail)
    })
}

fn terminate_transport(
    state: &ClientState,
    unsolicited: &SyncSender<Result<Value, HarnessError>>,
    error: HarnessError,
    diagnostics: &Mutex<Diagnostics>,
) {
    let error = error.with_diagnostics(&diagnostics.lock().expect("diagnostics lock"));
    let mut terminal = state.terminal_error.lock().expect("terminal error lock");
    if terminal.is_none() {
        *terminal = Some(error.clone());
    }
    drop(terminal);
    fail_pending(state, error.clone());
    let _ = unsolicited.try_send(Err(error));
}

fn fail_pending(state: &ClientState, error: HarnessError) {
    let pending = std::mem::take(&mut *state.pending.lock().expect("pending requests lock"));
    for sender in pending.into_values() {
        let _ = sender.send(Err(error.clone()));
    }
}
