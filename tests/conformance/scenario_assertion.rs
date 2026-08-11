use std::{collections::BTreeSet, fmt};

use serde_json::Value;

use super::{
    error::HarnessError, scenario_capture::CaptureStore, scenario_model::Assertion,
    scenario_normalization::normalize_public_value,
};

#[derive(Debug, Clone)]
pub(crate) struct AssertionError {
    detail: String,
}

impl AssertionError {
    fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
        }
    }
}

impl fmt::Display for AssertionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.detail)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StateObservation {
    before: Value,
    after: Value,
    cursor_before: Option<u64>,
    cursor_after: Option<u64>,
}

impl StateObservation {
    pub(crate) fn new(
        before: Value,
        after: Value,
        cursor_before: Option<u64>,
        cursor_after: Option<u64>,
    ) -> Self {
        Self {
            before,
            after,
            cursor_before,
            cursor_after,
        }
    }

    pub(crate) fn diagnostic_value(&self) -> &Value {
        &self.after
    }

    pub(crate) fn public_readback(&self) -> &Value {
        &self.after
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AssertionContext<'a> {
    pub(crate) observed: &'a Value,
    pub(crate) error: Option<&'a HarnessError>,
    pub(crate) captures: &'a CaptureStore,
    pub(crate) state: Option<&'a StateObservation>,
}

pub(crate) fn apply_assertion(
    assertion: &Assertion,
    context: &AssertionContext<'_>,
) -> Result<(), AssertionError> {
    match assertion {
        Assertion::Exact { value } => {
            let expected = context
                .captures
                .substitute(value)
                .map_err(|error| AssertionError::new(error.to_string()))?;
            require_equal("exact value", context.observed, &expected)
        }
        Assertion::PointerEquals {
            pointer,
            value,
            capture,
        } => {
            let observed = pointer_value(context.observed, pointer)?;
            let expected = if let Some(value) = value {
                context
                    .captures
                    .substitute(value)
                    .map_err(|error| AssertionError::new(error.to_string()))?
            } else {
                context
                    .captures
                    .get(capture.as_deref().expect("validated capture assertion"))
                    .map_err(|error| AssertionError::new(error.to_string()))?
                    .clone()
            };
            require_equal(pointer, observed, &expected)
        }
        Assertion::PointerPresent { pointer } => {
            pointer_value(context.observed, pointer).map(|_| ())
        }
        Assertion::PointerAbsent { pointer } => {
            if context.observed.pointer(pointer).is_none() {
                Ok(())
            } else {
                Err(AssertionError::new(format!(
                    "expected pointer {pointer:?} to be absent"
                )))
            }
        }
        Assertion::PointerNull { pointer } => require_equal(
            pointer,
            pointer_value(context.observed, pointer)?,
            &Value::Null,
        ),
        Assertion::ArrayLength { pointer, length } => {
            let observed = pointer_value(context.observed, pointer)?
                .as_array()
                .ok_or_else(|| AssertionError::new(format!("{pointer:?} is not an array")))?;
            if observed.len() == *length {
                Ok(())
            } else {
                Err(AssertionError::new(format!(
                    "{pointer:?} length mismatch: expected {length}, observed {}",
                    observed.len()
                )))
            }
        }
        Assertion::ArrayMembers { pointer, members } => {
            let observed = pointer_value(context.observed, pointer)?
                .as_array()
                .ok_or_else(|| AssertionError::new(format!("{pointer:?} is not an array")))?;
            let expected = members
                .iter()
                .map(|member| {
                    context
                        .captures
                        .substitute(member)
                        .map_err(|error| AssertionError::new(error.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            require_equal(
                pointer,
                &Value::Array(observed.clone()),
                &Value::Array(expected),
            )
        }
        Assertion::ObjectKeys { pointer, keys } => {
            let observed = pointer_value(context.observed, pointer)?
                .as_object()
                .ok_or_else(|| AssertionError::new(format!("{pointer:?} is not an object")))?
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>();
            let mut expected = keys.iter().cloned().collect::<BTreeSet<_>>();
            if pointer.is_empty()
                && expected.contains("isError")
                && context.observed.get("resultType").and_then(Value::as_str) == Some("complete")
            {
                expected.insert("resultType".to_owned());
            }
            if observed == expected {
                Ok(())
            } else {
                Err(AssertionError::new(format!(
                    "{pointer:?} object keys mismatch: expected {expected:?}, observed {observed:?}"
                )))
            }
        }
        Assertion::StringEquals { pointer, value } => require_string(
            pointer,
            context.observed,
            |observed| observed == value,
            value,
        ),
        Assertion::StringContains { pointer, value } => require_string(
            pointer,
            context.observed,
            |observed| observed.contains(value),
            &format!("contains {value:?}"),
        ),
        Assertion::StringStartsWith { pointer, value } => require_string(
            pointer,
            context.observed,
            |observed| observed.starts_with(value),
            &format!("starts with {value:?}"),
        ),
        Assertion::StringEndsWith { pointer, value } => require_string(
            pointer,
            context.observed,
            |observed| observed.ends_with(value),
            &format!("ends with {value:?}"),
        ),
        Assertion::ToolError {
            code,
            retryable,
            path,
            generation,
            expected_generation,
            observed_generation,
        } => {
            let error = context
                .error
                .ok_or_else(|| AssertionError::new("expected a tool error observation"))?;
            let failure = error
                .structured_tool_failure()
                .map_err(AssertionError::new)?;
            require_equal(
                "tool-error code",
                &failure["code"],
                &Value::String(code.clone()),
            )?;
            require_equal(
                "tool-error retryability",
                &failure["retryable"],
                &Value::Bool(*retryable),
            )?;
            if let Some(path) = path {
                require_equal(
                    "tool-error path",
                    &failure["path"],
                    &Value::String(path.clone()),
                )?;
            }
            if let Some(generation) = generation {
                let observed = failure
                    .get("observed_generation")
                    .or_else(|| failure.get("expected_generation"))
                    .and_then(Value::as_u64);
                if observed != Some(*generation) {
                    return Err(AssertionError::new(format!(
                        "tool-error generation mismatch: expected {generation}, observed \
                         {observed:?}"
                    )));
                }
            }
            if let Some(expected_generation) = expected_generation {
                require_equal(
                    "tool-error expected generation",
                    &failure["expected_generation"],
                    &Value::from(*expected_generation),
                )?;
            }
            if let Some(observed_generation) = observed_generation {
                require_equal(
                    "tool-error observed generation",
                    &failure["observed_generation"],
                    &Value::from(*observed_generation),
                )?;
            }
            Ok(())
        }
        Assertion::CompactLines { lines } => {
            let text = context
                .observed
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .ok_or_else(|| AssertionError::new("compact response omitted content text"))?;
            for required in lines {
                if !text.lines().any(|line| line == required) {
                    return Err(AssertionError::new(format!(
                        "compact response omitted exact semantic line {required:?}"
                    )));
                }
            }
            Ok(())
        }
        Assertion::CapturedEqual { left, right } => {
            require_captures_equal(context.captures, left, right)
        }
        Assertion::StateUnchanged => {
            let state = require_state(context)?;
            require_equal(
                "normalized public state",
                &normalize_public_value(&state.before),
                &normalize_public_value(&state.after),
            )
        }
        Assertion::CursorDelta { delta } => {
            let state = require_state(context)?;
            let before = state.cursor_before.unwrap_or(0);
            let observed = state
                .cursor_after
                .and_then(|after| after.checked_sub(before));
            if observed == Some(*delta) {
                Ok(())
            } else {
                Err(AssertionError::new(format!(
                    "cursor delta mismatch: expected {delta}, observed {observed:?}"
                )))
            }
        }
        Assertion::SelectedAction {
            path,
            role,
            stage,
            generation,
            state,
        } => {
            let selected = context
                .observed
                .get("structuredContent")
                .unwrap_or(context.observed);
            for (field, expected) in [
                ("path", Value::String(path.clone())),
                ("role", Value::String(role.clone())),
                ("stage", Value::String(stage.clone())),
                ("generation", Value::from(*generation)),
                ("state", Value::String(state.clone())),
            ] {
                require_equal(
                    &format!("selected action {field}"),
                    selected.get(field).unwrap_or(&Value::Null),
                    &expected,
                )?;
            }
            Ok(())
        }
        Assertion::DashboardUrl {
            workspace,
            project,
            path,
        } => {
            let url = context
                .observed
                .pointer("/structuredContent/dashboard/url")
                .or_else(|| context.observed.pointer("/structuredContent/url"))
                .and_then(Value::as_str)
                .ok_or_else(|| AssertionError::new("dashboard response omitted URL"))?;
            let route_and_query = url
                .split_once("://")
                .and_then(|(_, remainder)| remainder.find('/').map(|index| &remainder[index..]))
                .ok_or_else(|| AssertionError::new(format!("dashboard URL is invalid: {url}")))?;
            let (route, query) = route_and_query
                .split_once('?')
                .unwrap_or((route_and_query, ""));
            let segments = route
                .split('/')
                .filter(|segment| !segment.is_empty())
                .collect::<Vec<_>>();
            let has_workspace = segments
                .windows(2)
                .any(|pair| pair == ["workspaces", workspace.as_str()]);
            let has_project = segments
                .windows(2)
                .any(|pair| pair == ["projects", project.as_str()]);
            let selected_path = query.split('&').find_map(|part| {
                part.split_once('=')
                    .filter(|(key, _)| *key == "path")
                    .map(|(_, value)| value.replace("%2F", "/").replace("%2f", "/"))
            });
            if !has_workspace || !has_project || selected_path.as_deref() != Some(path) {
                return Err(AssertionError::new(format!(
                    "dashboard URL selector mismatch: expected workspace={workspace:?} \
                     project={project:?} path={path:?}, observed {url}"
                )));
            }
            Ok(())
        }
        Assertion::GitSpan { commits } => {
            let expected = commits
                .iter()
                .map(|capture| {
                    context
                        .captures
                        .get(capture)
                        .map_err(|error| AssertionError::new(error.to_string()))?
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            AssertionError::new(format!(
                                "Git commit capture {capture:?} is not a string"
                            ))
                        })
                })
                .collect::<Result<BTreeSet<_>, _>>()?;
            let mut observed = BTreeSet::new();
            collect_commit_ids(context.observed, &mut observed);
            if observed == expected {
                Ok(())
            } else {
                Err(AssertionError::new(format!(
                    "Git span mismatch: expected {expected:?}, observed {observed:?}"
                )))
            }
        }
        Assertion::RestartEqual { before, after } => {
            require_captures_equal(context.captures, before, after)
        }
        Assertion::Converges { captures, result } => {
            let expected = normalize_public_value(
                &context
                    .captures
                    .substitute(result)
                    .map_err(|error| AssertionError::new(error.to_string()))?,
            );
            for capture in captures {
                let observed = normalize_public_value(
                    context
                        .captures
                        .get(capture)
                        .map_err(|error| AssertionError::new(error.to_string()))?,
                );
                require_equal(
                    &format!("convergence capture {capture}"),
                    &observed,
                    &expected,
                )?;
            }
            Ok(())
        }
    }
}

fn require_state<'a>(
    context: &'a AssertionContext<'_>,
) -> Result<&'a StateObservation, AssertionError> {
    context
        .state
        .ok_or_else(|| AssertionError::new("assertion requires a state observation"))
}

fn pointer_value<'a>(observed: &'a Value, pointer: &str) -> Result<&'a Value, AssertionError> {
    observed
        .pointer(pointer)
        .ok_or_else(|| AssertionError::new(format!("pointer {pointer:?} did not resolve")))
}

fn require_equal(label: &str, observed: &Value, expected: &Value) -> Result<(), AssertionError> {
    if observed == expected {
        Ok(())
    } else {
        Err(AssertionError::new(format!(
            "{label} mismatch: expected {expected}, observed {observed}"
        )))
    }
}

fn require_string(
    pointer: &str,
    observed: &Value,
    predicate: impl FnOnce(&str) -> bool,
    expected: &str,
) -> Result<(), AssertionError> {
    let observed = pointer_value(observed, pointer)?
        .as_str()
        .ok_or_else(|| AssertionError::new(format!("{pointer:?} is not a string")))?;
    if predicate(observed) {
        Ok(())
    } else {
        Err(AssertionError::new(format!(
            "{pointer:?} string mismatch: expected {expected}, observed {observed:?}"
        )))
    }
}

fn require_captures_equal(
    captures: &CaptureStore,
    left: &str,
    right: &str,
) -> Result<(), AssertionError> {
    let left_value = normalize_public_value(
        captures
            .get(left)
            .map_err(|error| AssertionError::new(error.to_string()))?,
    );
    let right_value = normalize_public_value(
        captures
            .get(right)
            .map_err(|error| AssertionError::new(error.to_string()))?,
    );
    require_equal("captured semantic values", &left_value, &right_value)
}

fn collect_commit_ids(value: &Value, commits: &mut BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            if let Some(commit) = object.get("commit_id").and_then(Value::as_str) {
                commits.insert(commit.to_owned());
            }
            if let Some(commit_ids) = object.get("commit_ids").and_then(Value::as_array) {
                for commit in commit_ids.iter().filter_map(Value::as_str) {
                    commits.insert(commit.to_owned());
                }
            }
            for nested in object.values() {
                collect_commit_ids(nested, commits);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_commit_ids(nested, commits);
            }
        }
        _ => {}
    }
}
