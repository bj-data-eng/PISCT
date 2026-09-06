//! Client-only framing preflight using RMCP's exact message codec.
//!
//! RMCP's generic AsyncRwTransport intentionally ignores malformed JSON. An
//! inspection client must instead retain a typed error and close admission.
//! This adapter changes that error policy, not the protocol model or parsing
//! grammar. Valid original bytes still flow to RMCP's lifecycle/correlation.

use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use rmcp::{
    model::ServerJsonRpcMessage,
    transport::async_rw::{JsonRpcMessageCodec, JsonRpcMessageCodecError},
};
use tokio::io::{AsyncBufRead, AsyncRead, BufReader, ReadBuf};
use tokio_util::{bytes::BytesMut, codec::Decoder, sync::CancellationToken};

use super::{ClientError, ClientErrorKind, ClientPhase};

#[derive(Clone, Default)]
pub(super) struct ProtocolState(Arc<Mutex<Option<ClientError>>>);

impl ProtocolState {
    fn fail(&self, error: JsonRpcMessageCodecError) {
        let mut stored = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stored.is_none() {
            *stored = Some(ClientError::source_error(
                ClientErrorKind::Protocol,
                ClientPhase::Call,
                error,
            ));
        }
    }

    pub(super) fn error(&self, phase: ClientPhase) -> Option<ClientError> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .map(|error| error.at_phase(phase))
    }
}

pub(super) struct ValidatedReader<R> {
    // The inner reader already enforces the byte limit before buffering.
    inner: BufReader<R>,
    frame: Vec<u8>,
    offset: usize,
    ready: bool,
    failed: bool,
    state: ProtocolState,
    cancellation: CancellationToken,
}

impl<R: AsyncRead> ValidatedReader<R> {
    pub(super) fn new(inner: R, cancellation: CancellationToken) -> (Self, ProtocolState) {
        let state = ProtocolState::default();
        (
            Self {
                inner: BufReader::new(inner),
                frame: Vec::new(),
                offset: 0,
                ready: false,
                failed: false,
                state: state.clone(),
                cancellation,
            },
            state,
        )
    }

    fn validate(&mut self, eof: bool) -> io::Result<()> {
        // Preserve AsyncRwTransport's empty-line compatibility. All actual
        // messages use RMCP's codec, including BOM/notification handling.
        if self.frame == b"\n" || self.frame == b"\r\n" {
            return Ok(());
        }
        let mut codec = JsonRpcMessageCodec::<ServerJsonRpcMessage>::new();
        let mut bytes = BytesMut::from(self.frame.as_slice());
        let result = if eof {
            codec.decode_eof(&mut bytes)
        } else {
            codec.decode(&mut bytes)
        };
        if let Err(error) = result {
            self.state.fail(error);
            self.failed = true;
            self.cancellation.cancel();
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "malformed MCP server frame",
            ));
        }
        Ok(())
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ValidatedReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if this.failed {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "malformed MCP server frame",
            )));
        }
        loop {
            if this.ready {
                let count = output.remaining().min(this.frame.len() - this.offset);
                output.put_slice(&this.frame[this.offset..this.offset + count]);
                this.offset += count;
                if this.offset == this.frame.len() {
                    this.frame.clear();
                    this.offset = 0;
                    this.ready = false;
                }
                return Poll::Ready(Ok(()));
            }
            let input = match Pin::new(&mut this.inner).poll_fill_buf(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                Poll::Ready(Ok(input)) => input,
            };
            let eof = input.is_empty();
            if eof && this.frame.is_empty() {
                return Poll::Ready(Ok(()));
            }
            let newline = input.iter().position(|byte| *byte == b'\n');
            let count = newline.map_or(input.len(), |position| position + 1);
            this.frame.extend_from_slice(&input[..count]);
            Pin::new(&mut this.inner).consume(count);
            if newline.is_some() || eof {
                if let Err(error) = this.validate(eof) {
                    return Poll::Ready(Err(error));
                }
                this.ready = true;
            }
        }
    }
}
