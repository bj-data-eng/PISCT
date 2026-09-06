mod config;
mod error;
mod reader;
mod runtime;
mod writer;

pub use config::{ClientBuildError, ClientConfig, ClientLimits};
pub use error::{ClientError, ClientErrorKind, ClientPhase};

use std::sync::{Arc, Mutex};

use rmcp::{
    model::{CallToolRequest, CallToolRequestParams, ClientRequest, ServerResult},
    service::{ClientLifecycleMode, Peer, RoleClient, serve_client_with_lifecycle_and_ct},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{Semaphore, oneshot};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{ServeExit, Shutdown, tool::valid_tool_name, transport::BoundedReader};
use runtime::{Admission, Drain, PassiveClient, Shared};

/// A tool's structured application result, distinct from a protocol failure.
#[derive(Debug, Eq, PartialEq)]
pub enum ClientResult<Success, Failure> {
    /// The tool returned structured success content.
    Success(Success),
    /// The tool returned structured content with `isError=true`.
    Failure(Failure),
}

/// A modern-only generic-I/O MCP connection. See the crate's client section.
pub struct Client {
    peer: Peer<RoleClient>,
    shared: Arc<Shared>,
    drain: tokio::sync::Mutex<Drain>,
}

impl Client {
    /// Discover a server using only MCP `2026-07-28`.
    pub async fn connect_io<R, W>(
        config: ClientConfig,
        reader: R,
        writer: W,
        shutdown: Shutdown,
    ) -> Result<Self, ClientError>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        if shutdown.is_cancelled() {
            return Err(runtime::cancelled(ClientPhase::Discover));
        }
        let service = shutdown.token().child_token();
        let (reader, read) = BoundedReader::new(reader, config.limits.frame, service.clone());
        let (reader, protocol) = reader::ValidatedReader::new(reader, service.clone());
        let tracker = TaskTracker::new();
        let writer = writer::CancellableWriter::new(writer, service.clone(), tracker.token());
        let running = serve_client_with_lifecycle_and_ct(
            PassiveClient::new(&config),
            (reader, writer),
            ClientLifecycleMode::Discover {
                preferred_versions: vec![rmcp::model::ProtocolVersion::V_2026_07_28],
            },
            service.clone(),
        )
        .await
        .map_err(|error| {
            protocol
                .error(ClientPhase::Discover)
                .or_else(|| runtime::read_error(&read, ClientPhase::Discover))
                .unwrap_or_else(|| ClientError::startup(error))
        })?;
        let peer = running.peer().clone();
        let shared = Arc::new(Shared {
            service,
            read,
            protocol,
            admission: Mutex::new(Admission {
                tracker: Some(tracker),
                permits: Arc::new(Semaphore::new(config.limits.calls.get())),
            }),
        });
        let owner = tokio::spawn(runtime::drain(running, Arc::clone(&shared)));
        Ok(Self {
            peer,
            shared,
            drain: tokio::sync::Mutex::new(Drain::new(owner)),
        })
    }

    /// Call one tool using typed arguments and one structured result.
    pub async fn call_typed<I, S, F>(
        &self,
        tool: &str,
        input: &I,
        cancellation: &Shutdown,
    ) -> Result<ClientResult<S, F>, ClientError>
    where
        I: Serialize + ?Sized,
        S: DeserializeOwned,
        F: DeserializeOwned,
    {
        if self.shared.service.is_cancelled() {
            return Err(runtime::closed_or_error(&self.shared));
        }
        if cancellation.is_cancelled() {
            return Err(runtime::cancelled(ClientPhase::Call));
        }
        if !valid_tool_name(tool) {
            return Err(ClientError::plain(
                ClientErrorKind::InvalidInput,
                ClientPhase::Call,
                "invalid tool name",
            ));
        }
        let Value::Object(arguments) = serde_json::to_value(input).map_err(|error| {
            ClientError::source_error(ClientErrorKind::InvalidInput, ClientPhase::Call, error)
        })?
        else {
            return Err(ClientError::plain(
                ClientErrorKind::InvalidInput,
                ClientPhase::Call,
                "tool arguments must serialize as an object",
            ));
        };
        let request = ClientRequest::CallToolRequest(CallToolRequest::new(
            CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments),
        ));
        let dropped = CancellationToken::new();
        let _guard = dropped.clone().drop_guard();
        let (send, receive) = oneshot::channel();
        {
            let admission = self
                .shared
                .admission
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if self.shared.service.is_cancelled() {
                return Err(runtime::closed_or_error(&self.shared));
            }
            let tracker = admission.tracker.as_ref().ok_or_else(runtime::closed)?;
            let permit = Arc::clone(&admission.permits)
                .try_acquire_owned()
                .map_err(|_| {
                    ClientError::plain(
                        ClientErrorKind::Busy,
                        ClientPhase::Call,
                        "client in-flight call limit reached",
                    )
                })?;
            let peer = self.peer.clone();
            let shared = Arc::clone(&self.shared);
            let cancellation = cancellation.clone();
            tracker.spawn(async move {
                let result = runtime::call(peer, request, &shared, &cancellation, &dropped).await;
                drop(permit);
                let _ = send.send(result);
            });
        }
        let result = receive.await.map_err(|error| {
            ClientError::source_error(ClientErrorKind::Runtime, ClientPhase::Call, error)
        })??;
        let ServerResult::CallToolResult(result) = result else {
            return Err(ClientError::plain(
                ClientErrorKind::Protocol,
                ClientPhase::Call,
                "expected a complete tools/call result",
            ));
        };
        if !result.content.is_empty() {
            return Err(ClientError::plain(
                ClientErrorKind::Protocol,
                ClientPhase::Call,
                "tool result must contain structured content only",
            ));
        }
        let structured = result.structured_content.ok_or_else(|| {
            ClientError::plain(
                ClientErrorKind::Protocol,
                ClientPhase::Call,
                "tool result lacks structured content",
            )
        })?;
        if result.is_error.unwrap_or(false) {
            serde_json::from_value(structured).map(ClientResult::Failure)
        } else {
            serde_json::from_value(structured).map(ClientResult::Success)
        }
        .map_err(|error| {
            ClientError::source_error(ClientErrorKind::Protocol, ClientPhase::Call, error)
        })
    }

    /// Cancel admission and await owned request and transport cleanup.
    pub async fn shutdown(&self) -> Result<ServeExit, ClientError> {
        self.shared.service.cancel();
        self.drain.lock().await.wait().await
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shared.service.cancel();
    }
}
