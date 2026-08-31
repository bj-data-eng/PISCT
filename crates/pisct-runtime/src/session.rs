use std::{
    fmt,
    future::Future,
    io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_util::sync::CancellationToken;

/// A read-only view of runtime-owned session cancellation.
#[derive(Clone)]
pub struct Cancellation {
    token: CancellationToken,
}

impl Cancellation {
    pub(crate) const fn new(token: CancellationToken) -> Self {
        Self { token }
    }

    /// Returns whether cancellation has already been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Resolves when the runtime requests cancellation.
    pub fn cancelled(&self) -> impl Future<Output = ()> + Send + '_ {
        self.token.cancelled()
    }
}

impl fmt::Debug for Cancellation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Cancellation")
            .field("is_cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}

/// The asynchronous input half of one opaque host session.
pub struct SessionReader {
    inner: Pin<Box<dyn AsyncRead + Send + 'static>>,
}

impl SessionReader {
    pub(crate) fn new(reader: impl AsyncRead + Send + 'static) -> Self {
        Self {
            inner: Box::pin(reader),
        }
    }
}

impl fmt::Debug for SessionReader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionReader(..)")
    }
}

impl AsyncRead for SessionReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.inner.as_mut().poll_read(context, buffer)
    }
}

/// The asynchronous output half of one opaque host session.
pub struct SessionWriter {
    inner: Pin<Box<dyn AsyncWrite + Send + 'static>>,
}

impl SessionWriter {
    pub(crate) fn new(writer: impl AsyncWrite + Send + 'static) -> Self {
        Self {
            inner: Box::pin(writer),
        }
    }
}

impl fmt::Debug for SessionWriter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionWriter(..)")
    }
}

impl AsyncWrite for SessionWriter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.inner.as_mut().poll_write(context, buffer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.inner.as_mut().poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.inner.as_mut().poll_shutdown(context)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.inner.as_mut().poll_write_vectored(context, buffers)
    }
}

/// One role-neutral, full-duplex host session.
#[derive(Debug)]
pub struct Session {
    reader: SessionReader,
    writer: SessionWriter,
    cancellation: Cancellation,
}

impl Session {
    pub(crate) fn new(
        reader: impl AsyncRead + Send + 'static,
        writer: impl AsyncWrite + Send + 'static,
        cancellation: Cancellation,
    ) -> Self {
        Self {
            reader: SessionReader::new(reader),
            writer: SessionWriter::new(writer),
            cancellation,
        }
    }

    /// Separates the session into its input, output, and cancellation handles.
    #[must_use]
    pub fn into_parts(self) -> (SessionReader, SessionWriter, Cancellation) {
        (self.reader, self.writer, self.cancellation)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_util::sync::CancellationToken;

    use super::{Cancellation, Session};

    #[test]
    fn opaque_session_preserves_io_and_read_only_cancellation() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        runtime.block_on(async {
            let (host_side, mut peer_side) = tokio::io::duplex(64);
            let (reader, writer) = tokio::io::split(host_side);
            let token = CancellationToken::new();
            let cancellation = Cancellation::new(token.clone());
            let session = Session::new(reader, writer, cancellation.clone());
            let (mut reader, mut writer, observed) = session.into_parts();

            peer_side.write_all(b"request").await.expect("peer write");
            let mut request = [0_u8; 7];
            reader.read_exact(&mut request).await.expect("host read");
            assert_eq!(&request, b"request");

            writer.write_all(b"reply").await.expect("host write");
            writer.flush().await.expect("host flush");
            let mut reply = [0_u8; 5];
            peer_side.read_exact(&mut reply).await.expect("peer read");
            assert_eq!(&reply, b"reply");

            assert!(!observed.is_cancelled());
            token.cancel();
            observed.cancelled().await;
            assert!(cancellation.is_cancelled());
        });
    }
}
