use std::{
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use rmcp::{
    RoleServer,
    model::{ErrorCode, ErrorData, RequestId, ServerResult},
    service::{RxJsonRpcMessage, TxJsonRpcMessage},
    transport::Transport,
};
use serde::de::Visitor;

use super::request_workspace::{admit_request_meta_value, validate_cancelled_notification_params};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader, ReadBuf},
    sync::Mutex,
};

const MAX_MCP_MESSAGE_BYTES: usize = 2 * 1024 * 1024;

pub(super) struct StatelessIoTransport<R, W> {
    read: BufReader<BoundedLineReader<R>>,
    line: Vec<u8>,
    write: Arc<Mutex<Option<W>>>,
}

impl<R, W> StatelessIoTransport<R, W>
where
    R: AsyncRead + Send + Unpin,
    W: AsyncWrite + Send + Unpin + 'static,
{
    pub(super) fn new(read: R, write: W) -> Self {
        Self {
            read: BufReader::new(BoundedLineReader::new(read, MAX_MCP_MESSAGE_BYTES)),
            line: Vec::new(),
            write: Arc::new(Mutex::new(Some(write))),
        }
    }
}

impl<R, W> Transport<RoleServer> for StatelessIoTransport<R, W>
where
    R: AsyncRead + Send + Unpin,
    W: AsyncWrite + Send + Unpin + 'static,
{
    type Error = std::io::Error;

    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleServer>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        write_message(Arc::clone(&self.write), message)
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleServer>> {
        loop {
            match self.read.read_until(b'\n', &mut self.line).await {
                Ok(0) => return None,
                Ok(_) => {}
                Err(_) => return None,
            }
            let line = self.line.strip_suffix(b"\n").unwrap_or(&self.line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() {
                self.line.clear();
                continue;
            }

            let raw = match serde_json::from_slice::<PreservedJson>(line) {
                Ok(raw) => raw,
                Err(_) => {
                    self.line.clear();
                    let error = TxJsonRpcMessage::<RoleServer>::error(
                        ErrorData::parse_error("Parse error", None),
                        None,
                    );
                    if write_message(Arc::clone(&self.write), error).await.is_err() {
                        return None;
                    }
                    continue;
                }
            };
            self.line.clear();

            let status_arguments_error = raw.status_arguments_error();
            let raw = raw.into_value();

            if let Err(rejection) = admit_inbound_message(&raw) {
                if rejection.respond {
                    let error =
                        TxJsonRpcMessage::<RoleServer>::error(rejection.error, rejection.id);
                    if write_message(Arc::clone(&self.write), error).await.is_err() {
                        return None;
                    }
                }
                continue;
            }

            if let Some(error) = status_arguments_error {
                let request_id = message_request_id(&raw)
                    .expect("admitted tools/call request has a readable id");
                let response = match super::mcp::status_invalid_input_response(error) {
                    Ok(response) => TxJsonRpcMessage::<RoleServer>::response(
                        ServerResult::CallToolResult(response),
                        request_id,
                    ),
                    Err(error) => TxJsonRpcMessage::<RoleServer>::error(error, Some(request_id)),
                };
                if write_message(Arc::clone(&self.write), response)
                    .await
                    .is_err()
                {
                    return None;
                }
                continue;
            }

            let request_id = message_request_id(&raw);
            match serde_json::from_value(raw) {
                Ok(message) => return Some(message),
                Err(_) => {
                    let error = TxJsonRpcMessage::<RoleServer>::error(
                        ErrorData::invalid_params("Invalid params", None),
                        request_id,
                    );
                    if write_message(Arc::clone(&self.write), error).await.is_err() {
                        return None;
                    }
                }
            }
        }
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        let mut write = self.write.lock().await;
        if let Some(mut write) = write.take() {
            write.shutdown().await?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct BoundedLineReader<R> {
    inner: R,
    bytes_since_newline: usize,
    max_line_bytes: usize,
}

impl<R> BoundedLineReader<R> {
    pub(super) const fn new(inner: R, max_line_bytes: usize) -> Self {
        Self {
            inner,
            bytes_since_newline: 0,
            max_line_bytes,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for BoundedLineReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let mut scratch = [0_u8; 8192];
        let writable = output.remaining().min(scratch.len());
        let mut scratch_buffer = ReadBuf::new(&mut scratch[..writable]);
        match Pin::new(&mut this.inner).poll_read(context, &mut scratch_buffer) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Ready(Ok(())) => {
                for byte in scratch_buffer.filled() {
                    if *byte == b'\n' {
                        this.bytes_since_newline = 0;
                    } else {
                        this.bytes_since_newline = this.bytes_since_newline.saturating_add(1);
                        if this.bytes_since_newline > this.max_line_bytes {
                            return Poll::Ready(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "shared MCP message exceeds its byte bound",
                            )));
                        }
                    }
                }
                output.put_slice(scratch_buffer.filled());
                Poll::Ready(Ok(()))
            }
        }
    }
}

#[derive(Debug)]
enum PreservedJson {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<Self>),
    Object(Vec<(String, Self)>),
}

impl PreservedJson {
    fn object_value(&self, key: &str) -> Option<&Self> {
        let Self::Object(entries) = self else {
            return None;
        };
        entries
            .iter()
            .rev()
            .find_map(|(candidate, value)| (candidate == key).then_some(value))
    }

    fn string_value(&self) -> Option<&str> {
        let Self::String(value) = self else {
            return None;
        };
        Some(value)
    }

    fn contains_duplicate_object_key(&self) -> bool {
        match self {
            Self::Array(values) => values.iter().any(Self::contains_duplicate_object_key),
            Self::Object(entries) => {
                let mut keys = std::collections::BTreeSet::new();
                entries.iter().any(|(key, value)| {
                    !keys.insert(key.as_str()) || value.contains_duplicate_object_key()
                })
            }
            Self::Null | Self::Bool(_) | Self::Number(_) | Self::String(_) => false,
        }
    }

    fn status_arguments_error(&self) -> Option<&'static str> {
        if self.object_value("method")?.string_value()? != "tools/call" {
            return None;
        }
        let params = self.object_value("params")?;
        if params.object_value("name")?.string_value()? != "coordinator_status" {
            return None;
        }
        match params.object_value("arguments") {
            Some(arguments @ Self::Object(_)) if arguments.contains_duplicate_object_key() => {
                Some("coordinator_status arguments contain a duplicate field")
            }
            Some(Self::Null | Self::Object(_)) | None => None,
            Some(_) => Some("coordinator_status arguments must be an object"),
        }
    }

    fn into_value(self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => serde_json::Value::Bool(value),
            Self::Number(value) => serde_json::Value::Number(value),
            Self::String(value) => serde_json::Value::String(value),
            Self::Array(values) => {
                serde_json::Value::Array(values.into_iter().map(Self::into_value).collect())
            }
            Self::Object(entries) => {
                let mut object = serde_json::Map::new();
                for (key, value) in entries {
                    object.insert(key, value.into_value());
                }
                serde_json::Value::Object(object)
            }
        }
    }
}

impl<'de> serde::Deserialize<'de> for PreservedJson {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct PreservedJsonVisitor;

        impl<'de> Visitor<'de> for PreservedJsonVisitor {
            type Value = PreservedJson;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(PreservedJson::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                Ok(PreservedJson::Number(value.into()))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                Ok(PreservedJson::Number(value.into()))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                serde_json::Number::from_f64(value)
                    .map(PreservedJson::Number)
                    .ok_or_else(|| E::custom("JSON number must be finite"))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                Ok(PreservedJson::String(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                Ok(PreservedJson::String(value))
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(PreservedJson::Null)
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(PreservedJson::Null)
            }

            fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                let mut values = Vec::new();
                while let Some(value) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(PreservedJson::Array(values))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(PreservedJson::Object(entries))
            }
        }

        deserializer.deserialize_any(PreservedJsonVisitor)
    }
}

struct AdmissionRejection {
    error: ErrorData,
    id: Option<RequestId>,
    respond: bool,
}

fn admit_inbound_message(message: &serde_json::Value) -> Result<(), AdmissionRejection> {
    let Some(object) = message.as_object() else {
        return Err(invalid_request(None));
    };
    let readable_id = object
        .get("id")
        .and_then(|id| serde_json::from_value::<RequestId>(id.clone()).ok());
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0")
        || object
            .keys()
            .any(|key| !matches!(key.as_str(), "jsonrpc" | "id" | "method" | "params"))
        || object
            .get("method")
            .is_none_or(|method| !method.is_string())
        || object.contains_key("id") && readable_id.is_none()
    {
        return Err(invalid_request(readable_id));
    }

    let method = object
        .get("method")
        .and_then(serde_json::Value::as_str)
        .expect("request shape checked method");
    if method == "notifications/cancelled" {
        if object.contains_key("id") {
            return Err(invalid_request(readable_id));
        }
        let Some(params) = object.get("params") else {
            return Err(AdmissionRejection {
                error: ErrorData::invalid_params("notifications/cancelled requires params", None),
                id: None,
                respond: false,
            });
        };
        return validate_cancelled_notification_params(params).map_err(|error| {
            AdmissionRejection {
                error,
                id: None,
                respond: false,
            }
        });
    }

    if !matches!(
        method,
        "server/discover" | "tools/list" | "resources/list" | "resources/read" | "tools/call"
    ) {
        return Err(AdmissionRejection {
            error: ErrorData::new(ErrorCode::METHOD_NOT_FOUND, "Method not found", None),
            id: readable_id,
            respond: object.contains_key("id"),
        });
    }
    if !object.contains_key("id") {
        return Err(AdmissionRejection {
            error: ErrorData::invalid_request("MCP requests require an id", None),
            id: None,
            respond: false,
        });
    }

    let params = object
        .get("params")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| AdmissionRejection {
            error: ErrorData::invalid_params("request params must be an object", None),
            id: readable_id.clone(),
            respond: true,
        })?;
    let meta = params.get("_meta").ok_or_else(|| AdmissionRejection {
        error: ErrorData::invalid_params("request params require _meta", None),
        id: readable_id.clone(),
        respond: true,
    })?;
    admit_request_meta_value(meta).map_err(|error| AdmissionRejection {
        error,
        id: readable_id.clone(),
        respond: true,
    })?;

    if method == "server/discover" && params.keys().any(|key| key != "_meta") {
        return Err(AdmissionRejection {
            error: ErrorData::invalid_params(
                "server/discover params accept no field other than _meta",
                None,
            ),
            id: readable_id,
            respond: true,
        });
    }
    Ok(())
}

fn message_request_id(message: &serde_json::Value) -> Option<RequestId> {
    serde_json::from_value(message.as_object()?.get("id")?.clone()).ok()
}

fn invalid_request(id: Option<RequestId>) -> AdmissionRejection {
    AdmissionRejection {
        error: ErrorData::invalid_request("Invalid request", None),
        id,
        respond: true,
    }
}

async fn write_message<W>(
    write: Arc<Mutex<Option<W>>>,
    message: TxJsonRpcMessage<RoleServer>,
) -> Result<(), std::io::Error>
where
    W: AsyncWrite + Send + Unpin + 'static,
{
    let mut encoded = serde_json::to_vec(&message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    encoded.push(b'\n');
    let mut write = write.lock().await;
    let write = write.as_mut().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotConnected, "transport is closed")
    })?;
    write.write_all(&encoded).await?;
    write.flush().await
}
