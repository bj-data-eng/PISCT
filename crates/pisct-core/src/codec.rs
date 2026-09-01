//! Canonical, versioned adapters between core values and `pisct-db` bytes.

use pisct_db::{DocumentBody, FactKey, FactTuple, InputFact, RelationName};
use pisct_state_machine::Value;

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
    Attempt,
    AttemptOutcome,
    Effect,
    EffectOutcome,
    Review,
    Finding,
    FindingResolution,
    GitBasis,
    VersionDecision,
}

impl Relation {
    pub(crate) const ALL: [Self; 21] = [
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
        Self::Attempt,
        Self::AttemptOutcome,
        Self::Effect,
        Self::EffectOutcome,
        Self::Review,
        Self::Finding,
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
            Self::Attempt => "attempt",
            Self::AttemptOutcome => "attempt_outcome",
            Self::Effect => "effect",
            Self::EffectOutcome => "effect_outcome",
            Self::Review => "review",
            Self::Finding => "finding",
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
