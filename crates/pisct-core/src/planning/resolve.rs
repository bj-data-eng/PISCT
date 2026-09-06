use super::*;

pub(in crate::planning) fn move_subtree(
    plan: &DraftPlan,
    source: PlanningPath,
    destination: PlanningPath,
    limits: &CoreLimits,
) -> Result<DraftPlan> {
    if !plan.entities.contains_key(&source) {
        return Err(not_found("source subtree does not exist"));
    }
    if plan.entities.contains_key(&destination) {
        return Err(conflict("destination path is already selected"));
    }
    if let Some(parent) = destination.parent()
        && !plan.entities.contains_key(&parent)
    {
        return Err(invalid("destination parent is not selected"));
    }

    let mut remapped = BTreeMap::new();
    for path in plan.entities.keys().copied() {
        let target = if path == source || path.is_descendant_of(source) {
            rebase_path(path, source, destination)?
        } else {
            path
        };
        if remapped.insert(path, target).is_some() {
            return Err(corrupt("duplicate draft path during subtree move"));
        }
    }
    let mut entities = plan
        .entities
        .iter()
        .map(|(path, document)| {
            DraftEntity::scoped(
                remapped[path],
                document.clone(),
                plan.git_scopes
                    .get(path)
                    .expect("draft scopes exactly cover entities")
                    .to_vec(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    entities.sort_by_key(DraftEntity::path);
    if entities
        .windows(2)
        .any(|pair| pair[0].path() == pair[1].path())
    {
        return Err(conflict("moved subtree collides with an existing path"));
    }
    let mut dependencies = plan
        .dependencies
        .iter()
        .map(|dependency| {
            DraftDependency::new(
                remapped[&dependency.predecessor],
                remapped[&dependency.dependent],
            )
        })
        .collect::<Result<Vec<_>>>()?;
    dependencies.sort();
    let mut references = plan
        .references
        .iter()
        .map(|reference| {
            DraftReference::new(
                reference.name.clone(),
                remapped[&reference.target],
                reference.clause.clone(),
            )
        })
        .collect::<Vec<_>>();
    references.sort_by(|left, right| left.name.cmp(&right.name));
    let mut lineage = plan
        .lineage
        .iter()
        .map(|edge| {
            DraftLineage::new(
                edge.kind,
                remapped.get(&edge.source).copied().unwrap_or(edge.source),
                remapped.get(&edge.target).copied().unwrap_or(edge.target),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    lineage.sort();
    DraftPlan::new(
        plan.project,
        entities,
        dependencies,
        references,
        lineage,
        limits,
    )
}

pub(in crate::planning) fn rebase_path(
    path: PlanningPath,
    source: PlanningPath,
    destination: PlanningPath,
) -> Result<PlanningPath> {
    if path == source {
        return Ok(destination);
    }
    let source_text = source.to_string();
    let path_text = path.to_string();
    let suffix = path_text
        .strip_prefix(&source_text)
        .ok_or_else(|| corrupt("subtree descendant did not share its source prefix"))?;
    format!("{destination}{suffix}")
        .parse()
        .map_err(|error| invalid(format!("rebased path is invalid: {error}")))
}

pub(in crate::planning) fn resolve_dependencies(
    authored: &BTreeSet<DraftDependency>,
    selection: &BTreeMap<PlanningPath, RevisionPath>,
) -> Result<BTreeSet<crate::model::Dependency>> {
    authored
        .iter()
        .map(|dependency| {
            let predecessor = selection
                .get(&dependency.predecessor)
                .copied()
                .ok_or_else(|| corrupt("dependency predecessor was not selected"))?;
            let dependent = selection
                .get(&dependency.dependent)
                .copied()
                .ok_or_else(|| corrupt("dependency dependent was not selected"))?;
            crate::model::Dependency::new(predecessor, dependent)
        })
        .collect()
}

pub(in crate::planning) fn resolve_references(
    authored: &[DraftReference],
    selection: &BTreeMap<PlanningPath, RevisionPath>,
    documents: &BTreeMap<PlanningPath, PlanningDocument>,
) -> Result<NamedReferenceSet> {
    let mut resolved = Vec::with_capacity(authored.len());
    for reference in authored {
        let revision = selection
            .get(&reference.target)
            .copied()
            .ok_or_else(|| corrupt("reference target was not selected"))?;
        let document = documents
            .get(&reference.target)
            .ok_or_else(|| corrupt("reference target document is missing"))?;
        if document.section(&reference.clause).is_none() {
            return Err(invalid("reference target clause no longer exists"));
        }
        resolved.push(NamedReference::new(
            reference.name.clone(),
            RevisionLocator::new(revision, reference.clause.clone()),
        ));
    }
    NamedReferenceSet::new(resolved)
        .map_err(|error| document_error("invalid named references", error))
}

pub(in crate::planning) fn resolve_lineage(
    authored: &BTreeSet<DraftLineage>,
    accepted: &BTreeMap<PlanningPath, RevisionPath>,
    candidate: &BTreeMap<PlanningPath, RevisionPath>,
    existing: &BTreeSet<Lineage>,
    established_in: ProjectRevision,
) -> Result<BTreeSet<Lineage>> {
    let mut result = existing.clone();
    let explicitly_related = authored
        .iter()
        .filter(|edge| matches!(edge.kind, LineageKind::Supersedes | LineageKind::Reopens))
        .map(|edge| edge.target)
        .collect::<BTreeSet<_>>();

    for (path, prior) in accepted {
        let Some(next) = candidate.get(path) else {
            continue;
        };
        if prior != next && !explicitly_related.contains(path) {
            result.insert(Lineage::new(
                LineageKind::Supersedes,
                *prior,
                *next,
                established_in,
            )?);
        }
    }
    for edge in authored {
        let source = accepted
            .get(&edge.source)
            .copied()
            .ok_or_else(|| invalid("lineage source must be an accepted revision"))?;
        let target = candidate
            .get(&edge.target)
            .copied()
            .ok_or_else(|| invalid("lineage target must be selected by the candidate"))?;
        if source == target {
            return Err(invalid("lineage must bind distinct immutable revisions"));
        }
        result.insert(Lineage::new(edge.kind, source, target, established_in)?);
    }
    Ok(result)
}

pub(in crate::planning) fn validate_dependency_dag(
    edges: &BTreeSet<DraftDependency>,
) -> Result<()> {
    let adjacency = edges.iter().fold(
        BTreeMap::<PlanningPath, BTreeSet<PlanningPath>>::new(),
        |mut graph, edge| {
            graph
                .entry(edge.predecessor)
                .or_default()
                .insert(edge.dependent);
            graph.entry(edge.dependent).or_default();
            graph
        },
    );
    validate_acyclic(&adjacency, "planning dependency graph contains a cycle")
}

pub(in crate::planning) fn validate_lineage_dag(edges: &BTreeSet<Lineage>) -> Result<()> {
    let adjacency = edges.iter().fold(
        BTreeMap::<RevisionPath, BTreeSet<RevisionPath>>::new(),
        |mut graph, edge| {
            graph
                .entry(edge.source())
                .or_default()
                .insert(edge.target());
            graph.entry(edge.target()).or_default();
            graph
        },
    );
    validate_acyclic(&adjacency, "planning lineage graph contains a cycle")
}

pub(in crate::planning) fn validate_acyclic<T: Copy + Ord>(
    adjacency: &BTreeMap<T, BTreeSet<T>>,
    message: &'static str,
) -> Result<()> {
    let mut in_degree = adjacency
        .keys()
        .cloned()
        .map(|node| (node, 0_usize))
        .collect::<BTreeMap<_, _>>();
    for successors in adjacency.values() {
        for successor in successors {
            let degree = in_degree.entry(*successor).or_default();
            *degree += 1;
        }
    }

    let mut ready = in_degree
        .iter()
        .filter_map(|(node, degree)| (*degree == 0).then_some(*node))
        .collect::<BTreeSet<_>>();
    let mut removed = 0_usize;
    while let Some(node) = ready.pop_first() {
        removed += 1;
        let Some(successors) = adjacency.get(&node) else {
            continue;
        };
        for successor in successors {
            let degree = in_degree.get_mut(successor).ok_or_else(|| {
                corrupt("acyclic graph target is missing from its in-degree index")
            })?;
            *degree = degree
                .checked_sub(1)
                .ok_or_else(|| corrupt("acyclic graph in-degree underflowed"))?;
            if *degree == 0 {
                ready.insert(*successor);
            }
        }
    }

    if removed != in_degree.len() {
        Err(invalid(message))
    } else {
        Ok(())
    }
}

/// A normalized, borrowed-state-independent view of the planning facts that
/// give a path its lifecycle meaning.  Candidate deltas deliberately do not
/// appear here: they are frozen review evidence, not semantic authority.
#[derive(Debug, Eq, PartialEq)]
pub(in crate::planning) struct SemanticSnapshot<'a> {
    documents: BTreeMap<PlanningPath, &'a PlanningDocument>,
    git_scopes: BTreeMap<PlanningPath, &'a [GitScope]>,
    dependencies: BTreeSet<(PlanningPath, PlanningPath)>,
    lineage: BTreeSet<Lineage>,
    references: BTreeSet<(ReferenceName, PlanningPath, ClauseNumber)>,
}

fn semantic_lineage(
    project: ProjectPath,
    lineage: impl Iterator<Item = Lineage>,
) -> BTreeSet<Lineage> {
    let project = PlanningPath::Project(project);
    lineage
        .filter(|edge| {
            // Resolution automatically records this exact edge whenever the
            // project revision advances. An authored edge with these same
            // persisted fields is observationally identical after reopen, so
            // it has the same normalized (non-semantic) meaning.
            !(edge.kind() == LineageKind::Supersedes
                && edge.source().path() == project
                && edge.target().path() == project)
        })
        .collect()
}

fn semantic_draft_lineage_targets(draft: &DraftPlan) -> impl Iterator<Item = PlanningPath> + '_ {
    let project = PlanningPath::Project(draft.project);
    draft.lineage.iter().filter_map(move |edge| {
        (edge.kind() != LineageKind::Supersedes
            || edge.source() != project
            || edge.target() != project)
            .then_some(edge.target())
    })
}

impl<'a> SemanticSnapshot<'a> {
    pub(in crate::planning) fn empty() -> Self {
        Self {
            documents: BTreeMap::new(),
            git_scopes: BTreeMap::new(),
            dependencies: BTreeSet::new(),
            lineage: BTreeSet::new(),
            references: BTreeSet::new(),
        }
    }

    fn resolved(
        selection: impl Iterator<Item = (PlanningPath, RevisionPath)>,
        documents: &'a BTreeMap<RevisionPath, PlanningDocument>,
        scopes: &'a BTreeMap<PlanningPath, Box<[GitScope]>>,
        dependencies: impl Iterator<Item = crate::model::Dependency>,
        references: &NamedReferenceSet,
        lineage: impl Iterator<Item = Lineage>,
    ) -> Result<Self> {
        let selection = selection.collect::<BTreeMap<_, _>>();
        let documents = selection
            .iter()
            .map(|(path, revision)| {
                documents
                    .get(revision)
                    .map(|document| (*path, document))
                    .ok_or_else(|| corrupt("semantic snapshot document is missing"))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let git_scopes = selection
            .keys()
            .map(|path| {
                scopes
                    .get(path)
                    .map(|values| (*path, values.as_ref()))
                    .ok_or_else(|| corrupt("semantic snapshot Git scopes are missing"))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        Ok(Self {
            documents,
            git_scopes,
            dependencies: dependencies
                .map(|edge| (edge.predecessor().path(), edge.dependent().path()))
                .collect(),
            lineage: semantic_lineage(
                selection
                    .keys()
                    .next()
                    .map_or_else(|| unreachable!(), |path| path.project()),
                lineage,
            ),
            references: references
                .as_slice()
                .iter()
                .map(|reference| {
                    (
                        reference.name().clone(),
                        reference.target().revision().path(),
                        reference.target().clause().clone(),
                    )
                })
                .collect(),
        })
    }

    pub(in crate::planning) fn from_accepted(current: &'a ProjectPlanning) -> Result<Self> {
        if current.accepted.is_empty() {
            return Ok(Self::empty());
        }
        let scopes = current
            .accepted_git_scopes_map()
            .ok_or_else(|| corrupt("accepted planning Git scopes are missing"))?;
        Self::resolved(
            current
                .accepted
                .iter()
                .map(|(path, revision)| (*path, *revision)),
            &current.documents,
            scopes,
            current.accepted_dependencies.iter().copied(),
            &current.accepted_references,
            current.lineage.iter().copied(),
        )
    }

    pub(in crate::planning) fn from_draft(
        draft: &'a DraftPlan,
        retained_lineage: impl Iterator<Item = Lineage>,
    ) -> Self {
        Self {
            documents: draft
                .entities
                .iter()
                .map(|(path, document)| (*path, document))
                .collect(),
            git_scopes: draft
                .git_scopes
                .iter()
                .map(|(path, scopes)| (*path, scopes.as_ref()))
                .collect(),
            dependencies: draft
                .dependencies
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent()))
                .collect(),
            lineage: semantic_lineage(draft.project, retained_lineage),
            references: draft
                .references
                .iter()
                .map(|reference| {
                    (
                        reference.name().clone(),
                        reference.target(),
                        reference.clause().clone(),
                    )
                })
                .collect(),
        }
    }

    pub(in crate::planning) fn from_candidate(
        candidate: &'a PlanningCandidate,
        documents: &'a BTreeMap<RevisionPath, PlanningDocument>,
    ) -> Result<Self> {
        Self::resolved(
            candidate.selection(),
            documents,
            &candidate.git_scopes,
            candidate.dependencies.iter().copied(),
            &candidate.references,
            candidate.lineage(),
        )
    }

    pub(in crate::planning) fn from_purge_baseline(
        baseline: &'a PlanningPurgeBaseline,
        documents: &'a BTreeMap<RevisionPath, PlanningDocument>,
    ) -> Result<Self> {
        Self::resolved(
            baseline.selection().iter().copied(),
            documents,
            baseline.git_scopes(),
            baseline.dependencies().iter().copied(),
            baseline.references(),
            baseline.lineage().iter().copied(),
        )
    }
}

/// Derives the paths whose lifecycle meaning changed between two exact,
/// normalized snapshots.  Both publication and historical replay call this
/// pure function so a frozen broad `CandidateDelta::affected` cannot rewrite
/// a predecessor's current barrier.
pub(in crate::planning) fn semantic_changes(
    project: ProjectPath,
    before: &SemanticSnapshot<'_>,
    current: &SemanticSnapshot<'_>,
) -> BTreeSet<PlanningPath> {
    semantic_changes_with_seeds(project, before, current, std::iter::empty())
}

fn semantic_changes_with_seeds(
    project: ProjectPath,
    before: &SemanticSnapshot<'_>,
    current: &SemanticSnapshot<'_>,
    seeds: impl Iterator<Item = PlanningPath>,
) -> BTreeSet<PlanningPath> {
    let mut changed = seeds.collect::<BTreeSet<_>>();
    for path in before
        .documents
        .keys()
        .chain(current.documents.keys())
        .copied()
    {
        if before.documents.get(&path) != current.documents.get(&path)
            || before.git_scopes.get(&path) != current.git_scopes.get(&path)
        {
            changed.insert(path);
        }
    }
    for (_, dependent) in before
        .dependencies
        .symmetric_difference(&current.dependencies)
    {
        // A dependency is part of the dependent's semantics. Adding or
        // removing it must not mutate that meaning under the same path V.
        changed.insert(*dependent);
    }
    if before.references != current.references {
        changed.insert(project.into());
    }
    for edge in before.lineage.symmetric_difference(&current.lineage) {
        // The target owns an authored lineage relation; the immutable source
        // retains its prior meaning.
        changed.insert(edge.target().path());
    }

    let all_dependencies = before
        .dependencies
        .union(&current.dependencies)
        .copied()
        .collect::<BTreeSet<_>>();
    loop {
        let before = changed.len();
        for (predecessor, dependent) in &all_dependencies {
            if changed.contains(predecessor) {
                changed.insert(*dependent);
            }
        }
        if changed.len() == before {
            break;
        }
    }
    changed
}

pub(in crate::planning) fn derive_semantic_changes(
    current: &ProjectPlanning,
    draft: &DraftPlan,
) -> Result<BTreeSet<PlanningPath>> {
    Ok(semantic_changes_with_seeds(
        current.project,
        &SemanticSnapshot::from_accepted(current)?,
        &SemanticSnapshot::from_draft(draft, current.lineage.iter().copied()),
        semantic_draft_lineage_targets(draft),
    ))
}

pub(in crate::planning) fn derive_affected(
    direct_changes: &BTreeSet<PlanningPath>,
    old_dependencies: &BTreeSet<crate::model::Dependency>,
    new_dependencies: &BTreeSet<crate::model::Dependency>,
    old_references: &NamedReferenceSet,
    new_references: &NamedReferenceSet,
    old_lineage: &BTreeSet<Lineage>,
    new_lineage: &BTreeSet<Lineage>,
) -> Vec<PlanningPath> {
    let mut affected = direct_changes.clone();
    for dependency in old_dependencies.symmetric_difference(new_dependencies) {
        affected.insert(dependency.predecessor().path());
        affected.insert(dependency.dependent().path());
    }
    for reference in old_references.as_slice() {
        match new_references.get(reference.name()) {
            Some(target)
                if target.revision().path() == reference.target().revision().path()
                    && target.clause() == reference.target().clause() => {}
            _ => {
                affected.insert(reference.target().revision().path());
            }
        }
    }
    for reference in new_references.as_slice() {
        match old_references.get(reference.name()) {
            Some(target)
                if target.revision().path() == reference.target().revision().path()
                    && target.clause() == reference.target().clause() => {}
            _ => {
                affected.insert(reference.target().revision().path());
            }
        }
    }
    for edge in old_lineage.symmetric_difference(new_lineage) {
        let target = edge.target().path();
        if edge.source().path() != target || direct_changes.contains(&target) {
            // A lineage relation changes the target's lifecycle meaning. Its
            // immutable source is review evidence, not a newly selected
            // lifecycle authority. `build_review_package` closes the affected
            // set over lineage endpoints separately, so the reviewer still
            // receives both sides without rebinding completed source work.
            affected.insert(target);
        }
    }
    loop {
        let before = affected.len();
        for edge in old_dependencies.union(new_dependencies) {
            if affected.contains(&edge.predecessor().path()) {
                affected.insert(edge.dependent().path());
            }
        }
        if affected.len() == before {
            break;
        }
    }
    affected.into_iter().collect()
}

/// Authored scopes form a project-wide partition. Rejecting overlap keeps one
/// deterministic semantic owner for every repository path; no broader scope
/// silently shadows a narrower declaration.
pub(in crate::planning) fn validate_project_scope_partition<'a>(
    scopes: impl Iterator<Item = &'a GitScope>,
) -> Result<()> {
    let scopes = scopes.collect::<Vec<_>>();
    for (index, scope) in scopes.iter().enumerate() {
        if scopes
            .iter()
            .skip(index + 1)
            .any(|other| scope.intersects(other))
        {
            return Err(invalid(
                "authored Git scopes must not overlap anywhere in one project selection",
            ));
        }
    }
    Ok(())
}

pub(in crate::planning) struct ReviewPackageInput<'a> {
    pub(in crate::planning) candidate: CandidateReference,
    pub(in crate::planning) basis: Option<ProjectRevision>,
    pub(in crate::planning) delta: &'a CandidateDelta,
    pub(in crate::planning) before_selection: &'a BTreeMap<PlanningPath, RevisionPath>,
    pub(in crate::planning) immutable_documents: &'a BTreeMap<RevisionPath, PlanningDocument>,
    pub(in crate::planning) selection: &'a BTreeMap<PlanningPath, RevisionPath>,
    pub(in crate::planning) authored_documents: &'a BTreeMap<PlanningPath, PlanningDocument>,
    pub(in crate::planning) before_git_scopes: &'a BTreeMap<PlanningPath, Box<[GitScope]>>,
    pub(in crate::planning) git_scopes: &'a BTreeMap<PlanningPath, Box<[GitScope]>>,
    pub(in crate::planning) before_dependencies: &'a BTreeSet<crate::model::Dependency>,
    pub(in crate::planning) dependencies: &'a BTreeSet<crate::model::Dependency>,
    pub(in crate::planning) before_lineage: &'a BTreeSet<Lineage>,
    pub(in crate::planning) lineage: &'a BTreeSet<Lineage>,
    pub(in crate::planning) before_references: &'a NamedReferenceSet,
    pub(in crate::planning) references: &'a NamedReferenceSet,
    pub(in crate::planning) live_owners: &'a [LivePlanningOwner],
    pub(in crate::planning) before_source_basis: SourceBasis,
    pub(in crate::planning) source_basis: SourceBasis,
    pub(in crate::planning) limits: &'a CoreLimits,
}

pub(in crate::planning) fn build_review_package(
    input: ReviewPackageInput<'_>,
) -> Result<PlanningReviewPackage> {
    let ReviewPackageInput {
        candidate,
        basis,
        delta,
        before_selection,
        immutable_documents,
        selection,
        authored_documents,
        before_git_scopes,
        git_scopes,
        before_dependencies,
        dependencies,
        before_lineage,
        lineage,
        before_references,
        references,
        live_owners,
        before_source_basis,
        source_basis,
        limits,
    } = input;
    validate_live_owners(live_owners, candidate.project())?;
    let mut included = delta.affected.iter().copied().collect::<BTreeSet<_>>();
    for reference in before_references
        .as_slice()
        .iter()
        .chain(references.as_slice())
    {
        included.insert(reference.target().revision().path());
    }
    loop {
        let before = included.len();
        let current = included.clone();
        for path in current {
            let mut parent = path.parent();
            while let Some(path) = parent {
                included.insert(path);
                parent = path.parent();
            }
        }
        for edge in before_dependencies.union(dependencies) {
            let predecessor = edge.predecessor().path();
            let dependent = edge.dependent().path();
            if included.contains(&predecessor) || included.contains(&dependent) {
                included.insert(predecessor);
                included.insert(dependent);
            }
        }
        for edge in before_lineage.union(lineage) {
            let source = edge.source().path();
            let target = edge.target().path();
            if included.contains(&source) || included.contains(&target) {
                included.insert(source);
                included.insert(target);
            }
        }
        if included.len() == before {
            break;
        }
    }

    let before_dependencies = before_dependencies
        .iter()
        .filter(|edge| {
            included.contains(&edge.predecessor().path())
                || included.contains(&edge.dependent().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let dependencies = dependencies
        .iter()
        .filter(|edge| {
            included.contains(&edge.predecessor().path())
                || included.contains(&edge.dependent().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let before_lineage = before_lineage
        .iter()
        .filter(|edge| {
            included.contains(&edge.source().path()) || included.contains(&edge.target().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let lineage = lineage
        .iter()
        .filter(|edge| {
            included.contains(&edge.source().path()) || included.contains(&edge.target().path())
        })
        .copied()
        .collect::<Vec<_>>();
    let lineage_endpoints = before_lineage
        .iter()
        .chain(&lineage)
        .flat_map(|edge| [edge.source(), edge.target()])
        .collect::<BTreeSet<_>>();
    let review_before_scopes = included
        .iter()
        .filter_map(|path| before_git_scopes.get(path))
        .flat_map(|scopes| scopes.iter().cloned())
        .collect::<Vec<_>>();
    let review_scopes = included
        .iter()
        .filter_map(|path| git_scopes.get(path))
        .flat_map(|scopes| scopes.iter().cloned())
        .collect::<Vec<_>>();
    let mut package = PlanningReviewPackage {
        candidate,
        basis,
        delta: delta.clone(),
        before_documents: Box::new([]),
        documents: Box::new([]),
        before_git_scopes: Box::new([]),
        git_scopes: Box::new([]),
        before_dependencies: before_dependencies.into_boxed_slice(),
        dependencies: dependencies.into_boxed_slice(),
        before_lineage: before_lineage.into_boxed_slice(),
        lineage: lineage.into_boxed_slice(),
        before_references: Box::new([]),
        references: Box::new([]),
        before_source_basis: before_source_basis.subset(&review_before_scopes)?,
        source_basis: source_basis.subset(&review_scopes)?,
        active_conflicts: affected_blockers(delta.affected(), live_owners).into_boxed_slice(),
    };
    // An empty collection has the same canonical tag/count framing as a
    // populated collection. Each subsequently admitted entry therefore adds
    // exactly its canonical payload bytes to this complete metadata baseline.
    let mut budget = review_package_bytes(&package);
    ensure_review_package_budget(budget, limits)?;
    package.before_references =
        expand_immutable_references(before_references, immutable_documents, &mut budget, limits)?
            .into_boxed_slice();
    package.references =
        expand_authored_references(references, authored_documents, &mut budget, limits)?
            .into_boxed_slice();

    let mut before_documents = Vec::new();
    let mut documents = Vec::new();
    let mut frozen_before_scopes = Vec::new();
    let mut frozen_scopes = Vec::new();
    for path in &included {
        if let Some(revision) = before_selection.get(path) {
            let document = immutable_documents
                .get(revision)
                .ok_or_else(|| corrupt("accepted review document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            before_documents.push((*revision, document.clone()));
            let scopes = before_git_scopes
                .get(path)
                .ok_or_else(|| corrupt("accepted review Git scopes are missing"))?
                .clone();
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(&scopes)]),
                limits,
            )?;
            frozen_before_scopes.push((*revision, scopes));
        }
        if let Some(revision) = selection.get(path) {
            let document = authored_documents
                .get(path)
                .ok_or_else(|| corrupt("candidate review document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            documents.push((*revision, document.clone()));
            let scopes = git_scopes
                .get(path)
                .ok_or_else(|| corrupt("candidate review Git scopes are missing"))?
                .clone();
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(&scopes)]),
                limits,
            )?;
            frozen_scopes.push((*revision, scopes));
        }
    }

    let mut packaged_revisions = before_documents
        .iter()
        .chain(&documents)
        .map(|(revision, _)| *revision)
        .collect::<BTreeSet<_>>();
    for revision in lineage_endpoints {
        if packaged_revisions.insert(revision) {
            let document = immutable_documents
                .get(&revision)
                .ok_or_else(|| corrupt("lineage endpoint document is missing"))?;
            admit_review_package_entry(
                &mut budget,
                &Value::Tuple(vec![text(revision.to_string()), encode_document(document)]),
                limits,
            )?;
            before_documents.push((revision, document.clone()));
        }
    }
    before_documents.sort_by_key(|(revision, _)| *revision);

    package.before_documents = before_documents.into_boxed_slice();
    package.documents = documents.into_boxed_slice();
    package.before_git_scopes = frozen_before_scopes.into_boxed_slice();
    package.git_scopes = frozen_scopes.into_boxed_slice();
    validate_review_package_context(&package)?;
    if review_package_bytes(&package) != budget {
        return Err(corrupt(
            "planning review package budget disagrees with canonical encoding",
        ));
    }
    Ok(package)
}

pub(in crate::planning) fn expand_immutable_references(
    references: &NamedReferenceSet,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    budget: &mut usize,
    limits: &CoreLimits,
) -> Result<Vec<ExpandedReference>> {
    let mut expanded = Vec::with_capacity(references.len());
    for reference in references.as_slice() {
        let section = documents
            .get(&reference.target().revision())
            .and_then(|document| document.section(reference.target().clause()))
            .ok_or_else(|| corrupt("accepted reference cannot be expanded"))?;
        let item = ExpandedReference {
            name: reference.name().clone(),
            target: reference.target().clone(),
            heading: section.heading().clone(),
            body: section.body().clone(),
        };
        admit_review_package_entry(budget, &encode_expanded_reference(&item), limits)?;
        expanded.push(item);
    }
    Ok(expanded)
}

pub(in crate::planning) fn expand_authored_references(
    references: &NamedReferenceSet,
    documents: &BTreeMap<PlanningPath, PlanningDocument>,
    budget: &mut usize,
    limits: &CoreLimits,
) -> Result<Vec<ExpandedReference>> {
    let mut expanded = Vec::with_capacity(references.len());
    for reference in references.as_slice() {
        let section = documents
            .get(&reference.target().revision().path())
            .and_then(|document| document.section(reference.target().clause()))
            .ok_or_else(|| corrupt("resolved reference cannot be expanded"))?;
        let item = ExpandedReference {
            name: reference.name().clone(),
            target: reference.target().clone(),
            heading: section.heading().clone(),
            body: section.body().clone(),
        };
        admit_review_package_entry(budget, &encode_expanded_reference(&item), limits)?;
        expanded.push(item);
    }
    Ok(expanded)
}

pub(in crate::planning) fn review_package_bytes(package: &PlanningReviewPackage) -> usize {
    encode_review_package(package).encode().len()
}

pub(in crate::planning) fn admit_review_package_entry(
    budget: &mut usize,
    entry: &Value,
    limits: &CoreLimits,
) -> Result<()> {
    let header_bytes = Value::Bool(false)
        .encode()
        .len()
        .checked_sub(2)
        .ok_or_else(|| corrupt("canonical value header is malformed"))?;
    let entry_bytes = entry
        .encode()
        .len()
        .checked_sub(header_bytes)
        .ok_or_else(|| corrupt("canonical value entry is malformed"))?;
    *budget = budget
        .checked_add(entry_bytes)
        .ok_or_else(|| resource_limit("planning review package byte count overflowed"))?;
    ensure_review_package_budget(*budget, limits)
}

pub(in crate::planning) fn ensure_review_package_budget(
    bytes: usize,
    limits: &CoreLimits,
) -> Result<()> {
    if bytes > limits.max_review_package_bytes() {
        Err(resource_limit(
            "planning review package byte limit exceeded",
        ))
    } else {
        Ok(())
    }
}

pub(in crate::planning) fn affected_blockers(
    affected: &[PlanningPath],
    live_owners: &[LivePlanningOwner],
) -> Vec<LivePlanningOwner> {
    live_owners
        .iter()
        .filter(|owner| {
            affected.iter().any(|affected| {
                let owned = owner.revision().path();
                owned == *affected
                    || affected.is_descendant_of(owned)
                    || owned.is_descendant_of(*affected)
            })
        })
        .cloned()
        .collect()
}

pub(in crate::planning) fn validate_live_owners(
    owners: &[LivePlanningOwner],
    project: ProjectPath,
) -> Result<()> {
    if owners.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid("live owners must be strictly sorted and unique"));
    }
    if owners
        .iter()
        .any(|owner| owner.revision().path().project() != project)
    {
        return Err(invalid("live owner cannot cross project boundaries"));
    }
    Ok(())
}

pub(in crate::planning) fn allocate_path_version(
    path: PlanningPath,
    versions: &mut BTreeMap<PlanningPath, PathVersion>,
) -> Result<RevisionPath> {
    let version = match versions.get(&path).copied() {
        None => PathVersion::INITIAL,
        Some(current) => current
            .checked_next()
            .ok_or_else(|| resource_limit("path revision range exhausted"))?,
    };
    versions.insert(path, version);
    Ok(RevisionPath::new(path, version))
}

pub(in crate::planning) fn next_project_revision(
    current: Option<ProjectRevision>,
) -> Result<ProjectRevision> {
    match current {
        None => Ok(ProjectRevision::INITIAL),
        Some(current) => current
            .checked_next()
            .ok_or_else(|| resource_limit("project revision range exhausted")),
    }
}

pub(in crate::planning) fn next_draft_revision(current: DraftRevision) -> Result<DraftRevision> {
    current
        .checked_next()
        .ok_or_else(|| resource_limit("draft revision range exhausted"))
}

pub(in crate::planning) fn next_optional_draft_revision(
    current: Option<DraftRevision>,
) -> Result<DraftRevision> {
    match current {
        None => Ok(DraftRevision::INITIAL),
        Some(current) => next_draft_revision(current),
    }
}

pub(in crate::planning) fn require_next_draft_revision(
    prior: Option<DraftRevision>,
    current: DraftRevision,
    label: &str,
) -> Result<()> {
    let expected = match prior {
        None => DraftRevision::INITIAL,
        Some(prior) => prior
            .checked_next()
            .ok_or_else(|| corrupt("draft revision history overflowed"))?,
    };
    if current != expected {
        return Err(corrupt(format!(
            "{label} is not a contiguous project-wide draft revision"
        )));
    }
    Ok(())
}

pub(in crate::planning) fn validate_draft_revision(
    draft: &ProjectDraft,
    project: ProjectPath,
    accepted: Option<ProjectRevision>,
    limits: &CoreLimits,
) -> Result<()> {
    if draft.plan.project != project {
        return Err(corrupt("retained draft crosses project boundaries"));
    }
    if draft.base > accepted {
        return Err(corrupt("draft basis is newer than accepted planning"));
    }
    draft.plan.validate(limits).map_err(as_corrupt)
}

pub(in crate::planning) fn validate_draft_disposition(
    entry: &DraftHistory,
    drafts: &BTreeMap<DraftRevision, &ProjectDraft>,
    candidates: &[CandidateHistory],
) -> Result<()> {
    let prior = &entry.draft;
    let immediate_next = || {
        prior
            .revision
            .checked_next()
            .ok_or_else(|| corrupt("draft transition overflowed its revision range"))
    };
    match entry.disposition {
        DraftDisposition::Replaced(replacement) => {
            let next = replacement.next();
            if next != immediate_next()? {
                return Err(corrupt("replacement draft transition skips a revision"));
            }
            if !drafts.contains_key(&next) {
                return Err(corrupt("replacement draft outcome is missing"));
            }
        }
        DraftDisposition::Consumed(consumption) => {
            let candidate = consumption.candidate();
            if !candidates.iter().any(|entry| {
                entry.disposition == CandidateDisposition::Confirmed
                    && entry.reference() == candidate
                    && entry.candidate.source_draft_revision == prior.revision
            }) {
                return Err(corrupt(
                    "consumed draft does not identify its confirmed candidate",
                ));
            }
        }
        DraftDisposition::Abandoned => {}
    }
    Ok(())
}

pub(in crate::planning) fn symmetric_difference_len<T: Ord>(
    left: &BTreeSet<T>,
    right: &BTreeSet<T>,
) -> usize {
    left.symmetric_difference(right).count()
}

pub(in crate::planning) fn reference_difference_len(
    left: &NamedReferenceSet,
    right: &NamedReferenceSet,
) -> usize {
    let names = left
        .as_slice()
        .iter()
        .map(|reference| reference.name())
        .chain(right.as_slice().iter().map(|reference| reference.name()))
        .collect::<BTreeSet<_>>();
    names
        .into_iter()
        .filter(|name| left.get(name) != right.get(name))
        .count()
}

pub(in crate::planning) fn empty_references() -> Result<NamedReferenceSet> {
    NamedReferenceSet::new(Vec::new())
        .map_err(|error| document_error("invalid empty reference set", error))
}
