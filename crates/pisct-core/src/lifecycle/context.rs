use super::state::dispatch::validate_implementation_spans;
use super::*;

/// Exact immutable planning candidate and its frozen selected revisions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateLifecycleContext {
    candidate: CandidateReference,
    revisions: Box<[RevisionPath]>,
    package: crate::PlanningReviewPackage,
}

impl CandidateLifecycleContext {
    pub fn new(
        candidate: CandidateReference,
        revisions: impl Into<Box<[RevisionPath]>>,
        package: crate::PlanningReviewPackage,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let revisions = revisions.into();
        if revisions.is_empty() || revisions.len() > limits.max_selected_entities_per_project() {
            return Err(invalid(
                Phase::Derive,
                "candidate lifecycle context requires a bounded selection",
            ));
        }
        if revisions
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
            || revisions
                .iter()
                .any(|revision| revision.path().project() != candidate.project())
        {
            return Err(invalid(
                Phase::Derive,
                "candidate revisions must be project-local, path-sorted, and unique",
            ));
        }
        let exact_project = RevisionPath::new(
            PlanningPath::Project(candidate.project()),
            PathVersion::new(candidate.revision().get())
                .expect("candidate revisions are positive path versions"),
        );
        if !revisions.contains(&exact_project) {
            return Err(invalid(
                Phase::Derive,
                "candidate selection omits its exact project revision",
            ));
        }
        if package.candidate() != candidate {
            return Err(invalid(
                Phase::Derive,
                "candidate lifecycle context has the wrong immutable review package",
            ));
        }
        Ok(Self {
            candidate,
            revisions,
            package,
        })
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub fn revisions(&self) -> &[RevisionPath] {
        &self.revisions
    }

    #[must_use]
    pub const fn package(&self) -> &crate::PlanningReviewPackage {
        &self.package
    }
}

/// Complete, non-persisted planning and evidence context used for derivation.
///
/// Construction is fail-closed: a caller cannot omit the project revision,
/// accepted planning review, selected parent, dependency endpoint, or an exact
/// currentness component and still obtain lifecycle authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecyclePlanningContext {
    project: ProjectPath,
    selected: Box<[RevisionPath]>,
    impact_generations: Box<[(PlanningPath, ProjectRevision)]>,
    git_scopes: Box<[(PlanningPath, Box<[GitScope]>)]>,
    current_source_basis: SourceBasis,
    dependencies: Box<[crate::Dependency]>,
    lineage: Box<[crate::Lineage]>,
    planning_reviews: Box<[(ProjectRevision, RoleAttemptPath)]>,
    impact_aliases: Box<[(PlanningPath, ProjectRevision)]>,
    candidate: Option<CandidateLifecycleContext>,
}

impl LifecyclePlanningContext {
    #[must_use]
    pub fn new(
        project: ProjectPath,
        selected: impl Into<Box<[RevisionPath]>>,
        impact_generations: impl Into<Box<[(PlanningPath, ProjectRevision)]>>,
        dependencies: impl Into<Box<[crate::Dependency]>>,
        lineage: impl Into<Box<[crate::Lineage]>>,
        planning_reviews: impl Into<Box<[(ProjectRevision, RoleAttemptPath)]>>,
        candidate: Option<CandidateLifecycleContext>,
    ) -> Self {
        let selected = selected.into();
        let git_scopes = selected
            .iter()
            .map(|revision| (revision.path(), Box::new([]) as Box<[GitScope]>))
            .collect::<Vec<_>>();
        Self {
            project,
            selected,
            impact_generations: impact_generations.into(),
            git_scopes: git_scopes.into_boxed_slice(),
            current_source_basis: SourceBasis::empty(),
            dependencies: dependencies.into(),
            lineage: lineage.into(),
            planning_reviews: planning_reviews.into(),
            impact_aliases: Box::new([]),
            candidate,
        }
    }

    pub(crate) fn with_impact_aliases(
        mut self,
        impact_aliases: impl Into<Box<[(PlanningPath, ProjectRevision)]>>,
    ) -> Self {
        self.impact_aliases = impact_aliases.into();
        self
    }

    /// Replaces the compatibility empty source context with the exact current
    /// authored-scope allocation derived from repository ledgers.
    #[must_use]
    pub fn with_source(
        mut self,
        git_scopes: impl Into<Box<[(PlanningPath, Box<[GitScope]>)]>>,
        current_source_basis: SourceBasis,
    ) -> Self {
        self.git_scopes = git_scopes.into();
        self.current_source_basis = current_source_basis;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleContext {
    project: ProjectPath,
    selected: Box<[RevisionPath]>,
    impact_generations: Box<[(PlanningPath, ProjectRevision)]>,
    git_scopes: Box<[(PlanningPath, Box<[GitScope]>)]>,
    current_source_basis: SourceBasis,
    dependencies: Box<[crate::Dependency]>,
    lineage: Box<[crate::Lineage]>,
    planning_reviews: Box<[(ProjectRevision, RoleAttemptPath)]>,
    impact_aliases: Box<[(PlanningPath, ProjectRevision)]>,
    candidate: Option<CandidateLifecycleContext>,
    occupied_attempts: Box<[RoleAttemptPath]>,
}

impl LifecycleContext {
    pub fn new(
        planning: LifecyclePlanningContext,
        occupied_attempts: impl Into<Box<[RoleAttemptPath]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let LifecyclePlanningContext {
            project,
            selected,
            impact_generations,
            git_scopes,
            current_source_basis,
            dependencies,
            lineage,
            planning_reviews,
            impact_aliases,
            candidate,
        } = planning;
        if selected.len() > limits.max_selected_entities_per_project() {
            return Err(invalid(
                Phase::Derive,
                "selected lifecycle context exceeds its entity limit",
            ));
        }
        if selected
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
            || selected
                .iter()
                .any(|revision| revision.path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "selected lifecycle revisions must be project-local and strictly path-sorted",
            ));
        }
        let project_revision = selected
            .iter()
            .find(|revision| revision.path() == PlanningPath::Project(project))
            .copied();
        if selected.is_empty() != project_revision.is_none() {
            return Err(invalid(
                Phase::Derive,
                "nonempty selected planning must include its project revision",
            ));
        }
        if impact_generations.len() != selected.len()
            || impact_generations
                .windows(2)
                .any(|pair| pair[0].0 >= pair[1].0)
            || selected.iter().zip(impact_generations.iter()).any(
                |(revision, (path, generation))| {
                    revision.path() != *path
                        || project_revision.is_some_and(|project_revision| {
                            generation.get() > project_revision.version().get()
                        })
                },
            )
        {
            return Err(invalid(
                Phase::Derive,
                "planning-impact generations must exactly cover selected paths in canonical order",
            ));
        }
        if git_scopes.len() != selected.len()
            || git_scopes.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || selected
                .iter()
                .zip(git_scopes.iter())
                .any(|(revision, (path, _))| revision.path() != *path)
        {
            return Err(invalid(
                Phase::Derive,
                "lifecycle Git-scope allocations must exactly cover selected paths in canonical order",
            ));
        }
        let mut all_scopes = Vec::new();
        for (_, scopes) in &*git_scopes {
            let normalized = normalize_scopes(scopes.to_vec())?;
            if normalized.as_ref() != scopes.as_ref() {
                return Err(invalid(
                    Phase::Derive,
                    "lifecycle Git scopes must be canonically sorted",
                ));
            }
            all_scopes.extend(scopes.iter().cloned());
        }
        for (index, scope) in all_scopes.iter().enumerate() {
            if all_scopes
                .iter()
                .skip(index + 1)
                .any(|other| scope.intersects(other))
            {
                return Err(invalid(
                    Phase::Derive,
                    "accepted lifecycle Git scopes must form a project-wide non-overlapping partition",
                ));
            }
        }
        all_scopes.sort();
        if !current_source_basis.scopes().eq(all_scopes.iter()) {
            return Err(invalid(
                Phase::Derive,
                "current source basis must exactly cover accepted lifecycle Git scopes",
            ));
        }
        for revision in &*selected {
            if let Some(parent) = revision.path().parent()
                && !selected.iter().any(|candidate| candidate.path() == parent)
            {
                return Err(invalid(
                    Phase::Derive,
                    "selected planning omits a required parent",
                ));
            }
        }
        let mut impact_review_generations = impact_generations
            .iter()
            .map(|(_, generation)| *generation)
            .collect::<BTreeSet<_>>();
        if impact_aliases.windows(2).any(|pair| pair[0] >= pair[1])
            || impact_aliases.iter().any(|(path, generation)| {
                project_revision.is_none_or(|accepted| generation.get() > accepted.version().get())
                    || impact_generations
                        .binary_search_by_key(path, |(candidate, _)| *candidate)
                        .ok()
                        .is_none_or(|index| *generation <= impact_generations[index].1)
            })
        {
            return Err(invalid(
                Phase::Derive,
                "planning-impact compatibility aliases are not retained current-path generations",
            ));
        }
        impact_review_generations.extend(impact_aliases.iter().map(|(_, generation)| *generation));
        if planning_reviews
            .windows(2)
            .any(|pair| pair[0].0 >= pair[1].0)
            || planning_reviews.iter().any(|(generation, review)| {
                review.role() != RoleKind::Reviewer
                    || review.revision().path() != PlanningPath::Project(project)
                    || review.revision().version().get() != generation.get()
            })
            || planning_reviews
                .iter()
                .map(|(generation, _)| *generation)
                .collect::<BTreeSet<_>>()
                != impact_review_generations
        {
            return Err(invalid(
                Phase::Derive,
                "planning-impact generations require exact accepted planning-review provenance",
            ));
        }
        if candidate
            .as_ref()
            .is_some_and(|candidate| candidate.candidate().project() != project)
            || (selected.is_empty() && candidate.is_none())
        {
            return Err(invalid(
                Phase::Derive,
                "lifecycle context requires accepted planning or a project-local candidate",
            ));
        }

        let dependencies: Box<[crate::Dependency]> = dependencies;
        if dependencies.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Derive,
                "lifecycle dependencies must be strictly sorted and unique",
            ));
        }
        if dependencies.iter().any(|dependency| {
            !selected.contains(&dependency.predecessor())
                || !selected.contains(&dependency.dependent())
        }) || !revision_graph_is_acyclic(
            dependencies
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        ) {
            return Err(invalid(
                Phase::Derive,
                "lifecycle dependencies must reference exact selected revisions and form a DAG",
            ));
        }

        let lineage: Box<[crate::Lineage]> = lineage;
        if !lineage_is_contextually_valid(
            &lineage,
            project,
            project_revision.map(|revision| revision.version().get()),
        ) {
            return Err(invalid(
                Phase::Derive,
                "accepted lineage must be canonical, current, project-local, and acyclic",
            ));
        }

        let occupied_attempts = occupied_attempts.into();
        if occupied_attempts.windows(2).any(|pair| pair[0] >= pair[1])
            || occupied_attempts
                .iter()
                .any(|attempt| attempt.revision().path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "occupied role attempts must be sorted, unique, and project-local",
            ));
        }

        Ok(Self {
            project,
            selected,
            impact_generations,
            git_scopes,
            current_source_basis,
            dependencies,
            lineage,
            planning_reviews,
            impact_aliases,
            candidate,
            occupied_attempts,
        })
    }

    /// Builds a read-only projection context for retained lifecycle history
    /// after an initial candidate was abandoned before any planning revision
    /// was accepted. It grants no current candidate, planning, or action basis.
    pub fn history_only(
        project: ProjectPath,
        occupied_attempts: impl Into<Box<[RoleAttemptPath]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let occupied_attempts = occupied_attempts.into();
        if occupied_attempts.len() > max_lifecycle_records(limits)
            || occupied_attempts.windows(2).any(|pair| pair[0] >= pair[1])
            || occupied_attempts
                .iter()
                .any(|attempt| attempt.revision().path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "history-only role attempts must be bounded, sorted, unique, and project-local",
            ));
        }
        Ok(Self {
            project,
            selected: Box::new([]),
            impact_generations: Box::new([]),
            git_scopes: Box::new([]),
            current_source_basis: SourceBasis::empty(),
            dependencies: Box::new([]),
            lineage: Box::new([]),
            planning_reviews: Box::new([]),
            impact_aliases: Box::new([]),
            candidate: None,
            occupied_attempts,
        })
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub fn selected(&self) -> &[RevisionPath] {
        &self.selected
    }

    #[must_use]
    pub fn impact_generations(&self) -> &[(PlanningPath, ProjectRevision)] {
        &self.impact_generations
    }

    #[must_use]
    pub fn git_scopes(&self) -> &[(PlanningPath, Box<[GitScope]>)] {
        &self.git_scopes
    }

    #[must_use]
    pub const fn current_source_basis(&self) -> &SourceBasis {
        &self.current_source_basis
    }

    pub(crate) fn git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.git_scopes
            .binary_search_by_key(&path, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.git_scopes[index].1.as_ref())
    }

    #[must_use]
    pub fn dependencies(&self) -> &[crate::Dependency] {
        &self.dependencies
    }

    #[must_use]
    pub fn lineage(&self) -> &[crate::Lineage] {
        &self.lineage
    }

    #[must_use]
    pub fn planning_reviews(&self) -> &[(ProjectRevision, RoleAttemptPath)] {
        &self.planning_reviews
    }

    #[must_use]
    pub const fn candidate(&self) -> Option<&CandidateLifecycleContext> {
        self.candidate.as_ref()
    }

    #[must_use]
    pub fn occupied_attempts(&self) -> &[RoleAttemptPath] {
        &self.occupied_attempts
    }

    pub(in crate::lifecycle) fn selected_revision(
        &self,
        path: PlanningPath,
    ) -> Option<RevisionPath> {
        self.selected
            .binary_search_by_key(&path, |revision| revision.path())
            .ok()
            .map(|index| self.selected[index])
    }

    pub(in crate::lifecycle) fn impact_generation(
        &self,
        path: PlanningPath,
    ) -> Option<ProjectRevision> {
        self.impact_generations
            .binary_search_by_key(&path, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.impact_generations[index].1)
    }

    pub(in crate::lifecycle) fn impact_generation_matches(
        &self,
        path: PlanningPath,
        generation: ProjectRevision,
    ) -> bool {
        self.impact_generation(path) == Some(generation)
            || self
                .impact_aliases
                .binary_search(&(path, generation))
                .is_ok()
    }

    pub(in crate::lifecycle) fn impact_aliases(&self) -> &[(PlanningPath, ProjectRevision)] {
        &self.impact_aliases
    }

    pub(in crate::lifecycle) fn planning_review_for_generation(
        &self,
        generation: ProjectRevision,
    ) -> Option<RoleAttemptPath> {
        self.planning_reviews
            .binary_search_by_key(&generation, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.planning_reviews[index].1)
    }
}

/// Persisted exact basis against which lifecycle evidence is judged current.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(deny_unknown_fields)]
pub struct LifecycleBasisAuthority {
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

/// Persisted lifecycle-basis state. `Unknown` is a fail-closed reconciliation
/// blocker after a mutating owner cannot prove its observed post-state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBasisState {
    Unestablished,
    Current(LifecycleBasisAuthority),
    Unknown,
}

/// Observation attached to every terminal lifecycle owner after basis exists.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BasisObservation {
    Known(LifecycleBasisAuthority),
    Unknown,
}

impl LifecycleBasisAuthority {
    #[must_use]
    pub const fn new(
        check_policy: CheckPolicyBasis,
        toolchain: ToolchainBasis,
        configuration: ConfigurationBasis,
        implementation_source: SourceBasis,
        finalization_source: Option<SourceBasis>,
    ) -> Self {
        Self {
            check_policy,
            toolchain,
            configuration,
            implementation_source,
            finalization_source,
        }
    }

    #[must_use]
    pub const fn check_policy(&self) -> &CheckPolicyBasis {
        &self.check_policy
    }

    #[must_use]
    pub const fn toolchain(&self) -> &ToolchainBasis {
        &self.toolchain
    }

    #[must_use]
    pub const fn configuration(&self) -> &ConfigurationBasis {
        &self.configuration
    }

    #[must_use]
    pub const fn implementation_source(&self) -> &SourceBasis {
        &self.implementation_source
    }

    #[must_use]
    pub const fn finalization_source(&self) -> Option<&SourceBasis> {
        self.finalization_source.as_ref()
    }
}

pub(in crate::lifecycle) fn authority_matches_evidence(
    authority: &LifecycleBasisAuthority,
    evidence: &EvidenceBasis,
) -> bool {
    authority.check_policy() == evidence.check_policy()
        && authority.toolchain() == evidence.toolchain()
        && authority.configuration() == evidence.configuration()
        && authority
            .implementation_source()
            .covers(evidence.implementation_source())
        && evidence.finalization_source().is_none_or(|required| {
            authority
                .finalization_source()
                .is_some_and(|current| current.covers(required))
        })
}

pub(in crate::lifecycle) fn effective_source_planes<'a>(
    authority: &'a LifecycleBasisAuthority,
    current: &'a SourceBasis,
) -> (&'a SourceBasis, Option<&'a SourceBasis>) {
    match authority.finalization_source() {
        Some(finalization) if finalization == current => {
            (authority.implementation_source(), Some(current))
        }
        Some(_) | None => (current, None),
    }
}

pub(in crate::lifecycle) fn assignment_source_planes<'a>(
    authority: &'a LifecycleBasisAuthority,
    current: &'a SourceBasis,
) -> (&'a SourceBasis, Option<&'a SourceBasis>) {
    match authority.finalization_source() {
        None => (authority.implementation_source(), None),
        Some(_) => effective_source_planes(authority, current),
    }
}

pub(in crate::lifecycle) fn planning_scope_matches(
    left: &EvidenceBasis,
    right: &EvidenceBasis,
) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
}

pub(in crate::lifecycle) fn assignment_scope_matches_context(
    evidence: &AssignmentEvidence,
    target: ActionTarget,
    required_revisions: &[RevisionPath],
    context: &LifecycleContext,
) -> bool {
    match evidence {
        AssignmentEvidence::Lifecycle(package) => {
            revision_scope_matches(package.basis().revisions(), required_revisions)
                && context.selected_revision(target.revision().path()) == Some(target.revision())
                && context.impact_generation_matches(
                    target.revision().path(),
                    package.basis().target_impact_generation(),
                )
        }
        AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => true,
    }
}

pub(in crate::lifecycle) fn revision_scope_matches(
    frozen: &[RevisionPath],
    current: &[RevisionPath],
) -> bool {
    frozen.len() == current.len()
        && frozen.iter().zip(current).all(|(frozen, current)| {
            frozen == current
                || (frozen.path() == current.path()
                    && matches!(frozen.path(), PlanningPath::Project(_))
                    && frozen.version() <= current.version())
        })
}

pub(crate) fn validate_authorized_basis_transition_for_contract(
    contract: CompletionContract,
    before: &EvidenceBasis,
    after: &LifecycleBasisAuthority,
) -> Result<()> {
    if after.check_policy() != before.check_policy()
        || after.toolchain() != before.toolchain()
        || after.configuration() != before.configuration()
    {
        return Err(invalid(
            Phase::Normalize,
            "an action cannot rewrite check-policy, toolchain, or configuration authority",
        ));
    }
    let valid = match contract.basis_transition() {
        BasisTransitionPolicy::ReadOnly => authority_matches_evidence(after, before),
        BasisTransitionPolicy::ImplementationSource => {
            after
                .implementation_source()
                .contains_scopes(before.implementation_source())
                && before.finalization_source().is_none_or(|required| {
                    after
                        .finalization_source()
                        .is_some_and(|current| current.covers(required))
                })
        }
        BasisTransitionPolicy::ExternalSource => {
            authority_matches_evidence(after, before)
                || (after
                    .implementation_source()
                    .covers(before.implementation_source())
                    && after.finalization_source().is_some_and(|current| {
                        current.contains_scopes(before.implementation_source())
                    }))
        }
    };
    if !valid {
        return Err(invalid(
            Phase::Normalize,
            "observed post-basis contradicts the declared transition policy",
        ));
    }
    Ok(())
}

pub(in crate::lifecycle) fn validate_terminal_observation(
    assignment: &RoleAssignment,
    submission: Option<&RoleSubmission>,
    observation: Option<&BasisObservation>,
) -> Result<()> {
    let contract = assignment.completion_contract().resolve().ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "role assignment completion contract is not registered",
        )
    })?;
    validate_terminal_observation_for_contract(assignment, submission, observation, contract)
}

pub(in crate::lifecycle) fn validate_terminal_observation_for_contract(
    assignment: &RoleAssignment,
    submission: Option<&RoleSubmission>,
    observation: Option<&BasisObservation>,
    contract: CompletionContract,
) -> Result<()> {
    match (submission, assignment.evidence(), observation) {
        (None, _, None) => Ok(()),
        (None, _, Some(_)) => Err(invalid(
            Phase::Normalize,
            "a live role assignment cannot have a post-basis observation",
        )),
        (Some(_), AssignmentEvidence::Candidate(package), None)
            if contract.assignment_basis() == AssignmentBasisMode::CandidatePackage
                && assignment.target() == ActionTarget::Candidate(package.candidate()) =>
        {
            Ok(())
        }
        (Some(_), AssignmentEvidence::Candidate(_), Some(_)) => Err(invalid(
            Phase::Normalize,
            "bootstrap planning review cannot establish lifecycle source authority",
        )),
        (Some(_), AssignmentEvidence::SourceReview(_), None) => Ok(()),
        (Some(_), AssignmentEvidence::SourceReview(_), Some(_)) => Err(invalid(
            Phase::Normalize,
            "source-review adjudication cannot establish lifecycle source authority",
        )),
        (
            Some(RoleSubmission::Returned(_)),
            AssignmentEvidence::Lifecycle(_),
            Some(BasisObservation::Unknown),
        ) => Ok(()),
        (
            Some(RoleSubmission::Returned(_)),
            AssignmentEvidence::Lifecycle(_),
            Some(BasisObservation::Known(_)),
        ) => Err(invalid(
            Phase::Normalize,
            "a returned role must record unknown post-basis observation",
        )),
        (Some(submission), AssignmentEvidence::Lifecycle(package), Some(observation)) => {
            match observation {
                BasisObservation::Known(after) => {
                    if !role_submission_semantically_accepted(
                        assignment.completion_contract(),
                        Some(submission),
                    )? {
                        return Err(invalid(
                            Phase::Normalize,
                            "an unaccepted role outcome must record unknown post-basis observation",
                        ));
                    }
                    validate_authorized_basis_transition_for_contract(
                        contract,
                        package.basis(),
                        after,
                    )?;
                    if let RoleSubmission::Implementation(outcome) = submission
                        && validate_implementation_spans(assignment, outcome)?
                            != after.implementation_source().subset(
                                &package
                                    .basis()
                                    .implementation_source()
                                    .scopes()
                                    .cloned()
                                    .collect::<Vec<_>>(),
                            )?
                    {
                        return Err(invalid(
                            Phase::Normalize,
                            "observed implementation source differs from exact repository span evidence",
                        ));
                    }
                    if let RoleSubmission::Implementation(outcome) = submission
                        && outcome.status() == ImplementationStatus::Completed
                        && !outcome.verification().is_some_and(|verification| {
                            planning_scope_matches(package.basis(), verification.basis())
                                && authority_matches_evidence(after, verification.basis())
                        })
                    {
                        return Err(invalid(
                            Phase::Normalize,
                            "completed implementation verification does not prove its observed post-basis",
                        ));
                    }
                }
                BasisObservation::Unknown => {
                    if role_submission_semantically_accepted(
                        assignment.completion_contract(),
                        Some(submission),
                    )? {
                        return Err(invalid(
                            Phase::Normalize,
                            "an accepted role outcome requires a known observed post-basis",
                        ));
                    }
                }
            }
            Ok(())
        }
        (Some(_), AssignmentEvidence::Lifecycle(_), None) => Err(invalid(
            Phase::Normalize,
            "a terminal lifecycle role requires a known or unknown post-basis observation",
        )),
        (Some(_), AssignmentEvidence::Candidate(_), None) => Err(invalid(
            Phase::Normalize,
            "candidate evidence is not valid for this terminal action",
        )),
    }
}

#[cfg(test)]
pub(in crate::lifecycle) fn validate_effect_observation(
    assignment: &EffectAssignment,
    submission: Option<&EffectSubmission>,
    observation: Option<&BasisObservation>,
) -> Result<()> {
    let contract = assignment.completion_contract().resolve().ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "effect assignment completion contract is not registered",
        )
    })?;
    validate_effect_observation_for_contract(assignment, submission, observation, contract)
}

pub(in crate::lifecycle) fn validate_effect_observation_for_contract(
    assignment: &EffectAssignment,
    submission: Option<&EffectSubmission>,
    observation: Option<&BasisObservation>,
    contract: CompletionContract,
) -> Result<()> {
    if let Some(submission) = submission {
        validate_effect_repository_spans_for_contract(assignment, submission, contract)?;
    }
    match (submission, observation) {
        (None, None) => Ok(()),
        (None, Some(_)) => Err(invalid(
            Phase::Normalize,
            "a live effect cannot have a post-basis observation",
        )),
        (Some(submission), Some(BasisObservation::Unknown))
            if submission.outcome().status() != EffectStatus::Succeeded =>
        {
            Ok(())
        }
        (Some(submission), Some(BasisObservation::Known(_)))
            if submission.outcome().status() != EffectStatus::Succeeded =>
        {
            Err(invalid(
                Phase::Normalize,
                "an unsuccessful effect must record unknown post-basis observation",
            ))
        }
        (Some(submission), Some(BasisObservation::Known(after))) => {
            validate_authorized_basis_transition_for_contract(
                contract,
                assignment.evidence().basis(),
                after,
            )?;
            if submission.outcome().status() == EffectStatus::Succeeded
                && !submission.result().is_some_and(|result| {
                    planning_scope_matches(assignment.evidence().basis(), result.basis())
                        && authority_matches_evidence(after, result.basis())
                })
            {
                return Err(invalid(
                    Phase::Normalize,
                    "successful effect evidence does not prove its observed post-basis",
                ));
            }
            Ok(())
        }
        (Some(submission), Some(BasisObservation::Unknown)) => {
            if submission.outcome().status() == EffectStatus::Succeeded {
                return Err(invalid(
                    Phase::Normalize,
                    "a successful effect requires a known observed post-basis",
                ));
            }
            Ok(())
        }
        (Some(_), None) => Err(invalid(
            Phase::Normalize,
            "a terminal effect requires a known or unknown post-basis observation",
        )),
    }
}

pub(in crate::lifecycle) fn validate_effect_repository_spans_for_contract(
    assignment: &EffectAssignment,
    submission: &EffectSubmission,
    contract: CompletionContract,
) -> Result<()> {
    if contract.basis_transition() != BasisTransitionPolicy::ExternalSource {
        return if submission.repository_spans().is_empty() {
            Ok(())
        } else {
            Err(invalid(
                Phase::Normalize,
                "read-only effect cannot claim repository spans",
            ))
        };
    }
    if submission.outcome().status() != EffectStatus::Succeeded {
        return Ok(());
    }
    let mut after = SourceBasis::new(
        assignment
            .evidence()
            .repository_spans()
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    for evidence in submission.repository_spans() {
        let basis = assignment
            .evidence()
            .repository_spans()
            .iter()
            .find(|basis| basis.repository() == evidence.repository())
            .ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "effect span evidence references an unassigned repository",
                )
            })?;
        if basis.source_basis() != evidence.before_basis() {
            return Err(invalid(
                Phase::Normalize,
                "effect span evidence does not start at its frozen assignment basis",
            ));
        }
        after = after.replacing(evidence.after_basis())?;
    }
    let result = submission.result().ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "successful source-mutating effect lacks result evidence",
        )
    })?;
    let actual = result
        .basis()
        .finalization_source()
        .unwrap_or_else(|| result.basis().implementation_source())
        .subset(&after.scopes().cloned().collect::<Vec<_>>())?;
    if actual != after {
        return Err(invalid(
            Phase::Normalize,
            "effect result source differs from exact derived repository spans",
        ));
    }
    Ok(())
}
