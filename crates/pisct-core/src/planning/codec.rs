use super::*;

const DRAFT_PLAN_TYPE: &str = "pisct.core.v3.draft_plan";
const DOCUMENT_TYPE: &str = "pisct.core.v3.planning_document";
const SECTION_TYPE: &str = "pisct.core.v3.document_section";
const FROZEN_CANDIDATE_TYPE: &str = "pisct.core.v3.frozen_planning_candidate";
const CANDIDATE_REFERENCE_TYPE: &str = "pisct.core.v3.candidate_reference";
const CANDIDATE_DELTA_TYPE: &str = "pisct.core.v3.candidate_delta";
const REVIEW_PACKAGE_TYPE: &str = "pisct.core.v3.planning_review_package";
const EXPANDED_REFERENCE_TYPE: &str = "pisct.core.v3.expanded_reference";
const DEPENDENCY_TYPE: &str = "pisct.core.v3.dependency";
const DRAFT_DEPENDENCY_TYPE: &str = "pisct.core.v3.draft_dependency";
const NAMED_REFERENCE_TYPE: &str = "pisct.core.v3.named_reference";
const DRAFT_REFERENCE_TYPE: &str = "pisct.core.v3.draft_reference";
const LINEAGE_TYPE: &str = "pisct.core.v3.lineage";
const DRAFT_LINEAGE_TYPE: &str = "pisct.core.v3.draft_lineage";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftEntityWire {
    path: PlanningPath,
    document: PlanningDocument,
    git_scopes: Vec<GitScope>,
}

impl Serialize for DraftEntity {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftEntityWire {
            path: self.path,
            document: self.document.clone(),
            git_scopes: self.git_scopes.to_vec(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(DraftEntity, DraftEntityWire, "DraftEntity");

impl<'de> Deserialize<'de> for DraftEntity {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftEntityWire::deserialize(deserializer)?;
        wire.document
            .validate(&CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)?;
        let original = wire.git_scopes.clone();
        let value =
            Self::scoped(wire.path, wire.document, wire.git_scopes).map_err(de::Error::custom)?;
        if value.git_scopes.as_ref() != original {
            return Err(de::Error::custom(
                "draft Git scopes must be canonically sorted",
            ));
        }
        Ok(value)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftDependencyWire {
    predecessor: PlanningPath,
    dependent: PlanningPath,
}

impl Serialize for DraftDependency {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftDependencyWire {
            predecessor: self.predecessor,
            dependent: self.dependent,
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(DraftDependency, DraftDependencyWire, "DraftDependency");

impl<'de> Deserialize<'de> for DraftDependency {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftDependencyWire::deserialize(deserializer)?;
        Self::new(wire.predecessor, wire.dependent).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftReferenceWire {
    name: ReferenceName,
    target: PlanningPath,
    clause: ClauseNumber,
}

impl Serialize for DraftReference {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftReferenceWire {
            name: self.name.clone(),
            target: self.target,
            clause: self.clause.clone(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(DraftReference, DraftReferenceWire, "DraftReference");

impl<'de> Deserialize<'de> for DraftReference {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftReferenceWire::deserialize(deserializer)?;
        Ok(Self::new(wire.name, wire.target, wire.clause))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftLineageWire {
    kind: LineageKind,
    source: PlanningPath,
    target: PlanningPath,
}

impl Serialize for DraftLineage {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftLineageWire {
            kind: self.kind,
            source: self.source,
            target: self.target,
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(DraftLineage, DraftLineageWire, "DraftLineage");

impl<'de> Deserialize<'de> for DraftLineage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftLineageWire::deserialize(deserializer)?;
        Self::new(wire.kind, wire.source, wire.target).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct DraftPlanWire {
    project: ProjectPath,
    entities: Vec<DraftEntity>,
    dependencies: Vec<DraftDependency>,
    references: Vec<DraftReference>,
    lineage: Vec<DraftLineage>,
}

impl Serialize for DraftPlan {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        DraftPlanWire {
            project: self.project,
            entities: self
                .entities
                .iter()
                .map(|(path, document)| DraftEntity {
                    path: *path,
                    document: document.clone(),
                    git_scopes: self
                        .git_scopes
                        .get(path)
                        .expect("draft scopes exactly cover entities")
                        .clone(),
                })
                .collect(),
            dependencies: self.dependencies.iter().copied().collect(),
            references: self.references.to_vec(),
            lineage: self.lineage.iter().copied().collect(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(DraftPlan, DraftPlanWire, "DraftPlan");

impl<'de> Deserialize<'de> for DraftPlan {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DraftPlanWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.entities,
            wire.dependencies,
            wire.references,
            wire.lineage,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ProjectDraftWire {
    base: Option<ProjectRevision>,
    revision: DraftRevision,
    plan: DraftPlan,
}

impl Serialize for ProjectDraft {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        ProjectDraftWire {
            base: self.base,
            revision: self.revision,
            plan: self.plan.clone(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(ProjectDraft, ProjectDraftWire, "ProjectDraft");

impl<'de> Deserialize<'de> for ProjectDraft {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ProjectDraftWire::deserialize(deserializer)?;
        Ok(Self {
            base: wire.base,
            revision: wire.revision,
            plan: wire.plan,
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct PlanningReviewEvidenceWire {
    candidate: CandidateReference,
    decision: ReviewDecision,
}

impl Serialize for PlanningReviewEvidence {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        PlanningReviewEvidenceWire {
            candidate: self.candidate,
            decision: self.decision.clone(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    PlanningReviewEvidence,
    PlanningReviewEvidenceWire,
    "PlanningReviewEvidence"
);

impl<'de> Deserialize<'de> for PlanningReviewEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PlanningReviewEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.candidate, wire.decision).map_err(de::Error::custom)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct ConfirmationPreviewWire {
    candidate: CandidateReference,
    basis: Option<ProjectRevision>,
    affected: Box<[PlanningPath]>,
    blockers: Box<[LivePlanningOwner]>,
}

impl Serialize for ConfirmationPreview {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        ConfirmationPreviewWire {
            candidate: self.candidate,
            basis: self.basis,
            affected: self.affected.clone(),
            blockers: self.blockers.clone(),
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ConfirmationPreview,
    ConfirmationPreviewWire,
    "ConfirmationPreview"
);

impl<'de> Deserialize<'de> for ConfirmationPreview {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ConfirmationPreviewWire::deserialize(deserializer)?;
        if wire.affected.windows(2).any(|pair| pair[0] >= pair[1])
            || wire
                .affected
                .iter()
                .any(|path| path.project() != wire.candidate.project())
            || wire.blockers.windows(2).any(|pair| pair[0] >= pair[1])
            || wire
                .blockers
                .iter()
                .any(|owner| owner.revision().path().project() != wire.candidate.project())
        {
            return Err(de::Error::custom(
                "confirmation preview must be canonical and project-local",
            ));
        }
        Ok(Self {
            candidate: wire.candidate,
            basis: wire.basis,
            affected: wire.affected,
            blockers: wire.blockers,
        })
    }
}

impl Serialize for PlanningReviewPackage {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_bytes(&encode_review_package(self).encode())
    }
}

impl<'de> Deserialize<'de> for PlanningReviewPackage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        let value = Value::decode(&bytes).map_err(de::Error::custom)?;
        let fields = expect_record(&value, REVIEW_PACKAGE_TYPE, 16).map_err(de::Error::custom)?;
        let candidate = decode_candidate_reference(&fields[0]).map_err(de::Error::custom)?;
        decode_review_package(&value, candidate.project(), &CoreLimits::intrinsic_decode())
            .map_err(de::Error::custom)
    }
}

#[cfg(feature = "json-schema")]
impl schemars::JsonSchema for PlanningReviewPackage {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PlanningReviewPackage".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::PlanningReviewPackage").into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        generator.subschema_for::<Vec<u8>>()
    }
}

pub(in crate::planning) fn text(value: impl Into<String>) -> Value {
    Value::Text(value.into())
}

fn record(type_name: &str, fields: Vec<Value>) -> Value {
    Value::Record {
        type_name: type_name.into(),
        fields,
    }
}

fn encode_optional(value: Option<Value>) -> Value {
    Value::Tuple(value.into_iter().collect())
}

fn decode_optional<T>(
    value: &Value,
    decode: impl FnOnce(&Value) -> Result<T>,
) -> Result<Option<T>> {
    match expect_tuple(value, "optional value")? {
        [] => Ok(None),
        [value] => decode(value).map(Some),
        _ => Err(corrupt("optional values must contain zero or one item")),
    }
}

fn expect_record<'value>(
    value: &'value Value,
    expected_type: &str,
    field_count: usize,
) -> Result<&'value [Value]> {
    let Value::Record { type_name, fields } = value else {
        return Err(corrupt(format!("expected {expected_type} record")));
    };
    if type_name != expected_type || fields.len() != field_count {
        return Err(corrupt(format!(
            "{expected_type} record has an unknown type or field shape"
        )));
    }
    Ok(fields)
}

fn expect_tuple<'value>(value: &'value Value, label: &str) -> Result<&'value [Value]> {
    let Value::Tuple(values) = value else {
        return Err(corrupt(format!("{label} must be a canonical tuple")));
    };
    Ok(values)
}

fn expect_text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    let Value::Text(value) = value else {
        return Err(corrupt(format!("{label} must be text")));
    };
    Ok(value)
}

fn expect_u64(value: &Value, label: &str) -> Result<u64> {
    let Value::U64(value) = value else {
        return Err(corrupt(format!("{label} must be an unsigned integer")));
    };
    Ok(*value)
}

fn expect_u32(value: &Value, label: &str) -> Result<u32> {
    u32::try_from(expect_u64(value, label)?)
        .map_err(|_| corrupt(format!("{label} exceeds the unsigned 32-bit range")))
}

fn strict_heading(value: &Value, label: &str) -> Result<Heading> {
    let authored = expect_text(value, label)?;
    let result = Heading::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn strict_markdown(value: &Value, label: &str) -> Result<MarkdownBody> {
    let authored = expect_text(value, label)?;
    let result = MarkdownBody::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn strict_reference_name(value: &Value, label: &str) -> Result<ReferenceName> {
    let authored = expect_text(value, label)?;
    let result = ReferenceName::new(authored).map_err(as_corrupt)?;
    if result.as_str() != authored {
        return Err(corrupt(format!("{label} is not canonically normalized")));
    }
    Ok(result)
}

fn parse_project_path(value: &Value, label: &str) -> Result<ProjectPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_planning_path(value: &Value, label: &str) -> Result<PlanningPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_revision_path(value: &Value, label: &str) -> Result<RevisionPath> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_locator(value: &Value, label: &str) -> Result<RevisionLocator> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn parse_clause(value: &Value, label: &str) -> Result<ClauseNumber> {
    expect_text(value, label)?
        .parse()
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

pub(in crate::planning) fn require_strict_order<T: Copy + Ord>(
    prior: &mut Option<T>,
    current: T,
    label: &str,
) -> Result<()> {
    if prior.is_some_and(|prior| prior >= current) {
        return Err(corrupt(format!(
            "{label} must be strictly sorted and unique"
        )));
    }
    *prior = Some(current);
    Ok(())
}

fn encode_optional_project_revision(revision: Option<ProjectRevision>) -> Value {
    encode_optional(revision.map(|revision| Value::U64(u64::from(revision.get()))))
}

fn decode_optional_project_revision(value: &Value) -> Result<Option<ProjectRevision>> {
    decode_optional(value, |value| {
        ProjectRevision::new(expect_u32(value, "project revision")?).map_err(as_corrupt)
    })
}

pub(crate) fn encode_document(document: &PlanningDocument) -> Value {
    record(
        DOCUMENT_TYPE,
        vec![
            text(document.title().as_str()),
            Value::Tuple(document.sections().iter().map(encode_section).collect()),
        ],
    )
}

fn encode_section(section: &crate::document::DocumentSection) -> Value {
    record(
        SECTION_TYPE,
        vec![
            text(section.heading().as_str()),
            text(section.body().as_str()),
            Value::Tuple(section.children().iter().map(encode_section).collect()),
        ],
    )
}

pub(crate) fn decode_document(value: &Value, limits: &CoreLimits) -> Result<PlanningDocument> {
    let fields = expect_record(value, DOCUMENT_TYPE, 2)?;
    let title = strict_heading(&fields[0], "document title")?;
    let sections = expect_tuple(&fields[1], "document sections")?
        .iter()
        .map(decode_section)
        .collect::<Result<Vec<_>>>()?;
    PlanningDocument::new(title, sections, limits).map_err(as_corrupt)
}

fn decode_section(value: &Value) -> Result<crate::document::DocumentSection> {
    let fields = expect_record(value, SECTION_TYPE, 3)?;
    let heading = strict_heading(&fields[0], "section heading")?;
    let body = strict_markdown(&fields[1], "section body")?;
    let children = expect_tuple(&fields[2], "section children")?
        .iter()
        .map(decode_section)
        .collect::<Result<Vec<_>>>()?;
    Ok(crate::document::DocumentSection::new(
        heading, body, children,
    ))
}

pub(crate) fn encode_draft_plan(plan: &DraftPlan) -> Value {
    record(
        DRAFT_PLAN_TYPE,
        vec![
            text(plan.project.to_string()),
            Value::Tuple(
                plan.entities
                    .iter()
                    .map(|(path, document)| {
                        Value::Tuple(vec![
                            text(path.to_string()),
                            encode_document(document),
                            encode_git_scopes(
                                plan.git_scopes
                                    .get(path)
                                    .expect("draft scopes exactly cover entities"),
                            ),
                        ])
                    })
                    .collect(),
            ),
            Value::Tuple(
                plan.dependencies
                    .iter()
                    .map(|dependency| {
                        record(
                            DRAFT_DEPENDENCY_TYPE,
                            vec![
                                text(dependency.predecessor.to_string()),
                                text(dependency.dependent.to_string()),
                            ],
                        )
                    })
                    .collect(),
            ),
            Value::Tuple(plan.references.iter().map(encode_draft_reference).collect()),
            Value::Tuple(
                plan.lineage
                    .iter()
                    .map(|lineage| {
                        record(
                            DRAFT_LINEAGE_TYPE,
                            vec![
                                encode_lineage_kind(lineage.kind),
                                text(lineage.source.to_string()),
                                text(lineage.target.to_string()),
                            ],
                        )
                    })
                    .collect(),
            ),
        ],
    )
}

pub(crate) fn decode_draft_plan(
    value: &Value,
    expected: ProjectPath,
    limits: &CoreLimits,
) -> Result<DraftPlan> {
    let fields = expect_record(value, DRAFT_PLAN_TYPE, 5)?;
    let project = parse_project_path(&fields[0], "draft project")?;
    if project != expected {
        return Err(corrupt("draft plan belongs to another project"));
    }
    let mut entities = Vec::new();
    let mut prior_path = None;
    for value in expect_tuple(&fields[1], "draft entities")? {
        let pair = expect_tuple(value, "draft entity")?;
        if pair.len() != 3 {
            return Err(corrupt("draft entity has an unknown field shape"));
        }
        let path = parse_planning_path(&pair[0], "draft entity path")?;
        require_strict_order(&mut prior_path, path, "draft entities")?;
        entities.push(
            DraftEntity::scoped(
                path,
                decode_document(&pair[1], limits)?,
                decode_git_scopes(&pair[2])?,
            )
            .map_err(as_corrupt)?,
        );
    }
    let mut dependencies = Vec::new();
    let mut prior_dependency = None;
    for value in expect_tuple(&fields[2], "draft dependencies")? {
        let fields = expect_record(value, DRAFT_DEPENDENCY_TYPE, 2)?;
        let dependency = DraftDependency::new(
            parse_planning_path(&fields[0], "dependency predecessor")?,
            parse_planning_path(&fields[1], "dependency dependent")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior_dependency, dependency, "draft dependencies")?;
        dependencies.push(dependency);
    }
    let mut references = Vec::new();
    let mut prior_reference = None::<ReferenceName>;
    for value in expect_tuple(&fields[3], "draft references")? {
        let reference = decode_draft_reference(value)?;
        if prior_reference
            .as_ref()
            .is_some_and(|prior| prior >= reference.name())
        {
            return Err(corrupt(
                "draft references must be strictly name-sorted and unique",
            ));
        }
        prior_reference = Some(reference.name.clone());
        references.push(reference);
    }
    let mut lineage = Vec::new();
    let mut prior_lineage = None;
    for value in expect_tuple(&fields[4], "draft lineage")? {
        let fields = expect_record(value, DRAFT_LINEAGE_TYPE, 3)?;
        let edge = DraftLineage::new(
            decode_lineage_kind(&fields[0])?,
            parse_planning_path(&fields[1], "lineage source")?,
            parse_planning_path(&fields[2], "lineage target")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior_lineage, edge, "draft lineage")?;
        lineage.push(edge);
    }
    DraftPlan::new(project, entities, dependencies, references, lineage, limits).map_err(as_corrupt)
}

fn encode_selection(selection: &BTreeMap<PlanningPath, RevisionPath>) -> Value {
    Value::Tuple(
        selection
            .iter()
            .map(|(path, revision)| {
                Value::Tuple(vec![text(path.to_string()), text(revision.to_string())])
            })
            .collect(),
    )
}

fn decode_selection(
    value: &Value,
    project: ProjectPath,
) -> Result<BTreeMap<PlanningPath, RevisionPath>> {
    let mut selection = BTreeMap::new();
    let mut prior = None;
    for value in expect_tuple(value, "planning selection")? {
        let pair = expect_tuple(value, "planning selection entry")?;
        if pair.len() != 2 {
            return Err(corrupt("planning selection entry has an unknown shape"));
        }
        let path = parse_planning_path(&pair[0], "selection path")?;
        let revision = parse_revision_path(&pair[1], "selection revision")?;
        require_strict_order(&mut prior, path, "planning selection")?;
        if path.project() != project || revision.path() != path {
            return Err(corrupt("planning selection key and revision disagree"));
        }
        if selection.insert(path, revision).is_some() {
            return Err(corrupt("planning selection contains a duplicate path"));
        }
    }
    Ok(selection)
}

pub(crate) fn encode_dependencies(dependencies: &BTreeSet<crate::model::Dependency>) -> Value {
    Value::Tuple(
        dependencies
            .iter()
            .map(|dependency| {
                record(
                    DEPENDENCY_TYPE,
                    vec![
                        text(dependency.predecessor().to_string()),
                        text(dependency.dependent().to_string()),
                    ],
                )
            })
            .collect(),
    )
}

pub(crate) fn decode_dependencies(value: &Value) -> Result<BTreeSet<crate::model::Dependency>> {
    let mut dependencies = BTreeSet::new();
    let mut prior = None;
    for value in expect_tuple(value, "dependencies")? {
        let fields = expect_record(value, DEPENDENCY_TYPE, 2)?;
        let dependency = crate::model::Dependency::new(
            parse_revision_path(&fields[0], "dependency predecessor")?,
            parse_revision_path(&fields[1], "dependency dependent")?,
        )
        .map_err(as_corrupt)?;
        require_strict_order(&mut prior, dependency, "dependencies")?;
        if !dependencies.insert(dependency) {
            return Err(corrupt("dependencies contain a duplicate"));
        }
    }
    Ok(dependencies)
}

pub(crate) fn encode_named_references(references: &NamedReferenceSet) -> Value {
    Value::Tuple(
        references
            .as_slice()
            .iter()
            .map(|reference| {
                record(
                    NAMED_REFERENCE_TYPE,
                    vec![
                        text(reference.name().as_str()),
                        text(reference.target().to_string()),
                    ],
                )
            })
            .collect(),
    )
}

pub(crate) fn decode_named_references(value: &Value) -> Result<NamedReferenceSet> {
    let mut references = Vec::new();
    for value in expect_tuple(value, "named references")? {
        let fields = expect_record(value, NAMED_REFERENCE_TYPE, 2)?;
        references.push(NamedReference::new(
            strict_reference_name(&fields[0], "reference name")?,
            parse_locator(&fields[1], "reference locator")?,
        ));
    }
    NamedReferenceSet::new(references).map_err(as_corrupt)
}

fn encode_draft_reference(reference: &DraftReference) -> Value {
    record(
        DRAFT_REFERENCE_TYPE,
        vec![
            text(reference.name.as_str()),
            text(reference.target.to_string()),
            text(reference.clause.to_string()),
        ],
    )
}

fn decode_draft_reference(value: &Value) -> Result<DraftReference> {
    let fields = expect_record(value, DRAFT_REFERENCE_TYPE, 3)?;
    Ok(DraftReference::new(
        strict_reference_name(&fields[0], "draft reference name")?,
        parse_planning_path(&fields[1], "draft reference target")?,
        parse_clause(&fields[2], "draft reference clause")?,
    ))
}

pub(crate) fn encode_lineage(lineage: &BTreeSet<Lineage>) -> Value {
    Value::Tuple(lineage.iter().map(encode_lineage_edge).collect())
}

fn encode_lineage_edge(lineage: &Lineage) -> Value {
    record(
        LINEAGE_TYPE,
        vec![
            encode_lineage_kind(lineage.kind()),
            text(lineage.source().to_string()),
            text(lineage.target().to_string()),
            Value::U64(u64::from(lineage.established_in().get())),
        ],
    )
}

pub(crate) fn decode_lineage(value: &Value) -> Result<BTreeSet<Lineage>> {
    let mut lineage = BTreeSet::new();
    let mut prior = None;
    for value in expect_tuple(value, "lineage")? {
        let edge = decode_lineage_edge(value)?;
        require_strict_order(&mut prior, edge, "lineage")?;
        if !lineage.insert(edge) {
            return Err(corrupt("lineage contains a duplicate edge"));
        }
    }
    validate_lineage_dag(&lineage).map_err(as_corrupt)?;
    Ok(lineage)
}

fn decode_lineage_edge(value: &Value) -> Result<Lineage> {
    let fields = expect_record(value, LINEAGE_TYPE, 4)?;
    Lineage::new(
        decode_lineage_kind(&fields[0])?,
        parse_revision_path(&fields[1], "lineage source")?,
        parse_revision_path(&fields[2], "lineage target")?,
        ProjectRevision::new(expect_u32(&fields[3], "lineage generation")?).map_err(as_corrupt)?,
    )
    .map_err(as_corrupt)
}

fn encode_lineage_kind(kind: LineageKind) -> Value {
    let variant = match kind {
        LineageKind::Supersedes => 0,
        LineageKind::Reopens => 1,
        LineageKind::Remediates => 2,
        LineageKind::SplitFrom => 3,
        LineageKind::MergedFrom => 4,
    };
    Value::Enum {
        type_name: "pisct.core.v3.lineage_kind".into(),
        variant,
    }
}

fn decode_lineage_kind(value: &Value) -> Result<LineageKind> {
    let Value::Enum { type_name, variant } = value else {
        return Err(corrupt("lineage kind must be a canonical enum"));
    };
    if type_name != "pisct.core.v3.lineage_kind" {
        return Err(corrupt("lineage kind has an unknown type"));
    }
    match variant {
        0 => Ok(LineageKind::Supersedes),
        1 => Ok(LineageKind::Reopens),
        2 => Ok(LineageKind::Remediates),
        3 => Ok(LineageKind::SplitFrom),
        4 => Ok(LineageKind::MergedFrom),
        _ => Err(corrupt("lineage kind has an unknown variant")),
    }
}

fn encode_candidate_reference(reference: CandidateReference) -> Value {
    record(
        CANDIDATE_REFERENCE_TYPE,
        vec![
            text(reference.project().to_string()),
            Value::U64(u64::from(reference.revision().get())),
        ],
    )
}

fn decode_candidate_reference(value: &Value) -> Result<CandidateReference> {
    let fields = expect_record(value, CANDIDATE_REFERENCE_TYPE, 2)?;
    Ok(CandidateReference::new(
        parse_project_path(&fields[0], "candidate project")?,
        ProjectRevision::new(expect_u32(&fields[1], "candidate revision")?).map_err(as_corrupt)?,
    ))
}

fn encode_candidate_delta(delta: &CandidateDelta) -> Value {
    record(
        CANDIDATE_DELTA_TYPE,
        vec![
            encode_revision_list(&delta.added),
            encode_revision_list(&delta.revised),
            encode_revision_list(&delta.removed),
            Value::Tuple(
                delta
                    .affected
                    .iter()
                    .map(|path| text(path.to_string()))
                    .collect(),
            ),
        ],
    )
}

fn decode_candidate_delta(value: &Value, project: ProjectPath) -> Result<CandidateDelta> {
    let fields = expect_record(value, CANDIDATE_DELTA_TYPE, 4)?;
    let added = decode_revision_list(&fields[0], project, "added revisions")?;
    let revised = decode_revision_list(&fields[1], project, "revised revisions")?;
    let removed = decode_revision_list(&fields[2], project, "removed revisions")?;
    let mut affected = Vec::new();
    let mut prior = None;
    for value in expect_tuple(&fields[3], "affected paths")? {
        let path = parse_planning_path(value, "affected path")?;
        require_strict_order(&mut prior, path, "affected paths")?;
        if path.project() != project {
            return Err(corrupt("affected path crosses project boundaries"));
        }
        affected.push(path);
    }
    let categories = added
        .iter()
        .chain(&revised)
        .chain(&removed)
        .map(|revision| revision.path())
        .collect::<Vec<_>>();
    if categories
        .iter()
        .enumerate()
        .any(|(index, path)| categories[index + 1..].contains(path))
    {
        return Err(corrupt(
            "candidate delta path appears in more than one change category",
        ));
    }
    Ok(CandidateDelta {
        added: added.into_boxed_slice(),
        revised: revised.into_boxed_slice(),
        removed: removed.into_boxed_slice(),
        affected: affected.into_boxed_slice(),
    })
}

fn encode_revision_list(revisions: &[RevisionPath]) -> Value {
    Value::Tuple(
        revisions
            .iter()
            .map(|revision| text(revision.to_string()))
            .collect(),
    )
}

fn decode_revision_list(
    value: &Value,
    project: ProjectPath,
    label: &str,
) -> Result<Vec<RevisionPath>> {
    let mut revisions = Vec::new();
    let mut prior = None;
    for value in expect_tuple(value, label)? {
        let revision = parse_revision_path(value, label)?;
        require_strict_order(&mut prior, revision, label)?;
        if revision.path().project() != project {
            return Err(corrupt(format!("{label} cross project boundaries")));
        }
        revisions.push(revision);
    }
    Ok(revisions)
}

pub(in crate::planning) fn encode_expanded_reference(reference: &ExpandedReference) -> Value {
    record(
        EXPANDED_REFERENCE_TYPE,
        vec![
            text(reference.name.as_str()),
            text(reference.target.to_string()),
            text(reference.heading.as_str()),
            text(reference.body.as_str()),
        ],
    )
}

fn decode_expanded_reference(value: &Value) -> Result<ExpandedReference> {
    let fields = expect_record(value, EXPANDED_REFERENCE_TYPE, 4)?;
    Ok(ExpandedReference {
        name: strict_reference_name(&fields[0], "expanded reference name")?,
        target: parse_locator(&fields[1], "expanded reference target")?,
        heading: strict_heading(&fields[2], "expanded reference heading")?,
        body: strict_markdown(&fields[3], "expanded reference body")?,
    })
}

pub(in crate::planning) fn encode_review_package(package: &PlanningReviewPackage) -> Value {
    record(
        REVIEW_PACKAGE_TYPE,
        vec![
            encode_candidate_reference(package.candidate),
            encode_optional_project_revision(package.basis),
            encode_candidate_delta(&package.delta),
            encode_package_documents(&package.before_documents),
            encode_package_documents(&package.documents),
            encode_package_git_scopes(&package.before_git_scopes),
            encode_package_git_scopes(&package.git_scopes),
            encode_dependencies(&package.before_dependencies.iter().copied().collect()),
            encode_dependencies(&package.dependencies.iter().copied().collect()),
            encode_lineage(&package.before_lineage.iter().copied().collect()),
            encode_lineage(&package.lineage.iter().copied().collect()),
            encode_expanded_references(&package.before_references),
            encode_expanded_references(&package.references),
            encode_source_basis(&package.before_source_basis),
            encode_source_basis(&package.source_basis),
            encode_live_owners(&package.active_conflicts),
        ],
    )
}

fn encode_live_owners(owners: &[LivePlanningOwner]) -> Value {
    Value::Tuple(
        owners
            .iter()
            .map(|owner| {
                let bytes = serde_json::to_vec(owner)
                    .expect("validated live-owner serialization is infallible");
                Value::Bytes(bytes)
            })
            .collect(),
    )
}

pub(in crate::planning) fn encode_git_scopes(scopes: &[GitScope]) -> Value {
    Value::Bytes(
        serde_json::to_vec(scopes).expect("validated Git-scope serialization is infallible"),
    )
}

fn decode_git_scopes(value: &Value) -> Result<Vec<GitScope>> {
    let Value::Bytes(bytes) = value else {
        return Err(corrupt("Git scopes are not canonical bytes"));
    };
    let scopes = serde_json::from_slice::<Vec<GitScope>>(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "Git scopes are malformed",
            error,
        )
    })?;
    let normalized = normalize_scopes(scopes.clone()).map_err(as_corrupt)?;
    if normalized.as_ref() != scopes {
        return Err(corrupt("Git scopes are not canonically sorted"));
    }
    Ok(scopes)
}

pub(in crate::planning) fn encode_source_basis(basis: &SourceBasis) -> Value {
    Value::Bytes(
        serde_json::to_vec(basis).expect("validated source-basis serialization is infallible"),
    )
}

fn decode_source_basis(value: &Value) -> Result<SourceBasis> {
    let Value::Bytes(bytes) = value else {
        return Err(corrupt("source basis is not canonical bytes"));
    };
    serde_json::from_slice(bytes).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "source basis is malformed",
            error,
        )
    })
}

fn encode_package_git_scopes(scopes: &[(RevisionPath, Box<[GitScope]>)]) -> Value {
    Value::Tuple(
        scopes
            .iter()
            .map(|(revision, scopes)| {
                Value::Tuple(vec![text(revision.to_string()), encode_git_scopes(scopes)])
            })
            .collect(),
    )
}

fn decode_package_git_scopes(
    value: &Value,
    project: ProjectPath,
) -> Result<Vec<(RevisionPath, Box<[GitScope]>)>> {
    let mut scopes = Vec::new();
    let mut prior = None;
    for value in expect_tuple(value, "planning-review Git scopes")? {
        let pair = expect_tuple(value, "planning-review Git-scope entry")?;
        if pair.len() != 2 {
            return Err(corrupt(
                "planning-review Git-scope entry has an unknown shape",
            ));
        }
        let revision = parse_revision_path(&pair[0], "planning-review Git-scope revision")?;
        require_strict_order(&mut prior, revision, "planning-review Git-scope revisions")?;
        if revision.path().project() != project {
            return Err(corrupt(
                "planning-review Git scopes cross project boundaries",
            ));
        }
        scopes.push((revision, decode_git_scopes(&pair[1])?.into_boxed_slice()));
    }
    Ok(scopes)
}

fn encode_candidate_git_scopes(scopes: &BTreeMap<PlanningPath, Box<[GitScope]>>) -> Value {
    Value::Tuple(
        scopes
            .iter()
            .map(|(path, scopes)| {
                Value::Tuple(vec![text(path.to_string()), encode_git_scopes(scopes)])
            })
            .collect(),
    )
}

fn decode_candidate_git_scopes(
    value: &Value,
    project: ProjectPath,
) -> Result<BTreeMap<PlanningPath, Box<[GitScope]>>> {
    let mut scopes = BTreeMap::new();
    let mut prior = None;
    for value in expect_tuple(value, "candidate Git scopes")? {
        let pair = expect_tuple(value, "candidate Git-scope entry")?;
        if pair.len() != 2 {
            return Err(corrupt("candidate Git-scope entry has an unknown shape"));
        }
        let path = parse_planning_path(&pair[0], "candidate Git-scope path")?;
        require_strict_order(&mut prior, path, "candidate Git-scope paths")?;
        if path.project() != project {
            return Err(corrupt("candidate Git scopes cross project boundaries"));
        }
        scopes.insert(path, decode_git_scopes(&pair[1])?.into_boxed_slice());
    }
    validate_project_scope_partition(scopes.values().flat_map(|values| values.iter()))
        .map_err(as_corrupt)?;
    Ok(scopes)
}

fn encode_package_documents(documents: &[(RevisionPath, PlanningDocument)]) -> Value {
    Value::Tuple(
        documents
            .iter()
            .map(|(revision, document)| {
                Value::Tuple(vec![text(revision.to_string()), encode_document(document)])
            })
            .collect(),
    )
}

fn encode_expanded_references(references: &[ExpandedReference]) -> Value {
    Value::Tuple(references.iter().map(encode_expanded_reference).collect())
}

fn decode_review_package(
    value: &Value,
    project: ProjectPath,
    limits: &CoreLimits,
) -> Result<PlanningReviewPackage> {
    let fields = expect_record(value, REVIEW_PACKAGE_TYPE, 16)?;
    let candidate = decode_candidate_reference(&fields[0])?;
    if candidate.project() != project {
        return Err(corrupt("review package crosses project boundaries"));
    }
    let basis = decode_optional_project_revision(&fields[1])?;
    let delta = decode_candidate_delta(&fields[2], project)?;
    let before_documents = decode_package_documents(&fields[3], project, limits)?;
    let documents = decode_package_documents(&fields[4], project, limits)?;
    let before_git_scopes = decode_package_git_scopes(&fields[5], project)?;
    let git_scopes = decode_package_git_scopes(&fields[6], project)?;
    let before_dependencies = decode_dependencies(&fields[7])?
        .into_iter()
        .collect::<Vec<_>>();
    let dependencies = decode_dependencies(&fields[8])?
        .into_iter()
        .collect::<Vec<_>>();
    let before_lineage = decode_lineage(&fields[9])?.into_iter().collect::<Vec<_>>();
    let lineage = decode_lineage(&fields[10])?.into_iter().collect::<Vec<_>>();
    let before_references = decode_expanded_references(&fields[11])?;
    let references = decode_expanded_references(&fields[12])?;
    let before_source_basis = decode_source_basis(&fields[13])?;
    let source_basis = decode_source_basis(&fields[14])?;
    let active_conflicts = decode_live_owners(&fields[15], project)?;
    let package = PlanningReviewPackage {
        candidate,
        basis,
        delta,
        before_documents: before_documents.into_boxed_slice(),
        documents: documents.into_boxed_slice(),
        before_git_scopes: before_git_scopes.into_boxed_slice(),
        git_scopes: git_scopes.into_boxed_slice(),
        before_dependencies: before_dependencies.into_boxed_slice(),
        dependencies: dependencies.into_boxed_slice(),
        before_lineage: before_lineage.into_boxed_slice(),
        lineage: lineage.into_boxed_slice(),
        before_references: before_references.into_boxed_slice(),
        references: references.into_boxed_slice(),
        before_source_basis,
        source_basis,
        active_conflicts: active_conflicts.into_boxed_slice(),
    };
    validate_review_package_context(&package)?;
    if review_package_bytes(&package) > limits.max_review_package_bytes() {
        return Err(corrupt(
            "persisted review package exceeds its storage limit",
        ));
    }
    Ok(package)
}

pub(in crate::planning) fn validate_review_package_context(
    package: &PlanningReviewPackage,
) -> Result<()> {
    let project = package.candidate().project();
    if package
        .basis()
        .is_some_and(|basis| basis >= package.candidate().revision())
        || !lineage_is_contextually_valid(
            package.before_lineage(),
            project,
            package.basis().map(ProjectRevision::get),
        )
        || !lineage_is_contextually_valid(
            package.lineage(),
            project,
            Some(package.candidate().revision().get()),
        )
        || package
            .before_lineage()
            .iter()
            .any(|edge| !package.lineage().contains(edge))
        || package.lineage().iter().any(|edge| {
            !package.before_lineage().contains(edge)
                && edge.established_in() != package.candidate().revision()
        })
    {
        return Err(corrupt(
            "planning review package lineage is noncanonical, future, cyclic, or temporally inconsistent",
        ));
    }

    let documents = package
        .before_documents()
        .iter()
        .chain(package.documents())
        .map(|(revision, _)| *revision)
        .collect::<BTreeSet<_>>();
    if package
        .before_dependencies()
        .iter()
        .chain(package.dependencies())
        .any(|edge| {
            !documents.contains(&edge.predecessor()) || !documents.contains(&edge.dependent())
        })
        || !revision_graph_is_acyclic(
            package
                .before_dependencies()
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        )
        || !revision_graph_is_acyclic(
            package
                .dependencies()
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        )
        || package
            .before_lineage()
            .iter()
            .chain(package.lineage())
            .any(|edge| !documents.contains(&edge.source()) || !documents.contains(&edge.target()))
    {
        return Err(corrupt(
            "planning review package relations require included immutable endpoint documents",
        ));
    }

    for (entries, basis, label) in [
        (
            package.before_git_scopes(),
            package.before_source_basis(),
            "prior",
        ),
        (package.git_scopes(), package.source_basis(), "candidate"),
    ] {
        let mut scopes = entries
            .iter()
            .flat_map(|(_, scopes)| scopes.iter().cloned())
            .collect::<Vec<_>>();
        scopes.sort();
        if !basis.scopes().eq(scopes.iter()) {
            return Err(corrupt(format!(
                "planning review package {label} source basis does not exactly cover its Git scopes"
            )));
        }
    }
    Ok(())
}

fn decode_live_owners(value: &Value, project: ProjectPath) -> Result<Vec<LivePlanningOwner>> {
    let mut owners = Vec::new();
    for value in expect_tuple(value, "planning-review active conflicts")? {
        let Value::Bytes(bytes) = value else {
            return Err(corrupt(
                "planning-review active conflict is not canonical bytes",
            ));
        };
        let owner = serde_json::from_slice::<LivePlanningOwner>(bytes).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Decode,
                "planning-review active conflict is malformed",
                error,
            )
        })?;
        if owners.last().is_some_and(|prior| prior >= &owner) {
            return Err(corrupt(
                "planning-review active conflicts are not strictly sorted and unique",
            ));
        }
        owners.push(owner);
    }
    validate_live_owners(&owners, project).map_err(|error| {
        CoreError::with_source(
            ErrorKind::CorruptState,
            Phase::Decode,
            "planning-review active conflicts violate persisted invariants",
            error,
        )
    })?;
    Ok(owners)
}

fn decode_package_documents(
    value: &Value,
    project: ProjectPath,
    limits: &CoreLimits,
) -> Result<Vec<(RevisionPath, PlanningDocument)>> {
    let mut documents = Vec::new();
    let mut prior_revision = None;
    for value in expect_tuple(value, "review package documents")? {
        let pair = expect_tuple(value, "review package document")?;
        if pair.len() != 2 {
            return Err(corrupt("review package document has an unknown shape"));
        }
        let revision = parse_revision_path(&pair[0], "review package revision")?;
        require_strict_order(&mut prior_revision, revision, "review package documents")?;
        if revision.path().project() != project {
            return Err(corrupt(
                "review package document crosses project boundaries",
            ));
        }
        documents.push((revision, decode_document(&pair[1], limits)?));
    }
    Ok(documents)
}

fn decode_expanded_references(value: &Value) -> Result<Vec<ExpandedReference>> {
    let mut references = Vec::new();
    let mut prior_name = None::<ReferenceName>;
    for value in expect_tuple(value, "expanded references")? {
        let reference = decode_expanded_reference(value)?;
        if prior_name
            .as_ref()
            .is_some_and(|prior| prior >= reference.name())
        {
            return Err(corrupt(
                "expanded references must be strictly name-sorted and unique",
            ));
        }
        prior_name = Some(reference.name.clone());
        references.push(reference);
    }
    Ok(references)
}

pub(crate) fn encode_frozen_candidate(candidate: &PlanningCandidate) -> Value {
    record(
        FROZEN_CANDIDATE_TYPE,
        vec![
            encode_candidate_reference(candidate.reference),
            encode_optional_project_revision(candidate.basis),
            Value::U64(candidate.source_draft_revision.get()),
            encode_selection(&candidate.selection),
            encode_candidate_git_scopes(&candidate.git_scopes),
            encode_source_basis(&candidate.before_source_basis),
            encode_source_basis(&candidate.source_basis),
            encode_dependencies(&candidate.dependencies),
            encode_named_references(&candidate.references),
            encode_lineage(&candidate.lineage),
            encode_candidate_delta(&candidate.delta),
            encode_review_package(&candidate.package),
        ],
    )
}

pub(crate) fn decode_frozen_candidate(
    value: &Value,
    project: ProjectPath,
    documents: &BTreeMap<RevisionPath, PlanningDocument>,
    limits: &CoreLimits,
) -> Result<PlanningCandidate> {
    let fields = expect_record(value, FROZEN_CANDIDATE_TYPE, 12)?;
    let candidate = PlanningCandidate {
        reference: decode_candidate_reference(&fields[0])?,
        basis: decode_optional_project_revision(&fields[1])?,
        source_draft_revision: DraftRevision::new(expect_u64(
            &fields[2],
            "candidate source draft revision",
        )?)
        .map_err(as_corrupt)?,
        selection: decode_selection(&fields[3], project)?,
        git_scopes: decode_candidate_git_scopes(&fields[4], project)?,
        before_source_basis: decode_source_basis(&fields[5])?,
        source_basis: decode_source_basis(&fields[6])?,
        dependencies: decode_dependencies(&fields[7])?,
        references: decode_named_references(&fields[8])?,
        lineage: decode_lineage(&fields[9])?,
        delta: decode_candidate_delta(&fields[10], project)?,
        package: decode_review_package(&fields[11], project, limits)?,
        reviews: Vec::new(),
    };
    validate_candidate(&candidate, documents, limits)?;
    if encode_frozen_candidate(&candidate) != *value {
        return Err(corrupt("frozen candidate is not canonically encoded"));
    }
    Ok(candidate)
}
