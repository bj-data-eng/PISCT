use std::{
    fmt, io,
    num::NonZeroUsize,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

const SCRATCH_BYTES: usize = 8192;

/// Async reader that refuses to expose a newline-delimited frame after its
/// configured byte bound is crossed.
#[derive(Debug)]
pub(crate) struct BoundedReader<R> {
    inner: R,
    bytes_since_newline: usize,
    max_frame_bytes: NonZeroUsize,
    terminal: bool,
    service_token: CancellationToken,
    state: ReadState,
}

impl<R> BoundedReader<R> {
    pub(crate) fn new(
        inner: R,
        max_frame_bytes: NonZeroUsize,
        service_token: CancellationToken,
    ) -> (Self, ReadState) {
        let state = ReadState::new();
        (
            Self {
                inner,
                bytes_since_newline: 0,
                max_frame_bytes,
                terminal: false,
                service_token,
                state: state.clone(),
            },
            state,
        )
    }

    fn frame_too_large(&mut self) -> io::Error {
        self.terminal = true;
        let exceeded = FrameLimitExceeded {
            limit: self.max_frame_bytes,
        };
        self.state
            .set_termination(ReadTermination::FrameLimitExceeded(exceeded));
        self.service_token.cancel();
        io::Error::new(io::ErrorKind::InvalidData, exceeded)
    }
}

impl<R> AsyncRead for BoundedReader<R>
where
    R: AsyncRead + Unpin,
{
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.terminal {
            return Poll::Ready(Err(this.frame_too_large()));
        }
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }

        let mut scratch = [0_u8; SCRATCH_BYTES];
        let writable = output.remaining().min(scratch.len());
        let mut scratch_buffer = ReadBuf::new(&mut scratch[..writable]);
        match Pin::new(&mut this.inner).poll_read(context, &mut scratch_buffer) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => {
                this.state
                    .set_termination(ReadTermination::ReadError(ReadFailure::from(&error)));
                this.service_token.cancel();
                Poll::Ready(Err(error))
            }
            Poll::Ready(Ok(())) => {
                if scratch_buffer.filled().is_empty() {
                    this.state.set_termination(ReadTermination::InputClosed);
                    this.service_token.cancel();
                    return Poll::Ready(Ok(()));
                }

                for byte in scratch_buffer.filled() {
                    if *byte == b'\n' {
                        this.bytes_since_newline = 0;
                    } else if this.bytes_since_newline >= this.max_frame_bytes.get() {
                        return Poll::Ready(Err(this.frame_too_large()));
                    } else {
                        this.bytes_since_newline += 1;
                    }
                }
                output.put_slice(scratch_buffer.filled());
                Poll::Ready(Ok(()))
            }
        }
    }
}

/// Shared terminal state used to recover the cause after RMCP closes its
/// EOF-shaped byte-stream transport.
#[derive(Clone, Debug)]
pub(crate) struct ReadState {
    termination: Arc<Mutex<Option<ReadTermination>>>,
}

impl ReadState {
    fn new() -> Self {
        Self {
            termination: Arc::new(Mutex::new(None)),
        }
    }

    fn set_termination(&self, termination: ReadTermination) {
        let mut stored = self
            .termination
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stored.is_none() {
            *stored = Some(termination);
        }
    }

    pub(crate) fn termination(&self) -> Option<ReadTermination> {
        self.termination
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Why the bounded input reader terminated its owning service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReadTermination {
    InputClosed,
    FrameLimitExceeded(FrameLimitExceeded),
    ReadError(ReadFailure),
}

/// A typed marker for an input frame that crossed its configured byte bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameLimitExceeded {
    limit: NonZeroUsize,
}

impl FrameLimitExceeded {
    pub(crate) const fn limit(self) -> usize {
        self.limit.get()
    }
}

impl fmt::Display for FrameLimitExceeded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "input frame exceeds the configured {}-byte limit",
            self.limit
        )
    }
}

impl std::error::Error for FrameLimitExceeded {}

/// Cloneable diagnostic retained when the underlying reader fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadFailure {
    message: String,
}

impl ReadFailure {
    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl From<&io::Error> for ReadFailure {
    fn from(error: &io::Error) -> Self {
        Self {
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;

    use super::*;

    fn limit(value: usize) -> NonZeroUsize {
        NonZeroUsize::new(value).expect("test limit is positive")
    }

    fn reader(
        input: &'static [u8],
        max_frame_bytes: usize,
    ) -> (BoundedReader<&'static [u8]>, ReadState, CancellationToken) {
        let service_token = CancellationToken::new();
        let (reader, state) =
            BoundedReader::new(input, limit(max_frame_bytes), service_token.clone());
        (reader, state, service_token)
    }

    struct FailingReader;

    impl AsyncRead for FailingReader {
        fn poll_read(
            self: Pin<&mut Self>,
            _context: &mut Context<'_>,
            _output: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Ready(Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "fixture read failure",
            )))
        }
    }

    #[tokio::test]
    async fn accepts_exact_bound_and_records_eof() {
        let input = &b"abcd\nwxyz\n"[..];
        let (mut reader, state, service_token) = reader(input, 4);
        let mut output = Vec::new();

        reader
            .read_to_end(&mut output)
            .await
            .expect("both exact-bound frames are accepted");

        assert_eq!(output, input);
        assert_eq!(state.termination(), Some(ReadTermination::InputClosed));
        assert!(service_token.is_cancelled());
    }

    #[tokio::test]
    async fn rejects_first_byte_past_bound_across_reads() {
        let input = &b"abcde\n"[..];
        let (mut reader, state, service_token) = reader(input, 4);
        let mut first = [0_u8; 2];
        let mut second = [0_u8; 2];
        let mut overflow = [0_u8; 1];

        reader
            .read_exact(&mut first)
            .await
            .expect("first in-bound bytes");
        reader
            .read_exact(&mut second)
            .await
            .expect("remaining in-bound bytes");
        let error = reader
            .read_exact(&mut overflow)
            .await
            .expect_err("fifth byte crosses the frame bound");

        assert_eq!(first, *b"ab");
        assert_eq!(second, *b"cd");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            state.termination(),
            Some(ReadTermination::FrameLimitExceeded(FrameLimitExceeded {
                limit: limit(4)
            }))
        );
        assert!(service_token.is_cancelled());
    }

    #[tokio::test]
    async fn oversized_chunk_is_not_exposed() {
        let input = &b"abcde\n"[..];
        let (mut reader, state, service_token) = reader(input, 4);
        let mut output = Vec::new();

        let error = reader
            .read_to_end(&mut output)
            .await
            .expect_err("oversized frame is terminal");

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(output.is_empty());
        let Some(ReadTermination::FrameLimitExceeded(exceeded)) = state.termination() else {
            panic!("expected frame-limit termination")
        };
        assert_eq!(exceeded.limit(), 4);
        assert!(service_token.is_cancelled());
    }

    #[tokio::test]
    async fn carriage_return_counts_toward_the_bound() {
        let input = &b"abcd\r\n"[..];
        let (mut reader, state, service_token) = reader(input, 4);
        let mut output = Vec::new();

        reader
            .read_to_end(&mut output)
            .await
            .expect_err("carriage return is a byte before the delimiter");

        assert!(output.is_empty());
        assert!(matches!(
            state.termination(),
            Some(ReadTermination::FrameLimitExceeded(_))
        ));
        assert!(service_token.is_cancelled());
    }

    #[tokio::test]
    async fn retains_underlying_read_failure_and_cancels_service() {
        let service_token = CancellationToken::new();
        let (mut reader, state) =
            BoundedReader::new(FailingReader, limit(4), service_token.clone());
        let mut output = [0_u8; 1];

        let error = reader
            .read_exact(&mut output)
            .await
            .expect_err("fixture reader fails");

        assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
        let Some(ReadTermination::ReadError(failure)) = state.termination() else {
            panic!("expected read-error termination")
        };
        assert_eq!(failure.message(), "fixture read failure");
        assert!(service_token.is_cancelled());
    }
}
