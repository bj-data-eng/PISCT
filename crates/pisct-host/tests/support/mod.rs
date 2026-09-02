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

use serde::Serialize;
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

pub fn wait_for_runtime_record(state: &Path) {
    let record = runtime_record(state);
    let deadline = Instant::now() + IO_TIMEOUT;
    while Instant::now() < deadline {
        if fs::metadata(&record).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!(
        "runtime discovery record was not published at {}",
        record.display()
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
