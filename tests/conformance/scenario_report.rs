use std::{
    fmt,
    path::{Component, Path},
};

use serde_json::{Value, json};

use super::{
    scenario_normalization::normalize_public_value,
    scenario_tiers::{RunnerTier, exact_filter},
};

const MAX_VALUE_BYTES: usize = 4096;
const MAX_STREAM_BYTES: usize = 8192;
const MAX_REPORT_BYTES: usize = 64 * 1024;
const TRUNCATED: &str = "<truncated>";
const INVALID_SOURCE: &str = "<invalid-scenario-source>";

#[derive(Debug, Clone)]
pub(crate) struct FailureReport {
    rendered: String,
}

impl FailureReport {
    pub(crate) fn builder(
        scenario: &str,
        runner: RunnerTier,
        source: &Path,
        step: &str,
        step_index: usize,
    ) -> FailureReportBuilder {
        FailureReportBuilder {
            scenario: scenario.to_owned(),
            runner,
            source: repository_relative_source(source),
            step: step.to_owned(),
            step_index,
            client: "-".to_owned(),
            repository: "-".to_owned(),
            request: Value::Null,
            expected: Value::Null,
            observed: Value::Null,
            oracle_state: Value::Null,
            stderr: String::new(),
            protocol: String::new(),
        }
    }
}

impl fmt::Display for FailureReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.rendered)
    }
}

pub(crate) struct FailureReportBuilder {
    scenario: String,
    runner: RunnerTier,
    source: String,
    step: String,
    step_index: usize,
    client: String,
    repository: String,
    request: Value,
    expected: Value,
    observed: Value,
    oracle_state: Value,
    stderr: String,
    protocol: String,
}

impl FailureReportBuilder {
    pub(crate) fn client(mut self, client: &str) -> Self {
        self.client = client.to_owned();
        self
    }

    pub(crate) fn repository(mut self, repository: &str) -> Self {
        self.repository = repository.to_owned();
        self
    }

    pub(crate) fn request(mut self, request: Value) -> Self {
        self.request = request;
        self
    }

    pub(crate) fn expected(mut self, expected: Value) -> Self {
        self.expected = expected;
        self
    }

    pub(crate) fn observed(mut self, observed: Value) -> Self {
        self.observed = observed;
        self
    }

    pub(crate) fn oracle_state(mut self, state: Value) -> Self {
        self.oracle_state = state;
        self
    }

    pub(crate) fn stderr(mut self, stderr: impl Into<String>) -> Self {
        self.stderr = stderr.into();
        self
    }

    pub(crate) fn protocol(mut self, protocol: impl Into<String>) -> Self {
        self.protocol = protocol.into();
        self
    }

    pub(crate) fn finish(self) -> FailureReport {
        let payloads = normalize_public_value(&json!({
            "request": self.request,
            "expected": self.expected,
            "observed": self.observed,
            "oracle_state": self.oracle_state,
            "stderr": self.stderr,
            "protocol": self.protocol,
        }));
        let value = json!({
            "scenario": self.scenario,
            "source": self.source,
            "step": self.step,
            "step_index": self.step_index,
            "client": self.client,
            "repo": self.repository,
            "request": bounded_value(&payloads["request"]),
            "expected": bounded_value(&payloads["expected"]),
            "observed": bounded_value(&payloads["observed"]),
            "oracle_state": bounded_value(&payloads["oracle_state"]),
            "stderr": bounded_text(
                payloads["stderr"].as_str().expect("diagnostic stderr remains text"),
                MAX_STREAM_BYTES,
            ),
            "protocol": bounded_text(
                payloads["protocol"].as_str().expect("diagnostic protocol remains text"),
                MAX_STREAM_BYTES,
            ),
            "seed": "none",
            "rerun": rerun_command(self.runner, &self.scenario),
        });
        let mut rendered =
            serde_json::to_string_pretty(&value).expect("failure report values serialize");
        if rendered.len() > MAX_REPORT_BYTES {
            rendered = bounded_text(&rendered, MAX_REPORT_BYTES);
        }
        FailureReport { rendered }
    }
}

fn repository_relative_source(source: &Path) -> String {
    let manifest_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let relative = source
        .strip_prefix(manifest_root)
        .ok()
        .filter(|path| is_valid_relative_source(path))
        .or_else(|| (!source.is_absolute() && is_valid_relative_source(source)).then_some(source));
    relative
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| INVALID_SOURCE.to_owned())
}

fn is_valid_relative_source(path: &Path) -> bool {
    let mut components = path.components();
    components.next().is_some_and(|component| {
        matches!(component, Component::Normal(_))
            && components.all(|component| matches!(component, Component::Normal(_)))
    })
}

pub(crate) fn rerun_command(runner: RunnerTier, scenario: &str) -> String {
    exact_filter(runner, scenario)
}

fn bounded_value(value: &Value) -> Value {
    let encoded = serde_json::to_string(value).expect("diagnostic value serializes");
    if encoded.len() <= MAX_VALUE_BYTES {
        value.clone()
    } else {
        json!({"truncated": bounded_text(&encoded, MAX_VALUE_BYTES)})
    }
}

fn bounded_text(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_owned();
    }
    let content_limit = limit.saturating_sub(TRUNCATED.len());
    let mut bounded = String::with_capacity(limit);
    for character in value.chars() {
        if bounded.len() + character.len_utf8() > content_limit {
            break;
        }
        bounded.push(character);
    }
    bounded.push_str(TRUNCATED);
    bounded
}
