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

    pub(crate) async fn serve_io<Reader, Writer>(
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
