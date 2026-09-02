use std::{borrow::Cow, fmt, future::Future, marker::PhantomData, sync::Arc};

use rmcp::{
    ServerHandler,
    model::{
        CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ClientRequest,
        DiscoverResult, ErrorCode, ErrorData, Implementation, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerInfo, Tool,
        ToolsCapability,
    },
    service::{
        NotificationContext, QuitReason, RequestContext, RoleServer, Service, ServiceRole,
        serve_directly_with_ct,
    },
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Semaphore,
};

use crate::{
    catalog::{Catalog, CatalogBuildError, DispatchError, DispatchResult, ToolDescriptor},
    config::{BuildError, ServerConfig},
    model::{ClientIdentity, RequestId, ToolContext},
    shutdown::{ServeExit, Shutdown},
    transport::{BoundedReader, ReadTermination},
};

const CACHE_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
const SUPPORTED_PROTOCOLS: &[ProtocolVersion] = &[ProtocolVersion::V_2026_07_28];

/// A bound, immutable tool catalog and its host.
pub struct Server<Host, CatalogType> {
    config: ServerConfig,
    host: Arc<Host>,
    tools: Arc<[Tool]>,
    concurrency: Arc<Semaphore>,
    concurrency_limit: usize,
    _catalog: PhantomData<fn() -> CatalogType>,
}

impl<Host, CatalogType> Server<Host, CatalogType>
where
    Host: Send + Sync + 'static,
    CatalogType: Catalog<Host>,
{
    /// Binds a catalog to its immutable configuration and host.
    ///
    /// This method is public for expansion by [`crate::tool_catalog!`]. Prefer
    /// calling the generated catalog's `bind` method directly.
    #[doc(hidden)]
    pub fn bind(config: ServerConfig, host: Host) -> Result<Self, BuildError> {
        let descriptors = CatalogType::descriptors().map_err(catalog_build_error)?;
        let tools = descriptors
            .into_iter()
            .map(tool_from_descriptor)
            .collect::<Vec<_>>()
            .into();
        let concurrency_limit = config.limits().max_concurrent_calls();
        let concurrency = Arc::new(Semaphore::new(concurrency_limit));

        Ok(Self {
            config,
            host: Arc::new(host),
            tools,
            concurrency,
            concurrency_limit,
            _catalog: PhantomData,
        })
    }

    /// Serves newline-delimited MCP messages over this process's standard I/O.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the input frame limit is crossed, the input
    /// reader fails, or RMCP's owned service task cannot be joined.
    pub async fn serve_stdio(self, shutdown: Shutdown) -> Result<ServeExit, ServeError> {
        self.serve_io(tokio::io::stdin(), tokio::io::stdout(), shutdown)
            .await
    }

    /// Serves newline-delimited MCP messages over a caller-owned asynchronous
    /// input and output pair.
    ///
    /// This is the transport-neutral host seam. The reader and writer may be
    /// unrelated halves of a local runtime session; full-duplex behavior does
    /// not require a single combined stream.
    ///
    /// # Errors
    ///
    /// Returns a typed error when the input frame limit is crossed, the input
    /// reader fails, or RMCP's owned service task cannot be joined.
    pub async fn serve_io<Reader, Writer>(
        self,
        reader: Reader,
        writer: Writer,
        shutdown: Shutdown,
    ) -> Result<ServeExit, ServeError>
    where
        Reader: AsyncRead + Send + Unpin + 'static,
        Writer: AsyncWrite + Send + Unpin + 'static,
    {
        let service_token = shutdown.token().child_token();
        let (reader, read_state) = BoundedReader::new(
            reader,
            self.config.limits().frame_limit(),
            service_token.clone(),
        );
        let service = ModernService(KernelHandler(self));
        let running = serve_directly_with_ct::<RoleServer, _, _, _, _>(
            service,
            (reader, writer),
            None,
            service_token,
        );
        let quit_reason = running
            .waiting()
            .await
            .map_err(|error| ServeError::Runtime {
                message: error.to_string(),
            })?;

        let input_closed = match read_state.termination() {
            Some(ReadTermination::InputClosed) => true,
            Some(ReadTermination::FrameLimitExceeded(exceeded)) => {
                return Err(ServeError::InputFrameTooLarge {
                    limit: exceeded.limit(),
                });
            }
            Some(ReadTermination::ReadError(failure)) => {
                return Err(ServeError::TransportRead {
                    message: failure.message().to_owned(),
                });
            }
            None => false,
        };
        if shutdown.is_cancelled() {
            return Ok(ServeExit::ShutdownRequested);
        }
        if input_closed {
            return Ok(ServeExit::InputClosed);
        }

        match quit_reason {
            QuitReason::Closed => Ok(ServeExit::InputClosed),
            QuitReason::Cancelled => Ok(ServeExit::InputClosed),
            QuitReason::JoinError(error) => Err(ServeError::Runtime {
                message: error.to_string(),
            }),
            _ => Err(ServeError::Runtime {
                message: "MCP service stopped for an unknown reason".to_owned(),
            }),
        }
    }

    fn protocol_info(&self) -> ServerInfo {
        let mut capabilities = ServerCapabilities::builder().enable_tools().build();
        let mut tools = ToolsCapability::default();
        tools.list_changed = Some(false);
        capabilities.tools = Some(tools);

        let identity = self.config.identity();
        let mut info = ServerInfo::default();
        info.protocol_version = ProtocolVersion::V_2026_07_28;
        info.capabilities = capabilities;
        info.server_info = Implementation::new(identity.name(), identity.version());
        info.instructions = self.config.instructions().map(str::to_owned);
        info
    }

    fn discovery(&self) -> DiscoverResult {
        DiscoverResult::from_server_info(SUPPORTED_PROTOCOLS.to_vec(), self.protocol_info())
            .with_ttl_ms(CACHE_TTL_MS)
            .with_cache_scope(CacheScope::Public)
    }

    fn listed_tools(&self) -> ListToolsResult {
        ListToolsResult::with_all_items(self.tools.to_vec())
            .with_ttl_ms(CACHE_TTL_MS)
            .with_cache_scope(CacheScope::Public)
    }

    async fn invoke(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.input_responses.is_some() || request.request_state.is_some() {
            return Err(ErrorData::invalid_params(
                "multi-round tool requests are not supported",
                None,
            ));
        }

        let name = request.name.into_owned();
        if !CatalogType::entries()
            .iter()
            .any(|entry| entry.name == name)
        {
            return Err(ErrorData::invalid_params("tool not found", None));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let cancellation = context.ct.clone();
        let tool_context = tool_context(context);
        let permit = self
            .concurrency
            .clone()
            .try_acquire_owned()
            .map_err(|_| server_busy(self.concurrency_limit))?;
        let invocation = CatalogType::dispatch(self.host.as_ref(), &name, arguments, tool_context)
            .map_err(|_| ErrorData::invalid_params("tool not found", None))?;

        let result = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                drop(permit);
                return Err(ErrorData::internal_error("request cancelled", None));
            }
            result = invocation => result,
        };
        drop(permit);

        let (structured_content, is_error) = match result {
            Ok(DispatchResult::Success(value)) => (value, false),
            Ok(DispatchResult::Failure(value)) => (value, true),
            Err(DispatchError::Arguments(error)) => {
                return Err(ErrorData::invalid_params(
                    format!("invalid tool arguments: {error}"),
                    None,
                ));
            }
            Err(DispatchError::Serialization(error)) => {
                return Err(ErrorData::internal_error(
                    format!("tool result serialization failed: {error}"),
                    None,
                ));
            }
        };

        let mut response = CallToolResult::default();
        response.structured_content = Some(structured_content);
        response.is_error = Some(is_error);
        Ok(CallToolResponse::Complete(response))
    }
}

/// The private RMCP adapter around the public protocol-neutral server value.
struct KernelHandler<Host, CatalogType>(Server<Host, CatalogType>);

impl<Host, CatalogType> ServerHandler for KernelHandler<Host, CatalogType>
where
    Host: Send + Sync + 'static,
    CatalogType: Catalog<Host>,
{
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(SUPPORTED_PROTOCOLS)
    }

    fn discover(
        &self,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<DiscoverResult, ErrorData>> + Send + '_ {
        std::future::ready(Ok(self.0.discovery()))
    }

    fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        let result = if request.and_then(|request| request.cursor).is_some() {
            Err(ErrorData::invalid_params(
                "pagination cursors are not supported",
                None,
            ))
        } else {
            Ok(self.0.listed_tools())
        };
        std::future::ready(result)
    }

    fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<CallToolResponse, ErrorData>> + Send + '_ {
        self.0.invoke(request, context)
    }

    fn get_info(&self) -> ServerInfo {
        self.0.protocol_info()
    }
}

/// A direct-mode RMCP service that applies the modern stateless lifecycle to
/// every request before RMCP's server handler performs method dispatch.
struct ModernService<Host, CatalogType>(KernelHandler<Host, CatalogType>);

impl<Host, CatalogType> Service<RoleServer> for ModernService<Host, CatalogType>
where
    Host: Send + Sync + 'static,
    CatalogType: Catalog<Host>,
{
    async fn handle_request(
        &self,
        request: <RoleServer as ServiceRole>::PeerReq,
        context: RequestContext<RoleServer>,
    ) -> Result<<RoleServer as ServiceRole>::Resp, ErrorData> {
        if !matches!(
            request,
            ClientRequest::DiscoverRequest(_)
                | ClientRequest::ListToolsRequest(_)
                | ClientRequest::CallToolRequest(_)
        ) {
            return Err(method_not_found(request.method()));
        }
        validate_modern_metadata(&context)?;
        Service::<RoleServer>::handle_request(&self.0, request, context).await
    }

    fn handle_notification(
        &self,
        notification: <RoleServer as ServiceRole>::PeerNot,
        context: NotificationContext<RoleServer>,
    ) -> impl Future<Output = Result<(), ErrorData>> + Send + '_ {
        Service::<RoleServer>::handle_notification(&self.0, notification, context)
    }

    fn get_info(&self) -> <RoleServer as ServiceRole>::Info {
        self.0.0.protocol_info()
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(SUPPORTED_PROTOCOLS)
    }
}

fn validate_modern_metadata(context: &RequestContext<RoleServer>) -> Result<(), ErrorData> {
    const CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
    const LOG_LEVEL: &str = "io.modelcontextprotocol/logLevel";
    const PROGRESS_TOKEN: &str = "progressToken";

    let missing = context
        .meta
        .missing_required_keys(&ProtocolVersion::V_2026_07_28);
    if !missing.is_empty() {
        return Err(ErrorData::invalid_params(
            format!(
                "request _meta is missing or has malformed required fields: {}",
                missing.join(", ")
            ),
            None,
        ));
    }

    let requested = context
        .meta
        .protocol_version()
        .expect("required protocol metadata was validated");
    if requested != ProtocolVersion::V_2026_07_28 {
        return Err(ErrorData::unsupported_protocol_version(
            requested,
            SUPPORTED_PROTOCOLS,
        ));
    }
    if context.meta.contains_key(CLIENT_INFO) && context.meta.client_info().is_none() {
        return Err(malformed_metadata(CLIENT_INFO));
    }
    if context.meta.contains_key(LOG_LEVEL) && context.meta.log_level().is_none() {
        return Err(malformed_metadata(LOG_LEVEL));
    }
    if context.meta.contains_key(PROGRESS_TOKEN) && context.meta.get_progress_token().is_none() {
        return Err(malformed_metadata(PROGRESS_TOKEN));
    }
    Ok(())
}

fn malformed_metadata(field: &'static str) -> ErrorData {
    ErrorData::invalid_params(format!("request _meta field `{field}` is malformed"), None)
}

fn tool_context(context: RequestContext<RoleServer>) -> ToolContext {
    let client = context.client_info().map(ClientIdentity::from_rmcp);
    let metadata = context
        .meta
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    ToolContext::new(
        context.ct,
        RequestId::from_rmcp(context.id),
        client,
        metadata,
    )
}

fn method_not_found(method: &str) -> ErrorData {
    ErrorData::new(ErrorCode::METHOD_NOT_FOUND, method.to_owned(), None)
}

fn server_busy(limit: usize) -> ErrorData {
    ErrorData::new(
        ErrorCode(-32_000),
        "server busy",
        Some(json!({
            "kind": "server_busy",
            "retryable": true,
            "limit": limit,
        })),
    )
}

fn tool_from_descriptor(descriptor: ToolDescriptor) -> Tool {
    let mut tool = Tool::new_with_raw(
        descriptor.name,
        Some(descriptor.description),
        descriptor.input_schema,
    );
    tool.title = descriptor.title;
    tool.output_schema = Some(descriptor.output_schema);
    tool.annotations = Some(descriptor.annotations);
    tool
}

fn catalog_build_error(error: CatalogBuildError) -> BuildError {
    match error {
        CatalogBuildError::InvalidToolName { tool } => BuildError::InvalidToolName { tool },
        CatalogBuildError::DuplicateToolName { tool } => BuildError::DuplicateToolName { tool },
        CatalogBuildError::ContradictoryToolPolicy { tool } => {
            BuildError::ContradictoryToolPolicy { tool }
        }
        CatalogBuildError::InputSchemaNotObject { tool, actual } => {
            let reason = actual.map_or_else(
                || "expected object root, found no root type".to_owned(),
                |actual| format!("expected object root, found {actual}"),
            );
            BuildError::InvalidInputSchema { tool, reason }
        }
    }
}

/// A terminal failure while serving MCP requests.
#[derive(Debug)]
#[non_exhaustive]
pub enum ServeError {
    /// One newline-delimited input frame crossed the configured byte limit.
    InputFrameTooLarge {
        /// The configured limit in bytes.
        limit: usize,
    },
    /// The underlying input reader failed.
    TransportRead {
        /// The reader's safe diagnostic.
        message: String,
    },
    /// RMCP's owned runtime task failed.
    Runtime {
        /// The join failure's diagnostic.
        message: String,
    },
}

impl fmt::Display for ServeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputFrameTooLarge { limit } => {
                write!(
                    formatter,
                    "input frame exceeds the configured {limit}-byte limit"
                )
            }
            Self::TransportRead { message } => {
                write!(formatter, "input transport failed: {message}")
            }
            Self::Runtime { message } => write!(formatter, "MCP runtime failed: {message}"),
        }
    }
}

impl std::error::Error for ServeError {}

#[cfg(test)]
mod wire_tests {
    use std::{
        collections::BTreeMap,
        future::Future,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, duplex},
        sync::Notify,
        task::JoinHandle,
        time::{sleep, timeout},
    };

    use super::{ServeError, Server};
    use crate::{
        ServeExit, ServerConfig, ServerIdentity, ServerLimits, Shutdown, Tool, ToolContext,
        ToolPolicy,
    };

    const IO_TIMEOUT: Duration = Duration::from_secs(2);
    const NO_RESPONSE_WINDOW: Duration = Duration::from_millis(100);

    #[derive(Clone, Default)]
    struct TestHost {
        state: Arc<TestState>,
    }

    #[derive(Default)]
    struct TestState {
        invocations: AtomicUsize,
        blocking_started: AtomicUsize,
        blocking_dropped: AtomicUsize,
        release: Notify,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct ObserveInput {
        payload: NestedPayload,
        fail: bool,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct NestedPayload {
        value: String,
    }

    #[derive(JsonSchema, Serialize)]
    struct ObserveSuccess {
        echoed: String,
        request_id: String,
        client_name: Option<String>,
        metadata: BTreeMap<String, Value>,
    }

    #[derive(JsonSchema, Serialize)]
    struct TestFailure {
        kind: String,
    }

    struct Observe;

    impl Tool<TestHost> for Observe {
        const NAME: &'static str = "a.observe";
        const TITLE: Option<&'static str> = Some("Observe request context");
        const DESCRIPTION: &'static str = "Returns typed input and opaque request context";
        const POLICY: ToolPolicy = ToolPolicy::READ_ONLY.closed_world();

        type Input = ObserveInput;
        type Success = ObserveSuccess;
        type Failure = TestFailure;

        fn invoke(
            host: &TestHost,
            input: Self::Input,
            context: ToolContext,
        ) -> impl Future<Output = Result<Self::Success, Self::Failure>> + Send {
            host.state.invocations.fetch_add(1, Ordering::SeqCst);
            let result = if input.fail {
                Err(TestFailure {
                    kind: "semantic_rejection".to_owned(),
                })
            } else {
                Ok(ObserveSuccess {
                    echoed: input.payload.value,
                    request_id: context.request_id().to_string(),
                    client_name: context.client().map(|client| client.name().to_owned()),
                    metadata: context.custom_metadata().clone(),
                })
            };
            std::future::ready(result)
        }
    }

    struct Blocking;

    impl Tool<TestHost> for Blocking {
        const NAME: &'static str = "m.block";
        const DESCRIPTION: &'static str = "Blocks until released by the test host";
        const POLICY: ToolPolicy = ToolPolicy::READ_ONLY.closed_world();

        type Input = crate::Empty;
        type Success = crate::Empty;
        type Failure = crate::Never;

        fn invoke(
            host: &TestHost,
            _input: Self::Input,
            _context: ToolContext,
        ) -> impl Future<Output = Result<Self::Success, Self::Failure>> + Send {
            let state = Arc::clone(&host.state);
            async move {
                state.invocations.fetch_add(1, Ordering::SeqCst);
                state.blocking_started.fetch_add(1, Ordering::SeqCst);
                let _drop_guard = DropGuard(Arc::clone(&state));
                state.release.notified().await;
                Ok(crate::Empty::new())
            }
        }
    }

    struct DropGuard(Arc<TestState>);

    impl Drop for DropGuard {
        fn drop(&mut self) {
            self.0.blocking_dropped.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct ZetaInput {
        value: u64,
    }

    #[derive(JsonSchema, Serialize)]
    struct ZetaSuccess {
        value: u64,
    }

    struct Zeta;

    impl Tool<TestHost> for Zeta {
        const NAME: &'static str = "z.echo";
        const DESCRIPTION: &'static str = "Returns one unsigned integer";
        const POLICY: ToolPolicy = ToolPolicy::READ_ONLY.closed_world();

        type Input = ZetaInput;
        type Success = ZetaSuccess;
        type Failure = crate::Never;

        fn invoke(
            host: &TestHost,
            input: Self::Input,
            _context: ToolContext,
        ) -> impl Future<Output = Result<Self::Success, Self::Failure>> + Send {
            host.state.invocations.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Ok(ZetaSuccess { value: input.value }))
        }
    }

    crate::tool_catalog! {
        catalog TestCatalog for TestHost { Zeta, Blocking, Observe }
    }

    struct Harness {
        input: DuplexStream,
        output: BufReader<DuplexStream>,
        task: JoinHandle<Result<ServeExit, ServeError>>,
        shutdown: Shutdown,
        host: TestHost,
    }

    impl Harness {
        fn start(max_frame_bytes: usize, max_concurrent_calls: usize) -> Self {
            let (input, server_reader) = duplex(64 * 1024);
            let (server_writer, output) = duplex(64 * 1024);
            let host = TestHost::default();
            let identity =
                ServerIdentity::new("wire-test", "0.1.0").expect("test server identity is valid");
            let limits = ServerLimits::new(max_frame_bytes, max_concurrent_calls)
                .expect("test server limits are positive");
            let config = ServerConfig::new(identity).with_limits(limits);
            let server: Server<TestHost, TestCatalog> =
                TestCatalog::bind(config, host.clone()).expect("test catalog binds");
            let shutdown = Shutdown::new();
            let task_shutdown = shutdown.clone();
            let task = tokio::spawn(async move {
                server
                    .serve_io(server_reader, server_writer, task_shutdown)
                    .await
            });

            Self {
                input,
                output: BufReader::new(output),
                task,
                shutdown,
                host,
            }
        }

        async fn send(&mut self, message: Value) {
            let encoded = serde_json::to_vec(&message).expect("wire fixture serializes");
            self.send_raw(&encoded).await;
            self.input
                .write_all(b"\n")
                .await
                .expect("write request delimiter");
            self.input.flush().await.expect("flush request");
        }

        async fn send_raw(&mut self, bytes: &[u8]) {
            self.input
                .write_all(bytes)
                .await
                .expect("write raw request bytes");
        }

        async fn receive(&mut self) -> Value {
            let mut line = String::new();
            let read = timeout(IO_TIMEOUT, self.output.read_line(&mut line))
                .await
                .expect("server response timed out")
                .expect("read server response");
            assert_ne!(read, 0, "server output closed before a response arrived");
            serde_json::from_str(&line).expect("server response is JSON")
        }

        async fn expect_no_response(&mut self) {
            let mut line = String::new();
            assert!(
                timeout(NO_RESPONSE_WINDOW, self.output.read_line(&mut line))
                    .await
                    .is_err(),
                "cancelled request unexpectedly produced: {line}"
            );
        }

        async fn finish_with_eof(mut self) -> Result<ServeExit, ServeError> {
            self.input.shutdown().await.expect("close server input");
            timeout(IO_TIMEOUT, self.task)
                .await
                .expect("server did not stop at EOF")
                .expect("server task joins")
        }

        async fn finish_with_shutdown(self) -> Result<ServeExit, ServeError> {
            self.shutdown.cancel();
            timeout(IO_TIMEOUT, self.task)
                .await
                .expect("server did not stop after explicit shutdown")
                .expect("server task joins")
        }
    }

    fn modern_meta() -> Value {
        json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {
                "name": "raw-wire-client",
                "version": "1.0.0"
            }
        })
    }

    fn request(id: u64, method: &str, mut params: Value) -> Value {
        params
            .as_object_mut()
            .expect("request params fixture is an object")
            .insert("_meta".to_owned(), modern_meta());
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        })
    }

    fn request_with_metadata(
        id: u64,
        method: &str,
        params: Value,
        additions: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Value {
        let mut metadata = modern_meta()
            .as_object()
            .expect("modern metadata fixture is an object")
            .clone();
        metadata.extend(
            additions
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value)),
        );
        let mut request = request(id, method, params);
        request["params"]["_meta"] = Value::Object(metadata);
        request
    }

    fn assert_error(response: &Value, id: u64, code: i64) {
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id);
        assert_eq!(response["error"]["code"], code);
        assert!(response.get("result").is_none());
    }

    async fn wait_for_count(counter: &AtomicUsize, expected: usize) {
        timeout(IO_TIMEOUT, async {
            while counter.load(Ordering::SeqCst) < expected {
                sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("host counter did not reach expected value");
    }

    #[tokio::test]
    async fn discovery_listing_and_direct_typed_calls_are_self_contained() {
        let mut harness = Harness::start(16 * 1024, 4);

        // Listing and calling work before any discovery exchange.
        harness.send(request(2, "tools/list", json!({}))).await;
        let listing = harness.receive().await;
        let tools = listing["result"]["tools"]
            .as_array()
            .expect("tools/list returns an array");
        let names = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name"))
            .collect::<Vec<_>>();
        assert_eq!(names, ["a.observe", "m.block", "z.echo"]);
        assert_eq!(listing["result"]["ttlMs"], 86_400_000_u64);
        assert_eq!(listing["result"]["cacheScope"], "public");
        let observe = &tools[0];
        assert_eq!(observe["inputSchema"]["type"], "object");
        assert!(observe["inputSchema"].get("$defs").is_some());
        assert!(observe["outputSchema"].get("anyOf").is_some());
        assert!(observe["outputSchema"].get("$defs").is_some());

        harness.send(request(5, "tools/list", json!({}))).await;
        let repeated_listing = harness.receive().await;
        let repeated_names = repeated_listing["result"]["tools"]
            .as_array()
            .expect("repeated tools/list returns an array")
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name"))
            .collect::<Vec<_>>();
        assert_eq!(repeated_names, names);

        harness
            .send(request_with_metadata(
                3,
                "tools/call",
                json!({
                    "name": "a.observe",
                    "arguments": {"payload": {"value": "typed"}, "fail": false}
                }),
                [
                    ("example.test/trace", json!({"token": "opaque"})),
                    ("unprefixed", json!("ignored")),
                ],
            ))
            .await;
        let success = harness.receive().await;
        assert_eq!(success["id"], 3);
        assert_eq!(success["result"]["resultType"], "complete");
        assert_eq!(success["result"]["structuredContent"]["echoed"], "typed");
        assert_eq!(success["result"]["structuredContent"]["request_id"], "3");
        assert_eq!(
            success["result"]["structuredContent"]["client_name"],
            "raw-wire-client"
        );
        assert_eq!(
            success["result"]["structuredContent"]["metadata"]["example.test/trace"],
            json!({"token": "opaque"})
        );
        assert!(
            success["result"]["structuredContent"]["metadata"]
                .get("unprefixed")
                .is_none()
        );
        assert_eq!(success["result"]["isError"], false);
        assert_eq!(success["result"]["content"], json!([]));

        harness
            .send(request(
                4,
                "tools/call",
                json!({
                    "name": "a.observe",
                    "arguments": {"payload": {"value": "rejected"}, "fail": true}
                }),
            ))
            .await;
        let failure = harness.receive().await;
        assert_eq!(failure["result"]["resultType"], "complete");
        assert_eq!(failure["result"]["isError"], true);
        assert_eq!(
            failure["result"]["structuredContent"],
            json!({"kind": "semantic_rejection"})
        );
        assert_eq!(failure["result"]["content"], json!([]));

        harness.send(request(1, "server/discover", json!({}))).await;
        let discovery = harness.receive().await;
        assert_eq!(discovery["id"], 1);
        assert_eq!(discovery["result"]["resultType"], "complete");
        assert_eq!(
            discovery["result"]["supportedVersions"],
            json!(["2026-07-28"])
        );
        assert_eq!(
            discovery["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "wire-test"
        );
        assert_eq!(
            discovery["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        assert_eq!(discovery["result"]["ttlMs"], 86_400_000_u64);
        assert_eq!(discovery["result"]["cacheScope"], "public");

        assert_eq!(
            harness.finish_with_eof().await.expect("normal EOF"),
            ServeExit::InputClosed
        );
    }

    #[tokio::test]
    async fn protocol_and_structural_errors_recover_without_host_invocation() {
        let mut harness = Harness::start(16 * 1024, 4);

        harness
            .send(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}
            }))
            .await;
        assert_error(&harness.receive().await, 1, -32_602);

        harness
            .send(json!({
                "jsonrpc": "2.0", "id": 11, "method": "vendor/custom", "params": {}
            }))
            .await;
        assert_error(&harness.receive().await, 11, -32_601);

        harness
            .send(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {"_meta": {
                    "io.modelcontextprotocol/protocolVersion": 20260728,
                    "io.modelcontextprotocol/clientCapabilities": "invalid"
                }}
            }))
            .await;
        assert_error(&harness.receive().await, 2, -32_602);

        harness
            .send(json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/list",
                "params": {"_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "io.modelcontextprotocol/clientInfo": {
                        "name": 42,
                        "version": "invalid"
                    }
                }}
            }))
            .await;
        assert_error(&harness.receive().await, 12, -32_602);

        harness
            .send(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/list",
                "params": {"_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }}
            }))
            .await;
        assert_error(&harness.receive().await, 3, -32_022);

        harness
            .send(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2026-07-28",
                    "capabilities": {},
                    "clientInfo": {"name": "legacy", "version": "1"}
                }
            }))
            .await;
        assert_error(&harness.receive().await, 4, -32_601);

        harness.send(request(5, "resources/list", json!({}))).await;
        assert_error(&harness.receive().await, 5, -32_601);

        harness
            .send_raw(b"{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":")
            .await;
        harness.input.write_all(b"\n").await.expect("delimiter");
        // RMCP owns JSON parsing and deliberately discards an undecodable
        // newline-delimited frame. The next valid frame must still recover.
        harness.expect_no_response().await;

        harness
            .send(request(
                7,
                "tools/call",
                json!({"name": "z.echo", "arguments": {"value": "wrong"}}),
            ))
            .await;
        assert_error(&harness.receive().await, 7, -32_602);

        harness
            .send(request(
                8,
                "tools/call",
                json!({"name": "missing", "arguments": {}}),
            ))
            .await;
        assert_error(&harness.receive().await, 8, -32_602);

        harness
            .send(request(9, "tools/list", json!({"cursor": "unexpected"})))
            .await;
        assert_error(&harness.receive().await, 9, -32_602);

        harness
            .send(request(
                10,
                "tools/call",
                json!({"name": "z.echo", "arguments": {"value": 10}}),
            ))
            .await;
        let recovered = harness.receive().await;
        assert_eq!(recovered["id"], 10);
        assert_eq!(recovered["result"]["structuredContent"]["value"], 10);
        assert_eq!(harness.host.state.invocations.load(Ordering::SeqCst), 1);

        assert_eq!(
            harness.finish_with_eof().await.expect("normal EOF"),
            ServeExit::InputClosed
        );
    }

    #[tokio::test]
    async fn overload_is_fail_fast_and_releases_capacity_after_completion() {
        let mut harness = Harness::start(16 * 1024, 1);
        harness
            .send(request(
                1,
                "tools/call",
                json!({"name": "m.block", "arguments": {}}),
            ))
            .await;
        wait_for_count(&harness.host.state.blocking_started, 1).await;

        harness
            .send(request(
                2,
                "tools/call",
                json!({"name": "z.echo", "arguments": {"value": 2}}),
            ))
            .await;
        let busy = harness.receive().await;
        assert_error(&busy, 2, -32_000);
        assert_eq!(
            busy["error"]["data"],
            json!({"kind": "server_busy", "retryable": true, "limit": 1})
        );
        assert_eq!(harness.host.state.invocations.load(Ordering::SeqCst), 1);

        harness.host.state.release.notify_one();
        let completed = harness.receive().await;
        assert_eq!(completed["id"], 1);
        assert_eq!(completed["result"]["isError"], false);

        harness
            .send(request(
                3,
                "tools/call",
                json!({"name": "z.echo", "arguments": {"value": 3}}),
            ))
            .await;
        let after_release = harness.receive().await;
        assert_eq!(after_release["id"], 3);
        assert_eq!(after_release["result"]["structuredContent"]["value"], 3);
        assert_eq!(harness.host.state.invocations.load(Ordering::SeqCst), 2);

        assert_eq!(
            harness.finish_with_eof().await.expect("normal EOF"),
            ServeExit::InputClosed
        );
    }

    #[tokio::test]
    async fn cancellation_drops_the_invocation_and_emits_no_late_response() {
        let mut harness = Harness::start(16 * 1024, 1);
        harness
            .send(request(
                1,
                "tools/call",
                json!({"name": "m.block", "arguments": {}}),
            ))
            .await;
        wait_for_count(&harness.host.state.blocking_started, 1).await;

        harness
            .send(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": {"requestId": 1}
            }))
            .await;
        wait_for_count(&harness.host.state.blocking_dropped, 1).await;
        harness.expect_no_response().await;

        harness
            .send(request(
                2,
                "tools/call",
                json!({"name": "z.echo", "arguments": {"value": 2}}),
            ))
            .await;
        let alive = harness.receive().await;
        assert_eq!(alive["id"], 2);
        assert_eq!(alive["result"]["structuredContent"]["value"], 2);

        assert_eq!(
            harness
                .finish_with_shutdown()
                .await
                .expect("explicit shutdown"),
            ServeExit::ShutdownRequested
        );
    }

    #[tokio::test]
    async fn oversized_frames_terminate_before_invocation() {
        let mut harness = Harness::start(64, 1);
        harness.send_raw(&[b'x'; 65]).await;

        let result = timeout(IO_TIMEOUT, harness.task)
            .await
            .expect("oversized input should stop the server")
            .expect("server task joins");
        assert!(matches!(
            result,
            Err(ServeError::InputFrameTooLarge { limit: 64 })
        ));
        assert_eq!(harness.host.state.invocations.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn eof_and_explicit_shutdown_have_distinct_typed_exits() {
        let mut eof = Harness::start(16 * 1024, 1);
        eof.send(request(
            1,
            "tools/call",
            json!({"name": "m.block", "arguments": {}}),
        ))
        .await;
        wait_for_count(&eof.host.state.blocking_started, 1).await;
        let eof_state = Arc::clone(&eof.host.state);
        assert_eq!(
            eof.finish_with_eof().await.expect("EOF exit"),
            ServeExit::InputClosed
        );
        assert_eq!(eof_state.blocking_dropped.load(Ordering::SeqCst), 1);

        let mut shutdown = Harness::start(16 * 1024, 1);
        shutdown
            .send(request(
                2,
                "tools/call",
                json!({"name": "m.block", "arguments": {}}),
            ))
            .await;
        wait_for_count(&shutdown.host.state.blocking_started, 1).await;
        let shutdown_state = Arc::clone(&shutdown.host.state);
        assert_eq!(
            shutdown
                .finish_with_shutdown()
                .await
                .expect("shutdown exit"),
            ServeExit::ShutdownRequested
        );
        assert_eq!(shutdown_state.blocking_dropped.load(Ordering::SeqCst), 1);
    }
}
