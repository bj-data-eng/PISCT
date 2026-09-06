use std::{error::Error, fmt, sync::Arc};

/// Stable client failure classification independent of the protocol backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ClientErrorKind {
    /// Caller arguments cannot form a typed object-root tool request.
    InvalidInput,
    /// A protocol response or result representation is incompatible.
    Protocol,
    /// The server and client do not support the same modern protocol.
    UnsupportedProtocol,
    /// The transport ended or failed.
    Transport,
    /// One incoming frame exceeded the configured byte limit.
    FrameLimit,
    /// The configured concurrent-request limit is full.
    Busy,
    /// This request or client was explicitly cancelled.
    Cancelled,
    /// The client has closed admission.
    Closed,
    /// An owned protocol task failed to join.
    Runtime,
}

/// Client operation in which a failure occurred.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientPhase {
    Discover,
    Call,
    Shutdown,
}

/// A typed error with an optional original source and JSON-RPC error code.
#[derive(Clone, Debug)]
pub struct ClientError {
    kind: ClientErrorKind,
    phase: ClientPhase,
    message: String,
    code: Option<i32>,
    source: Option<Arc<dyn Error + Send + Sync>>,
}

impl ClientError {
    pub(super) fn at_phase(mut self, phase: ClientPhase) -> Self {
        self.phase = phase;
        self
    }
    /// Stable failure classification.
    #[must_use]
    pub fn kind(&self) -> ClientErrorKind {
        self.kind
    }
    /// Operation that failed.
    #[must_use]
    pub fn phase(&self) -> ClientPhase {
        self.phase
    }
    /// Original JSON-RPC code, when the peer returned a protocol error.
    #[must_use]
    pub fn protocol_code(&self) -> Option<i32> {
        self.code
    }
    pub(super) fn plain(
        kind: ClientErrorKind,
        phase: ClientPhase,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            phase,
            message: message.into(),
            code: None,
            source: None,
        }
    }

    pub(super) fn source_error<E>(kind: ClientErrorKind, phase: ClientPhase, source: E) -> Self
    where
        E: Error + Send + Sync + 'static,
    {
        Self {
            kind,
            phase,
            message: source.to_string(),
            code: None,
            source: Some(Arc::new(source)),
        }
    }

    pub(super) fn startup(source: rmcp::service::ClientInitializeError) -> Self {
        use rmcp::service::ClientInitializeError as E;
        let (kind, code) = match &source {
            E::NoCompatibleProtocolVersion { .. } | E::NoPreferredProtocolVersion => {
                (ClientErrorKind::UnsupportedProtocol, None)
            }
            E::JsonRpcError(error) => (ClientErrorKind::Protocol, Some(error.code.0)),
            E::Cancelled => (ClientErrorKind::Cancelled, None),
            E::ConnectionClosed(_) | E::TransportError { .. } => (ClientErrorKind::Transport, None),
            _ => (ClientErrorKind::Protocol, None),
        };
        let mut result = Self::source_error(kind, ClientPhase::Discover, source);
        result.code = code;
        result
    }

    pub(super) fn service(source: rmcp::service::ServiceError) -> Self {
        use rmcp::service::ServiceError as E;
        let (kind, code) = match &source {
            E::McpError(error) => (ClientErrorKind::Protocol, Some(error.code.0)),
            E::TransportSend(_) | E::TransportClosed => (ClientErrorKind::Transport, None),
            E::Cancelled { .. } => (ClientErrorKind::Cancelled, None),
            _ => (ClientErrorKind::Protocol, None),
        };
        let mut result = Self::source_error(kind, ClientPhase::Call, source);
        result.code = code;
        result
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl Error for ClientError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_ref()
            .map(|error| error.as_ref() as &(dyn Error + 'static))
    }
}
