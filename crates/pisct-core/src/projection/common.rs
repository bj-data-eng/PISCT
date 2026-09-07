use std::{collections::BTreeMap, str::FromStr};

use pisct_state_machine::Value;

use crate::{
    CoreError, DraftRevision, ErrorKind, FindingNumber, Phase, ProjectEpoch, ProjectKey,
    ProjectPath, ProjectRevision, Result, RevisionPath, RoleAttemptPath, WorkspaceName,
    persistence::{DocumentEncoder, PreparedDocument},
    state::{DocumentReference, DomainState},
};

pub(super) fn resolve_document(
    persistence: &impl DocumentEncoder,
    domain: &DomainState,
    existing: Option<DocumentReference>,
    expected: Value,
    label: &str,
    prepared: &mut Vec<PreparedDocument>,
) -> Result<DocumentReference> {
    if let Some(reference) = existing {
        let stored = domain
            .document(reference)
            .ok_or_else(|| corrupt(format!("{label} body is missing")))?;
        if stored != &expected {
            return Err(conflict(format!(
                "immutable {label} identity already has different meaning"
            )));
        }
        Ok(reference)
    } else {
        let document = persistence.prepare_document(expected)?;
        let reference = document.reference();
        prepared.push(document);
        Ok(reference)
    }
}

pub(super) fn insert_unique<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    key: K,
    value: V,
    label: &str,
) -> Result<()> {
    if map.insert(key, value).is_some() {
        Err(corrupt(format!("duplicate {label} natural identity")))
    } else {
        Ok(())
    }
}

pub(super) fn project_key(
    workspace_value: &Value,
    project_value: &Value,
    label: &str,
) -> Result<ProjectKey> {
    let workspace = workspace(workspace_value, &format!("{label} workspace"))?;
    let project = ProjectPath::from_str(text(project_value, &format!("{label} project"))?)
        .map_err(|error| corrupt(format!("invalid {label} project: {error}")))?;
    Ok(ProjectKey::new(workspace, project))
}

pub(super) fn workspace(value: &Value, label: &str) -> Result<WorkspaceName> {
    WorkspaceName::new(text(value, label)?.to_owned())
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn revision_path(value: &Value, label: &str) -> Result<RevisionPath> {
    RevisionPath::from_str(text(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn role_attempt(value: &Value, label: &str) -> Result<RoleAttemptPath> {
    RoleAttemptPath::from_str(text(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn project_revision(value: &Value, label: &str) -> Result<ProjectRevision> {
    let value = unsigned(value, label)?;
    let value = u32::try_from(value).map_err(|_| corrupt(format!("{label} exceeds u32")))?;
    ProjectRevision::new(value).map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn project_epoch(value: &Value, label: &str) -> Result<ProjectEpoch> {
    ProjectEpoch::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn next_project_epoch(domain: &DomainState, key: &ProjectKey) -> Result<ProjectEpoch> {
    let current = domain
        .project_epoch(key)
        .ok_or_else(|| corrupt("lifecycle mutation requires an existing project epoch"))?
        .epoch();
    let next = current.checked_add(1).ok_or_else(|| {
        CoreError::message(
            ErrorKind::ResourceLimit,
            Phase::Persist,
            "project epoch is exhausted",
        )
    })?;
    ProjectEpoch::new(next).map_err(|error| corrupt(format!("invalid next project epoch: {error}")))
}

pub(super) fn optional_project_revision(
    value: &Value,
    label: &str,
) -> Result<Option<ProjectRevision>> {
    let Value::Tuple(values) = value else {
        return Err(corrupt(format!("{label} is not a canonical option")));
    };
    match values.as_slice() {
        [] => Ok(None),
        [value] => project_revision(value, label).map(Some),
        _ => Err(corrupt(format!("{label} is not a canonical option"))),
    }
}

pub(super) fn draft_revision(value: &Value, label: &str) -> Result<DraftRevision> {
    DraftRevision::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn finding_number(value: &Value, label: &str) -> Result<FindingNumber> {
    let value = unsigned(value, label)?;
    let value = u32::try_from(value).map_err(|_| corrupt(format!("{label} exceeds u32")))?;
    FindingNumber::new(value).map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(super) fn document_reference(value: &Value, label: &str) -> Result<DocumentReference> {
    DocumentReference::from_value(value, label)
}

pub(super) fn text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    if let Value::Text(value) = value {
        Ok(value)
    } else {
        Err(corrupt(format!("{label} is not text")))
    }
}

pub(super) fn unsigned(value: &Value, label: &str) -> Result<u64> {
    if let Value::U64(value) = value {
        Ok(*value)
    } else {
        Err(corrupt(format!("{label} is not an unsigned integer")))
    }
}

pub(super) fn boolean(value: &Value, label: &str) -> Result<bool> {
    if let Value::Bool(value) = value {
        Ok(*value)
    } else {
        Err(corrupt(format!("{label} is not Boolean")))
    }
}

pub(super) fn workspace_value(workspace: &WorkspaceName) -> Value {
    Value::Text(workspace.as_str().to_owned())
}

pub(super) fn enum_variant(value: &Value, expected: &str, label: &str) -> Result<u16> {
    let Value::Enum { type_name, variant } = value else {
        return Err(corrupt(format!("{label} is not a canonical enum")));
    };
    if type_name == expected {
        Ok(*variant)
    } else {
        Err(corrupt(format!("{label} has an unknown type")))
    }
}

pub(super) fn record_fields<'value>(
    value: &'value Value,
    expected: &str,
    label: &str,
) -> Result<&'value [Value]> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt(format!("{label} is not a canonical record")));
    };
    if type_name == expected {
        Ok(fields)
    } else {
        Err(corrupt(format!("{label} has an unknown type")))
    }
}

pub(super) fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

pub(super) fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Validate, message)
}
