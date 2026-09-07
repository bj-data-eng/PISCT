use super::*;

/// One complete authored document at a manually selected P/I/S/C/T path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftEntity {
    pub(in crate::planning) path: PlanningPath,
    pub(in crate::planning) document: PlanningDocument,
    pub(in crate::planning) git_scopes: Box<[GitScope]>,
}

impl DraftEntity {
    /// Binds an authored document to its manually chosen path.
    #[must_use]
    pub fn new(path: PlanningPath, document: PlanningDocument) -> Self {
        Self {
            path,
            document,
            git_scopes: Box::new([]),
        }
    }

    /// Binds a document to canonical, non-overlapping authored Git scopes.
    pub fn scoped(
        path: PlanningPath,
        document: PlanningDocument,
        git_scopes: Vec<GitScope>,
    ) -> Result<Self> {
        Ok(Self {
            path,
            document,
            git_scopes: normalize_scopes(git_scopes)?,
        })
    }

    #[must_use]
    pub const fn path(&self) -> PlanningPath {
        self.path
    }

    #[must_use]
    pub const fn document(&self) -> &PlanningDocument {
        &self.document
    }

    #[must_use]
    pub fn git_scopes(&self) -> &[GitScope] {
        &self.git_scopes
    }
}

/// One unversioned predecessor edge in a mutable planning draft.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DraftDependency {
    pub(in crate::planning) predecessor: PlanningPath,
    pub(in crate::planning) dependent: PlanningPath,
}

impl DraftDependency {
    /// Constructs a task edge within one cycle or a cycle edge within one
    /// sequence.
    pub fn new(predecessor: PlanningPath, dependent: PlanningPath) -> Result<Self> {
        let same_boundary = match (predecessor, dependent) {
            (PlanningPath::Task(left), PlanningPath::Task(right)) => left.cycle() == right.cycle(),
            (PlanningPath::Cycle(left), PlanningPath::Cycle(right)) => {
                left.sequence() == right.sequence()
            }
            _ => false,
        };
        if !same_boundary || predecessor == dependent {
            return Err(invalid(
                "draft dependencies must connect distinct tasks in one cycle or cycles in one sequence",
            ));
        }
        Ok(Self {
            predecessor,
            dependent,
        })
    }

    #[must_use]
    pub const fn predecessor(self) -> PlanningPath {
        self.predecessor
    }

    #[must_use]
    pub const fn dependent(self) -> PlanningPath {
        self.dependent
    }
}

/// One authored reference that is resolved to an immutable locator only when
/// its draft is published.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftReference {
    pub(in crate::planning) name: ReferenceName,
    pub(in crate::planning) target: PlanningPath,
    pub(in crate::planning) clause: ClauseNumber,
}

impl DraftReference {
    #[must_use]
    pub const fn new(name: ReferenceName, target: PlanningPath, clause: ClauseNumber) -> Self {
        Self {
            name,
            target,
            clause,
        }
    }

    #[must_use]
    pub const fn name(&self) -> &ReferenceName {
        &self.name
    }

    #[must_use]
    pub const fn target(&self) -> PlanningPath {
        self.target
    }

    #[must_use]
    pub const fn clause(&self) -> &ClauseNumber {
        &self.clause
    }
}

/// One project-local lineage intention resolved against accepted and candidate
/// path revisions during publication.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DraftLineage {
    pub(in crate::planning) kind: LineageKind,
    pub(in crate::planning) source: PlanningPath,
    pub(in crate::planning) target: PlanningPath,
}

impl DraftLineage {
    pub fn new(kind: LineageKind, source: PlanningPath, target: PlanningPath) -> Result<Self> {
        if source.project() != target.project() {
            return Err(invalid("draft lineage cannot cross project boundaries"));
        }
        match kind {
            LineageKind::Supersedes | LineageKind::Reopens if source != target => {
                return Err(invalid(
                    "supersedes and reopens identify two versions of one path",
                ));
            }
            LineageKind::SplitFrom | LineageKind::MergedFrom
                if source == target || source.kind() != target.kind() =>
            {
                return Err(invalid(
                    "split and merge lineage require distinct paths of the same kind",
                ));
            }
            LineageKind::Supersedes
            | LineageKind::Reopens
            | LineageKind::Remediates
            | LineageKind::SplitFrom
            | LineageKind::MergedFrom => {}
        }
        Ok(Self {
            kind,
            source,
            target,
        })
    }

    #[must_use]
    pub const fn kind(self) -> LineageKind {
        self.kind
    }

    #[must_use]
    pub const fn source(self) -> PlanningPath {
        self.source
    }

    #[must_use]
    pub const fn target(self) -> PlanningPath {
        self.target
    }
}

/// One intrinsically valid mutable project selection before immutable versions
/// are allocated. Symbolic relationships may remain unresolved until publication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftPlan {
    pub(in crate::planning) project: ProjectPath,
    pub(in crate::planning) entities: BTreeMap<PlanningPath, PlanningDocument>,
    pub(in crate::planning) git_scopes: BTreeMap<PlanningPath, Box<[GitScope]>>,
    pub(in crate::planning) dependencies: BTreeSet<DraftDependency>,
    pub(in crate::planning) references: Box<[DraftReference]>,
    pub(in crate::planning) lineage: BTreeSet<DraftLineage>,
}

impl DraftPlan {
    /// Constructs a normalized editable planning snapshot. Missing parents,
    /// unresolved targets, dependency cycles, and cross-entity scope overlap
    /// are rejected at publication, not while authoring. Inputs must already be
    /// in canonical path/name order so decoding cannot silently repair authority.
    pub fn new(
        project: ProjectPath,
        entities: Vec<DraftEntity>,
        dependencies: Vec<DraftDependency>,
        references: Vec<DraftReference>,
        lineage: Vec<DraftLineage>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        if entities
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err(invalid(
                "draft entities must be strictly path-sorted and unique",
            ));
        }
        if dependencies.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                "draft dependencies must be strictly sorted and unique",
            ));
        }
        if references
            .windows(2)
            .any(|pair| pair[0].name() >= pair[1].name())
        {
            return Err(invalid(
                "draft references must be strictly name-sorted and unique",
            ));
        }
        if lineage.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid("draft lineage must be strictly sorted and unique"));
        }

        let mut documents = BTreeMap::new();
        let mut git_scopes = BTreeMap::new();
        for entity in entities {
            documents.insert(entity.path, entity.document);
            git_scopes.insert(entity.path, entity.git_scopes);
        }
        let plan = Self {
            project,
            entities: documents,
            git_scopes,
            dependencies: dependencies.into_iter().collect(),
            references: references.into_boxed_slice(),
            lineage: lineage.into_iter().collect(),
        };
        plan.validate(limits)?;
        Ok(plan)
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub fn entities(&self) -> impl ExactSizeIterator<Item = (PlanningPath, &PlanningDocument)> {
        self.entities
            .iter()
            .map(|(path, document)| (*path, document))
    }

    /// Returns the authored scopes for one exact draft path.
    #[must_use]
    pub fn git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.git_scopes.get(&path).map(AsRef::as_ref)
    }

    /// Returns every project-wide authored scope in canonical path/scope order.
    pub fn git_scopes(&self) -> impl Iterator<Item = &GitScope> {
        self.git_scopes.values().flat_map(|scopes| scopes.iter())
    }

    #[must_use]
    pub fn dependencies(&self) -> impl ExactSizeIterator<Item = DraftDependency> + '_ {
        self.dependencies.iter().copied()
    }

    #[must_use]
    pub fn references(&self) -> &[DraftReference] {
        &self.references
    }

    #[must_use]
    pub fn lineage(&self) -> impl ExactSizeIterator<Item = DraftLineage> + '_ {
        self.lineage.iter().copied()
    }

    pub(in crate::planning) fn validate(&self, limits: &CoreLimits) -> Result<()> {
        if self.entities.len() > limits.max_selected_entities_per_project() {
            return Err(resource_limit("selected entity limit exceeded"));
        }
        if !self.entities.contains_key(&self.project.into()) {
            return Err(invalid("a draft must contain its project document"));
        }
        for (path, document) in &self.entities {
            if path.project() != self.project {
                return Err(invalid("a draft cannot cross project boundaries"));
            }
            document
                .validate(limits)
                .map_err(|error| document_error("invalid draft document", error))?;
        }
        if self.git_scopes.keys().copied().collect::<BTreeSet<_>>()
            != self.entities.keys().copied().collect()
        {
            return Err(invalid(
                "draft Git-scope entries must exactly cover authored planning paths",
            ));
        }
        let mut per_dependent = BTreeMap::<PlanningPath, usize>::new();
        let mut per_local_graph = BTreeMap::<PlanningPath, usize>::new();
        for dependency in &self.dependencies {
            if dependency.predecessor.project() != self.project
                || dependency.dependent.project() != self.project
            {
                return Err(invalid(
                    "draft dependencies cannot cross project boundaries",
                ));
            }
            let count = per_dependent.entry(dependency.dependent).or_default();
            *count += 1;
            if *count > limits.max_dependencies_per_entity() {
                return Err(resource_limit("per-entity dependency limit exceeded"));
            }
            let boundary = dependency
                .dependent
                .parent()
                .ok_or_else(|| corrupt("dependency target has no local graph boundary"))?;
            let edge_count = per_local_graph.entry(boundary).or_default();
            *edge_count += 1;
            if *edge_count > limits.max_sequence_edges() {
                return Err(resource_limit("local dependency edge limit exceeded"));
            }
        }
        for reference in &self.references {
            if reference.target.project() != self.project {
                return Err(invalid("draft references cannot cross project boundaries"));
            }
        }
        for edge in &self.lineage {
            if edge.source.project() != self.project || edge.target.project() != self.project {
                return Err(invalid("draft lineage cannot cross project boundaries"));
            }
        }
        Ok(())
    }

    /// Resolves whole-draft consistency at the immutable publication boundary.
    pub(in crate::planning) fn validate_for_publication(&self, limits: &CoreLimits) -> Result<()> {
        self.validate(limits)?;
        for path in self.entities.keys() {
            if let Some(parent) = path.parent()
                && !self.entities.contains_key(&parent)
            {
                return Err(invalid("every selected path must have its selected parent"));
            }
        }
        validate_project_scope_partition(self.git_scopes())?;
        for dependency in &self.dependencies {
            if !self.entities.contains_key(&dependency.predecessor)
                || !self.entities.contains_key(&dependency.dependent)
            {
                return Err(invalid("draft dependencies must target selected paths"));
            }
        }
        validate_dependency_dag(&self.dependencies)?;
        for reference in &self.references {
            let document = self
                .entities
                .get(&reference.target)
                .ok_or_else(|| invalid("draft reference targets an unselected path"))?;
            if document.section(&reference.clause).is_none() {
                return Err(invalid("draft reference targets an unknown clause"));
            }
        }
        Ok(())
    }

    pub(in crate::planning) fn patched(
        &self,
        edits: &[crate::DraftEdit],
        locked_prefixes: &BTreeSet<PlanningPath>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let mutation_count = edits.iter().try_fold(0usize, |count, edit| {
            count
                .checked_add(edit.mutation_count())
                .ok_or_else(|| resource_limit("draft patch mutation count overflowed"))
        })?;
        if mutation_count > limits.max_mutations_per_transition() {
            return Err(resource_limit(
                "draft patch exceeds the per-transition mutation limit",
            ));
        }

        let mut patched = self.clone();
        for edit in edits {
            match edit {
                crate::DraftEdit::CreateEntity(entity) => {
                    if patched.entities.contains_key(&entity.path()) {
                        return Err(conflict("draft entity already exists"));
                    }
                    patched
                        .entities
                        .insert(entity.path(), entity.document().clone());
                    patched.git_scopes.insert(
                        entity.path(),
                        normalize_scopes(entity.git_scopes().to_vec())?,
                    );
                }
                crate::DraftEdit::ReplaceDocument(replacement) => {
                    let document = patched
                        .entities
                        .get_mut(&replacement.path())
                        .ok_or_else(|| not_found("draft document path does not exist"))?;
                    *document = replacement.document().clone();
                }
                crate::DraftEdit::EditDocument(document_edits) => {
                    let document = patched
                        .entities
                        .get_mut(&document_edits.path())
                        .ok_or_else(|| not_found("draft document path does not exist"))?;
                    *document = document
                        .edited(document_edits.edits(), limits)
                        .map_err(|error| document_error("invalid draft document edit", error))?;
                }
                crate::DraftEdit::RemoveSubtree(removal) => {
                    let root = removal.root();
                    if !patched.entities.contains_key(&root) {
                        return Err(not_found("draft subtree root does not exist"));
                    }
                    let removed = |path: PlanningPath| path == root || path.is_descendant_of(root);
                    patched.entities.retain(|path, _| !removed(*path));
                    patched.git_scopes.retain(|path, _| !removed(*path));
                    patched
                        .dependencies
                        .retain(|edge| !removed(edge.predecessor) && !removed(edge.dependent));
                    patched.references = patched
                        .references
                        .iter()
                        .filter(|reference| !removed(reference.target))
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_boxed_slice();
                    patched
                        .lineage
                        .retain(|edge| !removed(edge.source) && !removed(edge.target));
                }
                crate::DraftEdit::MoveSubtree(movement) => {
                    if locked_prefixes.iter().any(|locked| {
                        *locked == movement.source()
                            || locked.is_descendant_of(movement.source())
                            || *locked == movement.destination()
                            || locked.is_descendant_of(movement.destination())
                    }) {
                        return Err(transition(
                            "a subtree move cannot source from or intersect an issued identity",
                        ));
                    }
                    patched =
                        move_subtree(&patched, movement.source(), movement.destination(), limits)?;
                }
                crate::DraftEdit::SetGitScopes(scopes) => {
                    let current = patched
                        .git_scopes
                        .get_mut(&scopes.path())
                        .ok_or_else(|| not_found("draft scope path does not exist"))?;
                    let normalized = normalize_scopes(scopes.scopes().to_vec())?;
                    if normalized.as_ref() != scopes.scopes() {
                        return Err(invalid("draft Git scopes are not canonical"));
                    }
                    *current = normalized;
                }
                crate::DraftEdit::AddDependency(edge) => {
                    if !patched.dependencies.insert(*edge) {
                        return Err(conflict("draft dependency already exists"));
                    }
                }
                crate::DraftEdit::RemoveDependency(edge) => {
                    if !patched.dependencies.remove(edge) {
                        return Err(not_found("draft dependency does not exist"));
                    }
                }
                crate::DraftEdit::AddReference(reference) => {
                    if patched
                        .references
                        .iter()
                        .any(|current| current.name() == reference.name())
                    {
                        return Err(conflict("draft reference name already exists"));
                    }
                    let mut references = patched.references.to_vec();
                    references.push(reference.clone());
                    references.sort_by(|left, right| left.name().cmp(right.name()));
                    patched.references = references.into_boxed_slice();
                }
                crate::DraftEdit::RemoveReference(name) => {
                    let before = patched.references.len();
                    patched.references = patched
                        .references
                        .iter()
                        .filter(|reference| reference.name() != name)
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_boxed_slice();
                    if patched.references.len() == before {
                        return Err(not_found("draft reference does not exist"));
                    }
                }
                crate::DraftEdit::AddLineage(edge) => {
                    if !patched.lineage.insert(*edge) {
                        return Err(conflict("draft lineage already exists"));
                    }
                }
                crate::DraftEdit::RemoveLineage(edge) => {
                    if !patched.lineage.remove(edge) {
                        return Err(not_found("draft lineage does not exist"));
                    }
                }
            }
        }
        patched.validate(limits)?;
        Ok(patched)
    }
}

/// A stale-guarded mutable project draft.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDraft {
    pub(in crate::planning) base: Option<ProjectRevision>,
    pub(in crate::planning) revision: DraftRevision,
    pub(in crate::planning) plan: DraftPlan,
}

/// Why one immutable draft revision left the mutable slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DraftDisposition {
    Replaced(DraftReplacement),
    Consumed(DraftConsumption),
    Abandoned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DraftReplacement {
    pub(in crate::planning) next: DraftRevision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DraftConsumption {
    pub(in crate::planning) candidate: CandidateReference,
}

impl DraftDisposition {
    #[must_use]
    pub const fn replaced(next: DraftRevision) -> Self {
        Self::Replaced(DraftReplacement { next })
    }

    #[must_use]
    pub const fn consumed(candidate: CandidateReference) -> Self {
        Self::Consumed(DraftConsumption { candidate })
    }
}

impl DraftReplacement {
    #[must_use]
    pub const fn next(self) -> DraftRevision {
        self.next
    }
}

impl DraftConsumption {
    #[must_use]
    pub const fn candidate(self) -> CandidateReference {
        self.candidate
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "disposition", rename_all = "snake_case", deny_unknown_fields)]
enum DraftDispositionWire {
    Replaced { next: DraftRevision },
    Consumed { candidate: CandidateReference },
    Abandoned,
}

impl Serialize for DraftDisposition {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match *self {
            Self::Replaced(value) => DraftDispositionWire::Replaced { next: value.next },
            Self::Consumed(value) => DraftDispositionWire::Consumed {
                candidate: value.candidate,
            },
            Self::Abandoned => DraftDispositionWire::Abandoned,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DraftDisposition {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(match DraftDispositionWire::deserialize(deserializer)? {
            DraftDispositionWire::Replaced { next } => Self::replaced(next),
            DraftDispositionWire::Consumed { candidate } => Self::consumed(candidate),
            DraftDispositionWire::Abandoned => Self::Abandoned,
        })
    }
}

/// One retained immutable draft revision for retry and recovery.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftHistory {
    pub(in crate::planning) draft: ProjectDraft,
    pub(in crate::planning) disposition: DraftDisposition,
}

impl DraftHistory {
    pub(crate) const fn new(draft: ProjectDraft, disposition: DraftDisposition) -> Self {
        Self { draft, disposition }
    }

    #[must_use]
    pub const fn draft(&self) -> &ProjectDraft {
        &self.draft
    }

    #[must_use]
    pub const fn disposition(&self) -> DraftDisposition {
        self.disposition
    }
}

impl ProjectDraft {
    pub(crate) const fn from_parts(
        base: Option<ProjectRevision>,
        revision: DraftRevision,
        plan: DraftPlan,
    ) -> Self {
        Self {
            base,
            revision,
            plan,
        }
    }

    #[must_use]
    pub const fn base(&self) -> Option<ProjectRevision> {
        self.base
    }

    #[must_use]
    pub const fn revision(&self) -> DraftRevision {
        self.revision
    }

    #[must_use]
    pub const fn plan(&self) -> &DraftPlan {
        &self.plan
    }
}
