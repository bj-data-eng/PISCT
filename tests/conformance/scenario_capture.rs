use std::{collections::BTreeMap, fmt};

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureSource {
    FixturePath,
    FixtureHead,
    Response,
    GitCommit,
    ParallelResponse,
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
