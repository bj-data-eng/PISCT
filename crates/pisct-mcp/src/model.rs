use std::{collections::BTreeMap, fmt, sync::Arc};

use rmcp::model::{Implementation, NumberOrString};
use serde_json::{Map as JsonMap, Value};
use tokio_util::sync::CancellationToken;

/// An opaque JSON-RPC request identifier.
///
/// The identifier is useful for correlating host diagnostics, but its numeric
/// or string representation is intentionally not exposed. It carries no
/// authorization, ordering, or persistence semantics.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct RequestId(RequestIdValue);

#[derive(Clone, Eq, Hash, PartialEq)]
enum RequestIdValue {
    Number(i64),
    String(Arc<str>),
}

impl fmt::Debug for RequestId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RequestId(..)")
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            RequestIdValue::Number(value) => value.fmt(formatter),
            RequestIdValue::String(value) => value.fmt(formatter),
        }
    }
}

impl RequestId {
    pub(crate) fn from_rmcp(value: NumberOrString) -> Self {
        match value {
            NumberOrString::Number(value) => Self(RequestIdValue::Number(value)),
            NumberOrString::String(value) => Self(RequestIdValue::String(value)),
        }
    }
}

/// Self-reported information about the client that issued a request.
///
/// MCP does not authenticate this information. Hosts may use it for display,
/// logging, and diagnostics, but must not use it for authorization or other
/// security decisions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientIdentity {
    name: String,
    title: Option<String>,
    version: String,
    description: Option<String>,
    website_url: Option<String>,
}

impl ClientIdentity {
    /// Returns the client's self-reported implementation name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the client's optional self-reported display title.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Returns the client's self-reported implementation version.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Returns the client's optional self-reported description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Returns the client's optional self-reported website URL.
    #[must_use]
    pub fn website_url(&self) -> Option<&str> {
        self.website_url.as_deref()
    }

    pub(crate) fn from_rmcp(value: Implementation) -> Self {
        Self {
            name: value.name,
            title: value.title,
            version: value.version,
            description: value.description,
            website_url: value.website_url,
        }
    }
}

/// Per-invocation context supplied to a typed tool handler.
///
/// A context is an immutable request snapshot. It does not expose the RMCP
/// service, a transport, or any application-specific state.
#[derive(Clone, Debug)]
pub struct ToolContext {
    cancellation: CancellationToken,
    request_id: RequestId,
    client: Option<ClientIdentity>,
    custom_metadata: Arc<BTreeMap<String, Value>>,
}

impl ToolContext {
    /// Returns this invocation's opaque request identifier.
    #[must_use]
    pub fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    /// Returns the client's non-authoritative self-reported identity.
    #[must_use]
    pub fn client(&self) -> Option<&ClientIdentity> {
        self.client.as_ref()
    }

    /// Returns valid, non-reserved vendor-prefixed request metadata.
    ///
    /// Protocol metadata and unprefixed keys are deliberately excluded. Keys
    /// use the MCP `<vendor-prefix>/<name>` convention.
    #[must_use]
    pub fn custom_metadata(&self) -> &BTreeMap<String, Value> {
        &self.custom_metadata
    }

    /// Returns one custom metadata value, if the request supplied it.
    #[must_use]
    pub fn metadata(&self, key: &str) -> Option<&Value> {
        self.custom_metadata.get(key)
    }

    /// Returns whether cancellation has already been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Completes when this invocation is cancelled.
    pub async fn cancelled(&self) {
        self.cancellation.cancelled().await;
    }

    pub(crate) fn new(
        cancellation: CancellationToken,
        request_id: RequestId,
        client: Option<ClientIdentity>,
        metadata: JsonMap<String, Value>,
    ) -> Self {
        let custom_metadata = metadata
            .into_iter()
            .filter(|(key, _)| is_custom_namespaced_key(key))
            .collect();

        Self {
            cancellation,
            request_id,
            client,
            custom_metadata: Arc::new(custom_metadata),
        }
    }
}

fn is_custom_namespaced_key(key: &str) -> bool {
    let Some((prefix, name)) = key.split_once('/') else {
        return false;
    };

    if prefix.is_empty() || !valid_metadata_name(name) {
        return false;
    }

    let labels = prefix.split('.').collect::<Vec<_>>();
    labels.iter().all(|label| valid_prefix_label(label))
        && !prefix.eq_ignore_ascii_case("io.modelcontextprotocol")
}

fn valid_prefix_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    let Some(last) = bytes.last() else {
        return false;
    };

    first.is_ascii_alphabetic()
        && last.is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

fn valid_metadata_name(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }

    let bytes = name.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::is_custom_namespaced_key;

    #[test]
    fn accepts_only_non_reserved_namespaced_metadata() {
        assert!(is_custom_namespaced_key("com.example/request-hint"));
        assert!(is_custom_namespaced_key("com.example.mcp/request_hint"));
        assert!(is_custom_namespaced_key("dev.mcp/extension"));
        assert!(is_custom_namespaced_key("example/hint"));

        assert!(!is_custom_namespaced_key("progressToken"));
        assert!(!is_custom_namespaced_key(
            "io.modelcontextprotocol/protocolVersion"
        ));
        assert!(!is_custom_namespaced_key("example/"));
        assert!(!is_custom_namespaced_key("1example/hint"));
        assert!(!is_custom_namespaced_key("com..example/hint"));
        assert!(!is_custom_namespaced_key("com.example/-hint"));
    }
}
