//! Immutable compiled-program representation and defensive validation.

use crate::{DecodeError, Digest, Value, ValueType};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::sync::{Mutex, OnceLock};

type CachedDescriptor = Result<&'static ProgramDescriptor, ProgramError>;

static DESCRIPTORS: OnceLock<Mutex<BTreeMap<std::any::TypeId, CachedDescriptor>>> = OnceLock::new();
const MAX_STATIC_DEPTH: usize = 128;

/// Stable source-identity-derived relation identity.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RelationId(u64);

impl RelationId {
    /// Construct an identity emitted by the program macro.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Return the stable numeric identity.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Stable source-identity-derived rule identity.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RuleId(u64);

impl RuleId {
    /// Construct an identity emitted by the program macro.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Return the stable numeric identity.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Whether a relation is supplied by the host or derived by rules.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RelationKind {
    /// Host-owned facts.
    Input,
    /// Engine-owned facts.
    Derived,
}

/// A supported aggregate over distinct visible tuples.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Aggregate {
    /// Number of contributing tuples, returned as `u64`.
    Count,
    /// Least contributing value.
    Min,
    /// Greatest contributing value.
    Max,
    /// Checked integer sum.
    Sum,
}

/// A pure comparison in a rule body.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Comparison {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}

/// Binary-embedded closed value schema emitted by [`crate::program!`].
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticValueType {
    Bool,
    I64,
    U64,
    Text,
    Bytes,
    Tuple(&'static [StaticValueType]),
    Newtype {
        name: &'static str,
        inner: &'static StaticValueType,
    },
    Record {
        name: &'static str,
        fields: &'static [StaticTypeField],
    },
    Enum {
        name: &'static str,
        variants: &'static [&'static str],
    },
}

/// Binary-embedded record schema field.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticTypeField {
    pub name: &'static str,
    pub value_type: StaticValueType,
}

/// Binary-embedded canonical constant.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    Text(&'static str),
    Bytes(&'static [u8]),
    Tuple(&'static [StaticValue]),
    Newtype {
        type_name: &'static str,
        value: &'static StaticValue,
    },
    Record {
        type_name: &'static str,
        fields: &'static [StaticValue],
    },
    Enum {
        type_name: &'static str,
        variant: u16,
    },
}

/// Binary-embedded lowered term.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticTerm {
    Variable(u16),
    Wildcard,
    Constant(StaticValue),
    Aggregate(Aggregate, u16),
}

/// Binary-embedded relation atom.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticAtom {
    pub relation: RelationId,
    pub terms: &'static [StaticTerm],
}

/// Binary-embedded body literal.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticLiteral {
    Positive(StaticAtom),
    Negative(StaticAtom),
    Compare {
        left: StaticTerm,
        comparison: Comparison,
        right: StaticTerm,
    },
}

/// Binary-embedded custom type declaration.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticType {
    pub identity: &'static str,
    pub value_type: StaticValueType,
}

/// Binary-embedded relation field.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticField {
    pub name: &'static str,
    pub value_type: StaticValueType,
}

/// Binary-embedded relation declaration.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticRelation {
    pub id: RelationId,
    pub identity: &'static str,
    pub name: &'static str,
    pub kind: RelationKind,
    pub fields: &'static [StaticField],
}

/// Binary-embedded rule declaration.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticRule {
    pub id: RuleId,
    pub identity: &'static str,
    pub name: &'static str,
    pub head: StaticAtom,
    pub body: &'static [StaticLiteral],
    pub stratum: u16,
}

/// Complete const-capable program image embedded in the downstream binary.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticProgram {
    pub identity: &'static str,
    pub types: &'static [StaticType],
    pub relations: &'static [StaticRelation],
    pub rules: &'static [StaticRule],
    pub strata: &'static [&'static [RuleId]],
}

/// Closed lowered term form.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TermImage {
    /// A program-local variable index.
    Variable(u16),
    /// An ignored atom column.
    Wildcard,
    /// A closed canonical constant.
    Constant(Value),
    /// An aggregate applied to a bound variable in a rule head.
    Aggregate(Aggregate, u16),
}

/// Lowered relation atom.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AtomImage {
    /// Relation referenced by the atom.
    pub relation: RelationId,
    /// One term per relation field.
    pub terms: Vec<TermImage>,
}

/// Lowered body literal.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum LiteralImage {
    /// A positive relation match.
    Positive(AtomImage),
    /// Absence of a matching relation row.
    Negative(AtomImage),
    /// A comparison between bound terms.
    Compare {
        /// Left operand.
        left: TermImage,
        /// Comparison operation.
        comparison: Comparison,
        /// Right operand.
        right: TermImage,
    },
}

/// Lowered field declaration.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FieldImage {
    /// Stable source-level field name.
    pub name: String,
    /// Exact admitted value schema.
    pub value_type: ValueType,
}

/// Lowered relation declaration.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RelationImage {
    /// Stable relation identity.
    pub id: RelationId,
    /// Fully qualified source identity.
    pub identity: String,
    /// Generated Rust type name.
    pub name: String,
    /// Ownership kind.
    pub kind: RelationKind,
    /// Declaration-ordered fields.
    pub fields: Vec<FieldImage>,
}

/// Lowered rule declaration.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RuleImage {
    /// Stable rule identity.
    pub id: RuleId,
    /// Fully qualified source identity.
    pub identity: String,
    /// Source-level rule name.
    pub name: String,
    /// Derived relation head.
    pub head: AtomImage,
    /// Ordered body literals.
    pub body: Vec<LiteralImage>,
    /// Macro-computed evaluation stratum.
    pub stratum: u16,
}

/// Lowered macro-declared value type.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TypeImage {
    /// Fully qualified stable type identity.
    pub identity: String,
    /// Exact closed schema.
    pub value_type: ValueType,
}

/// Complete immutable output of the whole-program macro.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramImage {
    /// Stable source-level program identity.
    pub identity: String,
    /// Closed custom types.
    pub types: Vec<TypeImage>,
    /// All relation declarations.
    pub relations: Vec<RelationImage>,
    /// All rules.
    pub rules: Vec<RuleImage>,
    /// Rule identities grouped in evaluation order.
    pub strata: Vec<Vec<RuleId>>,
}

impl StaticProgram {
    fn lower_image(&self) -> Result<ProgramImage, ProgramError> {
        let mut active_types = BTreeSet::new();
        let mut active_values = BTreeSet::new();
        Ok(ProgramImage {
            identity: self.identity.to_owned(),
            types: self
                .types
                .iter()
                .map(|item| {
                    Ok(TypeImage {
                        identity: item.identity.to_owned(),
                        value_type: item.value_type.lower_type(&mut active_types, 0)?,
                    })
                })
                .collect::<Result<_, ProgramError>>()?,
            relations: self
                .relations
                .iter()
                .map(|relation| {
                    Ok(RelationImage {
                        id: relation.id,
                        identity: relation.identity.to_owned(),
                        name: relation.name.to_owned(),
                        kind: relation.kind,
                        fields: relation
                            .fields
                            .iter()
                            .map(|field| {
                                Ok(FieldImage {
                                    name: field.name.to_owned(),
                                    value_type: field
                                        .value_type
                                        .lower_type(&mut active_types, 0)?,
                                })
                            })
                            .collect::<Result<_, ProgramError>>()?,
                    })
                })
                .collect::<Result<_, ProgramError>>()?,
            rules: self
                .rules
                .iter()
                .map(|rule| rule.lower_rule(&mut active_values))
                .collect::<Result<_, ProgramError>>()?,
            strata: self.strata.iter().map(|items| items.to_vec()).collect(),
        })
    }
}

impl StaticValueType {
    fn lower_type(
        &self,
        active: &mut BTreeSet<usize>,
        depth: usize,
    ) -> Result<ValueType, ProgramError> {
        let address = std::ptr::from_ref(self).addr();
        if depth >= MAX_STATIC_DEPTH || !active.insert(address) {
            return Err(ProgramError::new(
                "compiled value schema is cyclic or excessively nested",
            ));
        }
        let result = (|| {
            Ok(match self {
                Self::Bool => ValueType::Bool,
                Self::I64 => ValueType::I64,
                Self::U64 => ValueType::U64,
                Self::Text => ValueType::Text,
                Self::Bytes => ValueType::Bytes,
                Self::Tuple(values) => ValueType::Tuple(
                    values
                        .iter()
                        .map(|value| value.lower_type(active, depth + 1))
                        .collect::<Result<_, ProgramError>>()?,
                ),
                Self::Newtype { name, inner } => ValueType::Newtype {
                    name: (*name).to_owned(),
                    inner: Box::new(inner.lower_type(active, depth + 1)?),
                },
                Self::Record { name, fields } => ValueType::Record {
                    name: (*name).to_owned(),
                    fields: fields
                        .iter()
                        .map(|field| {
                            Ok((
                                field.name.to_owned(),
                                field.value_type.lower_type(active, depth + 1)?,
                            ))
                        })
                        .collect::<Result<_, ProgramError>>()?,
                },
                Self::Enum { name, variants } => ValueType::Enum {
                    name: (*name).to_owned(),
                    variants: variants
                        .iter()
                        .map(|variant| (*variant).to_owned())
                        .collect(),
                },
            })
        })();
        active.remove(&address);
        result
    }
}

impl StaticValue {
    fn lower_value(
        &self,
        active: &mut BTreeSet<usize>,
        depth: usize,
    ) -> Result<Value, ProgramError> {
        let address = std::ptr::from_ref(self).addr();
        if depth >= MAX_STATIC_DEPTH || !active.insert(address) {
            return Err(ProgramError::new(
                "compiled constant is cyclic or excessively nested",
            ));
        }
        let result = (|| {
            Ok(match self {
                Self::Bool(value) => Value::Bool(*value),
                Self::I64(value) => Value::I64(*value),
                Self::U64(value) => Value::U64(*value),
                Self::Text(value) => Value::Text((*value).to_owned()),
                Self::Bytes(value) => Value::Bytes(value.to_vec()),
                Self::Tuple(values) => Value::Tuple(
                    values
                        .iter()
                        .map(|value| value.lower_value(active, depth + 1))
                        .collect::<Result<_, ProgramError>>()?,
                ),
                Self::Newtype { type_name, value } => Value::Newtype {
                    type_name: (*type_name).to_owned(),
                    value: Box::new(value.lower_value(active, depth + 1)?),
                },
                Self::Record { type_name, fields } => Value::Record {
                    type_name: (*type_name).to_owned(),
                    fields: fields
                        .iter()
                        .map(|value| value.lower_value(active, depth + 1))
                        .collect::<Result<_, ProgramError>>()?,
                },
                Self::Enum { type_name, variant } => Value::Enum {
                    type_name: (*type_name).to_owned(),
                    variant: *variant,
                },
            })
        })();
        active.remove(&address);
        result
    }
}

impl StaticTerm {
    fn lower_term(&self, active: &mut BTreeSet<usize>) -> Result<TermImage, ProgramError> {
        match self {
            Self::Variable(value) => Ok(TermImage::Variable(*value)),
            Self::Wildcard => Ok(TermImage::Wildcard),
            Self::Constant(value) => Ok(TermImage::Constant(value.lower_value(active, 0)?)),
            Self::Aggregate(aggregate, variable) => Ok(TermImage::Aggregate(*aggregate, *variable)),
        }
    }
}

impl StaticAtom {
    fn lower_atom(&self, active: &mut BTreeSet<usize>) -> Result<AtomImage, ProgramError> {
        Ok(AtomImage {
            relation: self.relation,
            terms: self
                .terms
                .iter()
                .map(|term| term.lower_term(active))
                .collect::<Result<_, ProgramError>>()?,
        })
    }
}

impl StaticLiteral {
    fn lower_literal(&self, active: &mut BTreeSet<usize>) -> Result<LiteralImage, ProgramError> {
        match self {
            Self::Positive(atom) => Ok(LiteralImage::Positive(atom.lower_atom(active)?)),
            Self::Negative(atom) => Ok(LiteralImage::Negative(atom.lower_atom(active)?)),
            Self::Compare {
                left,
                comparison,
                right,
            } => Ok(LiteralImage::Compare {
                left: left.lower_term(active)?,
                comparison: *comparison,
                right: right.lower_term(active)?,
            }),
        }
    }
}

impl StaticRule {
    fn lower_rule(&self, active: &mut BTreeSet<usize>) -> Result<RuleImage, ProgramError> {
        Ok(RuleImage {
            id: self.id,
            identity: self.identity.to_owned(),
            name: self.name.to_owned(),
            head: self.head.lower_atom(active)?,
            body: self
                .body
                .iter()
                .map(|literal| literal.lower_literal(active))
                .collect::<Result<_, ProgramError>>()?,
            stratum: self.stratum,
        })
    }
}

/// Validated immutable program metadata shared by all machine instances.
#[derive(Debug, Eq, PartialEq)]
pub struct ProgramDescriptor {
    image: ProgramImage,
    digest: Digest,
    relation_slots: BTreeMap<RelationId, usize>,
    rule_slots: BTreeMap<RuleId, usize>,
    dependencies: BTreeMap<RelationId, Vec<RelationId>>,
    dependents: BTreeMap<RelationId, Vec<RelationId>>,
}

impl ProgramDescriptor {
    /// Validate a macro-produced program image.
    ///
    /// The procedural macro performs the same checks at compile time. This
    /// boundary is retained so a macro defect fails closed before evaluation.
    fn from_image(image: ProgramImage) -> Result<Self, ProgramError> {
        validate_declarations(&image)?;
        validate_rules(&image)?;
        let (dependencies, dependents) = dependency_graph(&image);
        validate_strata(&image, &dependencies)?;
        let digest = digest_image(&image);
        let relation_slots = image
            .relations
            .iter()
            .enumerate()
            .map(|(slot, relation)| (relation.id, slot))
            .collect();
        let rule_slots = image
            .rules
            .iter()
            .enumerate()
            .map(|(slot, rule)| (rule.id, slot))
            .collect();
        Ok(Self {
            image,
            digest,
            relation_slots,
            rule_slots,
            dependencies,
            dependents,
        })
    }

    /// Borrow the canonical lowered program.
    #[must_use]
    pub fn image(&self) -> &ProgramImage {
        &self.image
    }

    /// Stable digest of all semantic declarations and rules.
    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    /// Resolve a relation descriptor by identity.
    #[must_use]
    pub fn relation(&self, id: RelationId) -> Option<&RelationImage> {
        self.relation_slots
            .get(&id)
            .and_then(|slot| self.image.relations.get(*slot))
    }

    /// Resolve a rule descriptor by identity.
    #[must_use]
    pub fn rule(&self, id: RuleId) -> Option<&RuleImage> {
        self.rule_slots
            .get(&id)
            .and_then(|slot| self.image.rules.get(*slot))
    }

    /// Relations read directly by this relation's rules.
    #[must_use]
    pub fn dependencies(&self, id: RelationId) -> &[RelationId] {
        self.dependencies.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Relations whose rules directly read this relation.
    #[must_use]
    pub fn dependents(&self, id: RelationId) -> &[RelationId] {
        self.dependents.get(&id).map_or(&[], Vec::as_slice)
    }
}

/// A binary-embedded state program.
///
/// [`crate::program!`] is the supported implementation path. The associated
/// image is const-only, so even a manual implementation cannot load or replace
/// rules at runtime.
#[doc(hidden)]
pub trait Program: 'static {
    /// Complete program data embedded in the downstream binary.
    const IMAGE: &'static StaticProgram;
}

pub(crate) fn descriptor_for<P: Program>() -> Result<&'static ProgramDescriptor, ProgramError> {
    let cache = DESCRIPTORS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let marker = std::any::TypeId::of::<P>();
    if let Some(cached) = cache.get(&marker) {
        return cached.clone();
    }
    let compiled = P::IMAGE
        .lower_image()
        .and_then(ProgramDescriptor::from_image)
        .map(|descriptor| &*Box::leak(Box::new(descriptor)));
    cache.insert(marker, compiled.clone());
    compiled
}

/// A generated relation marker.
pub trait Relation: 'static {
    /// Program containing this relation.
    type Program: Program;
    /// Generated row value.
    type Row: StateRow;
    /// Generated typed query pattern.
    type Pattern: RelationPattern;
    /// Stable relation identity.
    const ID: RelationId;
}

/// Marker for a host-owned input relation.
pub trait InputRelation: Relation {}

/// Marker for an engine-owned derived relation.
pub trait DerivedRelation: Relation {}

/// Conversion implemented by generated row structs.
pub trait StateRow: Clone + Eq + Ord + Sized + 'static {
    /// Lower the row to declaration-ordered canonical values.
    fn into_values(self) -> Vec<Value>;

    /// Recover the generated row.
    fn from_values(values: Vec<Value>) -> Result<Self, DecodeError>;
}

/// Conversion implemented by generated relation-pattern structs.
pub trait RelationPattern: Clone + 'static {
    /// Lower to one optional value per relation field.
    fn to_pattern(&self) -> Vec<Option<Value>>;
}

/// A malformed lowered program. Generated programs should never produce this.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramError {
    detail: String,
}

impl ProgramError {
    fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ProgramError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl Error for ProgramError {}

fn validate_declarations(image: &ProgramImage) -> Result<(), ProgramError> {
    if image.identity.is_empty() {
        return Err(ProgramError::new("program identity cannot be empty"));
    }
    let mut type_identities = BTreeMap::new();
    for declaration in &image.types {
        if declaration.identity.is_empty()
            || type_identities
                .insert(declaration.identity.clone(), &declaration.value_type)
                .is_some()
        {
            return Err(ProgramError::new(
                "type identities must be nonempty and unique",
            ));
        }
        if custom_type_name(&declaration.value_type) != Some(declaration.identity.as_str()) {
            return Err(ProgramError::new(format!(
                "type image {} does not own its declared schema",
                declaration.identity
            )));
        }
    }
    for declaration in &image.types {
        validate_value_schema(&declaration.value_type, &type_identities)?;
    }

    let mut identities = BTreeSet::new();
    let mut relation_ids = BTreeSet::new();
    for relation in &image.relations {
        if !relation_ids.insert(relation.id) {
            return Err(ProgramError::new(
                "relation numeric identities must be unique",
            ));
        }
        if relation.identity.is_empty() || !identities.insert(relation.identity.clone()) {
            return Err(ProgramError::new(
                "relation identities must be nonempty and unique",
            ));
        }
        let mut fields = BTreeSet::new();
        if relation.fields.is_empty()
            || relation
                .fields
                .iter()
                .any(|field| field.name.is_empty() || !fields.insert(field.name.clone()))
        {
            return Err(ProgramError::new(format!(
                "relation {} must have nonempty, uniquely named fields",
                relation.identity
            )));
        }
        for field in &relation.fields {
            validate_value_schema(&field.value_type, &type_identities)?;
        }
    }
    let mut rule_ids = BTreeSet::new();
    let mut rule_identities = BTreeSet::new();
    for rule in &image.rules {
        if !rule_ids.insert(rule.id)
            || rule.identity.is_empty()
            || rule.name.is_empty()
            || !rule_identities.insert(rule.identity.clone())
        {
            return Err(ProgramError::new(
                "rule identities and names must be nonempty and identities unique",
            ));
        }
    }
    Ok(())
}

fn validate_rules(image: &ProgramImage) -> Result<(), ProgramError> {
    for rule in &image.rules {
        if rule.body.is_empty() {
            return Err(ProgramError::new(format!(
                "rule {} must contain at least one body literal",
                rule.identity
            )));
        }
        let head_relation = relation(image, rule.head.relation)?;
        if head_relation.kind != RelationKind::Derived {
            return Err(ProgramError::new(format!(
                "rule {} writes input relation {}",
                rule.identity, head_relation.identity
            )));
        }
        validate_atom(image, &rule.head, true)?;
        let positive_variables = rule
            .body
            .iter()
            .filter_map(|literal| match literal {
                LiteralImage::Positive(atom) => Some(atom),
                _ => None,
            })
            .flat_map(|atom| atom.terms.iter())
            .filter_map(variable)
            .collect::<BTreeSet<_>>();
        for literal in &rule.body {
            match literal {
                LiteralImage::Positive(atom) | LiteralImage::Negative(atom) => {
                    validate_atom(image, atom, false)?;
                    if matches!(literal, LiteralImage::Negative(_))
                        && atom
                            .terms
                            .iter()
                            .filter_map(variable)
                            .any(|item| !positive_variables.contains(&item))
                    {
                        return Err(ProgramError::new(format!(
                            "rule {} has an unbound variable in negation",
                            rule.identity
                        )));
                    }
                }
                LiteralImage::Compare { left, right, .. } => {
                    for term in [left, right] {
                        if matches!(term, TermImage::Wildcard | TermImage::Aggregate(..)) {
                            return Err(ProgramError::new(format!(
                                "rule {} has an invalid comparison operand",
                                rule.identity
                            )));
                        }
                        if variable(term).is_some_and(|item| !positive_variables.contains(&item)) {
                            return Err(ProgramError::new(format!(
                                "rule {} has an unbound comparison variable",
                                rule.identity
                            )));
                        }
                    }
                }
            }
        }
        if rule
            .head
            .terms
            .iter()
            .filter_map(variable_or_aggregate_variable)
            .any(|item| !positive_variables.contains(&item))
        {
            return Err(ProgramError::new(format!(
                "rule {} has an unbound head variable",
                rule.identity
            )));
        }
        validate_rule_types(image, rule)?;
    }
    for relation in &image.relations {
        let definitions = image
            .rules
            .iter()
            .filter(|rule| rule.head.relation == relation.id)
            .collect::<Vec<_>>();
        if relation.kind == RelationKind::Derived && definitions.is_empty() {
            return Err(ProgramError::new(format!(
                "derived relation {} has no defining rule",
                relation.identity
            )));
        }
        let aggregate_count = definitions
            .iter()
            .filter(|rule| {
                rule.head
                    .terms
                    .iter()
                    .any(|term| matches!(term, TermImage::Aggregate(..)))
            })
            .count();
        if aggregate_count != 0 && aggregate_count != definitions.len() {
            return Err(ProgramError::new(format!(
                "derived relation {} mixes aggregate and ordinary rules",
                relation.identity
            )));
        }
        if aggregate_count > 1 {
            return Err(ProgramError::new(format!(
                "aggregate relation {} has more than one defining rule",
                relation.identity
            )));
        }
    }
    Ok(())
}

fn custom_type_name(kind: &ValueType) -> Option<&str> {
    match kind {
        ValueType::Newtype { name, .. }
        | ValueType::Record { name, .. }
        | ValueType::Enum { name, .. } => Some(name),
        ValueType::Bool
        | ValueType::I64
        | ValueType::U64
        | ValueType::Text
        | ValueType::Bytes
        | ValueType::Tuple(_) => None,
    }
}

fn validate_value_schema(
    kind: &ValueType,
    known: &BTreeMap<String, &ValueType>,
) -> Result<(), ProgramError> {
    match kind {
        ValueType::Tuple(values) => {
            if values.len() > 12 {
                return Err(ProgramError::new(
                    "tuple schemas may contain at most 12 elements",
                ));
            }
            for value in values {
                validate_value_schema(value, known)?;
            }
        }
        ValueType::Newtype { name, inner } => {
            if known.get(name).copied() != Some(kind) {
                return Err(ProgramError::new(format!(
                    "unknown or inconsistent custom type schema {name}",
                )));
            }
            validate_value_schema(inner, known)?;
        }
        ValueType::Record { name, fields } => {
            if known.get(name).copied() != Some(kind) {
                return Err(ProgramError::new(format!(
                    "unknown or inconsistent custom type schema {name}",
                )));
            }
            if fields.is_empty() {
                return Err(ProgramError::new(format!(
                    "record schema {name} must have at least one field",
                )));
            }
            let mut names = BTreeSet::new();
            for (field, value) in fields {
                if field.is_empty() || !names.insert(field) {
                    return Err(ProgramError::new(format!(
                        "record schema {name} has invalid field identities",
                    )));
                }
                validate_value_schema(value, known)?;
            }
        }
        ValueType::Enum { name, variants } => {
            if known.get(name).copied() != Some(kind) {
                return Err(ProgramError::new(format!(
                    "unknown or inconsistent custom type schema {name}",
                )));
            }
            let unique = variants.iter().collect::<BTreeSet<_>>();
            if variants.is_empty()
                || variants.len() > u16::MAX as usize
                || variants.iter().any(String::is_empty)
                || unique.len() != variants.len()
            {
                return Err(ProgramError::new(format!(
                    "enum schema {name} must have nonempty unique variants",
                )));
            }
        }
        ValueType::Bool | ValueType::I64 | ValueType::U64 | ValueType::Text | ValueType::Bytes => {}
    }
    Ok(())
}

fn validate_atom(
    image: &ProgramImage,
    atom: &AtomImage,
    aggregate_allowed: bool,
) -> Result<(), ProgramError> {
    let declaration = relation(image, atom.relation)?;
    if atom.terms.len() != declaration.fields.len() {
        return Err(ProgramError::new(format!(
            "atom for {} has arity {}, expected {}",
            declaration.identity,
            atom.terms.len(),
            declaration.fields.len()
        )));
    }
    if !aggregate_allowed
        && atom
            .terms
            .iter()
            .any(|term| matches!(term, TermImage::Aggregate(..)))
    {
        return Err(ProgramError::new(
            "aggregates are permitted only in rule heads",
        ));
    }
    Ok(())
}

fn validate_rule_types(image: &ProgramImage, rule: &RuleImage) -> Result<(), ProgramError> {
    let mut variable_types = BTreeMap::<u16, ValueType>::new();
    for atom in rule.body.iter().filter_map(|literal| match literal {
        LiteralImage::Positive(atom) => Some(atom),
        _ => None,
    }) {
        let declaration = relation(image, atom.relation)?;
        for (term, field) in atom.terms.iter().zip(&declaration.fields) {
            match term {
                TermImage::Variable(variable) => match variable_types.get(variable) {
                    Some(found) if found != &field.value_type => {
                        return Err(ProgramError::new(format!(
                            "rule {} binds one variable to incompatible field types",
                            rule.identity
                        )));
                    }
                    Some(_) => {}
                    None => {
                        variable_types.insert(*variable, field.value_type.clone());
                    }
                },
                TermImage::Constant(value) if !value.conforms_to(&field.value_type) => {
                    return Err(ProgramError::new(format!(
                        "rule {} contains a constant with the wrong type",
                        rule.identity
                    )));
                }
                _ => {}
            }
        }
    }
    for literal in &rule.body {
        if let LiteralImage::Compare { left, right, .. } = literal {
            for term in [left, right] {
                if let TermImage::Constant(value) = term
                    && !constant_uses_declared_schema(image, value)
                {
                    return Err(ProgramError::new(format!(
                        "rule {} compares an invalid custom constant",
                        rule.identity
                    )));
                }
            }
            match (left, right) {
                (TermImage::Variable(left), TermImage::Variable(right))
                    if variable_types.get(left) != variable_types.get(right) =>
                {
                    return Err(ProgramError::new(format!(
                        "rule {} compares variables of incompatible types",
                        rule.identity
                    )));
                }
                (TermImage::Variable(variable), TermImage::Constant(value))
                | (TermImage::Constant(value), TermImage::Variable(variable))
                    if variable_types
                        .get(variable)
                        .is_none_or(|kind| !value.conforms_to(kind)) =>
                {
                    return Err(ProgramError::new(format!(
                        "rule {} compares values of incompatible types",
                        rule.identity
                    )));
                }
                (TermImage::Constant(left), TermImage::Constant(right))
                    if !same_value_domain(left, right) =>
                {
                    return Err(ProgramError::new(format!(
                        "rule {} compares constants of incompatible types",
                        rule.identity
                    )));
                }
                _ => {}
            }
        }
        let atom = match literal {
            LiteralImage::Positive(atom) | LiteralImage::Negative(atom) => atom,
            LiteralImage::Compare { .. } => continue,
        };
        let declaration = relation(image, atom.relation)?;
        for (term, field) in atom.terms.iter().zip(&declaration.fields) {
            if let TermImage::Variable(variable) = term
                && variable_types.get(variable) != Some(&field.value_type)
            {
                return Err(ProgramError::new(format!(
                    "rule {} uses a variable at an incompatible field type",
                    rule.identity
                )));
            }
            if let TermImage::Constant(value) = term
                && !value.conforms_to(&field.value_type)
            {
                return Err(ProgramError::new(format!(
                    "rule {} contains a constant with the wrong type",
                    rule.identity
                )));
            }
        }
    }
    let head = relation(image, rule.head.relation)?;
    for (term, field) in rule.head.terms.iter().zip(&head.fields) {
        let actual = match term {
            TermImage::Variable(variable) => variable_types.get(variable),
            TermImage::Constant(value) => {
                if value.conforms_to(&field.value_type) {
                    continue;
                }
                None
            }
            TermImage::Aggregate(Aggregate::Count, _) => {
                if field.value_type == ValueType::U64 {
                    continue;
                }
                None
            }
            TermImage::Aggregate(Aggregate::Sum, variable) => {
                let actual = variable_types.get(variable);
                if !matches!(actual, Some(ValueType::I64 | ValueType::U64)) {
                    return Err(ProgramError::new(format!(
                        "rule {} applies sum to a noninteger value",
                        rule.identity
                    )));
                }
                actual
            }
            TermImage::Aggregate(Aggregate::Min | Aggregate::Max, variable) => {
                variable_types.get(variable)
            }
            TermImage::Wildcard => None,
        };
        if actual != Some(&field.value_type) {
            return Err(ProgramError::new(format!(
                "rule {} produces a value incompatible with its head",
                rule.identity
            )));
        }
    }
    Ok(())
}

fn validate_strata(
    image: &ProgramImage,
    dependencies: &BTreeMap<RelationId, Vec<RelationId>>,
) -> Result<(), ProgramError> {
    let mut seen = BTreeSet::new();
    for (stratum, rules) in image.strata.iter().enumerate() {
        for id in rules {
            let rule = image
                .rules
                .iter()
                .find(|rule| rule.id == *id)
                .ok_or_else(|| ProgramError::new("strata reference an unknown rule"))?;
            if usize::from(rule.stratum) != stratum || !seen.insert(*id) {
                return Err(ProgramError::new(
                    "rule strata are inconsistent or duplicated",
                ));
            }
        }
    }
    if seen.len() != image.rules.len() {
        return Err(ProgramError::new(
            "every rule must occur in exactly one stratum",
        ));
    }

    let mut relation_strata = image
        .relations
        .iter()
        .map(|relation| (relation.id, 0_u16))
        .collect::<BTreeMap<_, _>>();
    let limit = image.relations.len().saturating_add(1);
    let mut converged = false;
    for _ in 0..limit {
        let mut changed = false;
        for rule in &image.rules {
            let mut required = 0_u16;
            let aggregate = rule
                .head
                .terms
                .iter()
                .any(|term| matches!(term, TermImage::Aggregate(..)));
            for literal in &rule.body {
                let (relation, strict) = match literal {
                    LiteralImage::Positive(atom) => (atom.relation, aggregate),
                    LiteralImage::Negative(atom) => (atom.relation, true),
                    LiteralImage::Compare { .. } => continue,
                };
                let base = relation_strata[&relation];
                required = required.max(if strict {
                    base.checked_add(1).ok_or_else(|| {
                        ProgramError::new("program requires too many evaluation strata")
                    })?
                } else {
                    base
                });
            }
            let target = relation_strata
                .get_mut(&rule.head.relation)
                .expect("validated head relation must exist");
            if required > *target {
                *target = required;
                changed = true;
            }
        }
        if !changed {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(ProgramError::new(
            "rule dependency graph cannot be assigned finite strata",
        ));
    }

    for rule in &image.rules {
        let expected = relation_strata[&rule.head.relation];
        if rule.stratum != expected {
            return Err(ProgramError::new(format!(
                "rule {} has stratum {}, expected {}",
                rule.identity, rule.stratum, expected
            )));
        }
        for literal in &rule.body {
            let relation = match literal {
                LiteralImage::Negative(atom) => Some(atom.relation),
                LiteralImage::Positive(_) | LiteralImage::Compare { .. } => None,
            };
            if relation.is_some_and(|id| reachable(dependencies, id, rule.head.relation)) {
                return Err(ProgramError::new(format!(
                    "rule {} participates in a negative dependency cycle",
                    rule.identity
                )));
            }
        }
    }
    Ok(())
}

fn dependency_graph(
    image: &ProgramImage,
) -> (
    BTreeMap<RelationId, Vec<RelationId>>,
    BTreeMap<RelationId, Vec<RelationId>>,
) {
    let mut dependencies = image
        .relations
        .iter()
        .map(|relation| (relation.id, BTreeSet::new()))
        .collect::<BTreeMap<_, _>>();
    let mut dependents = dependencies.clone();
    for rule in &image.rules {
        for atom in rule.body.iter().filter_map(|literal| match literal {
            LiteralImage::Positive(atom) | LiteralImage::Negative(atom) => Some(atom),
            LiteralImage::Compare { .. } => None,
        }) {
            dependencies
                .get_mut(&rule.head.relation)
                .expect("validated head relation must exist")
                .insert(atom.relation);
            dependents
                .get_mut(&atom.relation)
                .expect("validated body relation must exist")
                .insert(rule.head.relation);
        }
    }
    (
        dependencies
            .into_iter()
            .map(|(id, values)| (id, values.into_iter().collect()))
            .collect(),
        dependents
            .into_iter()
            .map(|(id, values)| (id, values.into_iter().collect()))
            .collect(),
    )
}

fn relation(image: &ProgramImage, id: RelationId) -> Result<&RelationImage, ProgramError> {
    image
        .relations
        .iter()
        .find(|relation| relation.id == id)
        .ok_or_else(|| ProgramError::new("rule references an unknown relation"))
}

fn reachable(
    dependencies: &BTreeMap<RelationId, Vec<RelationId>>,
    start: RelationId,
    target: RelationId,
) -> bool {
    let mut pending = vec![start];
    let mut visited = BTreeSet::new();
    while let Some(current) = pending.pop() {
        if current == target {
            return true;
        }
        if visited.insert(current) {
            pending.extend(dependencies.get(&current).into_iter().flatten().copied());
        }
    }
    false
}

fn variable(term: &TermImage) -> Option<u16> {
    match term {
        TermImage::Variable(variable) => Some(*variable),
        _ => None,
    }
}

fn variable_or_aggregate_variable(term: &TermImage) -> Option<u16> {
    match term {
        TermImage::Variable(variable) | TermImage::Aggregate(_, variable) => Some(*variable),
        _ => None,
    }
}

fn same_value_domain(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Bool(_), Value::Bool(_))
        | (Value::I64(_), Value::I64(_))
        | (Value::U64(_), Value::U64(_))
        | (Value::Text(_), Value::Text(_))
        | (Value::Bytes(_), Value::Bytes(_)) => true,
        (Value::Tuple(left), Value::Tuple(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| same_value_domain(left, right))
        }
        (
            Value::Newtype {
                type_name: left, ..
            },
            Value::Newtype {
                type_name: right, ..
            },
        )
        | (
            Value::Record {
                type_name: left, ..
            },
            Value::Record {
                type_name: right, ..
            },
        )
        | (
            Value::Enum {
                type_name: left, ..
            },
            Value::Enum {
                type_name: right, ..
            },
        ) => left == right,
        _ => false,
    }
}

fn constant_uses_declared_schema(image: &ProgramImage, value: &Value) -> bool {
    match value {
        Value::Bool(_) | Value::I64(_) | Value::U64(_) | Value::Text(_) | Value::Bytes(_) => true,
        Value::Tuple(values) => values
            .iter()
            .all(|value| constant_uses_declared_schema(image, value)),
        Value::Newtype { type_name, .. }
        | Value::Record { type_name, .. }
        | Value::Enum { type_name, .. } => image
            .types
            .iter()
            .find(|declaration| declaration.identity == *type_name)
            .is_some_and(|declaration| value.conforms_to(&declaration.value_type)),
    }
}

fn digest_image(image: &ProgramImage) -> Digest {
    let mut bytes = Vec::new();
    put_text(&image.identity, &mut bytes);
    put_len(image.types.len(), &mut bytes);
    let mut types = image.types.iter().collect::<Vec<_>>();
    types.sort_by(|left, right| left.identity.cmp(&right.identity));
    for kind in types {
        put_text(&kind.identity, &mut bytes);
        put_type(&kind.value_type, &mut bytes);
    }
    put_len(image.relations.len(), &mut bytes);
    let mut relations = image.relations.iter().collect::<Vec<_>>();
    relations.sort_by_key(|relation| relation.id);
    for relation in relations {
        bytes.extend_from_slice(&relation.id.value().to_be_bytes());
        put_text(&relation.identity, &mut bytes);
        put_text(&relation.name, &mut bytes);
        bytes.push(match relation.kind {
            RelationKind::Input => 0,
            RelationKind::Derived => 1,
        });
        put_len(relation.fields.len(), &mut bytes);
        for field in &relation.fields {
            put_text(&field.name, &mut bytes);
            put_type(&field.value_type, &mut bytes);
        }
    }
    put_len(image.rules.len(), &mut bytes);
    let mut rules = image.rules.iter().collect::<Vec<_>>();
    rules.sort_by_key(|rule| rule.id);
    for rule in rules {
        bytes.extend_from_slice(&rule.id.value().to_be_bytes());
        put_text(&rule.identity, &mut bytes);
        put_text(&rule.name, &mut bytes);
        put_atom(&rule.head, &mut bytes);
        put_len(rule.body.len(), &mut bytes);
        for literal in &rule.body {
            put_literal(literal, &mut bytes);
        }
        bytes.extend_from_slice(&rule.stratum.to_be_bytes());
    }
    Digest::of_bytes(&bytes)
}

fn put_type(kind: &ValueType, bytes: &mut Vec<u8>) {
    match kind {
        ValueType::Bool => bytes.push(0),
        ValueType::I64 => bytes.push(1),
        ValueType::U64 => bytes.push(2),
        ValueType::Text => bytes.push(3),
        ValueType::Bytes => bytes.push(4),
        ValueType::Tuple(items) => {
            bytes.push(5);
            put_len(items.len(), bytes);
            for item in items {
                put_type(item, bytes);
            }
        }
        ValueType::Newtype { name, inner } => {
            bytes.push(6);
            put_text(name, bytes);
            put_type(inner, bytes);
        }
        ValueType::Record { name, fields } => {
            bytes.push(7);
            put_text(name, bytes);
            put_len(fields.len(), bytes);
            for (name, kind) in fields {
                put_text(name, bytes);
                put_type(kind, bytes);
            }
        }
        ValueType::Enum { name, variants } => {
            bytes.push(8);
            put_text(name, bytes);
            put_len(variants.len(), bytes);
            for variant in variants {
                put_text(variant, bytes);
            }
        }
    }
}

fn put_literal(literal: &LiteralImage, bytes: &mut Vec<u8>) {
    match literal {
        LiteralImage::Positive(atom) => {
            bytes.push(0);
            put_atom(atom, bytes);
        }
        LiteralImage::Negative(atom) => {
            bytes.push(1);
            put_atom(atom, bytes);
        }
        LiteralImage::Compare {
            left,
            comparison,
            right,
        } => {
            bytes.push(2);
            put_term(left, bytes);
            bytes.push(*comparison as u8);
            put_term(right, bytes);
        }
    }
}

fn put_atom(atom: &AtomImage, bytes: &mut Vec<u8>) {
    bytes.extend_from_slice(&atom.relation.value().to_be_bytes());
    put_len(atom.terms.len(), bytes);
    for term in &atom.terms {
        put_term(term, bytes);
    }
}

fn put_term(term: &TermImage, bytes: &mut Vec<u8>) {
    match term {
        TermImage::Variable(variable) => {
            bytes.push(0);
            bytes.extend_from_slice(&variable.to_be_bytes());
        }
        TermImage::Wildcard => bytes.push(1),
        TermImage::Constant(value) => {
            bytes.push(2);
            value.canonical_bytes(bytes);
        }
        TermImage::Aggregate(aggregate, variable) => {
            bytes.push(3);
            bytes.push(*aggregate as u8);
            bytes.extend_from_slice(&variable.to_be_bytes());
        }
    }
}

fn put_len(length: usize, bytes: &mut Vec<u8>) {
    bytes.extend_from_slice(&(length as u64).to_be_bytes());
}

fn put_text(text: &str, bytes: &mut Vec<u8>) {
    put_len(text.len(), bytes);
    bytes.extend_from_slice(text.as_bytes());
}
