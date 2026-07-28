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
