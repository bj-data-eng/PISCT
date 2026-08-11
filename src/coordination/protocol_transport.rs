use std::sync::Arc;

use rmcp::{
    RoleServer,
    model::{ErrorData, RequestId},
    service::{RxJsonRpcMessage, TxJsonRpcMessage},
    transport::Transport,
};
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

            if let Some(id) = discover_sibling_request_id(&raw) {
                let error = TxJsonRpcMessage::<RoleServer>::error(
                    ErrorData::invalid_params(
                        "server/discover params accept no field other than _meta",
                        None,
                    ),
                    Some(id),
                );
                if write_message(Arc::clone(&self.write), error).await.is_err() {
                    return None;
                }
                continue;
            }

            match serde_json::from_value(raw) {
                Ok(message) => return Some(message),
                Err(_) => {
                    let error = TxJsonRpcMessage::<RoleServer>::error(
                        ErrorData::invalid_request("Invalid request", None),
                        None,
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

fn discover_sibling_request_id(message: &serde_json::Value) -> Option<RequestId> {
    let object = message.as_object()?;
    if object.get("method").and_then(serde_json::Value::as_str) != Some("server/discover") {
        return None;
    }
    let params = object.get("params")?.as_object()?;
    if params.keys().all(|key| key == "_meta") {
        return None;
    }
    serde_json::from_value(object.get("id")?.clone()).ok()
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
