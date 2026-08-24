use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{path::HierarchyPath, sha256};

const MAX_RESOLUTION_TARGETS: usize = 64;
const MAX_RESULT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClosureError {
    InvalidPath(String),
    InvalidGeneration,
    InvalidDigest(&'static str),
    InvalidIdentifier(&'static str),
    UnknownProject(String),
    UnknownInitiative(String),
    UnknownCycle(String),
    WrongStage(&'static str),
    StalePrerequisite(&'static str),
    ChangedRetry(String),
    InvalidCleanup(String),
    InvalidResolution(String),
    FinalizationUnavailable,
    NonVersionChange(String),
    VersionDecisionExists,
    Replay(String),
    Serialize(String),
}

impl fmt::Display for ClosureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(formatter, "invalid closure path '{path}'"),
            Self::InvalidGeneration => formatter.write_str("generation must be positive"),
            Self::InvalidDigest(field) => write!(formatter, "invalid {field} digest"),
            Self::InvalidIdentifier(field) => write!(formatter, "invalid {field}"),
            Self::UnknownProject(path) => write!(formatter, "unknown project '{path}'"),
            Self::UnknownInitiative(path) => write!(formatter, "unknown initiative '{path}'"),
            Self::UnknownCycle(path) => write!(formatter, "unknown cycle '{path}'"),
            Self::WrongStage(stage) => write!(formatter, "{stage} is not currently eligible"),
            Self::StalePrerequisite(field) => write!(formatter, "stale {field} prerequisite"),
            Self::ChangedRetry(identity) => {
                write!(formatter, "retry identity '{identity}' changed its request")
            }
            Self::InvalidCleanup(reason) => write!(formatter, "invalid cleanup: {reason}"),
            Self::InvalidResolution(reason) => write!(formatter, "invalid resolution: {reason}"),
            Self::FinalizationUnavailable => {
                formatter.write_str("project finalization prerequisites are incomplete")
            }
            Self::NonVersionChange(path) => {
                write!(
                    formatter,
                    "finalization change '{path}' is outside version authority"
                )
            }
            Self::VersionDecisionExists => {
                formatter.write_str("one project version decision already exists")
            }
            Self::Replay(reason) => write!(formatter, "closure replay failed: {reason}"),
            Self::Serialize(reason) => write!(formatter, "closure serialization failed: {reason}"),
        }
    }
}

impl std::error::Error for ClosureError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct EvidenceBasis {
    pub(super) repository_digest: String,
    pub(super) planning_digest: String,
    pub(super) workflow_digest: String,
    pub(super) checks_digest: String,
    pub(super) constraints_digest: String,
}

impl EvidenceBasis {
    pub(super) fn new(seed: &str) -> Self {
        Self {
            repository_digest: digest(&format!("{seed}:repository")),
            planning_digest: digest(&format!("{seed}:planning")),
            workflow_digest: digest(&format!("{seed}:workflow")),
            checks_digest: digest(&format!("{seed}:checks")),
            constraints_digest: digest(&format!("{seed}:constraints")),
        }
    }

    fn validate(&self) -> Result<(), ClosureError> {
        for (field, value) in [
            ("repository", &self.repository_digest),
            ("planning", &self.planning_digest),
            ("workflow", &self.workflow_digest),
            ("checks", &self.checks_digest),
            ("constraints", &self.constraints_digest),
        ] {
            validate_digest(field, value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum SprawlVerdict {
    Clean,
    Report,
    ReportWithEscalations,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum VersionClassification {
    Major,
    Minor,
    Patch,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum ResolutionTargetKind {
    Changed,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "disposition")]
pub(crate) enum CleanupRootResult {
    Cleaned {
        authority_root: String,
        cargo_invocation: String,
        succeeded: bool,
        outcome_digest: String,
    },
    NotApplicable {
        authority_root: String,
        repository_kind_evidence_digest: String,
    },
}

impl CleanupRootResult {
    fn authority_root(&self) -> &str {
        match self {
            Self::Cleaned { authority_root, .. } | Self::NotApplicable { authority_root, .. } => {
                authority_root
            }
        }
    }

    fn succeeded(&self) -> bool {
        match self {
            Self::Cleaned { succeeded, .. } => *succeeded,
            Self::NotApplicable { .. } => true,
        }
    }

    fn validate(&self) -> Result<(), ClosureError> {
        if self.authority_root().is_empty() {
            return Err(ClosureError::InvalidCleanup(
                "authority root is empty".into(),
            ));
        }
        match self {
            Self::Cleaned {
                cargo_invocation,
                outcome_digest,
                ..
            } => {
                if cargo_invocation != "cargo clean" {
                    return Err(ClosureError::InvalidCleanup(
                        "Rust authority roots require the exact cargo clean invocation".into(),
                    ));
                }
                validate_digest("cargo outcome", outcome_digest)
            }
            Self::NotApplicable {
                repository_kind_evidence_digest,
                ..
            } => validate_digest("repository kind evidence", repository_kind_evidence_digest),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CorrectnessReceipt {
    pub(super) receipt_id: String,
    pub(super) receipt_digest: String,
    pub(super) path: String,
    pub(super) generation: u64,
    pub(super) basis: EvidenceBasis,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CyclePublicationReceipt {
    pub(super) publication_id: String,
    pub(super) publication_digest: String,
    pub(super) cycle_path: String,
    pub(super) cycle_generation: u64,
    pub(super) correctness_receipt_id: String,
    pub(super) correctness_receipt_digest: String,
    pub(super) remote_readback_sha: String,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CycleCleanupReceipt {
    pub(super) cleanup_id: String,
    pub(super) cleanup_digest: String,
    pub(super) cycle_path: String,
    pub(super) cycle_generation: u64,
    pub(super) action_generation: u64,
    pub(super) publication_id: String,
    pub(super) publication_digest: String,
    pub(super) remote_readback_sha: String,
    pub(super) authority_roots_digest: String,
    pub(super) process_audit_digest: String,
    pub(super) roots: Vec<CleanupRootResult>,
    pub(super) context_digest: String,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CycleCleanupBlocked {
    pub(super) attempt_id: String,
    pub(super) attempt_digest: String,
    pub(super) request_digest: String,
    pub(super) cycle_path: String,
    pub(super) cycle_generation: u64,
    pub(super) action_generation: u64,
    pub(super) publication_id: String,
    pub(super) publication_digest: String,
    pub(super) remote_readback_sha: String,
    pub(super) authority_roots_digest: String,
    pub(super) process_audit_digest: String,
    pub(super) all_owned_processes_closed: bool,
    pub(super) roots: Vec<CleanupRootResult>,
    pub(super) context_digest: String,
    pub(super) summary: String,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "result")]
pub(crate) enum CycleCleanupOutcome {
    Accepted(CycleCleanupReceipt),
    Blocked(CycleCleanupBlocked),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CycleCleanupSubmission {
    pub(super) attempt_id: String,
    pub(super) cycle_path: String,
    pub(super) cycle_generation: u64,
    pub(super) action_generation: u64,
    pub(super) publication_id: String,
    pub(super) publication_digest: String,
    pub(super) remote_readback_sha: String,
    pub(super) authority_roots_digest: String,
    pub(super) process_audit_digest: String,
    pub(super) all_owned_processes_closed: bool,
    pub(super) roots: Vec<CleanupRootResult>,
    pub(super) context_digest: String,
    pub(super) failure_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SprawlReviewResult {
    pub(super) result_id: String,
    pub(super) result_digest: String,
    pub(super) initiative_path: String,
    pub(super) initiative_generation: u64,
    pub(super) action_generation: u64,
    pub(super) context_digest: String,
    pub(super) verdict: SprawlVerdict,
    pub(super) normalized_result: Vec<u8>,
    pub(super) correctness_receipt_id: String,
    pub(super) correctness_receipt_digest: String,
    pub(super) basis: EvidenceBasis,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SprawlSubmission {
    pub(super) result_id: String,
    pub(super) initiative_path: String,
    pub(super) initiative_generation: u64,
    pub(super) action_generation: u64,
    pub(super) context_digest: String,
    pub(super) verdict: SprawlVerdict,
    pub(super) normalized_result: Vec<u8>,
    pub(super) correctness_receipt_id: String,
    pub(super) correctness_receipt_digest: String,
    pub(super) basis: EvidenceBasis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ResolutionTarget {
    pub(super) path: String,
    pub(super) generation: u64,
    pub(super) target_kind: ResolutionTargetKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AcceptedPlanningReference {
    pub(super) project_path: String,
    pub(super) project_generation: u64,
    pub(super) snapshot_id: String,
    pub(super) snapshot_digest: String,
    pub(super) review_receipt_id: String,
    pub(super) review_receipt_digest: String,
}

impl AcceptedPlanningReference {
    fn validate(&self) -> Result<(), ClosureError> {
        if project_path_of(&self.project_path)? != self.project_path {
            return Err(ClosureError::InvalidResolution(
                "planning reference project is not canonical".into(),
            ));
        }
        require_generation(self.project_generation)?;
        validate_identifier("planning snapshot_id", &self.snapshot_id)?;
        validate_digest("planning snapshot", &self.snapshot_digest)?;
        validate_identifier("planning review receipt_id", &self.review_receipt_id)?;
        validate_digest("planning review receipt", &self.review_receipt_digest)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanningResolutionLink {
    pub(super) link_id: String,
    pub(super) link_digest: String,
    pub(super) source_evidence_id: String,
    pub(super) source_evidence_digest: String,
    pub(super) source_initiative_path: String,
    pub(super) source_initiative_generation: u64,
    pub(super) planning: AcceptedPlanningReference,
    pub(super) targets: Vec<ResolutionTarget>,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanningResolutionSubmission {
    pub(super) link_id: String,
    pub(super) source_evidence_id: String,
    pub(super) source_evidence_digest: String,
    pub(super) planning: AcceptedPlanningReference,
    pub(super) targets: Vec<ResolutionTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct VersionDecision {
    pub(super) decision_id: String,
    pub(super) project_path: String,
    pub(super) project_generation: u64,
    pub(super) classification: VersionClassification,
    pub(super) prior_version: String,
    pub(super) result_version: String,
    pub(super) included_initiative_evidence: Vec<String>,
    pub(super) basis: EvidenceBasis,
    pub(super) decision_digest: String,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FinalizationEvidence {
    pub(super) version_files_digest: String,
    pub(super) lockfile_digest: String,
    pub(super) plugin_manifest_digest: String,
    pub(super) generated_plan_digest: String,
    pub(super) git_integrity_digest: String,
}

impl FinalizationEvidence {
    pub(super) fn from_basis(basis: &EvidenceBasis) -> Self {
        Self {
            version_files_digest: basis.constraints_digest.clone(),
            lockfile_digest: basis.checks_digest.clone(),
            plugin_manifest_digest: basis.workflow_digest.clone(),
            generated_plan_digest: basis.planning_digest.clone(),
            git_integrity_digest: basis.repository_digest.clone(),
        }
    }

    fn validate(&self) -> Result<(), ClosureError> {
        for (field, value) in [
            ("version files", &self.version_files_digest),
            ("lockfile", &self.lockfile_digest),
            ("plugin manifest", &self.plugin_manifest_digest),
            ("generated plan", &self.generated_plan_digest),
            ("Git integrity", &self.git_integrity_digest),
        ] {
            validate_digest(field, value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FinalizationVersionSource {
    pub(super) path: String,
    pub(super) prior_commit: String,
    pub(super) prior_tree: String,
    pub(super) prior_blob: String,
    pub(super) prior_content_digest: String,
    pub(super) result_commit: String,
    pub(super) result_tree: String,
    pub(super) result_blob: String,
    pub(super) result_content_digest: String,
}

impl FinalizationVersionSource {
    fn validate(&self) -> Result<(), ClosureError> {
        if normalized_relative_path(&self.path)? != self.path || self.path != "Cargo.toml" {
            return Err(ClosureError::NonVersionChange(self.path.clone()));
        }
        for (field, value) in [
            ("prior commit", &self.prior_commit),
            ("prior tree", &self.prior_tree),
            ("prior version blob", &self.prior_blob),
            ("result commit", &self.result_commit),
            ("result tree", &self.result_tree),
            ("result version blob", &self.result_blob),
        ] {
            validate_git_object_id(field, value)?;
        }
        validate_digest("prior version content", &self.prior_content_digest)?;
        validate_digest("result version content", &self.result_content_digest)?;
        if self.prior_commit == self.result_commit
            || (self.prior_blob == self.result_blob
                && self.prior_content_digest != self.result_content_digest)
        {
            return Err(ClosureError::NonVersionChange(
                "version source identities are inconsistent".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectFinalizationReceipt {
    pub(super) finalization_id: String,
    pub(super) finalization_digest: String,
    pub(super) project_path: String,
    pub(super) project_generation: u64,
    pub(super) git_span_id: String,
    pub(super) changed_paths: Vec<String>,
    pub(super) finalization_evidence: FinalizationEvidence,
    pub(super) version_source: FinalizationVersionSource,
    pub(super) version_decision: VersionDecision,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectFinalizationSubmission {
    pub(super) finalization_id: String,
    pub(super) decision_id: String,
    pub(super) project_path: String,
    pub(super) project_generation: u64,
    pub(super) classification: VersionClassification,
    pub(super) prior_version: String,
    pub(super) result_version: String,
    pub(super) authorized_version_paths: Vec<String>,
    pub(super) changed_paths: Vec<String>,
    pub(super) git_span_id: String,
    pub(super) basis: EvidenceBasis,
    pub(super) finalization_evidence: FinalizationEvidence,
    pub(super) version_source: FinalizationVersionSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GitSpanRecord {
    pub(super) span_id: String,
    pub(super) path: String,
    pub(super) kind: String,
    pub(super) recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case", tag = "kind")]
pub(super) enum ClosureEvent {
    ProjectDeclared {
        path: String,
        generation: u64,
        basis: EvidenceBasis,
        authorized_version_paths: Vec<String>,
    },
    InitiativeDeclared {
        path: String,
        generation: u64,
    },
    InitiativeRevised {
        path: String,
        from_generation: u64,
        to_generation: u64,
    },
    PlanningAccepted(AcceptedPlanningReference),
    CycleDeclared {
        path: String,
        generation: u64,
        ordinal: u32,
    },
    CorrectnessAccepted(CorrectnessReceipt),
    CyclePublished(CyclePublicationReceipt),
    CycleCleanupBlocked(CycleCleanupBlocked),
    CycleCleanupReset {
        cycle_path: String,
        from_generation: u64,
        to_generation: u64,
    },
    CycleCleanupAccepted(CycleCleanupReceipt),
    SprawlRecorded(SprawlReviewResult),
    ResolutionBound(PlanningResolutionLink),
    ProjectFinalized(Box<ProjectFinalizationReceipt>),
    WorkerGitSpanRecorded(GitSpanRecord),
    EvidenceInvalidated {
        project_path: String,
        changed_paths: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CycleState {
    generation: u64,
    ordinal: u32,
    correctness: Option<CorrectnessReceipt>,
    publication: Option<CyclePublicationReceipt>,
    cleanup_generation: u64,
    cleanup_blocked: Option<CycleCleanupBlocked>,
    cleanup: Option<CycleCleanupReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct InitiativeState {
    generation: u64,
    declared_sequence: u64,
    cycles: BTreeMap<String, CycleState>,
    correctness: Option<CorrectnessReceipt>,
    sprawl: Option<SprawlReviewResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectState {
    generation: u64,
    basis: EvidenceBasis,
    authorized_version_paths: BTreeSet<String>,
    accepted_planning: Option<AcceptedPlanningReference>,
    initiatives: BTreeMap<String, InitiativeState>,
    resolutions: BTreeMap<String, PlanningResolutionLink>,
    finalization: Option<ProjectFinalizationReceipt>,
    correctness: Option<CorrectnessReceipt>,
    git_spans: Vec<GitSpanRecord>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ClosureProjection {
    projects: BTreeMap<String, ProjectState>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ClosureLedger {
    events: Vec<ClosureEvent>,
    projection: ClosureProjection,
}

impl ClosureLedger {
    pub(super) fn events(&self) -> &[ClosureEvent] {
        &self.events
    }

    pub(super) fn replay(events: &[ClosureEvent]) -> Result<Self, ClosureError> {
        let mut ledger = Self::default();
        for event in events {
            ledger.apply(event.clone())?;
            ledger.events.push(event.clone());
        }
        Ok(ledger)
    }

    pub(super) fn canonical_projection_bytes(&self) -> Result<Vec<u8>, ClosureError> {
        serde_json::to_vec(&self.projection)
            .map_err(|error| ClosureError::Serialize(error.to_string()))
    }

    pub(super) fn project_basis(&self, project_path: &str) -> Result<&EvidenceBasis, ClosureError> {
        Ok(&self.project(project_path)?.basis)
    }

    pub(super) fn accepted_planning(
        &self,
        project_path: &str,
    ) -> Result<Option<&AcceptedPlanningReference>, ClosureError> {
        Ok(self.project(project_path)?.accepted_planning.as_ref())
    }

    pub(super) fn project_generation(&self, project_path: &str) -> Result<u64, ClosureError> {
        Ok(self.project(project_path)?.generation)
    }

    pub(super) fn initiative_generation(&self, initiative_path: &str) -> Result<u64, ClosureError> {
        Ok(self.initiative(initiative_path)?.generation)
    }

    pub(super) fn initiative_exists(&self, initiative_path: &str) -> Result<bool, ClosureError> {
        let project = self.project(&project_path_of(initiative_path)?)?;
        Ok(project.initiatives.contains_key(initiative_path))
    }

    pub(super) fn cycle_generation(&self, cycle_path: &str) -> Result<u64, ClosureError> {
        Ok(self.cycle(cycle_path)?.generation)
    }

    pub(super) fn cycle_exists(&self, cycle_path: &str) -> Result<bool, ClosureError> {
        let initiative = self.initiative(&initiative_parent(cycle_path)?)?;
        Ok(initiative.cycles.contains_key(cycle_path))
    }

    pub(super) fn next_cycle_ordinal(&self, initiative_path: &str) -> Result<u32, ClosureError> {
        self.initiative(initiative_path)?
            .cycles
            .values()
            .map(|cycle| cycle.ordinal)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(ClosureError::InvalidGeneration)
    }

    pub(super) fn correctness(
        &self,
        path: &str,
    ) -> Result<Option<&CorrectnessReceipt>, ClosureError> {
        match path_kind(path)? {
            super::path::EntityKind::Cycle => Ok(self.cycle(path)?.correctness.as_ref()),
            super::path::EntityKind::Initiative => Ok(self.initiative(path)?.correctness.as_ref()),
            super::path::EntityKind::Project => Ok(self.project(path)?.correctness.as_ref()),
            _ => Err(ClosureError::InvalidPath(path.into())),
        }
    }

    pub(super) fn cycle_publication(
        &self,
        cycle_path: &str,
    ) -> Result<Option<&CyclePublicationReceipt>, ClosureError> {
        Ok(self.cycle(cycle_path)?.publication.as_ref())
    }

    pub(super) fn purge_project(&mut self, project_path: &str) -> Result<(), ClosureError> {
        let project = project_path_of(project_path)?;
        self.events
            .retain(|event| event_project(event).as_deref() != Some(&project));
        *self = Self::replay(&self.events)?;
        Ok(())
    }

    pub(super) fn declare_project(
        &mut self,
        path: &str,
        generation: u64,
        basis: EvidenceBasis,
        authorized_version_paths: Vec<String>,
    ) -> Result<(), ClosureError> {
        require_generation(generation)?;
        basis.validate()?;
        let path = project_path_of(path)?;
        let version_paths = authorized_version_paths
            .iter()
            .map(|candidate| normalized_relative_path(candidate))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if version_paths.is_empty()
            || version_paths.len() != authorized_version_paths.len()
            || version_paths.iter().cloned().collect::<Vec<_>>() != authorized_version_paths
        {
            return Err(ClosureError::NonVersionChange(
                "project version authority must be canonical, non-empty, and duplicate-free".into(),
            ));
        }
        self.append(ClosureEvent::ProjectDeclared {
            path,
            generation,
            basis,
            authorized_version_paths,
        })
    }

    pub(super) fn declare_initiative(
        &mut self,
        path: &str,
        generation: u64,
    ) -> Result<(), ClosureError> {
        require_generation(generation)?;
        let path = initiative_path_of(path)?;
        self.append(ClosureEvent::InitiativeDeclared { path, generation })
    }

    pub(super) fn accept_planning(
        &mut self,
        reference: AcceptedPlanningReference,
    ) -> Result<(), ClosureError> {
        reference.validate()?;
        let project = self.project(&reference.project_path)?;
        if project.generation != reference.project_generation {
            return Err(ClosureError::StalePrerequisite("accepted planning"));
        }
        self.append(ClosureEvent::PlanningAccepted(reference))
    }

    pub(super) fn declare_cycle(
        &mut self,
        path: &str,
        generation: u64,
        ordinal: u32,
    ) -> Result<(), ClosureError> {
        require_generation(generation)?;
        if ordinal == 0 {
            return Err(ClosureError::InvalidGeneration);
        }
        let path = cycle_path_of(path)?;
        self.append(ClosureEvent::CycleDeclared {
            path,
            generation,
            ordinal,
        })
    }

    pub(super) fn revise_initiative(
        &mut self,
        path: &str,
        from_generation: u64,
        to_generation: u64,
    ) -> Result<(), ClosureError> {
        let path = initiative_path_of(path)?;
        if to_generation <= from_generation {
            return Err(ClosureError::InvalidGeneration);
        }
        self.append(ClosureEvent::InitiativeRevised {
            path,
            from_generation,
            to_generation,
        })
    }

    pub(super) fn accept_correctness(
        &mut self,
        receipt_id: &str,
        path: &str,
        generation: u64,
        basis: EvidenceBasis,
    ) -> Result<CorrectnessReceipt, ClosureError> {
        validate_identifier("receipt_id", receipt_id)?;
        require_generation(generation)?;
        basis.validate()?;
        let path = canonical_path(path)?;
        if let Some(existing) = self.correctness_receipt(receipt_id) {
            let expected = correctness_receipt(
                receipt_id,
                &path,
                generation,
                basis,
                existing.recorded_sequence,
            )?;
            return if *existing == expected {
                Ok(existing.clone())
            } else {
                Err(ClosureError::ChangedRetry(receipt_id.into()))
            };
        }
        if path_kind(&path)? == super::path::EntityKind::Project
            && self.project(&path)?.basis != basis
        {
            return Err(ClosureError::StalePrerequisite(
                "project finalization basis",
            ));
        }
        self.require_correctness_eligible(&path, generation)?;
        let receipt =
            correctness_receipt(receipt_id, &path, generation, basis, self.next_sequence())?;
        self.append(ClosureEvent::CorrectnessAccepted(receipt.clone()))?;
        Ok(receipt)
    }

    pub(super) fn publish_cycle(
        &mut self,
        publication_id: &str,
        cycle_path: &str,
        cycle_generation: u64,
        correctness_receipt_id: &str,
        correctness_receipt_digest: &str,
        remote_readback_sha: &str,
    ) -> Result<CyclePublicationReceipt, ClosureError> {
        validate_identifier("publication_id", publication_id)?;
        validate_git_sha(remote_readback_sha)?;
        let cycle_path = cycle_path_of(cycle_path)?;
        let cycle = self.cycle(&cycle_path)?;
        if let Some(existing) = &cycle.publication {
            let expected = publication_receipt(
                publication_id,
                &cycle_path,
                cycle_generation,
                correctness_receipt_id,
                correctness_receipt_digest,
                remote_readback_sha,
                existing.recorded_sequence,
            )?;
            return if *existing == expected {
                Ok(existing.clone())
            } else {
                Err(ClosureError::ChangedRetry(publication_id.into()))
            };
        }
        let correctness = cycle
            .correctness
            .as_ref()
            .ok_or(ClosureError::WrongStage("cycle publication"))?;
        if cycle.generation != cycle_generation
            || correctness.receipt_id != correctness_receipt_id
            || correctness.receipt_digest != correctness_receipt_digest
        {
            return Err(ClosureError::StalePrerequisite("cycle correctness"));
        }
        let receipt = publication_receipt(
            publication_id,
            &cycle_path,
            cycle_generation,
            correctness_receipt_id,
            correctness_receipt_digest,
            remote_readback_sha,
            self.next_sequence(),
        )?;
        self.append(ClosureEvent::CyclePublished(receipt.clone()))?;
        Ok(receipt)
    }

    pub(super) fn submit_cycle_cleanup(
        &mut self,
        submission: CycleCleanupSubmission,
    ) -> Result<CycleCleanupOutcome, ClosureError> {
        validate_identifier("cleanup attempt_id", &submission.attempt_id)?;
        require_generation(submission.action_generation)?;
        let cycle_path = cycle_path_of(&submission.cycle_path)?;
        if let Some(existing) = self.cleanup_outcome(&submission.attempt_id) {
            return if cleanup_request_matches(&submission, &existing)? {
                Ok(existing)
            } else {
                Err(ClosureError::ChangedRetry(submission.attempt_id))
            };
        }
        let cycle = self.cycle(&cycle_path)?;
        let publication = cycle
            .publication
            .as_ref()
            .ok_or(ClosureError::WrongStage("cycle cleanup"))?;
        if cycle.generation != submission.cycle_generation
            || cycle.cleanup_generation > submission.action_generation
            || publication.publication_id != submission.publication_id
            || publication.publication_digest != submission.publication_digest
            || publication.remote_readback_sha != submission.remote_readback_sha
        {
            return Err(ClosureError::StalePrerequisite("cycle publication"));
        }
        if cycle.cleanup.is_some() || cycle.cleanup_blocked.is_some() {
            return Err(ClosureError::WrongStage("cycle cleanup"));
        }
        validate_digest("authority roots", &submission.authority_roots_digest)?;
        validate_digest("process audit", &submission.process_audit_digest)?;
        validate_digest("cleanup context", &submission.context_digest)?;
        let mut seen = BTreeSet::new();
        for root in &submission.roots {
            root.validate()?;
            if !seen.insert(root.authority_root()) {
                return Err(ClosureError::InvalidCleanup(
                    "authority roots must be unique".into(),
                ));
            }
        }
        let sequence = self.next_sequence();
        let request_digest = canonical_digest("cycle-cleanup-submission:v1", &submission)?;
        let succeeds = submission.all_owned_processes_closed
            && !submission.roots.is_empty()
            && submission.roots.iter().all(CleanupRootResult::succeeded)
            && submission.failure_summary.is_none();
        if succeeds {
            let mut receipt = CycleCleanupReceipt {
                cleanup_id: submission.attempt_id,
                cleanup_digest: String::new(),
                cycle_path,
                cycle_generation: submission.cycle_generation,
                action_generation: submission.action_generation,
                publication_id: submission.publication_id,
                publication_digest: submission.publication_digest,
                remote_readback_sha: submission.remote_readback_sha,
                authority_roots_digest: submission.authority_roots_digest,
                process_audit_digest: submission.process_audit_digest,
                roots: submission.roots,
                context_digest: submission.context_digest,
                recorded_sequence: sequence,
            };
            receipt.cleanup_digest = canonical_digest("cycle-cleanup-receipt:v1", &receipt)?;
            self.append(ClosureEvent::CycleCleanupAccepted(receipt.clone()))?;
            Ok(CycleCleanupOutcome::Accepted(receipt))
        } else {
            let summary = submission.failure_summary.ok_or_else(|| {
                ClosureError::InvalidCleanup(
                    "failed process audit requires a bounded failure summary".into(),
                )
            })?;
            if summary.is_empty() || summary.len() > 2_048 {
                return Err(ClosureError::InvalidCleanup(
                    "failure summary is outside 1..=2048 bytes".into(),
                ));
            }
            let mut blocked = CycleCleanupBlocked {
                attempt_id: submission.attempt_id,
                attempt_digest: String::new(),
                request_digest,
                cycle_path,
                cycle_generation: submission.cycle_generation,
                action_generation: submission.action_generation,
                publication_id: submission.publication_id,
                publication_digest: submission.publication_digest,
                remote_readback_sha: submission.remote_readback_sha,
                authority_roots_digest: submission.authority_roots_digest,
                process_audit_digest: submission.process_audit_digest,
                all_owned_processes_closed: submission.all_owned_processes_closed,
                roots: submission.roots,
                context_digest: submission.context_digest,
                summary,
                recorded_sequence: sequence,
            };
            blocked.attempt_digest = canonical_digest("cycle-cleanup-blocked:v1", &blocked)?;
            self.append(ClosureEvent::CycleCleanupBlocked(blocked.clone()))?;
            Ok(CycleCleanupOutcome::Blocked(blocked))
        }
    }

    pub(super) fn recover_cycle_cleanup(&mut self, cycle_path: &str) -> Result<u64, ClosureError> {
        let cycle_path = cycle_path_of(cycle_path)?;
        let cycle = self.cycle(&cycle_path)?;
        if cycle.cleanup_blocked.is_none() || cycle.cleanup.is_some() {
            return Err(ClosureError::WrongStage("cleanup recovery"));
        }
        let from = cycle.cleanup_generation;
        let to = from.checked_add(1).ok_or(ClosureError::InvalidGeneration)?;
        self.append(ClosureEvent::CycleCleanupReset {
            cycle_path,
            from_generation: from,
            to_generation: to,
        })?;
        Ok(to)
    }

    pub(super) fn next_cycle_eligible(&self, cycle_path: &str) -> Result<bool, ClosureError> {
        let cycle_path = cycle_path_of(cycle_path)?;
        let initiative_path = initiative_parent(&cycle_path)?;
        let initiative = self.initiative(&initiative_path)?;
        let cycle = initiative
            .cycles
            .get(&cycle_path)
            .ok_or_else(|| ClosureError::UnknownCycle(cycle_path.clone()))?;
        Ok(initiative
            .cycles
            .values()
            .filter(|candidate| candidate.ordinal < cycle.ordinal)
            .all(|candidate| candidate.cleanup.is_some()))
    }

    pub(super) fn submit_sprawl(
        &mut self,
        submission: SprawlSubmission,
    ) -> Result<SprawlReviewResult, ClosureError> {
        validate_identifier("sprawl result_id", &submission.result_id)?;
        require_generation(submission.initiative_generation)?;
        require_generation(submission.action_generation)?;
        validate_digest("sprawl context", &submission.context_digest)?;
        submission.basis.validate()?;
        if submission.normalized_result.is_empty()
            || submission.normalized_result.len() > MAX_RESULT_BYTES
        {
            return Err(ClosureError::InvalidResolution(
                "sprawl result is outside its byte bound".into(),
            ));
        }
        let initiative_path = initiative_path_of(&submission.initiative_path)?;
        let initiative = self.initiative(&initiative_path)?;
        if let Some(existing) = self.sprawl_result(&submission.result_id) {
            let expected = sprawl_result(&submission, existing.recorded_sequence)?;
            return if *existing == expected {
                Ok(existing.clone())
            } else {
                Err(ClosureError::ChangedRetry(submission.result_id))
            };
        }
        let correctness = initiative
            .correctness
            .as_ref()
            .ok_or(ClosureError::WrongStage("sprawl review"))?;
        if initiative.generation != submission.initiative_generation
            || correctness.receipt_id != submission.correctness_receipt_id
            || correctness.receipt_digest != submission.correctness_receipt_digest
            || correctness.basis != submission.basis
        {
            return Err(ClosureError::StalePrerequisite("initiative correctness"));
        }
        let result = sprawl_result(&submission, self.next_sequence())?;
        self.append(ClosureEvent::SprawlRecorded(result.clone()))?;
        Ok(result)
    }

    pub(super) fn bind_planning_resolution(
        &mut self,
        submission: PlanningResolutionSubmission,
    ) -> Result<PlanningResolutionLink, ClosureError> {
        validate_identifier("resolution link_id", &submission.link_id)?;
        submission.planning.validate()?;
        if submission.targets.is_empty() || submission.targets.len() > MAX_RESOLUTION_TARGETS {
            return Err(ClosureError::InvalidResolution(
                "resolution target count is outside 1..=64".into(),
            ));
        }
        if let Some(existing) = self.resolution(&submission.link_id) {
            return if resolution_request_matches(&submission, existing) {
                Ok(existing.clone())
            } else {
                Err(ClosureError::ChangedRetry(submission.link_id))
            };
        }
        let link = self.resolution_link(&submission, self.next_sequence())?;
        let project = project_path_of(&link.source_initiative_path)?;
        let mut edges = self.resolution_edges(&project)?;
        for target in &link.targets {
            if target.path == link.source_initiative_path
                && target.generation > link.source_initiative_generation
            {
                continue;
            }
            edges
                .entry(link.source_initiative_path.clone())
                .or_default()
                .insert(target.path.clone());
        }
        if graph_has_cycle(&edges) {
            return Err(ClosureError::InvalidResolution(
                "resolution links must remain acyclic".into(),
            ));
        }
        self.append(ClosureEvent::ResolutionBound(link.clone()))?;
        Ok(link)
    }

    pub(super) fn project_finalization_eligible(
        &self,
        project_path: &str,
    ) -> Result<bool, ClosureError> {
        let project_path = project_path_of(project_path)?;
        let project = self.project(&project_path)?;
        if project.initiatives.is_empty() {
            return Ok(false);
        }
        for (path, initiative) in &project.initiatives {
            if initiative.correctness.is_none() || !self.initiative_sprawl_closed(path)? {
                return Ok(false);
            }
        }
        Ok(project
            .resolutions
            .values()
            .all(|link| self.resolution_is_closed(link)))
    }

    pub(super) fn project_review_eligible(&self, project_path: &str) -> Result<bool, ClosureError> {
        let project_path = project_path_of(project_path)?;
        let project = self.project(&project_path)?;
        Ok(project.finalization.is_some() && project.correctness.is_none())
    }

    pub(super) fn project_generation_eligible(
        &self,
        project_path: &str,
    ) -> Result<bool, ClosureError> {
        let project_path = project_path_of(project_path)?;
        Ok(self.project(&project_path)?.correctness.is_some())
    }

    pub(super) fn finalize_project(
        &mut self,
        submission: ProjectFinalizationSubmission,
    ) -> Result<ProjectFinalizationReceipt, ClosureError> {
        validate_identifier("finalization_id", &submission.finalization_id)?;
        validate_identifier("decision_id", &submission.decision_id)?;
        validate_identifier("git_span_id", &submission.git_span_id)?;
        submission.basis.validate()?;
        submission.finalization_evidence.validate()?;
        submission.version_source.validate()?;
        let project_path = project_path_of(&submission.project_path)?;
        let project = self.project(&project_path)?;
        if let Some(existing) = &project.finalization {
            let expected = self.finalization_receipt(&submission, existing.recorded_sequence)?;
            return if *existing == expected {
                Ok(existing.clone())
            } else if existing.finalization_id == submission.finalization_id {
                Err(ClosureError::ChangedRetry(submission.finalization_id))
            } else {
                Err(ClosureError::VersionDecisionExists)
            };
        }
        if project.generation != submission.project_generation
            || project.basis != submission.basis
            || submission.finalization_evidence != FinalizationEvidence::from_basis(&project.basis)
            || !self.project_finalization_eligible(&project_path)?
        {
            return Err(ClosureError::FinalizationUnavailable);
        }
        let allowed = submission
            .authorized_version_paths
            .iter()
            .map(|path| normalized_relative_path(path))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let changed = submission
            .changed_paths
            .iter()
            .map(|path| normalized_relative_path(path))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if changed.len() != submission.changed_paths.len()
            || allowed.len() != submission.authorized_version_paths.len()
            || allowed != project.authorized_version_paths
        {
            return Err(ClosureError::NonVersionChange("duplicate path".into()));
        }
        if let Some(path) = changed.iter().find(|path| !allowed.contains(*path)) {
            return Err(ClosureError::NonVersionChange(path.clone()));
        }
        validate_version_transition(
            submission.classification,
            &submission.prior_version,
            &submission.result_version,
        )?;
        let receipt = self.finalization_receipt(&submission, self.next_sequence())?;
        self.append(ClosureEvent::ProjectFinalized(Box::new(receipt.clone())))?;
        Ok(receipt)
    }

    pub(super) fn record_worker_git_span(
        &mut self,
        span_id: &str,
        path: &str,
    ) -> Result<(), ClosureError> {
        validate_identifier("git span_id", span_id)?;
        let path = canonical_path(path)?;
        self.append(ClosureEvent::WorkerGitSpanRecorded(GitSpanRecord {
            span_id: span_id.into(),
            path,
            kind: "worker".into(),
            recorded_sequence: self.next_sequence(),
        }))
    }

    pub(super) fn git_spans(&self, project_path: &str) -> Result<&[GitSpanRecord], ClosureError> {
        let project_path = project_path_of(project_path)?;
        Ok(&self.project(&project_path)?.git_spans)
    }

    pub(super) fn invalidate_for_source_change(
        &mut self,
        project_path: &str,
        changed_paths: Vec<String>,
    ) -> Result<bool, ClosureError> {
        let project_path = project_path_of(project_path)?;
        let changed = changed_paths
            .into_iter()
            .map(|path| normalized_relative_path(&path))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let version_paths = self
            .project(&project_path)?
            .authorized_version_paths
            .clone();
        if changed.iter().all(|path| version_paths.contains(path)) {
            return Ok(false);
        }
        self.append(ClosureEvent::EvidenceInvalidated {
            project_path,
            changed_paths: changed.into_iter().collect(),
        })?;
        Ok(true)
    }

    fn append(&mut self, event: ClosureEvent) -> Result<(), ClosureError> {
        self.apply(event.clone())?;
        self.events.push(event);
        Ok(())
    }

    fn apply(&mut self, event: ClosureEvent) -> Result<(), ClosureError> {
        let sequence = self.next_sequence();
        if event_recorded_sequence(&event).is_some_and(|recorded| recorded != sequence) {
            return Err(ClosureError::Replay(
                "event receipt sequence differs from append order".into(),
            ));
        }
        match event {
            ClosureEvent::ProjectDeclared {
                path,
                generation,
                basis,
                authorized_version_paths,
            } => {
                require_generation(generation)?;
                basis.validate()?;
                if project_path_of(&path)? != path {
                    return Err(ClosureError::Replay("non-canonical project path".into()));
                }
                let version_paths = authorized_version_paths
                    .iter()
                    .map(|candidate| normalized_relative_path(candidate))
                    .collect::<Result<BTreeSet<_>, _>>()?;
                if version_paths.is_empty()
                    || version_paths.len() != authorized_version_paths.len()
                    || version_paths.iter().cloned().collect::<Vec<_>>() != authorized_version_paths
                {
                    return Err(ClosureError::Replay(
                        "project version authority changed".into(),
                    ));
                }
                if self.projection.projects.contains_key(&path) {
                    return Err(ClosureError::Replay("project identity reused".into()));
                }
                self.projection.projects.insert(
                    path,
                    ProjectState {
                        generation,
                        basis,
                        authorized_version_paths: version_paths,
                        accepted_planning: None,
                        initiatives: BTreeMap::new(),
                        resolutions: BTreeMap::new(),
                        finalization: None,
                        correctness: None,
                        git_spans: Vec::new(),
                    },
                );
            }
            ClosureEvent::PlanningAccepted(reference) => {
                reference.validate()?;
                let project = self.project_mut(&reference.project_path)?;
                if project.generation != reference.project_generation
                    || project.accepted_planning.as_ref() == Some(&reference)
                {
                    return Err(ClosureError::Replay(
                        "accepted planning reference changed".into(),
                    ));
                }
                project.accepted_planning = Some(reference);
            }
            ClosureEvent::InitiativeDeclared { path, generation } => {
                require_generation(generation)?;
                if initiative_path_of(&path)? != path {
                    return Err(ClosureError::Replay("non-canonical initiative path".into()));
                }
                let project_path = project_path_of(&path)?;
                let project = self.project_mut(&project_path)?;
                if project.initiatives.contains_key(&path) {
                    return Err(ClosureError::Replay("initiative identity reused".into()));
                }
                project.initiatives.insert(
                    path,
                    InitiativeState {
                        generation,
                        declared_sequence: sequence,
                        cycles: BTreeMap::new(),
                        correctness: None,
                        sprawl: None,
                    },
                );
            }
            ClosureEvent::InitiativeRevised {
                path,
                from_generation,
                to_generation,
            } => {
                let initiative = self.initiative_mut(&path)?;
                if initiative.generation != from_generation || to_generation <= from_generation {
                    return Err(ClosureError::Replay("invalid initiative revision".into()));
                }
                initiative.generation = to_generation;
                initiative.declared_sequence = sequence;
                initiative.correctness = None;
                initiative.sprawl = None;
            }
            ClosureEvent::CycleDeclared {
                path,
                generation,
                ordinal,
            } => {
                require_generation(generation)?;
                if ordinal == 0 || cycle_path_of(&path)? != path {
                    return Err(ClosureError::Replay("invalid cycle declaration".into()));
                }
                let initiative_path = initiative_parent(&path)?;
                let initiative = self.initiative_mut(&initiative_path)?;
                if initiative.cycles.contains_key(&path)
                    || initiative
                        .cycles
                        .values()
                        .any(|cycle| cycle.ordinal == ordinal)
                {
                    return Err(ClosureError::Replay(
                        "cycle identity or ordinal reused".into(),
                    ));
                }
                initiative.cycles.insert(
                    path,
                    CycleState {
                        generation,
                        ordinal,
                        correctness: None,
                        publication: None,
                        cleanup_generation: 1,
                        cleanup_blocked: None,
                        cleanup: None,
                    },
                );
            }
            ClosureEvent::CorrectnessAccepted(receipt) => {
                validate_identifier("receipt_id", &receipt.receipt_id)?;
                require_generation(receipt.generation)?;
                receipt.basis.validate()?;
                let canonical = canonical_path(&receipt.path)?;
                if canonical != receipt.path
                    || correctness_receipt(
                        &receipt.receipt_id,
                        &receipt.path,
                        receipt.generation,
                        receipt.basis.clone(),
                        receipt.recorded_sequence,
                    )? != receipt
                {
                    return Err(ClosureError::Replay(
                        "correctness receipt identity or digest changed".into(),
                    ));
                }
                if path_kind(&receipt.path)? == super::path::EntityKind::Project
                    && self.project(&receipt.path)?.basis != receipt.basis
                {
                    return Err(ClosureError::Replay(
                        "project correctness basis changed".into(),
                    ));
                }
                self.require_correctness_eligible(&receipt.path, receipt.generation)?;
                match path_kind(&receipt.path)? {
                    super::path::EntityKind::Cycle => {
                        let path = receipt.path.clone();
                        self.cycle_mut(&path)?.correctness = Some(receipt);
                    }
                    super::path::EntityKind::Initiative => {
                        let path = receipt.path.clone();
                        self.initiative_mut(&path)?.correctness = Some(receipt);
                    }
                    super::path::EntityKind::Project => {
                        let path = receipt.path.clone();
                        self.project_mut(&path)?.correctness = Some(receipt);
                    }
                    _ => return Err(ClosureError::Replay("unsupported correctness path".into())),
                }
            }
            ClosureEvent::CyclePublished(receipt) => {
                validate_identifier("publication_id", &receipt.publication_id)?;
                validate_git_sha(&receipt.remote_readback_sha)?;
                let cycle = self.cycle(&receipt.cycle_path)?;
                let correctness = cycle.correctness.as_ref().ok_or_else(|| {
                    ClosureError::Replay("publication precedes correctness".into())
                })?;
                if cycle.generation != receipt.cycle_generation
                    || correctness.receipt_id != receipt.correctness_receipt_id
                    || correctness.receipt_digest != receipt.correctness_receipt_digest
                    || publication_receipt(
                        &receipt.publication_id,
                        &receipt.cycle_path,
                        receipt.cycle_generation,
                        &receipt.correctness_receipt_id,
                        &receipt.correctness_receipt_digest,
                        &receipt.remote_readback_sha,
                        receipt.recorded_sequence,
                    )? != receipt
                {
                    return Err(ClosureError::Replay(
                        "cycle publication authority changed".into(),
                    ));
                }
                let path = receipt.cycle_path.clone();
                self.cycle_mut(&path)?.publication = Some(receipt);
            }
            ClosureEvent::CycleCleanupBlocked(blocked) => {
                validate_identifier("cleanup attempt_id", &blocked.attempt_id)?;
                validate_digest("cleanup request", &blocked.request_digest)?;
                validate_digest("authority roots", &blocked.authority_roots_digest)?;
                validate_digest("process audit", &blocked.process_audit_digest)?;
                validate_digest("cleanup context", &blocked.context_digest)?;
                validate_git_sha(&blocked.remote_readback_sha)?;
                let mut roots = BTreeSet::new();
                for root in &blocked.roots {
                    root.validate()?;
                    if !roots.insert(root.authority_root()) {
                        return Err(ClosureError::Replay(
                            "blocked cleanup contains a duplicate authority root".into(),
                        ));
                    }
                }
                let mut expected = blocked.clone();
                expected.attempt_digest.clear();
                if blocked.summary.is_empty()
                    || blocked.summary.len() > 2_048
                    || canonical_digest("cycle-cleanup-blocked:v1", &expected)?
                        != blocked.attempt_digest
                {
                    return Err(ClosureError::Replay(
                        "blocked cleanup evidence changed".into(),
                    ));
                }
                let cycle = self.cycle(&blocked.cycle_path)?;
                let publication = cycle.publication.as_ref().ok_or_else(|| {
                    ClosureError::Replay("cleanup block precedes publication".into())
                })?;
                let reconstructed = CycleCleanupSubmission {
                    attempt_id: blocked.attempt_id.clone(),
                    cycle_path: blocked.cycle_path.clone(),
                    cycle_generation: blocked.cycle_generation,
                    action_generation: blocked.action_generation,
                    publication_id: blocked.publication_id.clone(),
                    publication_digest: blocked.publication_digest.clone(),
                    remote_readback_sha: blocked.remote_readback_sha.clone(),
                    authority_roots_digest: blocked.authority_roots_digest.clone(),
                    process_audit_digest: blocked.process_audit_digest.clone(),
                    all_owned_processes_closed: blocked.all_owned_processes_closed,
                    roots: blocked.roots.clone(),
                    context_digest: blocked.context_digest.clone(),
                    failure_summary: Some(blocked.summary.clone()),
                };
                if canonical_digest("cycle-cleanup-submission:v1", &reconstructed)?
                    != blocked.request_digest
                    || cycle.generation != blocked.cycle_generation
                    || cycle.cleanup_generation != blocked.action_generation
                    || cycle.cleanup.is_some()
                    || cycle.cleanup_blocked.is_some()
                    || publication.publication_id != blocked.publication_id
                    || publication.publication_digest != blocked.publication_digest
                    || publication.remote_readback_sha != blocked.remote_readback_sha
                {
                    return Err(ClosureError::Replay(
                        "blocked cleanup prerequisite changed".into(),
                    ));
                }
                let path = blocked.cycle_path.clone();
                self.cycle_mut(&path)?.cleanup_blocked = Some(blocked);
            }
            ClosureEvent::CycleCleanupReset {
                cycle_path,
                from_generation,
                to_generation,
            } => {
                let cycle = self.cycle_mut(&cycle_path)?;
                if cycle.cleanup_generation != from_generation
                    || from_generation.checked_add(1) != Some(to_generation)
                    || cycle.cleanup_blocked.is_none()
                {
                    return Err(ClosureError::Replay("invalid cleanup reset".into()));
                }
                cycle.cleanup_generation = to_generation;
                cycle.cleanup_blocked = None;
            }
            ClosureEvent::CycleCleanupAccepted(receipt) => {
                validate_identifier("cleanup_id", &receipt.cleanup_id)?;
                validate_digest("authority roots", &receipt.authority_roots_digest)?;
                validate_digest("process audit", &receipt.process_audit_digest)?;
                validate_digest("cleanup context", &receipt.context_digest)?;
                let mut roots = BTreeSet::new();
                for root in &receipt.roots {
                    root.validate()?;
                    if !root.succeeded() || !roots.insert(root.authority_root()) {
                        return Err(ClosureError::Replay(
                            "accepted cleanup contains failed or duplicate authority root".into(),
                        ));
                    }
                }
                let cycle = self.cycle(&receipt.cycle_path)?;
                let publication = cycle.publication.as_ref().ok_or_else(|| {
                    ClosureError::Replay("accepted cleanup precedes publication".into())
                })?;
                let mut expected = receipt.clone();
                expected.cleanup_digest.clear();
                if receipt.roots.is_empty()
                    || cycle.generation != receipt.cycle_generation
                    || cycle.cleanup_generation > receipt.action_generation
                    || cycle.cleanup.is_some()
                    || cycle.cleanup_blocked.is_some()
                    || publication.publication_id != receipt.publication_id
                    || publication.publication_digest != receipt.publication_digest
                    || publication.remote_readback_sha != receipt.remote_readback_sha
                    || canonical_digest("cycle-cleanup-receipt:v1", &expected)?
                        != receipt.cleanup_digest
                {
                    return Err(ClosureError::Replay(
                        "accepted cleanup authority changed".into(),
                    ));
                }
                let cycle = self.cycle_mut(&receipt.cycle_path)?;
                cycle.cleanup_generation = receipt.action_generation;
                cycle.cleanup = Some(receipt);
                cycle.cleanup_blocked = None;
            }
            ClosureEvent::SprawlRecorded(result) => {
                validate_identifier("sprawl result_id", &result.result_id)?;
                require_generation(result.initiative_generation)?;
                require_generation(result.action_generation)?;
                validate_digest("sprawl context", &result.context_digest)?;
                result.basis.validate()?;
                if result.normalized_result.is_empty()
                    || result.normalized_result.len() > MAX_RESULT_BYTES
                {
                    return Err(ClosureError::Replay(
                        "sprawl result exceeds its bounded representation".into(),
                    ));
                }
                let submission = SprawlSubmission {
                    result_id: result.result_id.clone(),
                    initiative_path: result.initiative_path.clone(),
                    initiative_generation: result.initiative_generation,
                    action_generation: result.action_generation,
                    context_digest: result.context_digest.clone(),
                    verdict: result.verdict,
                    normalized_result: result.normalized_result.clone(),
                    correctness_receipt_id: result.correctness_receipt_id.clone(),
                    correctness_receipt_digest: result.correctness_receipt_digest.clone(),
                    basis: result.basis.clone(),
                };
                let initiative = self.initiative(&result.initiative_path)?;
                let correctness = initiative.correctness.as_ref().ok_or_else(|| {
                    ClosureError::Replay("sprawl precedes initiative correctness".into())
                })?;
                if initiative.sprawl.is_some()
                    || initiative.generation != result.initiative_generation
                    || correctness.receipt_id != result.correctness_receipt_id
                    || correctness.receipt_digest != result.correctness_receipt_digest
                    || correctness.basis != result.basis
                    || sprawl_result(&submission, result.recorded_sequence)? != result
                {
                    return Err(ClosureError::Replay("sprawl evidence changed".into()));
                }
                let path = result.initiative_path.clone();
                self.initiative_mut(&path)?.sprawl = Some(result);
            }
            ClosureEvent::ResolutionBound(link) => {
                let submission = PlanningResolutionSubmission {
                    link_id: link.link_id.clone(),
                    source_evidence_id: link.source_evidence_id.clone(),
                    source_evidence_digest: link.source_evidence_digest.clone(),
                    planning: link.planning.clone(),
                    targets: link.targets.clone(),
                };
                if self.resolution(&link.link_id).is_some()
                    || self.resolution_link(&submission, link.recorded_sequence)? != link
                {
                    return Err(ClosureError::Replay(
                        "planning-resolution link changed".into(),
                    ));
                }
                let source_project = project_path_of(&link.source_initiative_path)?;
                let mut edges = self.resolution_edges(&source_project)?;
                for target in &link.targets {
                    if target.path == link.source_initiative_path
                        && target.generation > link.source_initiative_generation
                    {
                        continue;
                    }
                    edges
                        .entry(link.source_initiative_path.clone())
                        .or_default()
                        .insert(target.path.clone());
                }
                if graph_has_cycle(&edges) {
                    return Err(ClosureError::Replay(
                        "planning-resolution graph became cyclic".into(),
                    ));
                }
                let project_path = project_path_of(&link.source_initiative_path)?;
                self.project_mut(&project_path)?
                    .resolutions
                    .insert(link.link_id.clone(), link);
            }
            ClosureEvent::ProjectFinalized(receipt) => {
                let receipt = *receipt;
                validate_identifier("finalization_id", &receipt.finalization_id)?;
                validate_identifier("decision_id", &receipt.version_decision.decision_id)?;
                validate_identifier("git_span_id", &receipt.git_span_id)?;
                receipt.version_decision.basis.validate()?;
                receipt.finalization_evidence.validate()?;
                receipt.version_source.validate()?;
                let project = self.project(&receipt.project_path)?;
                let changed_paths = receipt
                    .changed_paths
                    .iter()
                    .map(|path| normalized_relative_path(path))
                    .collect::<Result<BTreeSet<_>, _>>()
                    .map_err(|_| {
                        ClosureError::Replay("project finalization authority changed".into())
                    })?;
                if changed_paths.len() != receipt.changed_paths.len()
                    || changed_paths
                        .iter()
                        .any(|path| !project.authorized_version_paths.contains(path))
                {
                    return Err(ClosureError::Replay(
                        "project finalization authority changed".into(),
                    ));
                }
                let reconstruction = ProjectFinalizationSubmission {
                    finalization_id: receipt.finalization_id.clone(),
                    decision_id: receipt.version_decision.decision_id.clone(),
                    project_path: receipt.project_path.clone(),
                    project_generation: receipt.project_generation,
                    classification: receipt.version_decision.classification,
                    prior_version: receipt.version_decision.prior_version.clone(),
                    result_version: receipt.version_decision.result_version.clone(),
                    authorized_version_paths: project
                        .authorized_version_paths
                        .iter()
                        .cloned()
                        .collect(),
                    changed_paths: receipt.changed_paths.clone(),
                    git_span_id: receipt.git_span_id.clone(),
                    basis: receipt.version_decision.basis.clone(),
                    finalization_evidence: receipt.finalization_evidence.clone(),
                    version_source: receipt.version_source.clone(),
                };
                let reconstructed = self
                    .finalization_receipt(&reconstruction, receipt.recorded_sequence)
                    .map_err(|_| {
                        ClosureError::Replay("project finalization authority changed".into())
                    })?;
                if project.finalization.is_some()
                    || project.generation != receipt.project_generation
                    || project.basis != receipt.version_decision.basis
                    || receipt.version_decision.project_path != receipt.project_path
                    || receipt.version_decision.project_generation != receipt.project_generation
                    || !self.project_finalization_eligible(&receipt.project_path)?
                    || reconstructed != receipt
                {
                    return Err(ClosureError::Replay(
                        "project finalization authority changed".into(),
                    ));
                }
                validate_version_transition(
                    receipt.version_decision.classification,
                    &receipt.version_decision.prior_version,
                    &receipt.version_decision.result_version,
                )?;
                let project = self.project_mut(&receipt.project_path)?;
                project.git_spans.push(GitSpanRecord {
                    span_id: receipt.git_span_id.clone(),
                    path: receipt.project_path.clone(),
                    kind: "project_finalization".into(),
                    recorded_sequence: receipt.recorded_sequence,
                });
                project.finalization = Some(receipt);
            }
            ClosureEvent::WorkerGitSpanRecorded(span) => {
                validate_identifier("git span_id", &span.span_id)?;
                if span.kind != "worker" || canonical_path(&span.path)? != span.path {
                    return Err(ClosureError::Replay("worker Git span changed".into()));
                }
                let project_path = project_path_of(&span.path)?;
                self.project_mut(&project_path)?.git_spans.push(span);
            }
            ClosureEvent::EvidenceInvalidated { project_path, .. } => {
                let project = self.project_mut(&project_path)?;
                for initiative in project.initiatives.values_mut() {
                    for cycle in initiative.cycles.values_mut() {
                        cycle.correctness = None;
                        cycle.publication = None;
                        cycle.cleanup_blocked = None;
                        cycle.cleanup = None;
                    }
                    initiative.correctness = None;
                    initiative.sprawl = None;
                }
                project.resolutions.clear();
                project.correctness = None;
                if let Some(finalization) = project.finalization.take() {
                    project
                        .git_spans
                        .retain(|span| span.span_id != finalization.git_span_id);
                }
            }
        }
        Ok(())
    }

    fn require_correctness_eligible(
        &self,
        path: &str,
        generation: u64,
    ) -> Result<(), ClosureError> {
        match path_kind(path)? {
            super::path::EntityKind::Cycle => {
                let cycle = self.cycle(path)?;
                if cycle.generation != generation || cycle.correctness.is_some() {
                    return Err(ClosureError::WrongStage("cycle correctness"));
                }
            }
            super::path::EntityKind::Initiative => {
                let initiative = self.initiative(path)?;
                if initiative.generation != generation
                    || initiative.correctness.is_some()
                    || initiative.cycles.is_empty()
                    || initiative
                        .cycles
                        .values()
                        .any(|cycle| cycle.cleanup.is_none())
                {
                    return Err(ClosureError::WrongStage("initiative correctness"));
                }
            }
            super::path::EntityKind::Project => {
                let project = self.project(path)?;
                if project.generation != generation
                    || project.finalization.is_none()
                    || project.correctness.is_some()
                {
                    return Err(ClosureError::WrongStage("project correctness"));
                }
            }
            _ => return Err(ClosureError::WrongStage("correctness")),
        }
        Ok(())
    }

    fn resolution_link(
        &self,
        submission: &PlanningResolutionSubmission,
        sequence: u64,
    ) -> Result<PlanningResolutionLink, ClosureError> {
        let source = self
            .sprawl_result(&submission.source_evidence_id)
            .ok_or_else(|| ClosureError::InvalidResolution("unknown source evidence".into()))?;
        let source_is_current = self
            .initiative(&source.initiative_path)?
            .sprawl
            .as_ref()
            .map(|result| &result.result_id)
            == Some(&source.result_id);
        let source_is_revised_target = submission.targets.iter().any(|target| {
            target.path == source.initiative_path
                && target.target_kind == ResolutionTargetKind::Changed
                && target.generation > source.initiative_generation
        });
        if source.verdict != SprawlVerdict::ReportWithEscalations
            || source.result_digest != submission.source_evidence_digest
            || !(source_is_current || source_is_revised_target)
        {
            return Err(ClosureError::StalePrerequisite("sprawl escalation"));
        }
        let source_project = project_path_of(&source.initiative_path)?;
        if submission.planning.project_path != source_project
            || self.project(&source_project)?.accepted_planning.as_ref()
                != Some(&submission.planning)
        {
            return Err(ClosureError::StalePrerequisite("accepted planning"));
        }
        let mut targets = submission.targets.clone();
        targets.sort_by(|left, right| {
            (&left.path, left.generation).cmp(&(&right.path, right.generation))
        });
        if targets != submission.targets
            || targets.windows(2).any(|pair| {
                pair[0].path == pair[1].path && pair[0].generation == pair[1].generation
            })
        {
            return Err(ClosureError::InvalidResolution(
                "targets must be canonical and duplicate-free".into(),
            ));
        }
        for target in &targets {
            let path = initiative_path_of(&target.path)?;
            if project_path_of(&path)? != source_project {
                return Err(ClosureError::InvalidResolution(
                    "resolution target is cross-project".into(),
                ));
            }
            let initiative = self.initiative(&path)?;
            if initiative.generation != target.generation
                || initiative.declared_sequence <= source.recorded_sequence
                || (target.target_kind == ResolutionTargetKind::Changed && target.generation == 1)
                || (target.target_kind == ResolutionTargetKind::New && target.generation != 1)
            {
                return Err(ClosureError::InvalidResolution(
                    "resolution target is stale or not generation-ordered".into(),
                ));
            }
        }
        let mut link = PlanningResolutionLink {
            link_id: submission.link_id.clone(),
            link_digest: String::new(),
            source_evidence_id: source.result_id.clone(),
            source_evidence_digest: source.result_digest.clone(),
            source_initiative_path: source.initiative_path.clone(),
            source_initiative_generation: source.initiative_generation,
            planning: submission.planning.clone(),
            targets,
            recorded_sequence: sequence,
        };
        link.link_digest = canonical_digest("planning-resolution-link:v1", &link)?;
        Ok(link)
    }

    fn finalization_receipt(
        &self,
        submission: &ProjectFinalizationSubmission,
        sequence: u64,
    ) -> Result<ProjectFinalizationReceipt, ClosureError> {
        let project = self.project(&submission.project_path)?;
        let included = project
            .initiatives
            .values()
            .flat_map(|initiative| {
                [
                    initiative
                        .correctness
                        .as_ref()
                        .map(|receipt| receipt.receipt_id.clone()),
                    initiative
                        .sprawl
                        .as_ref()
                        .map(|result| result.result_id.clone()),
                ]
                .into_iter()
                .flatten()
            })
            .collect::<Vec<_>>();
        let mut decision = VersionDecision {
            decision_id: submission.decision_id.clone(),
            project_path: submission.project_path.clone(),
            project_generation: submission.project_generation,
            classification: submission.classification,
            prior_version: submission.prior_version.clone(),
            result_version: submission.result_version.clone(),
            included_initiative_evidence: included,
            basis: submission.basis.clone(),
            decision_digest: String::new(),
            recorded_sequence: sequence,
        };
        decision.decision_digest = canonical_digest("project-version-decision:v1", &decision)?;
        let mut receipt = ProjectFinalizationReceipt {
            finalization_id: submission.finalization_id.clone(),
            finalization_digest: String::new(),
            project_path: submission.project_path.clone(),
            project_generation: submission.project_generation,
            git_span_id: submission.git_span_id.clone(),
            changed_paths: submission.changed_paths.clone(),
            finalization_evidence: FinalizationEvidence::from_basis(&project.basis),
            version_source: submission.version_source.clone(),
            version_decision: decision,
            recorded_sequence: sequence,
        };
        receipt.finalization_digest =
            canonical_digest("project-finalization-receipt:v1", &receipt)?;
        Ok(receipt)
    }

    fn initiative_sprawl_closed(&self, path: &str) -> Result<bool, ClosureError> {
        let initiative = self.initiative(path)?;
        let Some(result) = &initiative.sprawl else {
            return Ok(false);
        };
        Ok(match result.verdict {
            SprawlVerdict::Clean | SprawlVerdict::Report => true,
            SprawlVerdict::Blocked => false,
            SprawlVerdict::ReportWithEscalations => self
                .project(&project_path_of(path)?)?
                .resolutions
                .values()
                .filter(|link| link.source_evidence_id == result.result_id)
                .any(|link| self.resolution_is_closed(link)),
        })
    }

    fn resolution_is_closed(&self, link: &PlanningResolutionLink) -> bool {
        link.targets.iter().all(|target| {
            self.initiative(&target.path)
                .ok()
                .and_then(|initiative| initiative.sprawl.as_ref())
                .is_some_and(|result| {
                    result.recorded_sequence > link.recorded_sequence
                        && matches!(result.verdict, SprawlVerdict::Clean | SprawlVerdict::Report)
                })
        })
    }

    fn resolution_edges(
        &self,
        project_path: &str,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, ClosureError> {
        let mut edges = BTreeMap::<String, BTreeSet<String>>::new();
        for link in self.project(project_path)?.resolutions.values() {
            for target in &link.targets {
                if target.path == link.source_initiative_path
                    && target.generation > link.source_initiative_generation
                {
                    continue;
                }
                edges
                    .entry(link.source_initiative_path.clone())
                    .or_default()
                    .insert(target.path.clone());
            }
        }
        Ok(edges)
    }

    fn correctness_receipt(&self, id: &str) -> Option<&CorrectnessReceipt> {
        self.projection.projects.values().find_map(|project| {
            project
                .correctness
                .as_ref()
                .filter(|receipt| receipt.receipt_id == id)
                .or_else(|| {
                    project.initiatives.values().find_map(|initiative| {
                        initiative
                            .correctness
                            .as_ref()
                            .filter(|receipt| receipt.receipt_id == id)
                            .or_else(|| {
                                initiative.cycles.values().find_map(|cycle| {
                                    cycle
                                        .correctness
                                        .as_ref()
                                        .filter(|receipt| receipt.receipt_id == id)
                                })
                            })
                    })
                })
        })
    }

    fn sprawl_result(&self, id: &str) -> Option<&SprawlReviewResult> {
        self.events.iter().find_map(|event| match event {
            ClosureEvent::SprawlRecorded(result) if result.result_id == id => Some(result),
            _ => None,
        })
    }

    fn resolution(&self, id: &str) -> Option<&PlanningResolutionLink> {
        self.projection
            .projects
            .values()
            .find_map(|project| project.resolutions.get(id))
    }

    fn cleanup_outcome(&self, id: &str) -> Option<CycleCleanupOutcome> {
        self.projection.projects.values().find_map(|project| {
            project.initiatives.values().find_map(|initiative| {
                initiative.cycles.values().find_map(|cycle| {
                    cycle
                        .cleanup
                        .as_ref()
                        .filter(|receipt| receipt.cleanup_id == id)
                        .cloned()
                        .map(CycleCleanupOutcome::Accepted)
                        .or_else(|| {
                            cycle
                                .cleanup_blocked
                                .as_ref()
                                .filter(|attempt| attempt.attempt_id == id)
                                .cloned()
                                .map(CycleCleanupOutcome::Blocked)
                        })
                })
            })
        })
    }

    fn next_sequence(&self) -> u64 {
        u64::try_from(self.events.len()).unwrap_or(u64::MAX) + 1
    }

    fn project(&self, path: &str) -> Result<&ProjectState, ClosureError> {
        self.projection
            .projects
            .get(path)
            .ok_or_else(|| ClosureError::UnknownProject(path.into()))
    }

    fn project_mut(&mut self, path: &str) -> Result<&mut ProjectState, ClosureError> {
        self.projection
            .projects
            .get_mut(path)
            .ok_or_else(|| ClosureError::UnknownProject(path.into()))
    }

    fn initiative(&self, path: &str) -> Result<&InitiativeState, ClosureError> {
        self.project(&project_path_of(path)?)?
            .initiatives
            .get(path)
            .ok_or_else(|| ClosureError::UnknownInitiative(path.into()))
    }

    fn initiative_mut(&mut self, path: &str) -> Result<&mut InitiativeState, ClosureError> {
        self.project_mut(&project_path_of(path)?)?
            .initiatives
            .get_mut(path)
            .ok_or_else(|| ClosureError::UnknownInitiative(path.into()))
    }

    fn cycle(&self, path: &str) -> Result<&CycleState, ClosureError> {
        self.initiative(&initiative_parent(path)?)?
            .cycles
            .get(path)
            .ok_or_else(|| ClosureError::UnknownCycle(path.into()))
    }

    fn cycle_mut(&mut self, path: &str) -> Result<&mut CycleState, ClosureError> {
        self.initiative_mut(&initiative_parent(path)?)?
            .cycles
            .get_mut(path)
            .ok_or_else(|| ClosureError::UnknownCycle(path.into()))
    }
}

fn event_recorded_sequence(event: &ClosureEvent) -> Option<u64> {
    match event {
        ClosureEvent::CorrectnessAccepted(receipt) => Some(receipt.recorded_sequence),
        ClosureEvent::CyclePublished(receipt) => Some(receipt.recorded_sequence),
        ClosureEvent::CycleCleanupBlocked(attempt) => Some(attempt.recorded_sequence),
        ClosureEvent::CycleCleanupAccepted(receipt) => Some(receipt.recorded_sequence),
        ClosureEvent::SprawlRecorded(result) => Some(result.recorded_sequence),
        ClosureEvent::ResolutionBound(link) => Some(link.recorded_sequence),
        ClosureEvent::ProjectFinalized(receipt) => Some(receipt.recorded_sequence),
        ClosureEvent::WorkerGitSpanRecorded(span) => Some(span.recorded_sequence),
        ClosureEvent::ProjectDeclared { .. }
        | ClosureEvent::InitiativeDeclared { .. }
        | ClosureEvent::InitiativeRevised { .. }
        | ClosureEvent::PlanningAccepted(_)
        | ClosureEvent::CycleDeclared { .. }
        | ClosureEvent::CycleCleanupReset { .. }
        | ClosureEvent::EvidenceInvalidated { .. } => None,
    }
}

fn correctness_receipt(
    id: &str,
    path: &str,
    generation: u64,
    basis: EvidenceBasis,
    sequence: u64,
) -> Result<CorrectnessReceipt, ClosureError> {
    let mut receipt = CorrectnessReceipt {
        receipt_id: id.into(),
        receipt_digest: String::new(),
        path: path.into(),
        generation,
        basis,
        recorded_sequence: sequence,
    };
    receipt.receipt_digest = canonical_digest("correctness-receipt:v1", &receipt)?;
    Ok(receipt)
}

fn publication_receipt(
    id: &str,
    cycle_path: &str,
    cycle_generation: u64,
    correctness_id: &str,
    correctness_digest: &str,
    remote_sha: &str,
    sequence: u64,
) -> Result<CyclePublicationReceipt, ClosureError> {
    let mut receipt = CyclePublicationReceipt {
        publication_id: id.into(),
        publication_digest: String::new(),
        cycle_path: cycle_path.into(),
        cycle_generation,
        correctness_receipt_id: correctness_id.into(),
        correctness_receipt_digest: correctness_digest.into(),
        remote_readback_sha: remote_sha.into(),
        recorded_sequence: sequence,
    };
    receipt.publication_digest = canonical_digest("cycle-publication-receipt:v1", &receipt)?;
    Ok(receipt)
}

fn sprawl_result(
    submission: &SprawlSubmission,
    sequence: u64,
) -> Result<SprawlReviewResult, ClosureError> {
    let mut result = SprawlReviewResult {
        result_id: submission.result_id.clone(),
        result_digest: String::new(),
        initiative_path: submission.initiative_path.clone(),
        initiative_generation: submission.initiative_generation,
        action_generation: submission.action_generation,
        context_digest: submission.context_digest.clone(),
        verdict: submission.verdict,
        normalized_result: submission.normalized_result.clone(),
        correctness_receipt_id: submission.correctness_receipt_id.clone(),
        correctness_receipt_digest: submission.correctness_receipt_digest.clone(),
        basis: submission.basis.clone(),
        recorded_sequence: sequence,
    };
    result.result_digest = canonical_digest("sprawl-result:v1", &result)?;
    Ok(result)
}

fn cleanup_request_matches(
    request: &CycleCleanupSubmission,
    outcome: &CycleCleanupOutcome,
) -> Result<bool, ClosureError> {
    Ok(match outcome {
        CycleCleanupOutcome::Accepted(receipt) => {
            receipt.cleanup_id == request.attempt_id
                && receipt.cycle_path == request.cycle_path
                && receipt.cycle_generation == request.cycle_generation
                && receipt.action_generation == request.action_generation
                && receipt.publication_id == request.publication_id
                && receipt.publication_digest == request.publication_digest
                && receipt.remote_readback_sha == request.remote_readback_sha
                && receipt.authority_roots_digest == request.authority_roots_digest
                && receipt.process_audit_digest == request.process_audit_digest
                && receipt.roots == request.roots
                && receipt.context_digest == request.context_digest
                && request.all_owned_processes_closed
                && request.failure_summary.is_none()
        }
        CycleCleanupOutcome::Blocked(blocked) => {
            blocked.attempt_id == request.attempt_id
                && blocked.cycle_path == request.cycle_path
                && blocked.cycle_generation == request.cycle_generation
                && blocked.action_generation == request.action_generation
                && blocked.publication_id == request.publication_id
                && blocked.publication_digest == request.publication_digest
                && blocked.remote_readback_sha == request.remote_readback_sha
                && blocked.authority_roots_digest == request.authority_roots_digest
                && blocked.process_audit_digest == request.process_audit_digest
                && blocked.all_owned_processes_closed == request.all_owned_processes_closed
                && blocked.roots == request.roots
                && blocked.context_digest == request.context_digest
                && canonical_digest("cycle-cleanup-submission:v1", request)?
                    == blocked.request_digest
        }
    })
}

fn resolution_request_matches(
    request: &PlanningResolutionSubmission,
    link: &PlanningResolutionLink,
) -> bool {
    request.source_evidence_id == link.source_evidence_id
        && request.source_evidence_digest == link.source_evidence_digest
        && request.planning == link.planning
        && request.targets == link.targets
}

fn graph_has_cycle(edges: &BTreeMap<String, BTreeSet<String>>) -> bool {
    fn visit(
        node: &str,
        edges: &BTreeMap<String, BTreeSet<String>>,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
    ) -> bool {
        if visiting.contains(node) {
            return true;
        }
        if !visited.insert(node.into()) {
            return false;
        }
        visiting.insert(node.into());
        let cycle = edges
            .get(node)
            .into_iter()
            .flatten()
            .any(|next| visit(next, edges, visiting, visited));
        visiting.remove(node);
        cycle
    }
    let mut visited = BTreeSet::new();
    edges
        .keys()
        .any(|node| visit(node, edges, &mut BTreeSet::new(), &mut visited))
}

fn validate_version_transition(
    classification: VersionClassification,
    prior: &str,
    result: &str,
) -> Result<(), ClosureError> {
    if classify_version_transition(prior, result)? == classification {
        Ok(())
    } else {
        Err(ClosureError::NonVersionChange(
            "semantic version transition does not match its classification".into(),
        ))
    }
}

pub(super) fn classify_version_transition(
    prior: &str,
    result: &str,
) -> Result<VersionClassification, ClosureError> {
    let prior = parse_version(prior)?;
    let result = parse_version(result)?;
    if prior == result {
        Ok(VersionClassification::None)
    } else if result.0 > prior.0 && result.1 == 0 && result.2 == 0 {
        Ok(VersionClassification::Major)
    } else if result.0 == prior.0 && result.1 > prior.1 && result.2 == 0 {
        Ok(VersionClassification::Minor)
    } else if result.0 == prior.0 && result.1 == prior.1 && result.2 > prior.2 {
        Ok(VersionClassification::Patch)
    } else {
        Err(ClosureError::NonVersionChange(
            "semantic version transition is not monotonic or normalized".into(),
        ))
    }
}

fn parse_version(value: &str) -> Result<(u64, u64, u64), ClosureError> {
    let raw = value.split('.').collect::<Vec<_>>();
    if raw.len() != 3
        || raw
            .iter()
            .any(|part| part.is_empty() || (part.len() > 1 && part.starts_with('0')))
    {
        return Err(ClosureError::NonVersionChange(
            "invalid semantic version".into(),
        ));
    }
    let parts = raw
        .into_iter()
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ClosureError::NonVersionChange("invalid semantic version".into()))?;
    Ok((parts[0], parts[1], parts[2]))
}

fn event_project(event: &ClosureEvent) -> Option<String> {
    match event {
        ClosureEvent::ProjectDeclared { path, .. }
        | ClosureEvent::EvidenceInvalidated {
            project_path: path, ..
        } => Some(path.clone()),
        ClosureEvent::PlanningAccepted(reference) => Some(reference.project_path.clone()),
        ClosureEvent::InitiativeDeclared { path, .. }
        | ClosureEvent::InitiativeRevised { path, .. }
        | ClosureEvent::CycleDeclared { path, .. }
        | ClosureEvent::CorrectnessAccepted(CorrectnessReceipt { path, .. })
        | ClosureEvent::WorkerGitSpanRecorded(GitSpanRecord { path, .. }) => {
            project_path_of(path).ok()
        }
        ClosureEvent::CyclePublished(receipt) => project_path_of(&receipt.cycle_path).ok(),
        ClosureEvent::CycleCleanupBlocked(receipt) => project_path_of(&receipt.cycle_path).ok(),
        ClosureEvent::CycleCleanupReset { cycle_path, .. } => project_path_of(cycle_path).ok(),
        ClosureEvent::CycleCleanupAccepted(receipt) => project_path_of(&receipt.cycle_path).ok(),
        ClosureEvent::SprawlRecorded(result) => project_path_of(&result.initiative_path).ok(),
        ClosureEvent::ResolutionBound(link) => project_path_of(&link.source_initiative_path).ok(),
        ClosureEvent::ProjectFinalized(receipt) => Some(receipt.project_path.clone()),
    }
}

fn canonical_path(value: &str) -> Result<String, ClosureError> {
    HierarchyPath::parse(value)
        .map(|path| path.to_string())
        .map_err(|_| ClosureError::InvalidPath(value.into()))
}

fn path_kind(value: &str) -> Result<super::path::EntityKind, ClosureError> {
    HierarchyPath::parse(value)
        .map(|path| path.kind())
        .map_err(|_| ClosureError::InvalidPath(value.into()))
}

fn project_path_of(value: &str) -> Result<String, ClosureError> {
    let mut path =
        HierarchyPath::parse(value).map_err(|_| ClosureError::InvalidPath(value.into()))?;
    while path.kind() != super::path::EntityKind::Project {
        path = path
            .parent()
            .ok_or_else(|| ClosureError::InvalidPath(value.into()))?;
    }
    Ok(path.to_string())
}

fn initiative_path_of(value: &str) -> Result<String, ClosureError> {
    let path = HierarchyPath::parse(value).map_err(|_| ClosureError::InvalidPath(value.into()))?;
    if path.kind() != super::path::EntityKind::Initiative {
        return Err(ClosureError::InvalidPath(value.into()));
    }
    Ok(path.to_string())
}

fn cycle_path_of(value: &str) -> Result<String, ClosureError> {
    let path = HierarchyPath::parse(value).map_err(|_| ClosureError::InvalidPath(value.into()))?;
    if path.kind() != super::path::EntityKind::Cycle {
        return Err(ClosureError::InvalidPath(value.into()));
    }
    Ok(path.to_string())
}

fn initiative_parent(cycle: &str) -> Result<String, ClosureError> {
    let path = HierarchyPath::parse(cycle).map_err(|_| ClosureError::InvalidPath(cycle.into()))?;
    path.parent()
        .and_then(|sequence| sequence.parent())
        .filter(|initiative| initiative.kind() == super::path::EntityKind::Initiative)
        .map(|initiative| initiative.to_string())
        .ok_or_else(|| ClosureError::InvalidPath(cycle.into()))
}

fn normalized_relative_path(value: &str) -> Result<String, ClosureError> {
    if value.is_empty()
        || value.starts_with('/')
        || value
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(ClosureError::NonVersionChange(value.into()));
    }
    Ok(value.replace('\\', "/"))
}

fn require_generation(value: u64) -> Result<(), ClosureError> {
    if value == 0 || value > i64::MAX as u64 {
        Err(ClosureError::InvalidGeneration)
    } else {
        Ok(())
    }
}

fn validate_identifier(field: &'static str, value: &str) -> Result<(), ClosureError> {
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_whitespace) {
        Err(ClosureError::InvalidIdentifier(field))
    } else {
        Ok(())
    }
}

fn validate_digest(field: &'static str, value: &str) -> Result<(), ClosureError> {
    if value.len() == 71
        && value.starts_with("sha256:")
        && value[7..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        Ok(())
    } else {
        Err(ClosureError::InvalidDigest(field))
    }
}

fn validate_git_sha(value: &str) -> Result<(), ClosureError> {
    if matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(ClosureError::InvalidIdentifier("remote readback SHA"))
    }
}

fn validate_git_object_id(field: &'static str, value: &str) -> Result<(), ClosureError> {
    if matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(())
    } else {
        Err(ClosureError::InvalidIdentifier(field))
    }
}

fn canonical_digest<T: Serialize>(domain: &str, value: &T) -> Result<String, ClosureError> {
    serde_json::to_vec(&(domain, value))
        .map(|bytes| sha256::digest_hex(&bytes))
        .map_err(|error| ClosureError::Serialize(error.to_string()))
}

fn digest(value: &str) -> String {
    sha256::digest_hex(value.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "P01";
    const INITIATIVE: &str = "P01/I01";
    const CYCLE_ONE: &str = "P01/I01/S01/C01";
    const CYCLE_TWO: &str = "P01/I01/S01/C02";

    fn remote_sha(character: char) -> String {
        character.to_string().repeat(40)
    }

    fn version_paths() -> Vec<String> {
        vec![
            ".codex-plugin/plugin.json".into(),
            "Cargo.lock".into(),
            "Cargo.toml".into(),
            "plans/generated/current.md".into(),
        ]
    }

    fn fixture(cycle_count: usize) -> ClosureLedger {
        let mut ledger = ClosureLedger::default();
        ledger
            .declare_project(PROJECT, 1, EvidenceBasis::new("project"), version_paths())
            .expect("project");
        ledger
            .declare_initiative(INITIATIVE, 1)
            .expect("initiative");
        ledger.declare_cycle(CYCLE_ONE, 1, 1).expect("cycle one");
        if cycle_count > 1 {
            ledger.declare_cycle(CYCLE_TWO, 1, 2).expect("cycle two");
        }
        ledger
    }

    fn planning_reference(seed: &str) -> AcceptedPlanningReference {
        AcceptedPlanningReference {
            project_path: PROJECT.into(),
            project_generation: 1,
            snapshot_id: seed.into(),
            snapshot_digest: digest(&format!("{seed}:snapshot")),
            review_receipt_id: format!("{seed}-review"),
            review_receipt_digest: digest(&format!("{seed}:review")),
        }
    }

    fn accept_planning(ledger: &mut ClosureLedger, seed: &str) -> AcceptedPlanningReference {
        let reference = planning_reference(seed);
        ledger
            .accept_planning(reference.clone())
            .expect("accepted planning");
        reference
    }

    fn accept_cycle_correctness(
        ledger: &mut ClosureLedger,
        cycle: &str,
        suffix: &str,
    ) -> CorrectnessReceipt {
        ledger
            .accept_correctness(
                &format!("cycle-correctness-{suffix}"),
                cycle,
                1,
                EvidenceBasis::new(&format!("cycle-{suffix}")),
            )
            .expect("cycle correctness")
    }

    fn publish_cycle(
        ledger: &mut ClosureLedger,
        cycle: &str,
        suffix: &str,
        correctness: &CorrectnessReceipt,
    ) -> CyclePublicationReceipt {
        ledger
            .publish_cycle(
                &format!("cycle-publication-{suffix}"),
                cycle,
                1,
                &correctness.receipt_id,
                &correctness.receipt_digest,
                &remote_sha('a'),
            )
            .expect("cycle publication")
    }

    fn cleanup_submission(
        cycle: &str,
        suffix: &str,
        action_generation: u64,
        publication: &CyclePublicationReceipt,
        succeeds: bool,
    ) -> CycleCleanupSubmission {
        CycleCleanupSubmission {
            attempt_id: format!("cleanup-{suffix}-{action_generation}"),
            cycle_path: cycle.into(),
            cycle_generation: 1,
            action_generation,
            publication_id: publication.publication_id.clone(),
            publication_digest: publication.publication_digest.clone(),
            remote_readback_sha: publication.remote_readback_sha.clone(),
            authority_roots_digest: digest(&format!("roots-{suffix}")),
            process_audit_digest: digest(&format!("process-{suffix}-{action_generation}")),
            all_owned_processes_closed: succeeds,
            roots: vec![CleanupRootResult::Cleaned {
                authority_root: "/workspace".into(),
                cargo_invocation: "cargo clean".into(),
                succeeded: succeeds,
                outcome_digest: digest(&format!("cargo-{suffix}-{action_generation}")),
            }],
            context_digest: digest(&format!("cleanup-context-{suffix}-{action_generation}")),
            failure_summary: (!succeeds).then(|| "owned process remained live".into()),
        }
    }

    fn close_cycle(ledger: &mut ClosureLedger, cycle: &str, suffix: &str) {
        let correctness = accept_cycle_correctness(ledger, cycle, suffix);
        let publication = publish_cycle(ledger, cycle, suffix, &correctness);
        let outcome = ledger
            .submit_cycle_cleanup(cleanup_submission(cycle, suffix, 1, &publication, true))
            .expect("cleanup");
        assert!(matches!(outcome, CycleCleanupOutcome::Accepted(_)));
    }

    fn accept_initiative_correctness(ledger: &mut ClosureLedger) -> CorrectnessReceipt {
        ledger
            .accept_correctness(
                "initiative-correctness",
                INITIATIVE,
                1,
                EvidenceBasis::new("initiative"),
            )
            .expect("initiative correctness")
    }

    fn sprawl_submission(
        result_id: &str,
        path: &str,
        generation: u64,
        correctness: &CorrectnessReceipt,
        verdict: SprawlVerdict,
    ) -> SprawlSubmission {
        SprawlSubmission {
            result_id: result_id.into(),
            initiative_path: path.into(),
            initiative_generation: generation,
            action_generation: 1,
            context_digest: digest(&format!("sprawl-context-{result_id}")),
            verdict,
            normalized_result: format!("{{\"result\":\"{result_id}\"}}").into_bytes(),
            correctness_receipt_id: correctness.receipt_id.clone(),
            correctness_receipt_digest: correctness.receipt_digest.clone(),
            basis: correctness.basis.clone(),
        }
    }

    fn close_single_initiative(ledger: &mut ClosureLedger) -> CorrectnessReceipt {
        close_cycle(ledger, CYCLE_ONE, "one");
        accept_initiative_correctness(ledger)
    }

    fn finalization_submission() -> ProjectFinalizationSubmission {
        let basis = EvidenceBasis::new("project");
        ProjectFinalizationSubmission {
            finalization_id: "project-finalization".into(),
            decision_id: "project-version-decision".into(),
            project_path: PROJECT.into(),
            project_generation: 1,
            classification: VersionClassification::Patch,
            prior_version: "1.2.3".into(),
            result_version: "1.2.4".into(),
            authorized_version_paths: version_paths(),
            changed_paths: vec!["Cargo.toml".into(), "Cargo.lock".into()],
            git_span_id: "finalization-span".into(),
            finalization_evidence: FinalizationEvidence::from_basis(&basis),
            version_source: FinalizationVersionSource {
                path: "Cargo.toml".into(),
                prior_commit: "1".repeat(40),
                prior_tree: "2".repeat(40),
                prior_blob: "3".repeat(40),
                prior_content_digest: digest("prior-version-content"),
                result_commit: "4".repeat(40),
                result_tree: "5".repeat(40),
                result_blob: "6".repeat(40),
                result_content_digest: digest("result-version-content"),
            },
            basis,
        }
    }

    #[test]
    fn initiative_to_sprawl_ordering_and_all_sprawl_gating() {
        let mut ledger = fixture(2);
        let fabricated = CorrectnessReceipt {
            receipt_id: "fabricated".into(),
            receipt_digest: digest("fabricated"),
            path: INITIATIVE.into(),
            generation: 1,
            basis: EvidenceBasis::new("initiative"),
            recorded_sequence: 1,
        };
        assert!(matches!(
            ledger.submit_sprawl(sprawl_submission(
                "too-early",
                INITIATIVE,
                1,
                &fabricated,
                SprawlVerdict::Clean,
            )),
            Err(ClosureError::WrongStage("sprawl review"))
        ));

        close_cycle(&mut ledger, CYCLE_ONE, "one");
        assert!(matches!(
            ledger.accept_correctness(
                "initiative-too-early",
                INITIATIVE,
                1,
                EvidenceBasis::new("initiative"),
            ),
            Err(ClosureError::WrongStage("initiative correctness"))
        ));
        close_cycle(&mut ledger, CYCLE_TWO, "two");
        let correctness = accept_initiative_correctness(&mut ledger);
        assert!(
            !ledger
                .project_finalization_eligible(PROJECT)
                .expect("eligibility")
        );
        ledger
            .submit_sprawl(sprawl_submission(
                "initiative-sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Report,
            ))
            .expect("sprawl report");
        assert!(
            ledger
                .project_finalization_eligible(PROJECT)
                .expect("eligibility")
        );
    }

    #[test]
    fn sprawl_verdict_retry_and_replay_are_separate_from_correctness() {
        for verdict in [
            SprawlVerdict::Clean,
            SprawlVerdict::Report,
            SprawlVerdict::ReportWithEscalations,
            SprawlVerdict::Blocked,
        ] {
            let mut ledger = fixture(1);
            let correctness = close_single_initiative(&mut ledger);
            let submission =
                sprawl_submission("sprawl-result", INITIATIVE, 1, &correctness, verdict);
            let result = ledger
                .submit_sprawl(submission.clone())
                .expect("sprawl result");
            assert_eq!(
                ledger
                    .submit_sprawl(submission.clone())
                    .expect("exact retry"),
                result
            );
            let mut changed = submission;
            changed.normalized_result.push(b'!');
            assert!(matches!(
                ledger.submit_sprawl(changed),
                Err(ClosureError::ChangedRetry(_))
            ));
            let rebuilt = ClosureLedger::replay(ledger.events()).expect("replay");
            assert_eq!(
                ledger.canonical_projection_bytes().expect("projection"),
                rebuilt.canonical_projection_bytes().expect("rebuilt")
            );
        }
    }

    #[test]
    fn sprawl_replay_rejects_tampered_digest_and_sequence() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl-result",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl result");
        let mut digest_tamper = ledger.events().to_vec();
        let result = digest_tamper
            .iter_mut()
            .find_map(|event| match event {
                ClosureEvent::SprawlRecorded(result) => Some(result),
                _ => None,
            })
            .expect("sprawl event");
        result.normalized_result.push(b'!');
        assert!(matches!(
            ClosureLedger::replay(&digest_tamper),
            Err(ClosureError::Replay(_))
        ));

        let mut sequence_tamper = ledger.events().to_vec();
        let result = sequence_tamper
            .iter_mut()
            .find_map(|event| match event {
                ClosureEvent::SprawlRecorded(result) => Some(result),
                _ => None,
            })
            .expect("sprawl event");
        result.recorded_sequence += 1;
        assert!(matches!(
            ClosureLedger::replay(&sequence_tamper),
            Err(ClosureError::Replay(reason)) if reason.contains("sequence")
        ));
    }

    #[test]
    fn cycle_cleanup_eligibility_orders_next_cycle_initiative_and_project() {
        let mut ledger = fixture(2);
        assert!(
            !ledger
                .next_cycle_eligible(CYCLE_TWO)
                .expect("second cycle eligibility")
        );
        close_cycle(&mut ledger, CYCLE_ONE, "one");
        assert!(
            ledger
                .next_cycle_eligible(CYCLE_TWO)
                .expect("second cycle eligibility")
        );
        assert!(matches!(
            ledger.accept_correctness(
                "initiative-too-early",
                INITIATIVE,
                1,
                EvidenceBasis::new("initiative"),
            ),
            Err(ClosureError::WrongStage("initiative correctness"))
        ));
        close_cycle(&mut ledger, CYCLE_TWO, "two");
        accept_initiative_correctness(&mut ledger);
    }

    #[test]
    fn cycle_cleanup_failure_preserves_publication_and_recovers_with_fresh_generation() {
        let mut ledger = fixture(1);
        let correctness = accept_cycle_correctness(&mut ledger, CYCLE_ONE, "one");
        let publication = publish_cycle(&mut ledger, CYCLE_ONE, "one", &correctness);
        let failed = cleanup_submission(CYCLE_ONE, "one", 1, &publication, false);
        let blocked = ledger
            .submit_cycle_cleanup(failed.clone())
            .expect("blocked cleanup");
        assert!(matches!(blocked, CycleCleanupOutcome::Blocked(_)));
        assert_eq!(
            ledger
                .submit_cycle_cleanup(failed)
                .expect("blocked exact retry"),
            blocked
        );
        assert!(
            ledger
                .cycle(CYCLE_ONE)
                .expect("cycle")
                .publication
                .is_some()
        );
        assert!(matches!(
            ledger.submit_cycle_cleanup(cleanup_submission(
                CYCLE_ONE,
                "one",
                1,
                &publication,
                true,
            )),
            Err(ClosureError::WrongStage("cycle cleanup")) | Err(ClosureError::ChangedRetry(_))
        ));
        let next_generation = ledger
            .recover_cycle_cleanup(CYCLE_ONE)
            .expect("fresh cleanup generation");
        assert_eq!(next_generation, 2);
        let accepted = ledger
            .submit_cycle_cleanup(cleanup_submission(
                CYCLE_ONE,
                "one",
                next_generation,
                &publication,
                true,
            ))
            .expect("recovered cleanup");
        assert!(matches!(accepted, CycleCleanupOutcome::Accepted(_)));
        assert_eq!(
            ledger.cycle(CYCLE_ONE).expect("cycle").publication.as_ref(),
            Some(&publication)
        );
    }

    #[test]
    fn planning_resolution_rejects_invalid_stale_cross_project_and_cyclic_escalations() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        let escalation = ledger
            .submit_sprawl(sprawl_submission(
                "source-escalation",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("escalation");
        ledger
            .declare_initiative("P01/I02", 1)
            .expect("remediation initiative");
        ledger
            .declare_cycle("P01/I02/S01/C01", 1, 1)
            .expect("remediation cycle");

        let planning = accept_planning(&mut ledger, "candidate-one");
        let base = PlanningResolutionSubmission {
            link_id: "resolution-one".into(),
            source_evidence_id: escalation.result_id.clone(),
            source_evidence_digest: escalation.result_digest.clone(),
            planning,
            targets: vec![ResolutionTarget {
                path: "P01/I02".into(),
                generation: 1,
                target_kind: ResolutionTargetKind::New,
            }],
        };
        let link = ledger
            .bind_planning_resolution(base.clone())
            .expect("valid resolution");
        assert_eq!(
            ledger
                .bind_planning_resolution(base.clone())
                .expect("exact resolution retry"),
            link
        );

        let mut changed = base.clone();
        changed.targets[0].generation = 2;
        assert!(matches!(
            ledger.bind_planning_resolution(changed),
            Err(ClosureError::ChangedRetry(_))
        ));
        let mut asserted = serde_json::to_value(&base).expect("submission JSON");
        asserted["planning_reviewed"] = serde_json::json!(false);
        assert!(serde_json::from_value::<PlanningResolutionSubmission>(asserted).is_err());
        let mut cycle_target = base.clone();
        cycle_target.link_id = "cycle-target".into();
        cycle_target.targets[0].path = "P01/I02/S01/C01".into();
        assert!(matches!(
            ledger.bind_planning_resolution(cycle_target),
            Err(ClosureError::InvalidPath(_))
        ));
        let mut stale = base.clone();
        stale.link_id = "stale".into();
        stale.targets[0].generation = 2;
        assert!(matches!(
            ledger.bind_planning_resolution(stale),
            Err(ClosureError::InvalidResolution(_))
        ));

        let mut cross = ClosureLedger::default();
        cross
            .declare_project("P02", 1, EvidenceBasis::new("other"), version_paths())
            .expect("other project");
        cross
            .declare_initiative("P02/I01", 1)
            .expect("other initiative");
        let mut cross_target = base.clone();
        cross_target.link_id = "cross-project".into();
        cross_target.targets[0] = ResolutionTarget {
            path: "P02/I01".into(),
            generation: 1,
            target_kind: ResolutionTargetKind::New,
        };
        let cross_result = ledger.bind_planning_resolution(cross_target);
        assert!(
            matches!(
                cross_result,
                Err(ClosureError::InvalidResolution(ref reason)) if reason.contains("cross-project")
            ),
            "{cross_result:?}"
        );

        let remediation_cycle =
            accept_cycle_correctness(&mut ledger, "P01/I02/S01/C01", "remediation");
        let remediation_publication = publish_cycle(
            &mut ledger,
            "P01/I02/S01/C01",
            "remediation",
            &remediation_cycle,
        );
        ledger
            .submit_cycle_cleanup(cleanup_submission(
                "P01/I02/S01/C01",
                "remediation",
                1,
                &remediation_publication,
                true,
            ))
            .expect("remediation cleanup");
        let remediation_correctness = ledger
            .accept_correctness(
                "remediation-correctness",
                "P01/I02",
                1,
                EvidenceBasis::new("remediation-initiative"),
            )
            .expect("remediation correctness");
        let remediation_escalation = ledger
            .submit_sprawl(sprawl_submission(
                "remediation-escalation",
                "P01/I02",
                1,
                &remediation_correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("remediation escalation");
        ledger
            .revise_initiative(INITIATIVE, 1, 2)
            .expect("newer source generation");
        let planning = accept_planning(&mut ledger, "candidate-cycle");
        assert!(matches!(
            ledger.bind_planning_resolution(PlanningResolutionSubmission {
                link_id: "cyclic-resolution".into(),
                source_evidence_id: remediation_escalation.result_id,
                source_evidence_digest: remediation_escalation.result_digest,
                planning,
                targets: vec![ResolutionTarget {
                    path: INITIATIVE.into(),
                    generation: 2,
                    target_kind: ResolutionTargetKind::Changed,
                }],
            }),
            Err(ClosureError::InvalidResolution(reason)) if reason.contains("acyclic")
        ));
    }

    #[test]
    fn planning_resolution_rejects_an_asserted_but_unpersisted_candidate() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        let escalation = ledger
            .submit_sprawl(sprawl_submission(
                "unbound-planning-source",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("escalation");
        ledger.declare_initiative("P01/I02", 1).expect("target");

        let result = ledger.bind_planning_resolution(PlanningResolutionSubmission {
            link_id: "unbound-planning-link".into(),
            source_evidence_id: escalation.result_id,
            source_evidence_digest: escalation.result_digest,
            planning: planning_reference("caller-invented-candidate"),
            targets: vec![ResolutionTarget {
                path: "P01/I02".into(),
                generation: 1,
                target_kind: ResolutionTargetKind::New,
            }],
        });
        assert_eq!(
            result,
            Err(ClosureError::StalePrerequisite("accepted planning"))
        );
    }

    #[test]
    fn planning_resolution_binds_only_the_exact_current_reviewed_planning_receipt() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        let escalation = ledger
            .submit_sprawl(sprawl_submission(
                "exact-planning-source",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("escalation");
        ledger.declare_initiative("P01/I02", 1).expect("target");
        let accepted = accept_planning(&mut ledger, "accepted-candidate");
        let prepared = PlanningResolutionSubmission {
            link_id: "exact-planning-link".into(),
            source_evidence_id: escalation.result_id,
            source_evidence_digest: escalation.result_digest,
            planning: accepted.clone(),
            targets: vec![ResolutionTarget {
                path: "P01/I02".into(),
                generation: 1,
                target_kind: ResolutionTargetKind::New,
            }],
        };

        for field in [
            "project",
            "generation",
            "snapshot_id",
            "snapshot_digest",
            "receipt_id",
            "receipt_digest",
        ] {
            let mut changed = prepared.clone();
            changed.link_id = format!("wrong-{field}");
            match field {
                "project" => changed.planning.project_path = "P02".into(),
                "generation" => changed.planning.project_generation = 2,
                "snapshot_id" => changed.planning.snapshot_id = "unrelated-snapshot".into(),
                "snapshot_digest" => changed.planning.snapshot_digest = digest("unrelated"),
                "receipt_id" => changed.planning.review_receipt_id = "unreviewed-receipt".into(),
                "receipt_digest" => changed.planning.review_receipt_digest = digest("unreviewed"),
                _ => unreachable!(),
            }
            assert_eq!(
                ledger.bind_planning_resolution(changed),
                Err(ClosureError::StalePrerequisite("accepted planning")),
                "wrong {field} planning authority was admitted"
            );
        }

        let before = ledger.events().len();
        ledger
            .accept_planning(planning_reference("superseding-candidate"))
            .expect("superseding accepted planning");
        assert_eq!(
            ledger.bind_planning_resolution(prepared),
            Err(ClosureError::StalePrerequisite("accepted planning"))
        );
        assert_eq!(
            ledger.events().len(),
            before + 1,
            "candidate supersession and stale bind must remain atomic"
        );
    }

    #[test]
    fn resolution_targets_close_source_sprawl_only_after_later_correctness_and_sprawl() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        let escalation = ledger
            .submit_sprawl(sprawl_submission(
                "source-escalation",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("escalation");
        ledger.declare_initiative("P01/I02", 1).expect("target");
        ledger
            .declare_cycle("P01/I02/S01/C01", 1, 1)
            .expect("target cycle");
        let planning = accept_planning(&mut ledger, "candidate");
        ledger
            .bind_planning_resolution(PlanningResolutionSubmission {
                link_id: "resolution".into(),
                source_evidence_id: escalation.result_id,
                source_evidence_digest: escalation.result_digest,
                planning,
                targets: vec![ResolutionTarget {
                    path: "P01/I02".into(),
                    generation: 1,
                    target_kind: ResolutionTargetKind::New,
                }],
            })
            .expect("resolution");
        assert!(
            !ledger
                .project_finalization_eligible(PROJECT)
                .expect("open resolution")
        );
        let target_cycle = accept_cycle_correctness(&mut ledger, "P01/I02/S01/C01", "target");
        let target_publication =
            publish_cycle(&mut ledger, "P01/I02/S01/C01", "target", &target_cycle);
        ledger
            .submit_cycle_cleanup(cleanup_submission(
                "P01/I02/S01/C01",
                "target",
                1,
                &target_publication,
                true,
            ))
            .expect("target cleanup");
        let target_correctness = ledger
            .accept_correctness(
                "target-correctness",
                "P01/I02",
                1,
                EvidenceBasis::new("target-initiative"),
            )
            .expect("target correctness");
        assert!(
            !ledger
                .project_finalization_eligible(PROJECT)
                .expect("sprawl pending")
        );
        ledger
            .submit_sprawl(sprawl_submission(
                "target-sprawl",
                "P01/I02",
                1,
                &target_correctness,
                SprawlVerdict::Clean,
            ))
            .expect("target sprawl");
        assert!(
            ledger
                .project_finalization_eligible(PROJECT)
                .expect("closed resolution")
        );
    }

    #[test]
    fn project_finalization_records_one_project_version_decision() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        assert!(
            !ledger
                .project_review_eligible(PROJECT)
                .expect("review eligibility")
        );
        assert!(matches!(
            ledger.accept_correctness(
                "project-review-too-early",
                PROJECT,
                1,
                EvidenceBasis::new("project"),
            ),
            Err(ClosureError::WrongStage("project correctness"))
        ));
        let submission = finalization_submission();
        let receipt = ledger
            .finalize_project(submission.clone())
            .expect("finalization");
        assert!(
            ledger
                .project_review_eligible(PROJECT)
                .expect("review eligibility")
        );
        assert!(
            !ledger
                .project_generation_eligible(PROJECT)
                .expect("generation eligibility")
        );
        ledger
            .accept_correctness(
                "project-correctness",
                PROJECT,
                1,
                EvidenceBasis::new("project"),
            )
            .expect("project correctness after finalization");
        assert!(
            ledger
                .project_generation_eligible(PROJECT)
                .expect("generation eligibility")
        );
        assert_eq!(
            ledger
                .finalize_project(submission)
                .expect("exact finalization retry"),
            receipt
        );
        let mut second = finalization_submission();
        second.finalization_id = "second-finalization".into();
        second.decision_id = "second-decision".into();
        assert_eq!(
            ledger.finalize_project(second),
            Err(ClosureError::VersionDecisionExists)
        );
        let spans = ledger.git_spans(PROJECT).expect("spans");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].kind, "project_finalization");
        assert_eq!(receipt.version_decision.project_path, PROJECT);
    }

    #[test]
    fn project_finalization_rejects_non_version_change_and_returns_to_planning() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        let mut submission = finalization_submission();
        submission.changed_paths.push("src/lib.rs".into());
        assert_eq!(
            ledger.finalize_project(submission),
            Err(ClosureError::NonVersionChange("src/lib.rs".into()))
        );
        assert!(ledger.git_spans(PROJECT).expect("spans").is_empty());
    }

    #[test]
    fn planning_and_sprawl_never_create_git_spans() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        assert!(ledger.git_spans(PROJECT).expect("spans").is_empty());
        let escalation = ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::ReportWithEscalations,
            ))
            .expect("sprawl");
        assert!(ledger.git_spans(PROJECT).expect("spans").is_empty());
        ledger.declare_initiative("P01/I02", 1).expect("target");
        let planning = accept_planning(&mut ledger, "candidate");
        ledger
            .bind_planning_resolution(PlanningResolutionSubmission {
                link_id: "resolution".into(),
                source_evidence_id: escalation.result_id,
                source_evidence_digest: escalation.result_digest,
                planning,
                targets: vec![ResolutionTarget {
                    path: "P01/I02".into(),
                    generation: 1,
                    target_kind: ResolutionTargetKind::New,
                }],
            })
            .expect("planning resolution");
        assert!(ledger.git_spans(PROJECT).expect("spans").is_empty());
        ledger
            .record_worker_git_span("worker-span", CYCLE_ONE)
            .expect("worker span");
        assert_eq!(ledger.git_spans(PROJECT).expect("spans").len(), 1);
    }

    #[test]
    fn project_finalization_source_change_invalidates_reused_initiative_evidence() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        ledger
            .finalize_project(finalization_submission())
            .expect("initial finalization");
        assert_eq!(ledger.git_spans(PROJECT).expect("spans").len(), 1);
        assert!(
            !ledger
                .invalidate_for_source_change(PROJECT, vec!["Cargo.toml".into()],)
                .expect("version-only preservation")
        );
        assert!(
            ledger
                .project_finalization_eligible(PROJECT)
                .expect("still current")
        );
        assert!(
            ledger
                .invalidate_for_source_change(PROJECT, vec!["src/lib.rs".into()],)
                .expect("source invalidation")
        );
        assert!(
            !ledger
                .project_finalization_eligible(PROJECT)
                .expect("invalidated")
        );
        assert!(ledger.git_spans(PROJECT).expect("spans").is_empty());
    }

    #[test]
    fn project_finalization_replay_rejects_recomputed_unauthorized_paths() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        ledger
            .finalize_project(finalization_submission())
            .expect("finalization");
        let mut events = ledger.events().to_vec();
        let ClosureEvent::ProjectFinalized(receipt) = events.last_mut().expect("event") else {
            panic!("final event must be project finalization");
        };
        receipt.changed_paths.push("src/lib.rs".into());
        receipt.finalization_digest.clear();
        receipt.finalization_digest =
            canonical_digest("project-finalization-receipt:v1", receipt.as_ref()).expect("digest");
        assert!(matches!(
            ClosureLedger::replay(&events),
            Err(ClosureError::Replay(reason)) if reason.contains("finalization authority")
        ));
    }

    #[test]
    fn project_finalization_replay_rejects_recomputed_substituted_closure_evidence() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        ledger
            .finalize_project(finalization_submission())
            .expect("finalization");
        let mut events = ledger.events().to_vec();
        let ClosureEvent::ProjectFinalized(receipt) = events.last_mut().expect("event") else {
            panic!("final event must be project finalization");
        };
        receipt.version_decision.included_initiative_evidence = vec![digest("substituted")];
        receipt.version_decision.decision_digest.clear();
        receipt.version_decision.decision_digest =
            canonical_digest("project-version-decision:v1", &receipt.version_decision)
                .expect("decision digest");
        receipt.finalization_digest.clear();
        receipt.finalization_digest =
            canonical_digest("project-finalization-receipt:v1", receipt.as_ref())
                .expect("receipt digest");
        assert!(matches!(
            ClosureLedger::replay(&events),
            Err(ClosureError::Replay(reason)) if reason.contains("finalization authority")
        ));
    }

    #[test]
    fn project_finalization_replay_rejects_recomputed_omitted_extra_and_stale_basis() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        ledger
            .finalize_project(finalization_submission())
            .expect("finalization");

        for tamper in [
            "omitted_evidence",
            "extra_evidence",
            "repository_basis",
            "planning_basis",
            "checks_basis",
            "toolchain_basis",
            "source_basis",
        ] {
            let mut events = ledger.events().to_vec();
            let ClosureEvent::ProjectFinalized(receipt) = events.last_mut().expect("event") else {
                panic!("final event must be project finalization");
            };
            match tamper {
                "omitted_evidence" => {
                    receipt
                        .version_decision
                        .included_initiative_evidence
                        .clear();
                }
                "extra_evidence" => receipt
                    .version_decision
                    .included_initiative_evidence
                    .push(digest("extra-evidence")),
                "repository_basis" => {
                    receipt.version_decision.basis.repository_digest = digest("stale-repository")
                }
                "planning_basis" => {
                    receipt.version_decision.basis.planning_digest = digest("stale-planning")
                }
                "checks_basis" => {
                    receipt.version_decision.basis.checks_digest = digest("stale-checks")
                }
                "toolchain_basis" => {
                    receipt.version_decision.basis.constraints_digest = digest("stale-toolchain")
                }
                "source_basis" => {
                    receipt.finalization_evidence.git_integrity_digest = digest("stale-source")
                }
                _ => unreachable!(),
            }
            receipt.version_decision.decision_digest.clear();
            receipt.version_decision.decision_digest =
                canonical_digest("project-version-decision:v1", &receipt.version_decision)
                    .expect("decision digest");
            receipt.finalization_digest.clear();
            receipt.finalization_digest =
                canonical_digest("project-finalization-receipt:v1", receipt.as_ref())
                    .expect("receipt digest");
            assert!(
                matches!(
                    ClosureLedger::replay(&events),
                    Err(ClosureError::Replay(reason)) if reason.contains("finalization authority")
                ),
                "recomputed {tamper} tamper was admitted"
            );
        }
    }

    #[test]
    fn planning_sprawl_cleanup_and_finalization_replay_retry_reopen_and_purge_are_deterministic() {
        let mut ledger = fixture(1);
        let correctness = close_single_initiative(&mut ledger);
        ledger
            .submit_sprawl(sprawl_submission(
                "sprawl",
                INITIATIVE,
                1,
                &correctness,
                SprawlVerdict::Clean,
            ))
            .expect("sprawl");
        ledger
            .finalize_project(finalization_submission())
            .expect("finalization");
        let rebuilt = ClosureLedger::replay(ledger.events()).expect("replay");
        assert_eq!(
            ledger.canonical_projection_bytes().expect("projection"),
            rebuilt.canonical_projection_bytes().expect("rebuilt")
        );
        let mut purged = rebuilt;
        purged.purge_project(PROJECT).expect("purge");
        assert_eq!(purged, ClosureLedger::default());
    }

    #[test]
    fn closure_transport_contracts_are_closed_and_bounded() {
        let sprawl =
            serde_json::to_value(schemars::schema_for!(SprawlSubmission)).expect("sprawl schema");
        assert_eq!(
            sprawl["$defs"]["SprawlVerdict"]["enum"],
            serde_json::json!(["clean", "report", "report_with_escalations", "blocked"])
        );
        let cleanup = serde_json::to_value(schemars::schema_for!(CycleCleanupSubmission))
            .expect("cleanup schema");
        assert!(cleanup["properties"]["publication_id"].is_object());
        assert!(cleanup["properties"]["roots"].is_object());
        let finalization =
            serde_json::to_value(schemars::schema_for!(ProjectFinalizationSubmission))
                .expect("finalization schema");
        assert_eq!(
            finalization["$defs"]["VersionClassification"]["enum"],
            serde_json::json!(["major", "minor", "patch", "none"])
        );
        let resolution = serde_json::to_value(schemars::schema_for!(PlanningResolutionSubmission))
            .expect("resolution schema");
        assert!(resolution["properties"].get("planning_reviewed").is_none());
        assert!(resolution["properties"].get("planning").is_some());
        let invalid = serde_json::json!({
            "result_id": "result",
            "initiative_path": INITIATIVE,
            "initiative_generation": 1,
            "action_generation": 1,
            "context_digest": digest("context"),
            "verdict": "clean",
            "normalized_result": [1],
            "correctness_receipt_id": "receipt",
            "correctness_receipt_digest": digest("receipt"),
            "basis": EvidenceBasis::new("basis"),
            "unexpected": true
        });
        assert!(serde_json::from_value::<SprawlSubmission>(invalid).is_err());
    }
}
