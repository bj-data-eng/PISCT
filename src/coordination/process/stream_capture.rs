use std::{
    io,
    sync::{Arc, Mutex, MutexGuard},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

use super::{CapturedStream, CleanupReport, ProcessOutput, StreamLimit};

#[derive(Debug, Default)]
struct CaptureState {
    bytes: Vec<u8>,
    truncated: bool,
    drained: bool,
    read_error: Option<io::ErrorKind>,
}

impl CaptureState {
    fn retain(&mut self, bytes: &[u8], limit: StreamLimit) {
        let available = limit.0.saturating_sub(self.bytes.len());
        let retained = available.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..retained]);
        self.truncated |= retained < bytes.len();
    }

    fn captured(&self) -> CapturedStream {
        CapturedStream {
            bytes: self.bytes.clone(),
            truncated: self.truncated,
        }
    }
}

pub(super) struct DrainTasks {
    stdout: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
    completion: mpsc::UnboundedReceiver<()>,
    stdout_state: Arc<Mutex<CaptureState>>,
    stderr_state: Arc<Mutex<CaptureState>>,
}

impl DrainTasks {
    pub(super) fn spawn(
        stdout: impl AsyncRead + Unpin + Send + 'static,
        stdout_limit: StreamLimit,
        stderr: impl AsyncRead + Unpin + Send + 'static,
        stderr_limit: StreamLimit,
    ) -> Self {
        let (completion_sender, completion) = mpsc::unbounded_channel();
        let stdout_state = Arc::new(Mutex::new(CaptureState::default()));
        let stderr_state = Arc::new(Mutex::new(CaptureState::default()));
        let stdout = tokio::spawn(drain_stream(
            stdout,
            stdout_limit,
            Arc::clone(&stdout_state),
            completion_sender.clone(),
        ));
        let stderr = tokio::spawn(drain_stream(
            stderr,
            stderr_limit,
            Arc::clone(&stderr_state),
            completion_sender.clone(),
        ));
        drop(completion_sender);
        Self {
            stdout: Some(stdout),
            stderr: Some(stderr),
            completion,
            stdout_state,
            stderr_state,
        }
    }

    pub(super) async fn complete_until(&mut self, deadline: Instant) -> bool {
        if self.stdout.is_none() && self.stderr.is_none() {
            return self.completed_successfully();
        }
        if !matches!(timeout_at(deadline, self.completion.recv()).await, Ok(None)) {
            return false;
        }
        self.join().await;
        true
    }

    pub(super) async fn abort(&mut self) {
        if let Some(stdout) = &self.stdout {
            stdout.abort();
        }
        if let Some(stderr) = &self.stderr {
            stderr.abort();
        }
        self.join().await;
    }

    async fn join(&mut self) {
        let stdout = self.stdout.take();
        let stderr = self.stderr.take();
        if let (Some(stdout), Some(stderr)) = (stdout, stderr) {
            let _ = tokio::join!(stdout, stderr);
        }
    }

    pub(super) fn completed_successfully(&self) -> bool {
        let stdout = lock_capture(&self.stdout_state);
        let stderr = lock_capture(&self.stderr_state);
        stdout.drained
            && stdout.read_error.is_none()
            && stderr.drained
            && stderr.read_error.is_none()
    }

    pub(super) fn report(
        &self,
        terminator_succeeded: bool,
        direct_child_reaped: bool,
    ) -> CleanupReport {
        let stdout = lock_capture(&self.stdout_state);
        let stderr = lock_capture(&self.stderr_state);
        CleanupReport {
            terminator_succeeded,
            direct_child_reaped,
            stdout_drained: stdout.drained && stdout.read_error.is_none(),
            stderr_drained: stderr.drained && stderr.read_error.is_none(),
        }
    }

    pub(super) fn output(&self) -> ProcessOutput {
        ProcessOutput {
            stdout: lock_capture(&self.stdout_state).captured(),
            stderr: lock_capture(&self.stderr_state).captured(),
        }
    }
}

async fn drain_stream(
    mut stream: impl AsyncRead + Unpin,
    limit: StreamLimit,
    state: Arc<Mutex<CaptureState>>,
    _completion_guard: mpsc::UnboundedSender<()>,
) {
    let mut buffer = [0_u8; 8192];
    loop {
        match stream.read(&mut buffer).await {
            Ok(0) => {
                lock_capture(&state).drained = true;
                break;
            }
            Ok(read) => lock_capture(&state).retain(&buffer[..read], limit),
            Err(error) => {
                lock_capture(&state).read_error = Some(error.kind());
                break;
            }
        }
    }
}

fn lock_capture(state: &Mutex<CaptureState>) -> MutexGuard<'_, CaptureState> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
