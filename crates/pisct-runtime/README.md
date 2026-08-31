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
