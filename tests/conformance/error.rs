use std::fmt;

use serde_json::Value;

const STABLE_TOOL_ERRORS: [(&str, bool); 21] = [
    ("authorization_denied", false),
    ("backend_error", true),
    ("code_exhausted", false),
    ("coordination_rejected", false),
    ("corrupt_ledger", false),
    ("cursor_exhausted", false),
    ("input_too_large", false),
    ("invalid_input", false),
    ("malformed_input", false),
    ("missing_input", false),
    ("not_found", false),
    ("query_too_broad", false),
    ("request_too_large", false),
    ("response_too_large", false),
    ("stale_generation", true),
    ("stale_workspace", true),
    ("unreadable_input", false),
    ("workspace_ambiguous", true),
    ("workspace_unavailable", true),
    ("workspace_untrusted", false),
    ("wrong_input_kind", false),
];
const MAX_PUBLIC_GENERATION: u64 = i64::MAX as u64;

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

    pub(crate) fn stderr(&self) -> &str {
        &self.stderr
    }

    pub(crate) fn last_message(&self) -> Option<&str> {
        self.last_message.as_deref()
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
        let object = failure
            .as_object()
            .ok_or_else(|| format!("MCP tool failure is not an object: {failure}"))?;
        let fields = object
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        let allowed = [
            "actor_workspace",
            "code",
            "expected_generation",
            "message",
            "mutation_guard",
            "observed_generation",
            "path",
            "recovery",
            "retryable",
            "target_workspace",
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
        if !fields.is_subset(&allowed) {
            return Err(format!(
                "MCP tool failure fields exceed the stable shape: observed {fields:?}"
            ));
        }
        for field in ["code", "message"] {
            if object
                .get(field)
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                return Err(format!(
                    "MCP tool failure omitted non-empty string {field}: {failure}"
                ));
            }
        }
        let code = object
            .get("code")
            .and_then(Value::as_str)
            .expect("validated code");
        let expected_retryable = STABLE_TOOL_ERRORS
            .iter()
            .find_map(|(expected, retryable)| (*expected == code).then_some(*retryable))
            .ok_or_else(|| format!("MCP tool failure used undeclared stable code {code:?}"))?;
        let retryable = object.get("retryable").and_then(Value::as_bool);
        if retryable != Some(expected_retryable) {
            return Err(format!(
                "MCP tool failure retryability drift for {code}: expected {expected_retryable}, \
                 observed {retryable:?}"
            ));
        }
        if object
            .get("path")
            .is_some_and(|path| path.as_str().is_none_or(|path| !is_canonical_path(path)))
        {
            return Err(format!("MCP tool failure has invalid path: {failure}"));
        }
        let expected = object.get("expected_generation");
        let observed = object.get("observed_generation");
        if expected.is_some() != observed.is_some()
            || expected.is_some_and(|value| {
                value
                    .as_u64()
                    .is_none_or(|generation| generation > MAX_PUBLIC_GENERATION)
            })
            || observed.is_some_and(|value| {
                value
                    .as_u64()
                    .is_none_or(|generation| generation > MAX_PUBLIC_GENERATION)
            })
        {
            return Err(format!(
                "MCP tool failure has incomplete generation details: {failure}"
            ));
        }
        for field in ["actor_workspace", "target_workspace"] {
            if object
                .get(field)
                .is_some_and(|value| value.as_str().is_none_or(|value| !is_provenance(value)))
            {
                return Err(format!(
                    "MCP tool failure has invalid {field} provenance: {failure}"
                ));
            }
        }
        Ok(failure)
    }
}

fn is_canonical_path(path: &str) -> bool {
    let mut expected_kind = b"PISCT".iter();
    path.split('/').all(|segment| {
        let Some(expected) = expected_kind.next() else {
            return false;
        };
        let bytes = segment.as_bytes();
        let Some(digits) = segment.get(1..) else {
            return false;
        };
        let Ok(number) = digits.parse::<u32>() else {
            return false;
        };
        bytes.first() == Some(expected)
            && number > 0
            && segment == format!("{}{number:02}", char::from(*expected))
    })
}

fn is_provenance(value: &str) -> bool {
    value.strip_prefix("repo-sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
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
