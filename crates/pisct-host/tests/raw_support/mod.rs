//! Raw stdio client: deliberately no domain DTOs, host library or MCP client.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

const DEADLINE: Duration = Duration::from_secs(20);
const STDERR_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub calls: usize,
    pub request_bytes: usize,
    pub response_bytes: usize,
}

impl Metrics {
    pub fn since(self, earlier: Self) -> Self {
        Self {
            calls: self.calls - earlier.calls,
            request_bytes: self.request_bytes - earlier.request_bytes,
            response_bytes: self.response_bytes - earlier.response_bytes,
        }
    }

    pub fn report(self, segment: &str) {
        eprintln!(
            "raw {segment}: calls={} request_bytes={} response_bytes={}",
            self.calls, self.request_bytes, self.response_bytes
        );
    }
}

impl std::ops::Add for Metrics {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            calls: self.calls + other.calls,
            request_bytes: self.request_bytes + other.request_bytes,
            response_bytes: self.response_bytes + other.response_bytes,
        }
    }
}

pub struct RawHost {
    child: Child,
    input: Option<ChildStdin>,
    output: mpsc::Receiver<Result<(Value, usize), String>>,
    stdout_task: Option<thread::JoinHandle<()>>,
    stderr_task: Option<thread::JoinHandle<()>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    next_id: u64,
    metrics: Metrics,
}

impl RawHost {
    pub fn start(state: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pisct-host"))
            .arg("serve")
            .arg("--state")
            .arg(state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn raw-JSON host");
        let input = child.stdin.take().expect("stdin");
        let output = child.stdout.take().expect("stdout");
        let mut stderr_pipe = child.stderr.take().expect("stderr");
        let (sender, receiver) = mpsc::channel();
        let stdout_task = thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let response = line
                    .map_err(|error| format!("stdout: {error}"))
                    .and_then(|line| {
                        serde_json::from_str(&line)
                            .map(|value| (value, line.len() + 1))
                            .map_err(|error| format!("host emitted invalid JSON: {error}"))
                    });
                if sender.send(response).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&stderr);
        let stderr_task = thread::spawn(move || {
            let mut buffer = [0; 1024];
            loop {
                match stderr_pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        let mut text = captured
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        text.extend_from_slice(&buffer[..count]);
                        let excess = text.len().saturating_sub(STDERR_BYTES);
                        text.drain(..excess);
                    }
                }
            }
        });
        Self {
            child,
            input: Some(input),
            output: receiver,
            stdout_task: Some(stdout_task),
            stderr_task: Some(stderr_task),
            stderr,
            next_id: 1,
            metrics: Metrics::default(),
        }
    }

    pub fn request(&mut self, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{},
            "io.modelcontextprotocol/clientInfo":{"name":"raw-agent-journey","version":"1"}
        });
        let id = self.next_id;
        self.next_id += 1;
        let mut bytes =
            serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
                .expect("encode request");
        bytes.push(b'\n');
        self.metrics.calls += 1;
        self.metrics.request_bytes += bytes.len();
        let input = self.input.as_mut().expect("open host input");
        input.write_all(&bytes).expect("write exact JSON-RPC bytes");
        input.flush().expect("flush request");
        let (response, count) = self
            .output
            .recv_timeout(DEADLINE)
            .unwrap_or_else(|error| {
                panic!(
                    "raw host response unavailable: {error}; stderr: {}",
                    self.stderr()
                )
            })
            .unwrap_or_else(|error| panic!("{error}; stderr: {}", self.stderr()));
        self.metrics.response_bytes += count;
        assert_eq!(
            response["id"], id,
            "response belongs to another request: {response}"
        );
        response
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name":tool,"arguments":arguments}))
    }

    pub fn success(&mut self, tool: &str, arguments: Value) -> Value {
        let op = arguments["op"].clone();
        let response = self.call(tool, arguments);
        let content = structured(&response, false);
        assert_eq!(content["op"], op, "wrong operation result: {response}");
        assert_eq!(
            content.as_object().expect("closed operation result").len(),
            2,
            "operation has one envelope: {content}"
        );
        content["value"].clone()
    }

    pub fn inspect(&mut self, op: &str, kind: &str, target: Value) -> Value {
        let value = self.success(
            "inspect",
            json!({"op":op,"request":{"selector":{"kind":kind,"target":target}}}),
        );
        assert_eq!(
            value["kind"], kind,
            "unexpected read selector result: {value}"
        );
        value["value"].clone()
    }

    pub fn read_link(&mut self, link: Value, kind: &str) -> Value {
        let result = self.success("inspect", link);
        assert_eq!(result["kind"], kind);
        result["value"].clone()
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn close(mut self) -> Metrics {
        drop(self.input.take());
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = self.child.try_wait().expect("poll exact host child") {
                self.join_readers();
                assert!(
                    status.success(),
                    "host exited {status}; stderr: {}",
                    self.stderr()
                );
                return self.metrics;
            }
            assert!(
                Instant::now() < deadline,
                "host did not close after stdin EOF; stderr: {}",
                self.stderr()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn join_readers(&mut self) {
        if let Some(task) = self.stdout_task.take() {
            task.join().expect("stdout reader joins");
        }
        if let Some(task) = self.stderr_task.take() {
            task.join().expect("stderr reader joins");
        }
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(
            &self
                .stderr
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
        .into_owned()
    }
}

impl Drop for RawHost {
    fn drop(&mut self) {
        drop(self.input.take());
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(task) = self.stdout_task.take() {
            let _ = task.join();
        }
        if let Some(task) = self.stderr_task.take() {
            let _ = task.join();
        }
    }
}

pub fn structured(response: &Value, is_error: bool) -> &Value {
    assert!(
        response.get("error").is_none(),
        "protocol failure: {response}"
    );
    assert_eq!(response["result"]["resultType"], "complete", "{response}");
    assert_eq!(response["result"]["isError"], is_error, "{response}");
    assert!(
        response["result"]["content"].is_null()
            || response["result"]["content"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "no duplicate textual JSON: {response}"
    );
    response["result"]
        .get("structuredContent")
        .expect("structured result")
}

pub fn assert_protocol_rejection(response: &Value) {
    assert_eq!(
        response["error"]["code"], -32602,
        "invalid arguments must be protocol errors: {response}"
    );
    assert!(response.get("result").is_none());
}
