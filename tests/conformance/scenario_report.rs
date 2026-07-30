use std::{fmt, path::Path};

use serde_json::{Value, json};

const MAX_VALUE_BYTES: usize = 4096;
const MAX_STREAM_BYTES: usize = 8192;
const MAX_REPORT_BYTES: usize = 64 * 1024;
const TRUNCATED: &str = "<truncated>";

#[derive(Debug, Clone)]
pub(crate) struct FailureReport {
    rendered: String,
}

impl FailureReport {
    pub(crate) fn builder(
        scenario: &str,
        source: &Path,
        step: &str,
        step_index: usize,
    ) -> FailureReportBuilder {
        FailureReportBuilder {
            scenario: scenario.to_owned(),
            source: source.to_string_lossy().into_owned(),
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
        let value = json!({
            "scenario": self.scenario,
            "source": self.source,
            "step": self.step,
            "step_index": self.step_index,
            "client": self.client,
            "repo": self.repository,
            "request": bounded_value(&self.request),
            "expected": bounded_value(&self.expected),
            "observed": bounded_value(&self.observed),
            "oracle_state": bounded_value(&self.oracle_state),
            "stderr": bounded_text(&self.stderr, MAX_STREAM_BYTES),
            "protocol": bounded_text(&self.protocol, MAX_STREAM_BYTES),
            "seed": "none",
            "rerun": rerun_command(&self.scenario),
        });
        let mut rendered =
            serde_json::to_string_pretty(&value).expect("failure report values serialize");
        if rendered.len() > MAX_REPORT_BYTES {
            rendered = bounded_text(&rendered, MAX_REPORT_BYTES);
        }
        FailureReport { rendered }
    }
}

pub(crate) fn rerun_command(scenario: &str) -> String {
    format!(
        "SURGEIST_CONFORMANCE_SCENARIO={scenario} cargo test --offline --locked \
--test mcp_conformance p04_c02_t03_run_one_scenario -- --exact --nocapture"
    )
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
