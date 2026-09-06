# pisct-runtime

`pisct-runtime` is a library-only asynchronous kernel for local single-owner
election, authenticated follower routing, and owned shutdown. It is deliberately
independent of PISCT coordination, persistence, MCP, and process-management
semantics.

An application supplies an absolute authority base path. The crate derives
owner-only `.runtime.lock` and `.runtime.json` sidecars from that path; it never
opens or interprets the base path itself. On Unix, the containing directory must
not be writable by group or others. On Windows, the authority must be a strict
descendant of canonical `LOCALAPPDATA`, whose normal user-local ACL protection is
a deployment precondition.

The caller owns the Tokio runtime. This crate never constructs a nested runtime.
When a leader exits, connected followers terminate. A later process may acquire
the released lease and become a fresh leader; live follower promotion and request
replay are intentionally out of scope.

Applications construct an [`AuthorityPath`], optionally replace the validated
[`RuntimeLimits`] on [`RuntimeConfig`], and pass a consuming [`HostFactory`] to
[`Runtime::new`]. Calling `serve_io` or `serve_stdio` performs discovery and
election. Only the elected leader invokes the factory. Its [`Host`] receives the
same role-neutral [`Session`] type for the leader's direct stream and every
authenticated follower stream. A cloneable [`Shutdown`] requests the owned
admission, session, host-cleanup, and authority-release sequence.

Attach-only clients instead call [`connect_existing`] with a [`RuntimeConfig`]
and a cancellation future. This path reads the existing authenticated discovery
state but never elects, claims a lease, writes sidecars, invokes a host factory,
opens the authority base path, or starts another process. It returns an opaque
[`FollowerConnection`] implementing Tokio `AsyncRead` and `AsyncWrite`, suitable
for the caller's existing protocol client. The connection is not a read-only
authorization role: the host still owns all application capabilities.

The existing election timeout bounds attachment convergence, with the same
per-attempt connect/authentication deadlines and retry interval. Absent, stale,
or temporarily unreachable discovery becomes `ErrorKind::Unavailable` at that
deadline; invalid discovery records fail closed as `ErrorKind::Authority`.
Failed authentication instead returns `ErrorKind::Authentication`, or
`ErrorKind::Timeout` for an expired handshake, with `Phase::Authentication`.
An explicit cancellation future resolves attachment as `ErrorKind::Cancelled`.
Outstanding read-only blocking discovery work is drained before return; if the
attachment future is dropped, a runtime-owned reaper retains that work. Keep the
caller-owned Tokio runtime alive for cleanup. Cancellation governs attachment
only, not the subsequently returned stream.

Dropping an established connection closes only that client. Output shutdown
half-closes the socket so the client can drain the host's remaining output.
Leader EOF or transport failure ends the connection. Reconnecting requires a
new explicit attachment and fresh application-protocol initialization; there is
no leader promotion, request replay, or automatic process startup.

[`AuthorityPath`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.AuthorityPath.html
[`RuntimeLimits`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.RuntimeLimits.html
[`RuntimeConfig`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.RuntimeConfig.html
[`HostFactory`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/trait.HostFactory.html
[`Runtime::new`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.Runtime.html#method.new
[`Host`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/trait.Host.html
[`Session`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.Session.html
[`Shutdown`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.Shutdown.html
[`connect_existing`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/fn.connect_existing.html
[`FollowerConnection`]: https://docs.rs/pisct-runtime/latest/pisct_runtime/struct.FollowerConnection.html
