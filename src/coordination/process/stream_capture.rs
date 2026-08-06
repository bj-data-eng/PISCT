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

#[cfg(test)]
use tokio::sync::Notify;

use super::{CapturedStream, CleanupReport, ProcessOutput, StreamLimit};

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DrainStream {
    Stdout,
    Stderr,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DrainLifecycleEvent {
    Ready(DrainStream),
    Exited(DrainStream),
    Joined(DrainStream),
}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct DrainLifecycleProbe {
    events: mpsc::UnboundedSender<DrainLifecycleEvent>,
    stdout_gate: Arc<Notify>,
    stderr_gate: Arc<Notify>,
}

#[cfg(test)]
pub(super) struct DrainLifecycleGates {
    stdout: Arc<Notify>,
    stderr: Arc<Notify>,
}

#[cfg(test)]
impl Drop for DrainLifecycleGates {
    fn drop(&mut self) {
        self.stdout.notify_waiters();
        self.stderr.notify_waiters();
    }
}

#[cfg(test)]
impl DrainLifecycleProbe {
    pub(super) fn closed() -> (
        Self,
        DrainLifecycleGates,
        mpsc::UnboundedReceiver<DrainLifecycleEvent>,
    ) {
        let (events, receiver) = mpsc::unbounded_channel();
        let stdout_gate = Arc::new(Notify::new());
        let stderr_gate = Arc::new(Notify::new());
        (
            Self {
                events,
                stdout_gate: Arc::clone(&stdout_gate),
                stderr_gate: Arc::clone(&stderr_gate),
            },
            DrainLifecycleGates {
                stdout: stdout_gate,
                stderr: stderr_gate,
            },
            receiver,
        )
    }

    fn task(&self, stream: DrainStream) -> DrainTaskProbe {
        DrainTaskProbe {
            stream,
            events: self.events.clone(),
            gate: match stream {
                DrainStream::Stdout => Arc::clone(&self.stdout_gate),
                DrainStream::Stderr => Arc::clone(&self.stderr_gate),
            },
        }
    }

    fn joined(&self, stream: DrainStream) {
        let _ = self.events.send(DrainLifecycleEvent::Joined(stream));
    }
}

#[cfg(test)]
#[derive(Clone)]
struct DrainTaskProbe {
    stream: DrainStream,
    events: mpsc::UnboundedSender<DrainLifecycleEvent>,
    gate: Arc<Notify>,
}

#[cfg(test)]
impl DrainTaskProbe {
    async fn wait_until_released(&self) {
        let _ = self.events.send(DrainLifecycleEvent::Ready(self.stream));
        self.gate.notified().await;
    }
}

#[cfg(test)]
struct DrainExitGuard(DrainTaskProbe);

#[cfg(test)]
impl Drop for DrainExitGuard {
    fn drop(&mut self) {
        let _ = self
            .0
            .events
            .send(DrainLifecycleEvent::Exited(self.0.stream));
    }
}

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
    #[cfg(test)]
    lifecycle_probe: Option<DrainLifecycleProbe>,
}

impl DrainTasks {
    pub(super) fn spawn(
        stdout: impl AsyncRead + Unpin + Send + 'static,
        stdout_limit: StreamLimit,
        stderr: impl AsyncRead + Unpin + Send + 'static,
        stderr_limit: StreamLimit,
        #[cfg(test)] lifecycle_probe: Option<DrainLifecycleProbe>,
    ) -> Self {
        let (completion_sender, completion) = mpsc::unbounded_channel();
        let stdout_state = Arc::new(Mutex::new(CaptureState::default()));
        let stderr_state = Arc::new(Mutex::new(CaptureState::default()));
        let stdout = tokio::spawn(drain_stream(
            stdout,
            stdout_limit,
            Arc::clone(&stdout_state),
            completion_sender.clone(),
            #[cfg(test)]
            lifecycle_probe
                .as_ref()
                .map(|probe| probe.task(DrainStream::Stdout)),
        ));
        let stderr = tokio::spawn(drain_stream(
            stderr,
            stderr_limit,
            Arc::clone(&stderr_state),
            completion_sender.clone(),
            #[cfg(test)]
            lifecycle_probe
                .as_ref()
                .map(|probe| probe.task(DrainStream::Stderr)),
        ));
        drop(completion_sender);
        Self {
            stdout: Some(stdout),
            stderr: Some(stderr),
            completion,
            stdout_state,
            stderr_state,
            #[cfg(test)]
            lifecycle_probe,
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
        #[cfg(not(test))]
        let stdout = join_drain(self.stdout.take());
        #[cfg(not(test))]
        let stderr = join_drain(self.stderr.take());
        #[cfg(test)]
        let stdout = join_drain(
            self.stdout.take(),
            DrainStream::Stdout,
            self.lifecycle_probe.clone(),
        );
        #[cfg(test)]
        let stderr = join_drain(
            self.stderr.take(),
            DrainStream::Stderr,
            self.lifecycle_probe.clone(),
        );
        tokio::join!(stdout, stderr);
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

impl Drop for DrainTasks {
    fn drop(&mut self) {
        if let Some(stdout) = &self.stdout {
            stdout.abort();
        }
        if let Some(stderr) = &self.stderr {
            stderr.abort();
        }
    }
}

#[cfg(not(test))]
async fn join_drain(handle: Option<JoinHandle<()>>) {
    if let Some(handle) = handle {
        let _ = handle.await;
    }
}

#[cfg(test)]
async fn join_drain(
    handle: Option<JoinHandle<()>>,
    stream: DrainStream,
    lifecycle_probe: Option<DrainLifecycleProbe>,
) {
    if let Some(handle) = handle {
        let _ = handle.await;
        if let Some(probe) = lifecycle_probe {
            probe.joined(stream);
        }
    }
}

async fn drain_stream(
    mut stream: impl AsyncRead + Unpin,
    limit: StreamLimit,
    state: Arc<Mutex<CaptureState>>,
    _completion_guard: mpsc::UnboundedSender<()>,
    #[cfg(test)] lifecycle_probe: Option<DrainTaskProbe>,
) {
    #[cfg(test)]
    let _exit_guard = lifecycle_probe.clone().map(DrainExitGuard);
    #[cfg(test)]
    if let Some(probe) = &lifecycle_probe {
        probe.wait_until_released().await;
    }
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
