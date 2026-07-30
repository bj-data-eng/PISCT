use std::{collections::BTreeMap, fmt};

use serde_json::Value;

use super::scenario_normalization::normalize_public_value;

const READBACK_RESULT_PREFIX: &str = "readback-result-";
const BARRIER_RESULT_PREFIX: &str = "barrier-result-";
const FIXTURE_REPOSITORY_PATH_PREFIX: &str = "fixture-repository-path-";
const FIXTURE_REPOSITORY_HEAD_PREFIX: &str = "fixture-repository-head-";
const FIXTURE_WORKTREE_PATH_PREFIX: &str = "fixture-worktree-path-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixtureCaptureKey {
    RepositoryPath {
        repository: String,
    },
    RepositoryHead {
        repository: String,
    },
    WorktreePath {
        repository: String,
        worktree: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixtureCaptureId(String);

impl FixtureCaptureId {
    fn repository_path(repository: &str) -> Self {
        Self(format!(
            "{FIXTURE_REPOSITORY_PATH_PREFIX}{}",
            encode_component(repository)
        ))
    }

    fn repository_head(repository: &str) -> Self {
        Self(format!(
            "{FIXTURE_REPOSITORY_HEAD_PREFIX}{}",
            encode_component(repository)
        ))
    }

    fn worktree_path(repository: &str, worktree: &str) -> Self {
        Self(format!(
            "{FIXTURE_WORKTREE_PATH_PREFIX}{}-{}",
            encode_component(repository),
            encode_component(worktree)
        ))
    }

    pub(crate) fn capture_id(&self) -> &str {
        &self.0
    }

    pub(crate) fn decode(&self) -> Option<FixtureCaptureKey> {
        decode_fixture_capture_id(&self.0)
    }
}

pub(crate) fn fixture_capture_ids<'a>(
    repository: &str,
    worktrees: impl IntoIterator<Item = &'a str>,
) -> Vec<FixtureCaptureId> {
    let mut captures = vec![
        FixtureCaptureId::repository_path(repository),
        FixtureCaptureId::repository_head(repository),
    ];
    captures.extend(
        worktrees
            .into_iter()
            .map(|worktree| FixtureCaptureId::worktree_path(repository, worktree)),
    );
    captures
}

fn encode_component(component: &str) -> String {
    format!("{}-{component}", component.len())
}

fn decode_fixture_capture_id(id: &str) -> Option<FixtureCaptureKey> {
    if let Some(encoded) = id.strip_prefix(FIXTURE_REPOSITORY_PATH_PREFIX) {
        let (repository, remainder) = decode_component(encoded)?;
        return remainder
            .is_empty()
            .then_some(FixtureCaptureKey::RepositoryPath {
                repository: repository.to_owned(),
            });
    }
    if let Some(encoded) = id.strip_prefix(FIXTURE_REPOSITORY_HEAD_PREFIX) {
        let (repository, remainder) = decode_component(encoded)?;
        return remainder
            .is_empty()
            .then_some(FixtureCaptureKey::RepositoryHead {
                repository: repository.to_owned(),
            });
    }
    let encoded = id.strip_prefix(FIXTURE_WORKTREE_PATH_PREFIX)?;
    let (repository, remainder) = decode_component(encoded)?;
    let (worktree, remainder) = decode_component(remainder.strip_prefix('-')?)?;
    remainder
        .is_empty()
        .then_some(FixtureCaptureKey::WorktreePath {
            repository: repository.to_owned(),
            worktree: worktree.to_owned(),
        })
}

fn decode_component(encoded: &str) -> Option<(&str, &str)> {
    let separator = encoded.find('-')?;
    let length = encoded[..separator].parse::<usize>().ok()?;
    let value_and_remainder = &encoded[separator + 1..];
    let value = value_and_remainder.get(..length)?;
    Some((value, &value_and_remainder[length..]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadbackResultId(String);

impl ReadbackResultId {
    pub(crate) fn for_step(step_id: &str) -> Self {
        Self(format!("{READBACK_RESULT_PREFIX}{step_id}"))
    }

    pub(crate) fn capture_id(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BarrierResultId(String);

impl BarrierResultId {
    pub(crate) fn for_group(group_id: &str) -> Self {
        Self(format!("{BARRIER_RESULT_PREFIX}{group_id}"))
    }

    pub(crate) fn capture_id(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureSource {
    FixturePath,
    FixtureHead,
    Response,
    GitCommit,
    ParallelResponse,
    ReadbackResult,
    BarrierResult,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NormalizedReadbackResult {
    value: Value,
}

impl NormalizedReadbackResult {
    pub(crate) fn new(value: &Value) -> Self {
        Self {
            value: normalize_public_value(value),
        }
    }

    pub(crate) fn value(&self) -> &Value {
        &self.value
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OrderedBarrierResult {
    values: Vec<Value>,
}

impl OrderedBarrierResult {
    pub(crate) fn new<'a>(values: impl IntoIterator<Item = &'a Value>) -> Self {
        Self {
            values: values.into_iter().map(normalize_public_value).collect(),
        }
    }

    pub(crate) fn values(&self) -> &[Value] {
        &self.values
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CaptureError {
    Duplicate { id: String },
    Unknown { id: String },
    IncompleteParallel { id: String },
    InvalidReference,
    MissingPointer { id: String, pointer: String },
}

impl fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate { id } => write!(formatter, "capture {id:?} was already published"),
            Self::Unknown { id } => write!(formatter, "capture {id:?} is unknown"),
            Self::IncompleteParallel { id } => {
                write!(formatter, "parallel capture {id:?} is not complete")
            }
            Self::InvalidReference => {
                formatter.write_str("reference object must contain only one string $ref")
            }
            Self::MissingPointer { id, pointer } => {
                write!(
                    formatter,
                    "capture {id:?} pointer {pointer:?} did not resolve"
                )
            }
        }
    }
}

#[derive(Debug, Clone)]
struct CapturedValue {
    value: Value,
    source: CaptureSource,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CaptureStore {
    values: BTreeMap<String, CapturedValue>,
    pending_parallel: BTreeMap<String, ()>,
}

impl CaptureStore {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn publish(
        &mut self,
        id: &str,
        value: Value,
        source: CaptureSource,
    ) -> Result<(), CaptureError> {
        if self.values.contains_key(id) || self.pending_parallel.contains_key(id) {
            return Err(CaptureError::Duplicate { id: id.to_owned() });
        }
        self.values
            .insert(id.to_owned(), CapturedValue { value, source });
        Ok(())
    }

    pub(crate) fn capture_pointer(
        &mut self,
        id: &str,
        pointer: &str,
        observed: &Value,
        source: CaptureSource,
    ) -> Result<(), CaptureError> {
        let value =
            observed
                .pointer(pointer)
                .cloned()
                .ok_or_else(|| CaptureError::MissingPointer {
                    id: id.to_owned(),
                    pointer: pointer.to_owned(),
                })?;
        self.publish(id, value, source)
    }

    pub(crate) fn reserve_parallel<'a>(
        &mut self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), CaptureError> {
        for id in ids {
            if self.values.contains_key(id) || self.pending_parallel.contains_key(id) {
                return Err(CaptureError::Duplicate { id: id.to_owned() });
            }
            self.pending_parallel.insert(id.to_owned(), ());
        }
        Ok(())
    }

    pub(crate) fn publish_parallel(
        &mut self,
        id: &str,
        value: Value,
        source: CaptureSource,
    ) -> Result<(), CaptureError> {
        if self.pending_parallel.remove(id).is_none() {
            return Err(CaptureError::Unknown { id: id.to_owned() });
        }
        self.values
            .insert(id.to_owned(), CapturedValue { value, source });
        Ok(())
    }

    pub(crate) fn publish_readback(
        &mut self,
        id: ReadbackResultId,
        result: NormalizedReadbackResult,
    ) -> Result<(), CaptureError> {
        self.publish(id.capture_id(), result.value, CaptureSource::ReadbackResult)
    }

    pub(crate) fn reserve_barrier(&mut self, id: BarrierResultId) -> Result<(), CaptureError> {
        self.reserve_parallel([id.capture_id()])
    }

    pub(crate) fn publish_barrier(
        &mut self,
        id: BarrierResultId,
        result: OrderedBarrierResult,
    ) -> Result<(), CaptureError> {
        self.publish_parallel(
            id.capture_id(),
            Value::Array(result.values),
            CaptureSource::BarrierResult,
        )
    }

    pub(crate) fn get(&self, id: &str) -> Result<&Value, CaptureError> {
        if let Some(value) = self.values.get(id) {
            return Ok(&value.value);
        }
        if self.pending_parallel.contains_key(id) {
            return Err(CaptureError::IncompleteParallel { id: id.to_owned() });
        }
        Err(CaptureError::Unknown { id: id.to_owned() })
    }

    pub(crate) fn source(&self, id: &str) -> Option<CaptureSource> {
        self.values.get(id).map(|capture| capture.source)
    }

    pub(crate) fn retained_readbacks(&self) -> BTreeMap<String, NormalizedReadbackResult> {
        self.values
            .iter()
            .filter(|(_, captured)| captured.source == CaptureSource::ReadbackResult)
            .map(|(id, captured)| {
                (
                    id.clone(),
                    NormalizedReadbackResult {
                        value: captured.value.clone(),
                    },
                )
            })
            .collect()
    }

    pub(crate) fn ordered_barrier_results(&self) -> BTreeMap<String, OrderedBarrierResult> {
        self.values
            .iter()
            .filter(|(_, captured)| captured.source == CaptureSource::BarrierResult)
            .map(|(id, captured)| {
                let values = captured
                    .value
                    .as_array()
                    .expect("barrier publication stores one ordered array")
                    .clone();
                (id.clone(), OrderedBarrierResult { values })
            })
            .collect()
    }

    pub(crate) fn substitute(&self, authored: &Value) -> Result<Value, CaptureError> {
        match authored {
            Value::Object(object) => {
                if let Some(reference) = object.get("$ref") {
                    if object.len() != 1 {
                        return Err(CaptureError::InvalidReference);
                    }
                    let id = reference.as_str().ok_or(CaptureError::InvalidReference)?;
                    return self.get(id).cloned();
                }
                object
                    .iter()
                    .map(|(key, value)| {
                        self.substitute(value)
                            .map(|substituted| (key.clone(), substituted))
                    })
                    .collect()
            }
            Value::Array(values) => values.iter().map(|value| self.substitute(value)).collect(),
            _ => Ok(authored.clone()),
        }
    }
}
