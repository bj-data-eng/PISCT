use std::sync::{Arc, Mutex};

use rmcp::{
    model::{
        ClientInfo, ClientRequest, ErrorCode, ErrorData, Implementation, ProtocolVersion,
        ServerResult,
    },
    service::{
        NotificationContext, Peer, PeerRequestOptions, QuitReason, RequestContext, RoleClient,
        RunningService, Service, ServiceRole,
    },
};
use tokio::{sync::Semaphore, task::JoinHandle};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use super::{ClientConfig, ClientError, ClientErrorKind, ClientPhase};
use crate::{
    ServeExit, Shutdown,
    transport::{ReadState, ReadTermination},
};

pub(super) struct PassiveClient(ClientInfo);

impl PassiveClient {
    pub(super) fn new(config: &ClientConfig) -> Self {
        let mut info = ClientInfo::default();
        info.protocol_version = ProtocolVersion::V_2026_07_28;
        info.client_info = Implementation::new(config.name.clone(), config.version.clone());
        Self(info)
    }
}

impl Service<RoleClient> for PassiveClient {
    fn get_info(&self) -> ClientInfo {
        self.0.clone()
    }

    async fn handle_request(
        &self,
        _request: <RoleClient as ServiceRole>::PeerReq,
        _context: RequestContext<RoleClient>,
    ) -> Result<<RoleClient as ServiceRole>::Resp, ErrorData> {
        Err(ErrorData::new(
            ErrorCode::METHOD_NOT_FOUND,
            "client exposes no reverse operations",
            None,
        ))
    }

    async fn handle_notification(
        &self,
        _notification: <RoleClient as ServiceRole>::PeerNot,
        _context: NotificationContext<RoleClient>,
    ) -> Result<(), ErrorData> {
        Ok(())
    }
}

pub(super) struct Shared {
    pub(super) service: CancellationToken,
    pub(super) read: ReadState,
    pub(super) protocol: super::reader::ProtocolState,
    pub(super) admission: Mutex<Admission>,
}

pub(super) struct Admission {
    pub(super) tracker: Option<TaskTracker>,
    pub(super) permits: Arc<Semaphore>,
}

pub(super) struct Drain {
    owner: Option<JoinHandle<Result<ServeExit, ClientError>>>,
    result: Option<Result<ServeExit, ClientError>>,
}

impl Drain {
    pub(super) fn new(owner: JoinHandle<Result<ServeExit, ClientError>>) -> Self {
        Self {
            owner: Some(owner),
            result: None,
        }
    }

    pub(super) async fn wait(&mut self) -> Result<ServeExit, ClientError> {
        if let Some(owner) = self.owner.as_mut() {
            // Await by mutable reference: cancelling this wait leaves the owner
            // in place for the next waiter, rather than dropping its handle.
            let result = owner.await.unwrap_or_else(|error| {
                Err(ClientError::source_error(
                    ClientErrorKind::Runtime,
                    ClientPhase::Shutdown,
                    error,
                ))
            });
            self.result = Some(result);
            self.owner.take();
        }
        self.result.clone().ok_or_else(|| {
            ClientError::plain(
                ClientErrorKind::Runtime,
                ClientPhase::Shutdown,
                "missing client drain result",
            )
        })?
    }
}

pub(super) async fn drain(
    running: RunningService<RoleClient, PassiveClient>,
    shared: Arc<Shared>,
) -> Result<ServeExit, ClientError> {
    let result = running.waiting().await;
    shared.service.cancel();
    let tracker = {
        let mut admission = shared
            .admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        admission.permits.close();
        admission.tracker.take()
    };
    if let Some(tracker) = tracker {
        tracker.close();
        tracker.wait().await;
    }
    if let Some(error) = shared
        .protocol
        .error(ClientPhase::Shutdown)
        .or_else(|| read_error(&shared.read, ClientPhase::Shutdown))
    {
        return Err(error);
    }
    if matches!(
        shared.read.termination(),
        Some(ReadTermination::InputClosed)
    ) {
        return Ok(ServeExit::InputClosed);
    }
    match result {
        Ok(QuitReason::Closed) => Ok(ServeExit::InputClosed),
        Ok(QuitReason::Cancelled) => Ok(ServeExit::ShutdownRequested),
        Ok(QuitReason::JoinError(error)) | Err(error) => Err(ClientError::source_error(
            ClientErrorKind::Runtime,
            ClientPhase::Shutdown,
            error,
        )),
        Ok(_) => Err(ClientError::plain(
            ClientErrorKind::Runtime,
            ClientPhase::Shutdown,
            "unknown protocol exit",
        )),
    }
}

pub(super) async fn call(
    peer: Peer<RoleClient>,
    request: ClientRequest,
    shared: &Shared,
    cancellation: &Shutdown,
    dropped: &CancellationToken,
) -> Result<ServerResult, ClientError> {
    let mut handle = tokio::select! {
        biased;
        _ = shared.service.cancelled() => return Err(connection_end(shared)),
        _ = cancellation.cancelled() => return Err(cancelled(ClientPhase::Call)),
        _ = dropped.cancelled() => return Err(cancelled(ClientPhase::Call)),
        handle = peer.send_cancellable_request(request, PeerRequestOptions::no_options()) => handle.map_err(ClientError::service)?,
    };
    tokio::select! {
        biased;
        _ = shared.service.cancelled() => Err(connection_end(shared)),
        _ = cancellation.cancelled() => cancel_request(handle, shared).await,
        _ = dropped.cancelled() => cancel_request(handle, shared).await,
        result = &mut handle.rx => result.map_err(|error| ClientError::source_error(ClientErrorKind::Transport, ClientPhase::Call, error))?.map_err(ClientError::service),
    }
}

async fn cancel_request(
    handle: rmcp::service::RequestHandle<RoleClient>,
    shared: &Shared,
) -> Result<ServerResult, ClientError> {
    tokio::select! {
        biased;
        _ = shared.service.cancelled() => Err(connection_end(shared)),
        result = handle.cancel(None) => {
            result.map_err(ClientError::service)?;
            Err(cancelled(ClientPhase::Call))
        }
    }
}

fn connection_end(shared: &Shared) -> ClientError {
    shared
        .protocol
        .error(ClientPhase::Call)
        .or_else(|| read_error(&shared.read, ClientPhase::Call))
        .unwrap_or_else(|| {
            if matches!(
                shared.read.termination(),
                Some(ReadTermination::InputClosed)
            ) {
                ClientError::plain(
                    ClientErrorKind::Transport,
                    ClientPhase::Call,
                    "server closed the transport",
                )
            } else {
                cancelled(ClientPhase::Call)
            }
        })
}

pub(super) fn read_error(read: &ReadState, phase: ClientPhase) -> Option<ClientError> {
    match read.termination() {
        Some(ReadTermination::FrameLimitExceeded(error)) => Some(ClientError::source_error(
            ClientErrorKind::FrameLimit,
            phase,
            error,
        )),
        Some(ReadTermination::ReadError(error)) => Some(ClientError::plain(
            ClientErrorKind::Transport,
            phase,
            error.message(),
        )),
        _ => None,
    }
}

pub(super) fn cancelled(phase: ClientPhase) -> ClientError {
    ClientError::plain(
        ClientErrorKind::Cancelled,
        phase,
        "client request cancelled",
    )
}

pub(super) fn closed() -> ClientError {
    ClientError::plain(
        ClientErrorKind::Closed,
        ClientPhase::Call,
        "client admission is closed",
    )
}

pub(super) fn closed_or_error(shared: &Shared) -> ClientError {
    shared
        .protocol
        .error(ClientPhase::Call)
        .or_else(|| read_error(&shared.read, ClientPhase::Call))
        .unwrap_or_else(closed)
}
