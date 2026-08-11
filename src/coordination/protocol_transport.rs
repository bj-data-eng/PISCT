use std::sync::Arc;

use rmcp::{
    RoleServer,
    model::{ErrorCode, ErrorData, RequestId},
    service::{RxJsonRpcMessage, TxJsonRpcMessage},
    transport::Transport,
};

use super::request_workspace::{admit_request_meta_value, validate_cancelled_notification_params};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader},
    sync::Mutex,
};

pub(super) struct StatelessIoTransport<R, W> {
    read: BufReader<R>,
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
            read: BufReader::new(read),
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

            let raw = match serde_json::from_slice::<serde_json::Value>(line) {
                Ok(raw) => raw,
                Err(_) => {
                    self.line.clear();
                    continue;
                }
            };
            self.line.clear();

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
