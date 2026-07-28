use std::fmt;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureClass {
    Protocol,
    JsonRpc,
    McpTool,
    Process,
    Timeout,
    Harness,
}

#[derive(Debug, Clone)]
pub(crate) struct HarnessError {
    pub(crate) class: FailureClass,
    pub(crate) detail: String,
    pub(crate) response: Option<Value>,
    stderr: String,
    last_message: Option<String>,
}

impl HarnessError {
    pub(super) fn new(class: FailureClass, detail: impl Into<String>) -> Self {
        Self {
            class,
            detail: detail.into(),
            response: None,
            stderr: String::new(),
            last_message: None,
        }
    }

    pub(super) fn with_response(mut self, response: Value) -> Self {
        self.response = Some(response);
        self
    }

    pub(super) fn with_diagnostics(mut self, diagnostics: &Diagnostics) -> Self {
        self.stderr.clone_from(&diagnostics.stderr);
        self.last_message.clone_from(&diagnostics.last_message);
        self
    }

    pub(super) fn structured_tool_failure(&self) -> Result<&Value, String> {
        if self.class != FailureClass::McpTool {
            return Err(format!(
                "expected MCP tool failure, observed {:?}",
                self.class
            ));
        }
        let failure = self
            .response
            .as_ref()
            .and_then(|response| response.get("structuredContent"))
            .ok_or_else(|| "MCP tool failure omitted structuredContent".to_owned())?;
        for field in ["code", "message"] {
            if failure
                .get(field)
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                return Err(format!(
                    "MCP tool failure omitted non-empty string {field}: {failure}"
                ));
            }
        }
        if failure.get("retryable").and_then(Value::as_bool).is_none() {
            return Err(format!(
                "MCP tool failure omitted boolean retryable: {failure}"
            ));
        }
        if failure
            .get("path")
            .is_some_and(|path| path.as_str().is_none_or(str::is_empty))
        {
            return Err(format!("MCP tool failure has invalid path: {failure}"));
        }
        let expected = failure.get("expected_generation");
        let observed = failure.get("observed_generation");
        if expected.is_some() != observed.is_some()
            || expected.is_some_and(|value| value.as_u64().is_none())
            || observed.is_some_and(|value| value.as_u64().is_none())
        {
            return Err(format!(
                "MCP tool failure has incomplete generation details: {failure}"
            ));
        }
        Ok(failure)
    }
}

impl fmt::Display for HarnessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {}", self.class, self.detail)?;
        if let Some(message) = &self.last_message {
            write!(formatter, "\nlast MCP message: {message}")?;
        }
        if !self.stderr.is_empty() {
            write!(formatter, "\nserver stderr:\n{}", self.stderr)?;
        }
        Ok(())
    }
}

impl std::error::Error for HarnessError {}

#[derive(Debug, Clone, Default)]
pub(super) struct Diagnostics {
    pub(super) stderr: String,
    pub(super) last_message: Option<String>,
}
