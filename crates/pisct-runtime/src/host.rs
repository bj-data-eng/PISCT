use std::{error::Error, fmt, future::Future};

use crate::{AuthorityPath, Cancellation, Session};

/// The elected role used to serve the caller's direct byte stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// This process owns the authority lease and hosts all sessions.
    Leader,
    /// This process is connected to the published local leader.
    Follower,
}

/// Why an elected leader is closing its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShutdownReason {
    /// A caller used the explicit shutdown capability.
    Requested,
    /// The leader's direct session completed successfully.
    DirectSessionCompleted,
    /// The leader's direct session or runtime failed.
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServeExitKind {
    SessionCompleted,
    ShutdownRequested,
}

/// Successful completion of one runtime serving operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServeExit {
    kind: ServeExitKind,
    role: Option<Role>,
}

impl ServeExit {
    pub(crate) const fn session_completed(role: Role) -> Self {
        Self {
            kind: ServeExitKind::SessionCompleted,
            role: Some(role),
        }
    }

    pub(crate) const fn shutdown_requested(role: Option<Role>) -> Self {
        Self {
            kind: ServeExitKind::ShutdownRequested,
            role,
        }
    }

    /// Returns the elected role, or `None` when shutdown preceded election.
    #[must_use]
    pub const fn role(self) -> Option<Role> {
        self.role
    }

    /// Returns whether the caller's direct session completed normally.
    #[must_use]
    pub const fn is_session_completed(self) -> bool {
        matches!(self.kind, ServeExitKind::SessionCompleted)
    }

    /// Returns whether explicit shutdown completed.
    #[must_use]
    pub const fn is_shutdown_requested(self) -> bool {
        matches!(self.kind, ServeExitKind::ShutdownRequested)
    }
}

/// Role-neutral context supplied only to the elected leader's factory.
#[derive(Clone)]
pub struct LeaderContext {
    authority: AuthorityPath,
    cancellation: Cancellation,
}

impl LeaderContext {
    pub(crate) const fn new(authority: AuthorityPath, cancellation: Cancellation) -> Self {
        Self {
            authority,
            cancellation,
        }
    }

    /// Returns the normalized authority selector owned by this leader.
    #[must_use]
    pub const fn authority_path(&self) -> &AuthorityPath {
        &self.authority
    }

    /// Returns a read-only view of leader shutdown.
    #[must_use]
    pub fn cancellation(&self) -> Cancellation {
        self.cancellation.clone()
    }
}

impl fmt::Debug for LeaderContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LeaderContext")
            .field("authority", &self.authority)
            .field("cancellation", &self.cancellation)
            .finish()
    }
}

/// Lazily constructs the application host after local authority is acquired.
///
/// Implementations and their returned futures must be owned, thread-safe
/// runtime work. A factory that captures thread-local state is rejected:
///
/// ```compile_fail
/// use std::{convert::Infallible, rc::Rc};
/// use pisct_runtime::{Host, HostFactory, LeaderContext, Session, ShutdownReason};
///
/// struct LocalFactory(Rc<()>);
/// struct LocalHost;
///
/// impl HostFactory for LocalFactory {
///     type Host = LocalHost;
///     type Error = Infallible;
///
///     async fn open(self, _: LeaderContext) -> Result<Self::Host, Self::Error> {
///         Ok(LocalHost)
///     }
/// }
///
/// impl Host for LocalHost {
///     type Error = Infallible;
///
///     async fn serve_session(&self, _: Session) -> Result<(), Self::Error> { Ok(()) }
///     fn observe_peer_failure(&self, _: Self::Error) {}
///     fn shutdown(
///         &mut self,
///         _: ShutdownReason,
///     ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
///         std::future::ready(Ok(()))
///     }
/// }
/// ```
pub trait HostFactory: Send + Sized + 'static {
    /// Concrete host shared by the leader's direct and authenticated sessions.
    type Host: Host;
    /// Factory failure retained as the source of a stable runtime error.
    type Error: Error + Send + Sync + 'static;

    /// Consumes the factory and opens the elected leader's host.
    fn open(
        self,
        context: LeaderContext,
    ) -> impl Future<Output = Result<Self::Host, Self::Error>> + Send + 'static;
}

/// Application behavior hosted behind the local leader/follower transport.
///
/// Session futures must be `Send`; capturing thread-local state is rejected:
///
/// ```compile_fail
/// use std::{convert::Infallible, future::Future, rc::Rc};
/// use pisct_runtime::{Host, Session, ShutdownReason};
///
/// struct NonSendSession;
///
/// impl Host for NonSendSession {
///     type Error = Infallible;
///
///     fn serve_session(
///         &self,
///         _: Session,
///     ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_ {
///         let local = Rc::new(());
///         async move { drop(local); Ok(()) }
///     }
///
///     fn observe_peer_failure(&self, _: Self::Error) {}
///
///     fn shutdown(
///         &mut self,
///         _: ShutdownReason,
///     ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
///         std::future::ready(Ok(()))
///     }
/// }
/// ```
///
/// Shutdown futures must own their state so the runtime can retain the host
/// independently when cleanup cannot be proven:
///
/// ```compile_fail
/// use std::{convert::Infallible, future::Future};
/// use pisct_runtime::{Host, Session, ShutdownReason};
///
/// struct BorrowedShutdown;
///
/// impl Host for BorrowedShutdown {
///     type Error = Infallible;
///
///     async fn serve_session(&self, _: Session) -> Result<(), Self::Error> { Ok(()) }
///     fn observe_peer_failure(&self, _: Self::Error) {}
///
///     fn shutdown(
///         &mut self,
///         _: ShutdownReason,
///     ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
///         async move { let _ = &*self; Ok(()) }
///     }
/// }
/// ```
pub trait Host: Send + Sync + Sized + 'static {
    /// Session and shutdown failure retained by the runtime.
    type Error: Error + Send + Sync + 'static;

    /// Serves one role-neutral direct or authenticated follower session.
    fn serve_session(
        &self,
        session: Session,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + '_;

    /// Observes a nonfatal authenticated follower-session failure.
    fn observe_peer_failure(&self, error: Self::Error);

    /// Performs application cleanup after admission and all sessions close.
    ///
    /// The returned future must own everything it needs. This lets the runtime
    /// retain the host itself if construction, polling, or completion fails.
    fn shutdown(
        &mut self,
        reason: ShutdownReason,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static;
}
