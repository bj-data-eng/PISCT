//! Authoritative in-memory state reconstructed from the domain-owned database
//! namespace.
//!
//! This module deliberately stores only inputs to the compiled rule program.
//! Readiness, closure, prompts, dashboards, and every other derived projection
//! are rebuilt by consumers after a load.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};

use pisct_db::{DocumentId, InputFact, Revision};
use pisct_state_machine::Value;

use crate::{
    codec::{self, Relation},
    error::{CoreError, ErrorKind, Phase, Result},
    identity::ProjectKey,
    limits::CoreLimits,
    model::WorkspaceName,
    path::ProjectPath,
};

const STORAGE_FAMILY_VERSION: u64 = 2;
const DOCUMENT_REFERENCE_TYPE: &str = "pisct.core.v2.document_ref";
const STORAGE_CONTRACT_TYPE: &str = "pisct.core.v2.storage_contract";
const WORKSPACE_EPOCH_TYPE: &str = "pisct.core.v2.workspace_epoch";
const PROJECT_EPOCH_TYPE: &str = "pisct.core.v2.project_epoch";
const PURGE_MARKER_TYPE: &str = "pisct.core.v2.planning_purge_marker";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlanningPurgeMarker {
    project: ProjectPath,
    target: crate::PlanningPath,
    project_epoch: u64,
    workspace_epoch: u64,
}

impl PlanningPurgeMarker {
    pub(crate) const fn new(
        project: ProjectPath,
        target: crate::PlanningPath,
        project_epoch: u64,
        workspace_epoch: u64,
    ) -> Self {
        Self {
            project,
            target,
            project_epoch,
            workspace_epoch,
        }
    }
    pub(crate) const fn project(self) -> ProjectPath {
        self.project
    }
    pub(crate) const fn target(self) -> crate::PlanningPath {
        self.target
    }
    pub(crate) const fn project_epoch(self) -> u64 {
        self.project_epoch
    }
    pub(crate) const fn workspace_epoch(self) -> u64 {
        self.workspace_epoch
    }
}

/// An exact immutable database document revision.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct DocumentReference {
    document_id: DocumentId,
    revision: Revision,
}

impl DocumentReference {
    pub(crate) const fn new(document_id: DocumentId, revision: Revision) -> Self {
        Self {
            document_id,
            revision,
        }
    }

    pub(crate) const fn document_id(self) -> DocumentId {
        self.document_id
    }

    pub(crate) const fn revision(self) -> Revision {
        self.revision
    }

    pub(crate) fn to_value(self) -> Value {
        Value::Record {
            type_name: DOCUMENT_REFERENCE_TYPE.to_owned(),
            fields: vec![
                Value::I64(self.document_id.get()),
                Value::I64(self.revision.get()),
            ],
        }
    }

    pub(crate) fn from_value(value: &Value, label: &str) -> Result<Self> {
        let Value::Record { type_name, fields } = value else {
            return Err(corrupt(format!(
                "{label} is not an exact document reference"
            )));
        };
        if type_name != DOCUMENT_REFERENCE_TYPE || fields.len() != 2 {
            return Err(corrupt(format!(
                "{label} is not an exact document reference"
            )));
        }
        let document_id = expect_positive_i64(&fields[0], &format!("{label} document id"))?;
        let revision = expect_positive_i64(&fields[1], &format!("{label} revision"))?;
        Ok(Self::new(
            DocumentId::new(document_id)
                .ok_or_else(|| corrupt(format!("{label} document id is not positive")))?,
            Revision::new(revision)
                .ok_or_else(|| corrupt(format!("{label} revision is not positive")))?,
        ))
    }
}

/// One canonical authoritative core fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AuthoritativeFact {
    relation: Relation,
    tuple: Value,
}

impl AuthoritativeFact {
    pub(crate) fn new(relation: Relation, fields: impl IntoIterator<Item = Value>) -> Result<Self> {
        Self::decode(relation, codec::tuple(fields))
    }

    pub(crate) fn decode(relation: Relation, tuple: Value) -> Result<Self> {
        let Value::Tuple(fields) = &tuple else {
            return Err(corrupt(format!(
                "core relation `{}` is not a tuple",
                relation.name()
            )));
        };
        validate_relation_shape(relation, fields)?;
        let fact = Self { relation, tuple };
        // Walking the value here makes malformed document-reference records a
        // decode error even when the referenced document is loaded later.
        fact.document_references()?;
        Ok(fact)
    }

    pub(crate) const fn relation(&self) -> Relation {
        self.relation
    }

    pub(crate) fn fields(&self) -> &[Value] {
        match &self.tuple {
            Value::Tuple(fields) => fields,
            _ => unreachable!("AuthoritativeFact construction requires a tuple"),
        }
    }

    pub(crate) fn to_input_fact(&self) -> InputFact {
        codec::input_fact(self.relation, self.tuple.clone())
    }

    pub(crate) fn document_references(&self) -> Result<BTreeSet<DocumentReference>> {
        let mut references = BTreeSet::new();
        collect_document_references(&self.tuple, &mut references)?;
        Ok(references)
    }
}

impl Ord for AuthoritativeFact {
    fn cmp(&self, other: &Self) -> Ordering {
        self.relation
            .suffix()
            .cmp(other.relation.suffix())
            .then_with(|| self.tuple.cmp(&other.tuple))
    }
}

impl PartialOrd for AuthoritativeFact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A logical mutation epoch guarded by an exact database document revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct EpochAnchor {
    epoch: u64,
    document: DocumentReference,
    last_planning_purge: Option<PlanningPurgeMarker>,
}

impl EpochAnchor {
    pub(crate) fn new(epoch: u64, document: DocumentReference) -> Result<Self> {
        if epoch == 0 {
            return Err(corrupt("a persisted epoch must be positive"));
        }
        Ok(Self {
            epoch,
            document,
            last_planning_purge: None,
        })
    }

    pub(crate) const fn epoch(self) -> u64 {
        self.epoch
    }

    pub(crate) const fn document(self) -> DocumentReference {
        self.document
    }

    pub(crate) const fn last_planning_purge(self) -> Option<PlanningPurgeMarker> {
        self.last_planning_purge
    }

    fn with_last_planning_purge(mut self, marker: Option<PlanningPurgeMarker>) -> Self {
        self.last_planning_purge = marker;
        self
    }
}

/// Complete authoritative core inputs at one observed database state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DomainState {
    limits: CoreLimits,
    facts: BTreeSet<AuthoritativeFact>,
    documents: BTreeMap<DocumentReference, Value>,
    storage_contract: DocumentReference,
    workspace_epochs: BTreeMap<WorkspaceName, EpochAnchor>,
    project_epochs: BTreeMap<ProjectKey, EpochAnchor>,
}

impl DomainState {
    pub(crate) fn from_parts(
        limits: CoreLimits,
        facts: BTreeSet<AuthoritativeFact>,
        documents: BTreeMap<DocumentReference, Value>,
    ) -> Result<Self> {
        if facts.is_empty() {
            return Err(corrupt("core state has no storage contract"));
        }

        let referenced = referenced_documents_in_facts(&facts)?;
        for reference in &referenced {
            if !documents.contains_key(reference) {
                return Err(corrupt(format!(
                    "core fact references missing document {} revision {}",
                    reference.document_id(),
                    reference.revision()
                )));
            }
        }
        if let Some(unreferenced) = documents.keys().find(|key| !referenced.contains(key)) {
            return Err(corrupt(format!(
                "loaded document {} revision {} is not referenced by current core facts",
                unreferenced.document_id(),
                unreferenced.revision()
            )));
        }

        let storage_contract = parse_storage_contract(&facts)?;
        let contract_body = documents
            .get(&storage_contract)
            .ok_or_else(|| corrupt("storage-contract document is missing"))?;
        validate_storage_contract_body(contract_body, &limits)?;

        let mut workspace_epochs = BTreeMap::new();
        let mut project_epochs = BTreeMap::new();
        for fact in &facts {
            match fact.relation() {
                Relation::WorkspaceEpoch => {
                    let (workspace, anchor) = parse_workspace_epoch(fact)?;
                    let marker = validate_workspace_epoch_body(
                        documents
                            .get(&anchor.document())
                            .ok_or_else(|| corrupt("workspace epoch document is missing"))?,
                        &workspace,
                        anchor.epoch(),
                    )?;
                    let anchor = anchor.with_last_planning_purge(marker);
                    if workspace_epochs.insert(workspace, anchor).is_some() {
                        return Err(corrupt(
                            "workspace has contradictory current epoch pointers",
                        ));
                    }
                }
                Relation::ProjectEpoch => {
                    let (project, anchor) = parse_project_epoch(fact)?;
                    let marker = validate_project_epoch_body(
                        documents
                            .get(&anchor.document())
                            .ok_or_else(|| corrupt("project epoch document is missing"))?,
                        &project,
                        anchor.epoch(),
                    )?;
                    let anchor = anchor.with_last_planning_purge(marker);
                    if project_epochs.insert(project, anchor).is_some() {
                        return Err(corrupt("project has contradictory current epoch pointers"));
                    }
                }
                _ => {}
            }
        }

        Ok(Self {
            limits,
            facts,
            documents,
            storage_contract,
            workspace_epochs,
            project_epochs,
        })
    }

    pub(crate) const fn limits(&self) -> &CoreLimits {
        &self.limits
    }

    pub(crate) fn facts(&self) -> impl ExactSizeIterator<Item = &AuthoritativeFact> {
        self.facts.iter()
    }

    pub(crate) fn document(&self, reference: DocumentReference) -> Option<&Value> {
        self.documents.get(&reference)
    }

    pub(crate) fn workspace_epoch(&self, workspace: &WorkspaceName) -> Option<EpochAnchor> {
        self.workspace_epochs.get(workspace).copied()
    }

    pub(crate) fn workspace_names(&self) -> impl ExactSizeIterator<Item = &WorkspaceName> {
        self.workspace_epochs.keys()
    }

    pub(crate) const fn storage_contract(&self) -> DocumentReference {
        self.storage_contract
    }

    pub(crate) fn project_epoch(&self, project: &ProjectKey) -> Option<EpochAnchor> {
        self.project_epochs.get(project).copied()
    }

    pub(crate) fn guard_documents(&self) -> impl Iterator<Item = DocumentReference> + '_ {
        std::iter::once(self.storage_contract)
            .chain(
                self.workspace_epochs
                    .values()
                    .map(|anchor| anchor.document()),
            )
            .chain(self.project_epochs.values().map(|anchor| anchor.document()))
    }

    pub(crate) fn cloned_facts(&self) -> BTreeSet<AuthoritativeFact> {
        self.facts.clone()
    }

    pub(crate) fn cloned_documents(&self) -> BTreeMap<DocumentReference, Value> {
        self.documents.clone()
    }
}

pub(crate) fn referenced_documents_in_facts(
    facts: &BTreeSet<AuthoritativeFact>,
) -> Result<BTreeSet<DocumentReference>> {
    let mut references = BTreeSet::new();
    for fact in facts {
        references.extend(fact.document_references()?);
    }
    Ok(references)
}

pub(crate) fn storage_contract_body(limits: &CoreLimits) -> Value {
    Value::Record {
        type_name: STORAGE_CONTRACT_TYPE.to_owned(),
        fields: std::iter::once(Value::U64(STORAGE_FAMILY_VERSION))
            .chain(limit_values(limits).into_iter().map(Value::U64))
            .collect(),
    }
}

pub(crate) fn storage_contract_fact(document: DocumentReference) -> AuthoritativeFact {
    AuthoritativeFact::new(Relation::StorageContract, [document.to_value()])
        .expect("the crate-owned storage-contract tuple is valid")
}

pub(crate) fn workspace_epoch_body(workspace: &WorkspaceName, epoch: u64) -> Value {
    workspace_epoch_body_with_marker(workspace, epoch, None)
}

pub(crate) fn workspace_epoch_body_with_marker(
    workspace: &WorkspaceName,
    epoch: u64,
    marker: Option<PlanningPurgeMarker>,
) -> Value {
    Value::Record {
        type_name: WORKSPACE_EPOCH_TYPE.to_owned(),
        fields: vec![
            Value::Text(workspace.as_str().to_owned()),
            Value::U64(epoch),
            encode_purge_marker(marker),
        ],
    }
}

pub(crate) fn workspace_epoch_fact(
    workspace: &WorkspaceName,
    epoch: u64,
    document: DocumentReference,
) -> AuthoritativeFact {
    AuthoritativeFact::new(
        Relation::WorkspaceEpoch,
        [
            Value::Text(workspace.as_str().to_owned()),
            Value::U64(epoch),
            document.to_value(),
        ],
    )
    .expect("the crate-owned workspace-epoch tuple is valid")
}

pub(crate) fn project_epoch_body(project: &ProjectKey, epoch: u64) -> Value {
    project_epoch_body_with_marker(project, epoch, None)
}

pub(crate) fn project_epoch_body_with_marker(
    project: &ProjectKey,
    epoch: u64,
    marker: Option<PlanningPurgeMarker>,
) -> Value {
    Value::Record {
        type_name: PROJECT_EPOCH_TYPE.to_owned(),
        fields: vec![
            Value::Text(project.workspace().as_str().to_owned()),
            Value::Text(project.project().to_string()),
            Value::U64(epoch),
            encode_purge_marker(marker),
        ],
    }
}

pub(crate) fn project_epoch_fact(
    project: &ProjectKey,
    epoch: u64,
    document: DocumentReference,
) -> AuthoritativeFact {
    AuthoritativeFact::new(
        Relation::ProjectEpoch,
        [
            Value::Text(project.workspace().as_str().to_owned()),
            Value::Text(project.project().to_string()),
            Value::U64(epoch),
            document.to_value(),
        ],
    )
    .expect("the crate-owned project-epoch tuple is valid")
}

fn validate_relation_shape(relation: Relation, fields: &[Value]) -> Result<()> {
    let expected = match relation {
        Relation::StorageContract => 1,
        Relation::WorkspaceEpoch => 3,
        Relation::ProjectEpoch => 4,
        Relation::ProjectState => 4,
        Relation::Draft => 6,
        Relation::Candidate => 7,
        Relation::Selection => 2,
        Relation::PlanningDocument => 4,
        Relation::NamedReference => 4,
        Relation::Dependency => 3,
        Relation::Lineage => 6,
        Relation::LifecycleBasis => 4,
        Relation::LifecycleBasisRevision => 5,
        Relation::Attempt | Relation::AttemptOutcome => 5,
        Relation::Effect | Relation::EffectOutcome => 7,
        Relation::LifecycleReview => 5,
        Relation::LifecycleFinding => 5,
        Relation::Adjudication => 6,
        Relation::FindingResolution => 6,
        Relation::VersionDecision => 5,
        Relation::PurgeBaseline => 3,
        Relation::RepositoryAttachment => 4,
        Relation::GitBasis => 5,
        Relation::GitBasisOwner => 4,
        Relation::GitBasisRetired => 3,
    };
    if fields.len() != expected {
        return Err(corrupt(format!(
            "core relation `{}` has {} fields, expected {expected}",
            relation.name(),
            fields.len()
        )));
    }
    Ok(())
}

fn collect_document_references(
    value: &Value,
    references: &mut BTreeSet<DocumentReference>,
) -> Result<()> {
    match value {
        Value::Record { type_name, fields } if type_name == DOCUMENT_REFERENCE_TYPE => {
            references.insert(DocumentReference::from_value(value, "fact field")?);
        }
        Value::Tuple(values) | Value::Record { fields: values, .. } => {
            for value in values {
                collect_document_references(value, references)?;
            }
        }
        Value::Newtype { value, .. } => collect_document_references(value, references)?,
        Value::Bool(_)
        | Value::I64(_)
        | Value::U64(_)
        | Value::Text(_)
        | Value::Bytes(_)
        | Value::Enum { .. } => {}
    }
    Ok(())
}

fn parse_storage_contract(facts: &BTreeSet<AuthoritativeFact>) -> Result<DocumentReference> {
    let mut contracts = facts
        .iter()
        .filter(|fact| fact.relation() == Relation::StorageContract);
    let contract = contracts
        .next()
        .ok_or_else(|| corrupt("core state has no storage-contract fact"))?;
    if contracts.next().is_some() {
        return Err(corrupt("core state has multiple storage-contract facts"));
    }
    DocumentReference::from_value(&contract.fields()[0], "storage contract")
}

fn parse_workspace_epoch(fact: &AuthoritativeFact) -> Result<(WorkspaceName, EpochAnchor)> {
    let fields = fact.fields();
    let workspace = WorkspaceName::new(expect_text(&fields[0], "workspace epoch workspace")?)
        .map_err(|error| corrupt(format!("invalid persisted workspace name: {error}")))?;
    let epoch = expect_positive_u64(&fields[1], "workspace epoch")?;
    let document = DocumentReference::from_value(&fields[2], "workspace epoch")?;
    Ok((workspace, EpochAnchor::new(epoch, document)?))
}

fn parse_project_epoch(fact: &AuthoritativeFact) -> Result<(ProjectKey, EpochAnchor)> {
    let fields = fact.fields();
    let workspace = WorkspaceName::new(expect_text(&fields[0], "project epoch workspace")?)
        .map_err(|error| corrupt(format!("invalid persisted workspace name: {error}")))?;
    let project = ProjectPath::from_str(expect_text(&fields[1], "project epoch project")?)
        .map_err(|error| corrupt(format!("invalid persisted project path: {error}")))?;
    let epoch = expect_positive_u64(&fields[2], "project epoch")?;
    let document = DocumentReference::from_value(&fields[3], "project epoch")?;
    Ok((
        ProjectKey::new(workspace, project),
        EpochAnchor::new(epoch, document)?,
    ))
}

fn validate_storage_contract_body(value: &Value, limits: &CoreLimits) -> Result<()> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt("storage-contract document is not a record"));
    };
    let expected_limits = limit_values(limits);
    if type_name != STORAGE_CONTRACT_TYPE || fields.len() != expected_limits.len() + 1 {
        return Err(corrupt("storage-contract document has the wrong schema"));
    }
    if fields[0] != Value::U64(STORAGE_FAMILY_VERSION) {
        return Err(CoreError::message(
            ErrorKind::Unsupported,
            Phase::Load,
            "core storage-contract version is unsupported",
        ));
    }
    for (stored, expected) in fields[1..].iter().zip(expected_limits) {
        if stored != &Value::U64(expected) {
            return Err(CoreError::message(
                ErrorKind::InvalidConfiguration,
                Phase::Load,
                "configured limits do not match the persisted core storage contract",
            ));
        }
    }
    Ok(())
}

fn validate_workspace_epoch_body(
    value: &Value,
    workspace: &WorkspaceName,
    epoch: u64,
) -> Result<Option<PlanningPurgeMarker>> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt("workspace epoch document is malformed"));
    };
    if type_name != WORKSPACE_EPOCH_TYPE
        || fields.len() != 3
        || fields[0] != Value::Text(workspace.as_str().to_owned())
        || fields[1] != Value::U64(epoch)
    {
        return Err(corrupt(
            "workspace epoch fact and immutable document disagree",
        ));
    }
    decode_purge_marker(&fields[2], workspace, None)
}

fn validate_project_epoch_body(
    value: &Value,
    project: &ProjectKey,
    epoch: u64,
) -> Result<Option<PlanningPurgeMarker>> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt("project epoch document is malformed"));
    };
    if type_name != PROJECT_EPOCH_TYPE
        || fields.len() != 4
        || fields[0] != Value::Text(project.workspace().as_str().to_owned())
        || fields[1] != Value::Text(project.project().to_string())
        || fields[2] != Value::U64(epoch)
    {
        return Err(corrupt(
            "project epoch fact and immutable document disagree",
        ));
    }
    decode_purge_marker(&fields[3], project.workspace(), Some(project.project()))
}

fn encode_purge_marker(marker: Option<PlanningPurgeMarker>) -> Value {
    Value::Tuple(
        marker
            .map(|marker| Value::Record {
                type_name: PURGE_MARKER_TYPE.to_owned(),
                fields: vec![
                    Value::Text(marker.project().to_string()),
                    Value::Text(marker.target().to_string()),
                    Value::U64(marker.project_epoch()),
                    Value::U64(marker.workspace_epoch()),
                ],
            })
            .into_iter()
            .collect(),
    )
}

fn decode_purge_marker(
    value: &Value,
    workspace: &WorkspaceName,
    expected_project: Option<ProjectPath>,
) -> Result<Option<PlanningPurgeMarker>> {
    let Value::Tuple(values) = value else {
        return Err(corrupt("planning purge marker is not optional"));
    };
    let [value] = values.as_slice() else {
        return if values.is_empty() {
            Ok(None)
        } else {
            Err(corrupt("planning purge marker is not singular"))
        };
    };
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt("planning purge marker is malformed"));
    };
    let [
        Value::Text(project),
        Value::Text(target),
        Value::U64(project_epoch),
        Value::U64(workspace_epoch),
    ] = fields.as_slice()
    else {
        return Err(corrupt("planning purge marker is malformed"));
    };
    if type_name != PURGE_MARKER_TYPE || *project_epoch == 0 || *workspace_epoch == 0 {
        return Err(corrupt("planning purge marker is malformed"));
    }
    let project = ProjectPath::from_str(project)
        .map_err(|error| corrupt(format!("invalid purge-marker project: {error}")))?;
    let target = crate::PlanningPath::from_str(target)
        .map_err(|error| corrupt(format!("invalid purge-marker target: {error}")))?;
    if target.project() != project || expected_project.is_some_and(|expected| expected != project) {
        return Err(corrupt(
            "planning purge marker crosses its containing epoch",
        ));
    }
    let _ = workspace;
    Ok(Some(PlanningPurgeMarker::new(
        project,
        target,
        *project_epoch,
        *workspace_epoch,
    )))
}

fn limit_values(limits: &CoreLimits) -> [u64; 11] {
    [
        to_u64(limits.max_selected_entities_per_project()),
        to_u64(limits.max_mutations_per_transition()),
        to_u64(limits.max_sections_per_document()),
        to_u64(limits.max_document_depth()),
        to_u64(limits.max_document_bytes()),
        to_u64(limits.max_review_package_bytes()),
        to_u64(limits.max_dependencies_per_entity()),
        to_u64(limits.max_sequence_edges()),
        to_u64(limits.max_findings_per_review()),
        to_u64(limits.max_remediation_targets()),
        to_u64(limits.mailbox_capacity()),
    ]
}

fn to_u64(value: usize) -> u64 {
    u64::try_from(value).expect("Rust usize is no wider than u64 on supported targets")
}

fn expect_text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    let Value::Text(value) = value else {
        return Err(corrupt(format!("{label} is not text")));
    };
    Ok(value)
}

fn expect_positive_u64(value: &Value, label: &str) -> Result<u64> {
    let Value::U64(value) = value else {
        return Err(corrupt(format!("{label} is not an unsigned integer")));
    };
    if *value == 0 {
        return Err(corrupt(format!("{label} is not positive")));
    }
    Ok(*value)
}

fn expect_positive_i64(value: &Value, label: &str) -> Result<i64> {
    let Value::I64(value) = value else {
        return Err(corrupt(format!("{label} is not a signed integer")));
    };
    if *value <= 0 {
        return Err(corrupt(format!("{label} is not positive")));
    }
    Ok(*value)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
