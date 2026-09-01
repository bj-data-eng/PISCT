//! Canonical, versioned adapters between core values and `pisct-db` bytes.

use pisct_db::{DocumentBody, FactKey, FactTuple, InputFact, RelationName};
use pisct_state_machine::Value;
use serde::{Serialize, de::DeserializeOwned};

use crate::error::{CoreError, ErrorKind, Phase};

const RELATION_PREFIX: &str = "pisct.core.v1.";

/// Every authoritative relation owned by this version of the core.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Relation {
    StorageContract,
    WorkspaceEpoch,
    RepositoryAttachment,
    ProjectEpoch,
    ProjectState,
    Draft,
    Candidate,
    Selection,
    PlanningDocument,
    NamedReference,
    Dependency,
    Lineage,
    LifecycleBasis,
    LifecycleBasisRevision,
    Attempt,
    AttemptOutcome,
    Effect,
    EffectOutcome,
    LifecycleReview,
    LifecycleFinding,
    Adjudication,
    FindingResolution,
    GitBasis,
    VersionDecision,
}

impl Relation {
    pub(crate) const ALL: [Self; 24] = [
        Self::StorageContract,
        Self::WorkspaceEpoch,
        Self::RepositoryAttachment,
        Self::ProjectEpoch,
        Self::ProjectState,
        Self::Draft,
        Self::Candidate,
        Self::Selection,
        Self::PlanningDocument,
        Self::NamedReference,
        Self::Dependency,
        Self::Lineage,
        Self::LifecycleBasis,
        Self::LifecycleBasisRevision,
        Self::Attempt,
        Self::AttemptOutcome,
        Self::Effect,
        Self::EffectOutcome,
        Self::LifecycleReview,
        Self::LifecycleFinding,
        Self::Adjudication,
        Self::FindingResolution,
        Self::GitBasis,
        Self::VersionDecision,
    ];

    pub(crate) const fn suffix(self) -> &'static str {
        match self {
            Self::StorageContract => "storage_contract",
            Self::WorkspaceEpoch => "workspace_epoch",
            Self::RepositoryAttachment => "repository_attachment",
            Self::ProjectEpoch => "project_epoch",
            Self::ProjectState => "project_state",
            Self::Draft => "draft",
            Self::Candidate => "candidate",
            Self::Selection => "selection",
            Self::PlanningDocument => "planning_document",
            Self::NamedReference => "named_reference",
            Self::Dependency => "dependency",
            Self::Lineage => "lineage",
            Self::LifecycleBasis => "lifecycle_basis",
            Self::LifecycleBasisRevision => "lifecycle_basis_revision",
            Self::Attempt => "attempt",
            Self::AttemptOutcome => "attempt_outcome",
            Self::Effect => "effect",
            Self::EffectOutcome => "effect_outcome",
            Self::LifecycleReview => "lifecycle_review",
            Self::LifecycleFinding => "lifecycle_finding",
            Self::Adjudication => "adjudication",
            Self::FindingResolution => "finding_resolution",
            Self::GitBasis => "git_basis",
            Self::VersionDecision => "version_decision",
        }
    }

    pub(crate) fn name(self) -> RelationName {
        RelationName::new(format!("{RELATION_PREFIX}{}", self.suffix()))
            .expect("core relation names are nonempty")
    }

    pub(crate) fn parse(name: &str) -> Result<Option<Self>, CoreError> {
        let Some(suffix) = name.strip_prefix(RELATION_PREFIX) else {
            return if name.starts_with("pisct.core.") {
                Err(CoreError::message(
                    ErrorKind::Unsupported,
                    Phase::Decode,
                    format!("unsupported core relation `{name}`"),
                ))
            } else {
                Ok(None)
            };
        };
        Self::ALL
            .into_iter()
            .find(|relation| relation.suffix() == suffix)
            .map(Some)
            .ok_or_else(|| corrupt(format!("unknown core relation `{name}`")))
    }
}

pub(crate) fn input_fact(relation: Relation, value: Value) -> InputFact {
    InputFact::new(
        FactKey::new(relation.name(), FactTuple::new(value.encode())),
        None,
    )
}

pub(crate) fn decode_fact(fact: &InputFact) -> Result<Option<(Relation, Value)>, CoreError> {
    let Some(relation) = Relation::parse(fact.key().relation().as_str())? else {
        return Ok(None);
    };
    if fact.provenance().is_some() {
        return Err(corrupt(format!(
            "core relation `{}` carries unsupported fact provenance",
            fact.key().relation()
        )));
    }
    let value = Value::decode(fact.key().tuple().as_bytes()).map_err(|error| {
        corrupt(format!(
            "core relation `{}` has a malformed tuple: {error}",
            fact.key().relation()
        ))
    })?;
    Ok(Some((relation, value)))
}

pub(crate) fn document_body(value: Value) -> DocumentBody {
    DocumentBody::new(value.encode())
}

pub(crate) fn decode_document(body: &DocumentBody, label: &str) -> Result<Value, CoreError> {
    Value::decode(body.as_bytes())
        .map_err(|error| corrupt(format!("{label} is malformed: {error}")))
}

pub(crate) fn tuple(values: impl IntoIterator<Item = Value>) -> Value {
    Value::Tuple(values.into_iter().collect())
}

/// Encodes one strict public model into a versioned immutable JSON envelope.
///
/// Natural identity remains in typed relation fields. JSON is used only for
/// the immutable payload so the public model's constructor-backed Serde is the
/// single validation boundary rather than a second handwritten field model.
pub(crate) fn canonical_json<T: Serialize>(
    type_name: &'static str,
    value: &T,
) -> Result<Value, CoreError> {
    let bytes = serde_json::to_vec(value).map_err(|error| {
        CoreError::with_source(
            ErrorKind::InvalidInput,
            Phase::Normalize,
            format!("failed to encode canonical `{type_name}` document"),
            error,
        )
    })?;
    Ok(Value::Record {
        type_name: type_name.to_owned(),
        fields: vec![Value::Bytes(bytes)],
    })
}

/// Decodes and canonicalizes one immutable JSON envelope.
pub(crate) fn decode_canonical_json<T>(
    value: &Value,
    type_name: &'static str,
    label: &str,
) -> Result<T, CoreError>
where
    T: DeserializeOwned + Serialize,
{
    let Value::Record {
        type_name: actual,
        fields,
    } = value
    else {
        return Err(corrupt(format!("{label} is not a `{type_name}` document")));
    };
    let [Value::Bytes(bytes)] = fields.as_slice() else {
        return Err(corrupt(format!("{label} is not a `{type_name}` document")));
    };
    if actual != type_name {
        return Err(corrupt(format!(
            "{label} has unexpected document type `{actual}`"
        )));
    }
    let decoded = serde_json::from_slice::<T>(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            format!("{label} has invalid canonical JSON"),
            error,
        )
    })?;
    let canonical = serde_json::to_vec(&decoded).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            format!("{label} cannot be canonically re-encoded"),
            error,
        )
    })?;
    if canonical != *bytes {
        return Err(corrupt(format!("{label} uses noncanonical JSON encoding")));
    }
    Ok(decoded)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relation_codec_is_closed_and_canonical() {
        for relation in Relation::ALL {
            let name = relation.name();
            assert_eq!(
                Relation::parse(name.as_str()).expect("parse"),
                Some(relation)
            );
        }
        assert!(
            Relation::parse("someone.else.v1.fact")
                .expect("foreign")
                .is_none()
        );
        assert!(Relation::parse("pisct.core.v1.future").is_err());
        assert!(Relation::parse("pisct.core.v2.project_epoch").is_err());
    }

    #[test]
    fn fact_codec_rejects_trailing_bytes() {
        let fact = input_fact(Relation::ProjectEpoch, tuple([Value::U64(1)]));
        assert!(decode_fact(&fact).is_ok());

        let mut bytes = fact.key().tuple().as_bytes().to_vec();
        bytes.push(0);
        let malformed = InputFact::new(
            FactKey::new(Relation::ProjectEpoch.name(), FactTuple::new(bytes)),
            None,
        );
        assert!(decode_fact(&malformed).is_err());
    }
}
