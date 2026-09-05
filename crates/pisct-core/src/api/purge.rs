use super::*;
use crate::FindingReference;

/// Exact project and workspace revisions guarding one planning purge.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningPurgeGuard {
    project_epoch: ProjectEpoch,
    workspace_epoch: WorkspaceEpoch,
}

impl PlanningPurgeGuard {
    #[must_use]
    pub const fn new(project_epoch: ProjectEpoch, workspace_epoch: WorkspaceEpoch) -> Self {
        Self {
            project_epoch,
            workspace_epoch,
        }
    }

    #[must_use]
    pub const fn project_epoch(self) -> ProjectEpoch {
        self.project_epoch
    }

    #[must_use]
    pub const fn workspace_epoch(self) -> WorkspaceEpoch {
        self.workspace_epoch
    }
}

/// Reads the exact semantic blast radius for one P/I/S/C/T subtree.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlanningPurgePreviewQuery {
    project: ProjectKey,
    target: crate::PlanningPath,
    after: Option<PlanningPurgeImpactItem>,
    limit: InspectionPageSize,
}

impl PlanningPurgePreviewQuery {
    pub fn new(project: ProjectKey, target: crate::PlanningPath) -> crate::Result<Self> {
        Self::page(
            project,
            target,
            None,
            InspectionPageSize::new(64).expect("default purge page size is valid"),
        )
    }

    pub fn page(
        project: ProjectKey,
        target: crate::PlanningPath,
        after: Option<PlanningPurgeImpactItem>,
        limit: InspectionPageSize,
    ) -> crate::Result<Self> {
        validate_target(&project, target)?;
        if after
            .as_ref()
            .is_some_and(|item| item.project() != project.project())
        {
            return Err(invalid("planning purge cursor belongs to another project"));
        }
        Ok(Self {
            project,
            target,
            after,
            limit,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn target(&self) -> crate::PlanningPath {
        self.target
    }

    #[must_use]
    pub const fn after(&self) -> Option<&PlanningPurgeImpactItem> {
        self.after.as_ref()
    }

    #[must_use]
    pub const fn limit(&self) -> InspectionPageSize {
        self.limit
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct PlanningPurgePreviewQueryWire<L> {
    project: ProjectKey,
    target: crate::PlanningPath,
    #[serde(default)]
    after: Option<PlanningPurgeImpactItem>,
    /// Omitted or null input selects 64; output always contains the resolved limit.
    #[serde(default)]
    // The input specialization is optional; the canonical output is not.
    // Do not manufacture a domain `Default` merely to document Serde's input.
    #[cfg_attr(feature = "json-schema", schemars(!default))]
    limit: L,
}

#[cfg(feature = "json-schema")]
impl schemars::JsonSchema for PlanningPurgePreviewQuery {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PlanningPurgePreviewQuery".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::PlanningPurgePreviewQuery").into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        if generator.contract().is_deserialize() {
            <PlanningPurgePreviewQueryWire<Option<InspectionPageSize>> as schemars::JsonSchema>::json_schema(generator)
        } else {
            <PlanningPurgePreviewQueryWire<InspectionPageSize> as schemars::JsonSchema>::json_schema(
                generator,
            )
        }
    }
}

impl<'de> Deserialize<'de> for PlanningPurgePreviewQuery {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire =
            PlanningPurgePreviewQueryWire::<Option<InspectionPageSize>>::deserialize(deserializer)?;
        let limit = wire.limit.unwrap_or_else(|| {
            InspectionPageSize::new(64).expect("default purge page size is valid")
        });
        Self::page(wire.project, wire.target, wire.after, limit).map_err(serde::de::Error::custom)
    }
}

/// Reads workspace-wide live execution ownership before destructive work.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceQuiescenceQuery {
    workspace: WorkspaceName,
}

impl WorkspaceQuiescenceQuery {
    #[must_use]
    pub const fn new(workspace: WorkspaceName) -> Self {
        Self { workspace }
    }

    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }
}

/// Confirms one exact previewed planning purge.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PurgePlanningPath {
    project: ProjectKey,
    target: crate::PlanningPath,
    guard: PlanningPurgeGuard,
}

impl PurgePlanningPath {
    pub fn new(
        project: ProjectKey,
        target: crate::PlanningPath,
        guard: PlanningPurgeGuard,
    ) -> crate::Result<Self> {
        validate_target(&project, target)?;
        Ok(Self {
            project,
            target,
            guard,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn target(&self) -> crate::PlanningPath {
        self.target
    }

    #[must_use]
    pub const fn guard(&self) -> PlanningPurgeGuard {
        self.guard
    }
}

impl<'de> Deserialize<'de> for PurgePlanningPath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            project: ProjectKey,
            target: crate::PlanningPath,
            guard: PlanningPurgeGuard,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.project, wire.target, wire.guard).map_err(serde::de::Error::custom)
    }
}

/// One project-qualified live owner in a workspace quiescence view.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceLiveOwner {
    project: ProjectPath,
    execution: crate::ExecutionReference,
}

impl<'de> Deserialize<'de> for WorkspaceLiveOwner {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            project: ProjectPath,
            execution: crate::ExecutionReference,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.project, wire.execution).map_err(serde::de::Error::custom)
    }
}

impl WorkspaceLiveOwner {
    pub(crate) fn new(
        project: ProjectPath,
        execution: crate::ExecutionReference,
    ) -> crate::Result<Self> {
        if execution.project().project() != project {
            return Err(invalid("workspace live owner crosses project boundaries"));
        }
        Ok(Self { project, execution })
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn execution(&self) -> &crate::ExecutionReference {
        &self.execution
    }
}

/// Exact live-owner inventory at one workspace revision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct WorkspaceQuiescence {
    workspace: WorkspaceName,
    workspace_epoch: Option<WorkspaceEpoch>,
    live_owners: Box<[WorkspaceLiveOwner]>,
}

impl WorkspaceQuiescence {
    pub(crate) fn new(
        workspace: WorkspaceName,
        workspace_epoch: Option<WorkspaceEpoch>,
        live_owners: Vec<WorkspaceLiveOwner>,
    ) -> crate::Result<Self> {
        if live_owners.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid("workspace live owners are not canonical"));
        }
        Ok(Self {
            workspace,
            workspace_epoch,
            live_owners: live_owners.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn workspace(&self) -> &WorkspaceName {
        &self.workspace
    }

    #[must_use]
    pub const fn workspace_epoch(&self) -> Option<WorkspaceEpoch> {
        self.workspace_epoch
    }

    #[must_use]
    pub fn live_owners(&self) -> &[WorkspaceLiveOwner] {
        &self.live_owners
    }

    #[must_use]
    pub const fn is_quiescent(&self) -> bool {
        self.live_owners.is_empty()
    }
}

impl<'de> Deserialize<'de> for WorkspaceQuiescence {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            workspace: WorkspaceName,
            workspace_epoch: Option<WorkspaceEpoch>,
            live_owners: Vec<WorkspaceLiveOwner>,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.workspace, wire.workspace_epoch, wire.live_owners)
            .map_err(serde::de::Error::custom)
    }
}

/// One typed item in the canonical semantic purge blast radius.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub enum PlanningPurgeImpactItem {
    Path(crate::PlanningPath),
    Revision(crate::RevisionPath),
    Execution(crate::ExecutionReference),
    Completion(crate::CompletionReference),
    FindingResolution(FindingReference),
    Dependency(crate::Dependency),
    Reference {
        name: ReferenceName,
        target: crate::RevisionLocator,
    },
    Lineage(crate::Lineage),
}

impl PlanningPurgeImpactItem {
    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        match self {
            Self::Path(path) => path.project(),
            Self::Revision(revision) => revision.path().project(),
            Self::Execution(reference) => reference.project().project(),
            Self::Completion(reference) => reference.execution().project().project(),
            Self::FindingResolution(finding) => finding.review().revision().path().project(),
            Self::Dependency(dependency) => dependency.predecessor().path().project(),
            Self::Reference { target, .. } => target.revision().path().project(),
            Self::Lineage(lineage) => lineage.source().path().project(),
        }
    }
}

/// Exact category totals for a purge preview, independent of page size.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningPurgeImpactTotals {
    paths: u64,
    revisions: u64,
    executions: u64,
    completions: u64,
    finding_resolutions: u64,
    dependencies: u64,
    references: u64,
    lineage: u64,
    total: u64,
}

impl PlanningPurgeImpactTotals {
    pub(crate) fn new(counts: [usize; 8]) -> crate::Result<Self> {
        let [
            paths,
            revisions,
            executions,
            completions,
            finding_resolutions,
            dependencies,
            references,
            lineage,
        ] = counts;
        let convert = |count| {
            u64::try_from(count).map_err(|_| resource_limit("purge impact count exceeds u64"))
        };
        let paths = convert(paths)?;
        let revisions = convert(revisions)?;
        let executions = convert(executions)?;
        let completions = convert(completions)?;
        let finding_resolutions = convert(finding_resolutions)?;
        let dependencies = convert(dependencies)?;
        let references = convert(references)?;
        let lineage = convert(lineage)?;
        let total = [
            paths,
            revisions,
            executions,
            completions,
            finding_resolutions,
            dependencies,
            references,
            lineage,
        ]
        .into_iter()
        .try_fold(0_u64, u64::checked_add)
        .ok_or_else(|| resource_limit("purge impact total is exhausted"))?;
        if paths == 0 {
            return Err(invalid("planning purge impact contains no path"));
        }
        Ok(Self {
            paths,
            revisions,
            executions,
            completions,
            finding_resolutions,
            dependencies,
            references,
            lineage,
            total,
        })
    }

    #[must_use]
    pub const fn paths(self) -> u64 {
        self.paths
    }
    #[must_use]
    pub const fn revisions(self) -> u64 {
        self.revisions
    }
    #[must_use]
    pub const fn executions(self) -> u64 {
        self.executions
    }
    #[must_use]
    pub const fn completions(self) -> u64 {
        self.completions
    }
    #[must_use]
    pub const fn finding_resolutions(self) -> u64 {
        self.finding_resolutions
    }
    #[must_use]
    pub const fn dependencies(self) -> u64 {
        self.dependencies
    }
    #[must_use]
    pub const fn references(self) -> u64 {
        self.references
    }
    #[must_use]
    pub const fn lineage(self) -> u64 {
        self.lineage
    }
    #[must_use]
    pub const fn total(self) -> u64 {
        self.total
    }
}

impl<'de> Deserialize<'de> for PlanningPurgeImpactTotals {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            paths: u64,
            revisions: u64,
            executions: u64,
            completions: u64,
            finding_resolutions: u64,
            dependencies: u64,
            references: u64,
            lineage: u64,
            total: u64,
        }
        let wire = Wire::deserialize(deserializer)?;
        let total = [
            wire.paths,
            wire.revisions,
            wire.executions,
            wire.completions,
            wire.finding_resolutions,
            wire.dependencies,
            wire.references,
            wire.lineage,
        ]
        .into_iter()
        .try_fold(0_u64, u64::checked_add)
        .ok_or_else(|| serde::de::Error::custom("purge impact total is exhausted"))?;
        if wire.paths == 0 || total != wire.total {
            return Err(serde::de::Error::custom(
                "purge impact totals are inconsistent",
            ));
        }
        Ok(Self {
            paths: wire.paths,
            revisions: wire.revisions,
            executions: wire.executions,
            completions: wire.completions,
            finding_resolutions: wire.finding_resolutions,
            dependencies: wire.dependencies,
            references: wire.references,
            lineage: wire.lineage,
            total,
        })
    }
}

/// Exact totals plus one bounded canonical page of a planning purge impact.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningPurgePreview {
    project: ProjectKey,
    target: crate::PlanningPath,
    guard: PlanningPurgeGuard,
    totals: PlanningPurgeImpactTotals,
    items: Box<[PlanningPurgeImpactItem]>,
    next: Option<PlanningPurgeImpactItem>,
    invalidated_draft: Option<DraftRevision>,
    invalidated_candidate: Option<CandidateReference>,
    retracted_facts: u64,
    orphaned_documents: u64,
}

pub(crate) struct PlanningPurgePreviewParts {
    pub(crate) project: ProjectKey,
    pub(crate) target: crate::PlanningPath,
    pub(crate) guard: PlanningPurgeGuard,
    pub(crate) totals: PlanningPurgeImpactTotals,
    pub(crate) items: Vec<PlanningPurgeImpactItem>,
    pub(crate) next: Option<PlanningPurgeImpactItem>,
    pub(crate) invalidated_draft: Option<DraftRevision>,
    pub(crate) invalidated_candidate: Option<CandidateReference>,
    pub(crate) retracted_facts: u64,
    pub(crate) orphaned_documents: u64,
}

impl PlanningPurgePreview {
    pub(crate) fn new(parts: PlanningPurgePreviewParts) -> crate::Result<Self> {
        validate_target(&parts.project, parts.target)?;
        validate_sorted_unique(&parts.items, "planning purge impact page")?;
        if parts
            .items
            .iter()
            .any(|item| item.project() != parts.project.project())
            || parts.next.as_ref().is_some_and(|cursor| {
                parts.items.last() != Some(cursor) || cursor.project() != parts.project.project()
            })
            || u64::try_from(parts.items.len()).is_ok_and(|page| page > parts.totals.total())
        {
            return Err(invalid("planning purge impact page is not canonical"));
        }
        Ok(Self {
            project: parts.project,
            target: parts.target,
            guard: parts.guard,
            totals: parts.totals,
            items: parts.items.into_boxed_slice(),
            next: parts.next,
            invalidated_draft: parts.invalidated_draft,
            invalidated_candidate: parts.invalidated_candidate,
            retracted_facts: parts.retracted_facts,
            orphaned_documents: parts.orphaned_documents,
        })
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn target(&self) -> crate::PlanningPath {
        self.target
    }
    #[must_use]
    pub const fn guard(&self) -> PlanningPurgeGuard {
        self.guard
    }
    #[must_use]
    pub const fn totals(&self) -> PlanningPurgeImpactTotals {
        self.totals
    }
    #[must_use]
    pub fn items(&self) -> &[PlanningPurgeImpactItem] {
        &self.items
    }
    #[must_use]
    pub const fn next(&self) -> Option<&PlanningPurgeImpactItem> {
        self.next.as_ref()
    }
    #[must_use]
    pub const fn invalidated_draft(&self) -> Option<DraftRevision> {
        self.invalidated_draft
    }
    #[must_use]
    pub const fn invalidated_candidate(&self) -> Option<CandidateReference> {
        self.invalidated_candidate
    }
    #[must_use]
    pub const fn retracted_facts(&self) -> u64 {
        self.retracted_facts
    }
    #[must_use]
    pub const fn orphaned_documents(&self) -> u64 {
        self.orphaned_documents
    }
}

impl<'de> Deserialize<'de> for PlanningPurgePreview {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            project: ProjectKey,
            target: crate::PlanningPath,
            guard: PlanningPurgeGuard,
            totals: PlanningPurgeImpactTotals,
            items: Vec<PlanningPurgeImpactItem>,
            next: Option<PlanningPurgeImpactItem>,
            invalidated_draft: Option<DraftRevision>,
            invalidated_candidate: Option<CandidateReference>,
            retracted_facts: u64,
            orphaned_documents: u64,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(PlanningPurgePreviewParts {
            project: wire.project,
            target: wire.target,
            guard: wire.guard,
            totals: wire.totals,
            items: wire.items,
            next: wire.next,
            invalidated_draft: wire.invalidated_draft,
            invalidated_candidate: wire.invalidated_candidate,
            retracted_facts: wire.retracted_facts,
            orphaned_documents: wire.orphaned_documents,
        })
        .map_err(serde::de::Error::custom)
    }
}

/// Result of one committed or exactly recovered planning purge.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct PlanningPathPurged {
    project: ProjectKey,
    target: crate::PlanningPath,
    guard: PlanningPurgeGuard,
    project_epoch: Option<ProjectEpoch>,
    workspace_epoch: WorkspaceEpoch,
}

impl PlanningPathPurged {
    pub(crate) fn new(
        project: ProjectKey,
        target: crate::PlanningPath,
        guard: PlanningPurgeGuard,
        project_epoch: Option<ProjectEpoch>,
        workspace_epoch: WorkspaceEpoch,
    ) -> crate::Result<Self> {
        validate_target(&project, target)?;
        let removes_project = target == crate::PlanningPath::from(project.project());
        if removes_project != project_epoch.is_none() {
            return Err(invalid(
                "planning purge result project epoch disagrees with its target",
            ));
        }
        Ok(Self {
            project,
            target,
            guard,
            project_epoch,
            workspace_epoch,
        })
    }
    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }
    #[must_use]
    pub const fn target(&self) -> crate::PlanningPath {
        self.target
    }
    #[must_use]
    pub const fn guard(&self) -> PlanningPurgeGuard {
        self.guard
    }
    #[must_use]
    pub const fn project_epoch(&self) -> Option<ProjectEpoch> {
        self.project_epoch
    }
    #[must_use]
    pub const fn workspace_epoch(&self) -> WorkspaceEpoch {
        self.workspace_epoch
    }
}

impl<'de> Deserialize<'de> for PlanningPathPurged {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            project: ProjectKey,
            target: crate::PlanningPath,
            guard: PlanningPurgeGuard,
            project_epoch: Option<ProjectEpoch>,
            workspace_epoch: WorkspaceEpoch,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.target,
            wire.guard,
            wire.project_epoch,
            wire.workspace_epoch,
        )
        .map_err(serde::de::Error::custom)
    }
}

fn validate_target(project: &ProjectKey, target: crate::PlanningPath) -> crate::Result<()> {
    if target.project() != project.project() {
        return Err(invalid("planning purge target belongs to another project"));
    }
    Ok(())
}

fn validate_sorted_unique<T: Ord>(values: &[T], label: &str) -> crate::Result<()> {
    if values.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid(format!(
            "{label} are not strictly sorted and unique"
        )));
    }
    Ok(())
}

pub(crate) fn in_subtree(path: crate::PlanningPath, root: crate::PlanningPath) -> bool {
    path == root || path.is_descendant_of(root)
}
