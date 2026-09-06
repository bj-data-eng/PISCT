use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::io::AsyncWrite;
use tokio_util::{
    sync::{CancellationToken, WaitForCancellationFutureOwned},
    task::task_tracker::TaskTrackerToken,
};

/// RMCP serializes sends behind its transport writer mutex. A backpressured
/// send must release that mutex on client shutdown so transport.close can run.
/// The tracker token also prevents declaring drain complete before backend
/// send-task cancellation has actually released the owned writer.
pub(super) struct CancellableWriter<W> {
    inner: W,
    cancellation: Pin<Box<WaitForCancellationFutureOwned>>,
    _ownership: TaskTrackerToken,
}

impl<W> CancellableWriter<W> {
    pub(super) fn new(
        inner: W,
        cancellation: CancellationToken,
        ownership: TaskTrackerToken,
    ) -> Self {
        Self {
            inner,
            cancellation: Box::pin(cancellation.cancelled_owned()),
            _ownership: ownership,
        }
    }

    fn is_cancelled(&mut self, cx: &mut Context<'_>) -> bool {
        self.cancellation.as_mut().poll(cx).is_ready()
    }
}

fn interrupted<T>() -> Poll<io::Result<T>> {
    Poll::Ready(Err(io::Error::new(
        io::ErrorKind::Interrupted,
        "MCP client transport cancelled",
    )))
}

impl<W: AsyncWrite + Unpin> AsyncWrite for CancellableWriter<W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if this.is_cancelled(cx) {
            return interrupted();
        }
        Pin::new(&mut this.inner).poll_write(cx, bytes)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.is_cancelled(cx) {
            return interrupted();
        }
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.is_cancelled(cx) {
            return interrupted();
        }
        Pin::new(&mut this.inner).poll_shutdown(cx)
    }
}
