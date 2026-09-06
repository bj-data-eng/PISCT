use std::{
    fmt, io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::TcpStream,
    time::{Instant, timeout_at},
};

use crate::{
    ErrorKind, Phase, RuntimeLimits, ServeError, authority::Discovery, config::deadline_from,
    protocol,
};

/// An owned authenticated connection to one existing runtime leader.
///
/// This opaque byte stream owns neither the leader nor its authority. Dropping
/// it closes only this connection; it never promotes, reconnects, or replays.
/// Output shutdown half-closes the socket so the caller can still drain input.
/// Leader EOF or an I/O failure terminates this session; a replacement leader
/// requires a fresh [`crate::connect_existing`] call and protocol initialization.
pub struct FollowerConnection {
    stream: TcpStream,
}

impl FollowerConnection {
    pub(crate) const fn new(stream: TcpStream) -> Self {
        Self { stream }
    }
}

impl fmt::Debug for FollowerConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FollowerConnection(..)")
    }
}

pub(crate) enum ConnectionAttempt {
    Unreachable,
    AuthenticationFailed(ServeError),
    Connected(TcpStream),
}

pub(crate) async fn connect_follower(
    discovery: Discovery,
    limits: &RuntimeLimits,
    deadline: Instant,
) -> Result<ConnectionAttempt, ServeError> {
    let connect_deadline =
        deadline_from(Instant::now(), limits.connect_timeout(), Phase::Connect)?.min(deadline);
    let stream = timeout_at(connect_deadline, TcpStream::connect(discovery.endpoint()))
        .await
        .ok()
        .and_then(Result::ok);
    let Some(mut stream) = stream else {
        return Ok(ConnectionAttempt::Unreachable);
    };
    let authentication_deadline = deadline_from(
        Instant::now(),
        limits.authentication_timeout(),
        Phase::Authentication,
    )?
    .min(deadline);
    let generation = *discovery.generation();
    let result = timeout_at(authentication_deadline, async {
        stream
            .write_all(&protocol::encode_request(&generation))
            .await?;
        let mut acknowledgement = [0_u8; protocol::FRAME_LEN];
        tokio::io::AsyncReadExt::read_exact(&mut stream, &mut acknowledgement).await?;
        protocol::verify_acknowledgement(&acknowledgement, &generation).map_err(io::Error::other)
    })
    .await;
    match result {
        Ok(Ok(())) => Ok(ConnectionAttempt::Connected(stream)),
        Ok(Err(error)) => Ok(ConnectionAttempt::AuthenticationFailed(
            ServeError::with_source(
                ErrorKind::Authentication,
                Phase::Authentication,
                "existing leader authentication failed",
                error,
            ),
        )),
        Err(error) => Ok(ConnectionAttempt::AuthenticationFailed(
            ServeError::with_source(
                ErrorKind::Timeout,
                Phase::Authentication,
                "existing leader authentication exceeded its deadline",
                error,
            ),
        )),
    }
}

impl AsyncRead for FollowerConnection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}

impl AsyncWrite for FollowerConnection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(context, buffer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(context, buffers)
    }
}
