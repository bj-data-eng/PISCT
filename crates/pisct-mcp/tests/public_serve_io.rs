use std::future::Future;

use pisct_mcp::{
    Empty, Never, ServeExit, ServerConfig, ServerIdentity, ServerLimits, Shutdown, Tool,
    ToolContext, ToolPolicy,
};

struct Host;

struct Observe;

impl Tool<Host> for Observe {
    const NAME: &'static str = "observe";
    const DESCRIPTION: &'static str = "Proves the public generic-I/O serving seam";
    const POLICY: ToolPolicy = ToolPolicy::READ_ONLY.closed_world();

    type Input = Empty;
    type Success = Empty;
    type Failure = Never;

    fn invoke(
        _host: &Host,
        _input: Self::Input,
        _context: ToolContext,
    ) -> impl Future<Output = Result<Self::Success, Self::Failure>> + Send {
        std::future::ready(Ok(Empty::new()))
    }
}

pisct_mcp::tool_catalog! {
    catalog ExternalCatalog for Host { Observe }
}

#[test]
fn downstream_catalog_binds_at_the_runtime_concurrency_capacity() {
    let identity = ServerIdentity::new("external-host", "0.1.0").expect("valid identity");
    let limits = ServerLimits::new(1, tokio::sync::Semaphore::MAX_PERMITS)
        .expect("the runtime maximum is a valid server limit");

    ExternalCatalog::bind(ServerConfig::new(identity).with_limits(limits), Host)
        .expect("catalog binding must not panic at the supported maximum");
}

#[tokio::test]
async fn downstream_host_can_serve_generic_io() {
    let identity = ServerIdentity::new("external-host", "0.1.0").expect("valid identity");
    let server = ExternalCatalog::bind(ServerConfig::new(identity), Host).expect("valid catalog");

    let exit = server
        .serve_io(tokio::io::empty(), tokio::io::sink(), Shutdown::new())
        .await
        .expect("EOF cleanly stops generic serving");

    assert_eq!(exit, ServeExit::InputClosed);
}
