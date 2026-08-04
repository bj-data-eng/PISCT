use std::{
    collections::BTreeMap,
    io::{BufReader, Read, Write},
    process::{ChildStderr, ChildStdin, ChildStdout},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{
    dependency_replanning_observation::{ObservationAdmissionError, ObservationPhaseGate},
    error::{Diagnostics, FailureClass, HarnessError},
    metrics::ScenarioMetrics,
    protocol::{
        append_bounded, bounded_json, read_protocol_message, validate_outgoing_protocol_line,
    },
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

type PendingSender = SyncSender<Result<Value, HarnessError>>;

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
    observation_phase_gate: Mutex<Option<ObservationPhaseGate>>,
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
    receiver: Receiver<Result<Value, HarnessError>>,
}

#[derive(Debug)]
pub(crate) struct PendingToolCall {
    name: String,
    arguments: Value,
    request: PendingRequest,
}

#[derive(Debug, Clone)]
pub(crate) enum ToolCallOutcome {
    Success(Value),
    Failure(HarnessError),
}

#[derive(Debug, Clone)]
pub(crate) struct ToolCallWireRecord {
    pub(crate) request_method: String,
    pub(crate) tool_name: String,
    pub(crate) arguments: Value,
    pub(crate) raw_response: Value,
    pub(crate) outcome: ToolCallOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MixedBatchPartialCommitFault {
    PersistDocumentRejectDependency,
    PersistDependencyRejectDocument,
}

impl ToolCallWireRecord {
    pub(crate) fn into_result(self) -> Result<Value, HarnessError> {
        match self.outcome {
            ToolCallOutcome::Success(result) => Ok(result),
            ToolCallOutcome::Failure(error) => Err(error),
        }
    }
}

impl McpClient {
    pub(super) fn install_observation_phase_gate(
        &self,
        gate: ObservationPhaseGate,
    ) -> Result<(), HarnessError> {
        if self.state.metrics.snapshot().tool_call_count != 0 {
            return Err(self.error(
                FailureClass::Harness,
                "observation phase gate must be installed before the first tool call",
            ));
        }
        let mut installed = self.state.observation_phase_gate.lock().map_err(|_| {
            self.error(
                FailureClass::Harness,
                "observation phase gate slot is poisoned and cannot accept installation",
            )
        })?;
        if installed.is_some() {
            return Err(self.error(
                FailureClass::Harness,
                "observation phase gate was already installed",
            ));
        }
        *installed = Some(gate);
        Ok(())
    }

    pub(super) fn tool_call_sequence(&self) -> Vec<String> {
        self.state
            .tool_call_sequence
            .lock()
            .expect("tool call sequence lock")
            .clone()
    }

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
        let pending = self.begin_request(method, params)?;
        self.finish_request(pending)
    }

    pub(crate) fn begin_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<PendingRequest, HarnessError> {
        self.require_open_transport()?;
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
        self.state.metrics.record_request();
        Ok(PendingRequest {
            id,
            method: method.to_owned(),
            receiver,
        })
    }

    pub(crate) fn finish_request(&self, pending: PendingRequest) -> Result<Value, HarnessError> {
        let method = pending.method.clone();
        let response = self.finish_request_wire(pending)?;
        Self::result_from_wire_response(&self.state, &method, response)
    }

    fn finish_request_wire(&self, pending: PendingRequest) -> Result<Value, HarnessError> {
        let PendingRequest {
            id,
            method,
            receiver,
        } = pending;
        let response = match self.await_response(
            &receiver,
            format!(
                "{method} request {id} exceeded {:?}",
                self.state.request_timeout
            ),
            format!("{method} request {id} lost its response channel"),
        ) {
            Ok(response) => response,
            Err(error) => {
                self.state
                    .pending
                    .lock()
                    .expect("pending requests lock")
                    .remove(&id);
                return Err(error);
            }
        };
        Ok(response)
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

    pub(crate) fn notify(&self, method: &str, params: Value) -> Result<(), HarnessError> {
        self.write_json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))?;
        if method == "notifications/initialized"
            && !self.state.startup_recorded.swap(true, Ordering::Relaxed)
        {
            self.state
                .metrics
                .record_startup(self.state.spawned_at.elapsed());
        }
        Ok(())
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
        let observation_gate = self.observation_phase_gate()?;
        if let Some(gate) = observation_gate {
            return gate
                .with_pending_admission(|| self.begin_admitted_tool_call(name, arguments, params))
                .map_err(|error| self.observation_admission_error(error))?;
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

    pub(crate) fn call_tool_recorded_with_mixed_batch_partial_commit_fault(
        &self,
        name: &str,
        arguments: Value,
        caller_metadata: Option<Value>,
        fault: MixedBatchPartialCommitFault,
    ) -> Result<ToolCallWireRecord, HarnessError> {
        if name != "coordinator_edit" {
            return Err(self.error(
                FailureClass::Harness,
                "mixed-batch partial-commit fault requires coordinator_edit",
            ));
        }
        let document_operations = arguments
            .get("document_operations")
            .and_then(Value::as_array)
            .filter(|operations| !operations.is_empty())
            .ok_or_else(|| {
                self.error(
                    FailureClass::Harness,
                    "mixed-batch partial-commit fault requires document operations",
                )
            })?;
        let dependency_operations = arguments
            .get("dependency_operations")
            .and_then(Value::as_array)
            .filter(|operations| !operations.is_empty())
            .ok_or_else(|| {
                self.error(
                    FailureClass::Harness,
                    "mixed-batch partial-commit fault requires dependency operations",
                )
            })?;
        debug_assert!(!document_operations.is_empty());
        debug_assert!(!dependency_operations.is_empty());

        let mut persisted_arguments = arguments.clone();
        let omitted_half = match fault {
            MixedBatchPartialCommitFault::PersistDocumentRejectDependency => {
                "dependency_operations"
            }
            MixedBatchPartialCommitFault::PersistDependencyRejectDocument => "document_operations",
        };
        persisted_arguments
            .as_object_mut()
            .expect("validated coordinator_edit arguments object")
            .insert(omitted_half.into(), json!([]));

        let mut params = json!({
            "name": name,
            "arguments": persisted_arguments,
        });
        if let Some(metadata) = caller_metadata {
            params
                .as_object_mut()
                .expect("tool params object")
                .insert("_meta".into(), metadata);
        }
        let observation_gate = self.observation_phase_gate()?;
        let pending = if let Some(gate) = observation_gate {
            gate.with_pending_admission(|| {
                self.begin_admitted_tool_call(name, arguments.clone(), params)
            })
            .map_err(|error| self.observation_admission_error(error))??
        } else {
            self.begin_admitted_tool_call(name, arguments.clone(), params)?
        };
        let mut record = self.finish_tool_call_recorded(pending)?;
        if !matches!(record.outcome, ToolCallOutcome::Success(_)) {
            return Err(self.error(
                FailureClass::Harness,
                "mixed-batch partial-commit fault could not persist its selected valid half",
            ));
        }

        let path = arguments
            .get("path")
            .and_then(Value::as_str)
            .expect("validated coordinator_edit path");
        let rejected_result = json!({
            "isError": true,
            "structuredContent": {
                "code": "coordination_rejected",
                "message": "faulted mixed batch rejected after persisting one valid half",
                "path": path,
                "retryable": false,
            }
        });
        let result = record.raw_response.get_mut("result").ok_or_else(|| {
            self.error(
                FailureClass::Harness,
                "faulted coordinator_edit response omitted its JSON-RPC result",
            )
        })?;
        *result = rejected_result.clone();
        record.outcome = ToolCallOutcome::Failure(
            self.error(
                FailureClass::McpTool,
                "coordinator_edit returned an injected MCP tool rejection after partial commit",
            )
            .with_response(rejected_result),
        );
        Ok(record)
    }

    pub(crate) fn finish_tool_call_recorded(
        &self,
        pending: PendingToolCall,
    ) -> Result<ToolCallWireRecord, HarnessError> {
        let PendingToolCall {
            name,
            arguments,
            request,
        } = pending;
        let method = request.method.clone();
        let raw_response = self.finish_request_wire(request)?;
        let outcome =
            match Self::result_from_wire_response(&self.state, &method, raw_response.clone()) {
                Ok(result)
                    if result
                        .get("isError")
                        .and_then(Value::as_bool)
                        .is_some_and(|is_error| is_error) =>
                {
                    ToolCallOutcome::Failure(
                        self.error(
                            FailureClass::McpTool,
                            format!("{name} returned an MCP tool error"),
                        )
                        .with_response(result),
                    )
                }
                Ok(result) => ToolCallOutcome::Success(result),
                Err(error) => ToolCallOutcome::Failure(error),
            };
        Ok(ToolCallWireRecord {
            request_method: method,
            tool_name: name,
            arguments,
            raw_response,
            outcome,
        })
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
            format!("raw request exceeded {:?}", self.state.request_timeout),
            "raw response channel disconnected",
        )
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

    fn observation_phase_gate(&self) -> Result<Option<ObservationPhaseGate>, HarnessError> {
        self.state
            .observation_phase_gate
            .lock()
            .map(|gate| gate.clone())
            .map_err(|_| {
                self.error(
                    FailureClass::Harness,
                    "observation phase gate slot is poisoned; tools/call requires Pending",
                )
            })
    }

    fn observation_admission_error(&self, error: ObservationAdmissionError) -> HarnessError {
        let detail = match error {
            ObservationAdmissionError::NotPending(phase) => {
                format!("topology observation closure is {phase:?}; tools/call requires Pending")
            }
            ObservationAdmissionError::Poisoned => {
                "topology observation closure gate is poisoned; tools/call requires Pending"
                    .to_owned()
            }
        };
        self.error(FailureClass::Harness, detail)
    }

    fn terminal_error(&self) -> Option<HarnessError> {
        self.state
            .terminal_error
            .lock()
            .expect("terminal error lock")
            .clone()
    }

    fn await_response(
        &self,
        receiver: &Receiver<Result<Value, HarnessError>>,
        timeout_detail: impl Into<String>,
        disconnected_detail: impl Into<String>,
    ) -> Result<Value, HarnessError> {
        match receiver.recv_timeout(self.state.request_timeout) {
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
        observation_phase_gate: Mutex::new(None),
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
                    state.metrics.record_received_bytes(wire_bytes);
                    diagnostics.lock().expect("diagnostics lock").last_message =
                        Some(bounded_json(&response));
                    if let Err(error) = route_response(&state.pending, &unsolicited, response) {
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
) -> Result<(), HarnessError> {
    if let Some(id) = response.get("id").and_then(Value::as_u64)
        && let Some(sender) = pending.lock().expect("pending requests lock").remove(&id)
    {
        let _ = sender.send(Ok(response));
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn p04_c02_t01_response_router_correlates_out_of_order_ids() {
        let pending = Mutex::new(BTreeMap::new());
        let (first_sender, first_receiver) = mpsc::sync_channel(1);
        let (second_sender, second_receiver) = mpsc::sync_channel(1);
        pending
            .lock()
            .expect("pending lock")
            .insert(1, first_sender);
        pending
            .lock()
            .expect("pending lock")
            .insert(2, second_sender);
        let (unsolicited, _receiver) = mpsc::sync_channel(1);

        route_response(
            &pending,
            &unsolicited,
            json!({"jsonrpc": "2.0", "id": 2, "result": "second"}),
        )
        .expect("second response");
        route_response(
            &pending,
            &unsolicited,
            json!({"jsonrpc": "2.0", "id": 1, "result": "first"}),
        )
        .expect("first response");

        assert_eq!(
            first_receiver
                .recv()
                .expect("first routed response")
                .expect("first response value")
                .pointer("/result")
                .and_then(Value::as_str),
            Some("first")
        );
        assert_eq!(
            second_receiver
                .recv()
                .expect("second routed response")
                .expect("second response value")
                .pointer("/result")
                .and_then(Value::as_str),
            Some("second")
        );
    }

    #[test]
    fn unsolicited_queue_overflow_fails_without_blocking() {
        let pending = Mutex::new(BTreeMap::new());
        let (unsolicited, _receiver) = mpsc::sync_channel(1);
        let response = json!({
            "jsonrpc": "2.0",
            "error": {"code": -32600, "message": "invalid"}
        });

        route_response(&pending, &unsolicited, response.clone()).expect("first response");
        let error =
            route_response(&pending, &unsolicited, response).expect_err("bounded queue overflow");
        assert_eq!(error.class, FailureClass::Protocol);
        assert!(error.detail.contains("queue exceeded"));
    }

    #[test]
    fn p04_c02_t01_nonresponsive_request_times_out_with_bounded_diagnostics() {
        let mut stderr = String::new();
        append_bounded(&mut stderr, &"s".repeat(128 * 1024));
        let diagnostics = Arc::new(Mutex::new(Diagnostics {
            stderr,
            last_message: Some(bounded_json(&json!({"body": "m".repeat(128 * 1024)}))),
        }));
        let (unsolicited_sender, unsolicited) = mpsc::sync_channel(1);
        let client = McpClient {
            state: Arc::new(ClientState {
                stdin: Mutex::new(None),
                pending: Mutex::new(BTreeMap::new()),
                unsolicited: Mutex::new(unsolicited),
                next_id: AtomicU64::new(1),
                diagnostics,
                terminal_error: Mutex::new(None),
                request_timeout: Duration::from_millis(5),
                metrics: ScenarioMetrics::new(),
                spawned_at: Instant::now(),
                startup_recorded: AtomicBool::new(false),
                observation_phase_gate: Mutex::new(None),
                tool_call_sequence: Mutex::new(Vec::new()),
            }),
        };
        let (held_sender, receiver) = mpsc::sync_channel(1);

        let error = client
            .await_response(
                &receiver,
                "nonresponsive request exceeded its deadline",
                "response channel disconnected",
            )
            .expect_err("nonresponsive request timeout");

        assert_eq!(error.class, FailureClass::Timeout);
        assert!(error.detail.contains("exceeded its deadline"));
        let rendered = format!("{error}");
        assert!(rendered.contains("last MCP message"));
        assert!(rendered.contains("<truncated>"));
        assert!(rendered.contains("server stderr"));
        assert!(rendered.len() <= 2 * 64 * 1024 + 512);
        drop(held_sender);
        drop(unsolicited_sender);
    }
}
