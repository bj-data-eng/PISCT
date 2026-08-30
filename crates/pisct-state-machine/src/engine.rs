//! Deterministic set evaluation, atomic batches, and typed query boundaries.

use crate::program::{
    Aggregate, AtomImage, Comparison, LiteralImage, Program, ProgramDescriptor, ProgramError,
    Relation, RelationId, RelationKind, RuleImage, StateRow, TermImage, descriptor_for,
};
use crate::provenance::{AbsenceReference, Explanation, FactReference, Support};
use crate::{DecodeError, Digest, InputRelation, RelationPattern, SourceBasis, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::fmt;
use std::marker::PhantomData;

type Row = Vec<Value>;
type RelationSet = BTreeSet<Row>;
type Relations = BTreeMap<RelationId, RelationSet>;
type SupportMap = BTreeMap<FactReference, BTreeSet<Support>>;

/// Canonical digests attached to a successful evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvaluationDigests {
    /// Immutable compiled-program identity.
    pub program: Digest,
    /// Visible input relation membership.
    pub input: Digest,
    /// Visible derived relation membership.
    pub output: Digest,
}

/// A typed membership change.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TypedChange<T> {
    /// A row became visible.
    Added(T),
    /// A row ceased to be visible.
    Retracted(T),
}

/// Direction of one visible set-membership change.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ChangeKind {
    /// A row became visible.
    Added,
    /// A row ceased to be visible.
    Retracted,
}

/// One exact, canonical, relation-agnostic membership change.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Change {
    relation: RelationId,
    kind: ChangeKind,
    row: Row,
}

impl Change {
    /// Relation whose membership changed.
    #[must_use]
    pub const fn relation(&self) -> RelationId {
        self.relation
    }

    /// Change direction.
    #[must_use]
    pub const fn kind(&self) -> ChangeKind {
        self.kind
    }

    /// Canonical declaration-ordered row values.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.row
    }
}

/// Canonically ordered exact net changes from one successful batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeBatch<P: Program> {
    descriptor: &'static ProgramDescriptor,
    changes: Vec<Change>,
    marker: PhantomData<fn() -> P>,
}

impl<P: Program> ChangeBatch<P> {
    /// Whether this batch changed any visible relation membership.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Number of exact row membership changes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    /// Iterate every exact net change in canonical order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Change> {
        self.changes.iter()
    }

    /// Decode the changes for one generated relation.
    pub fn for_relation<R>(&self) -> Result<Vec<TypedChange<R::Row>>, QueryError>
    where
        R: Relation<Program = P>,
    {
        if self.descriptor.relation(R::ID).is_none() {
            return Err(QueryError::UnknownRelation(R::ID));
        }
        self.changes
            .iter()
            .filter(|change| change.relation == R::ID)
            .map(|change| {
                let row = R::Row::from_values(change.row.clone()).map_err(QueryError::Decode)?;
                Ok(match change.kind {
                    ChangeKind::Added => TypedChange::Added(row),
                    ChangeKind::Retracted => TypedChange::Retracted(row),
                })
            })
            .collect()
    }
}

/// Failure at a generated typed query/decoding boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QueryError {
    /// The supplied relation marker is not part of this compiled descriptor.
    UnknownRelation(RelationId),
    /// A relation pattern did not preserve the compiled arity.
    PatternArity {
        /// Compiled field count.
        expected: usize,
        /// Pattern field count.
        found: usize,
    },
    /// A custom relation implementation could not decode validated storage.
    Decode(DecodeError),
}

impl fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRelation(relation) => {
                write!(formatter, "unknown relation marker {relation:?}")
            }
            Self::PatternArity { expected, found } => {
                write!(
                    formatter,
                    "query pattern has arity {found}, expected {expected}"
                )
            }
            Self::Decode(error) => error.fmt(formatter),
        }
    }
}

impl Error for QueryError {}

/// A complete host-owned starting fact set.
#[derive(Clone, Debug)]
pub struct Snapshot<P: Program> {
    basis: SourceBasis,
    facts: BTreeSet<FactReference>,
    marker: PhantomData<fn() -> P>,
}

impl<P: Program> Snapshot<P> {
    /// Start an empty snapshot at an exact external source basis.
    #[must_use]
    pub fn new(basis: SourceBasis) -> Self {
        Self {
            basis,
            facts: BTreeSet::new(),
            marker: PhantomData,
        }
    }

    /// Add one typed input fact. Repeated insertion coalesces by set semantics.
    pub fn insert<R>(&mut self, row: R::Row)
    where
        R: InputRelation<Program = P>,
    {
        self.facts
            .insert(FactReference::new(R::ID, row.into_values()));
    }

    /// Builder form of [`Self::insert`].
    #[must_use]
    pub fn with<R>(mut self, row: R::Row) -> Self
    where
        R: InputRelation<Program = P>,
    {
        self.insert::<R>(row);
        self
    }
}

/// A typed atomic transition between two exact source bases.
#[derive(Clone, Debug)]
pub struct Delta<P: Program> {
    expected_basis: SourceBasis,
    next_basis: SourceBasis,
    insertions: BTreeSet<FactReference>,
    retractions: BTreeSet<FactReference>,
    marker: PhantomData<fn() -> P>,
}

impl<P: Program> Delta<P> {
    /// Create an empty transition.
    #[must_use]
    pub fn between(expected_basis: SourceBasis, next_basis: SourceBasis) -> Self {
        Self {
            expected_basis,
            next_basis,
            insertions: BTreeSet::new(),
            retractions: BTreeSet::new(),
            marker: PhantomData,
        }
    }

    /// Request insertion of one typed input fact.
    pub fn insert<R>(&mut self, row: R::Row)
    where
        R: InputRelation<Program = P>,
    {
        self.insertions
            .insert(FactReference::new(R::ID, row.into_values()));
    }

    /// Request retraction of one typed input fact.
    pub fn retract<R>(&mut self, row: R::Row)
    where
        R: InputRelation<Program = P>,
    {
        self.retractions
            .insert(FactReference::new(R::ID, row.into_values()));
    }
}

/// Evidence returned by a successful atomic transition.
#[derive(Clone, Debug)]
pub struct Applied<P: Program> {
    previous_basis: SourceBasis,
    basis: SourceBasis,
    previous_digests: EvaluationDigests,
    digests: EvaluationDigests,
    changes: ChangeBatch<P>,
}

impl<P: Program> Applied<P> {
    /// Exact source basis before the transition.
    #[must_use]
    pub const fn previous_basis(&self) -> SourceBasis {
        self.previous_basis
    }

    /// New exact source basis.
    #[must_use]
    pub const fn basis(&self) -> SourceBasis {
        self.basis
    }

    /// Program/input/output digests before the transition.
    #[must_use]
    pub const fn previous_digests(&self) -> EvaluationDigests {
        self.previous_digests
    }

    /// Canonical program/input/output digests after the transition.
    #[must_use]
    pub const fn digests(&self) -> EvaluationDigests {
        self.digests
    }

    /// Immutable validated descriptor embedded by the program marker.
    #[must_use]
    pub const fn program(&self) -> &'static ProgramDescriptor {
        self.changes.descriptor
    }

    /// Exact net membership changes.
    #[must_use]
    pub const fn changes(&self) -> &ChangeBatch<P> {
        &self.changes
    }
}

/// A rejected state construction or transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StateError {
    /// The caller based a delta on an obsolete external state.
    StaleBasis {
        /// Machine's current basis.
        current: SourceBasis,
        /// Basis supplied by the delta.
        supplied: SourceBasis,
    },
    /// The same tuple was both inserted and retracted in one batch.
    ConflictingChange(FactReference),
    /// A lowered fact violated the compiled relation schema.
    InvalidFact {
        /// Relation receiving the fact.
        relation: RelationId,
        /// Human-readable defensive validation detail.
        detail: String,
    },
    /// Checked integer aggregation overflowed.
    AggregateOverflow {
        /// Rule performing the aggregate.
        rule: crate::RuleId,
        /// Aggregate operation.
        aggregate: Aggregate,
    },
    /// A const binary-embedded program image failed defensive validation.
    InvalidProgram(ProgramError),
}

impl fmt::Display for StateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleBasis { current, supplied } => {
                write!(
                    formatter,
                    "stale source basis {supplied}; current basis is {current}"
                )
            }
            Self::ConflictingChange(fact) => write!(
                formatter,
                "one batch cannot insert and retract relation {:?} row {:?}",
                fact.relation, fact.values
            ),
            Self::InvalidFact { relation, detail } => {
                write!(
                    formatter,
                    "invalid fact for relation {relation:?}: {detail}"
                )
            }
            Self::AggregateOverflow { rule, aggregate } => {
                write!(formatter, "{aggregate:?} overflow in rule {rule:?}")
            }
            Self::InvalidProgram(error) => write!(formatter, "invalid compiled program: {error}"),
        }
    }
}

impl Error for StateError {}

/// A deterministic instance of one compile-time declared program.
#[derive(Clone, Debug)]
pub struct Machine<P: Program> {
    descriptor: &'static ProgramDescriptor,
    basis: SourceBasis,
    relations: Relations,
    supports: SupportMap,
    digests: EvaluationDigests,
    marker: PhantomData<fn() -> P>,
}

impl<P: Program> Machine<P> {
    /// Evaluate a complete typed input snapshot.
    pub fn from_snapshot(snapshot: Snapshot<P>) -> Result<Self, StateError> {
        let descriptor = descriptor_for::<P>().map_err(StateError::InvalidProgram)?;
        Self::from_snapshot_with_descriptor(snapshot, descriptor)
    }

    fn from_snapshot_with_descriptor(
        snapshot: Snapshot<P>,
        descriptor: &'static ProgramDescriptor,
    ) -> Result<Self, StateError> {
        let mut relations = empty_relations(descriptor);
        for fact in snapshot.facts {
            validate_input_fact(descriptor, &fact)?;
            relations
                .get_mut(&fact.relation)
                .expect("validated relation must have storage")
                .insert(fact.values);
        }
        let mut supports = SupportMap::new();
        seed_input_supports(descriptor, &relations, &mut supports);
        let active = descriptor
            .image()
            .relations
            .iter()
            .filter(|relation| relation.kind == RelationKind::Derived)
            .map(|relation| relation.id)
            .collect();
        evaluate(descriptor, &mut relations, &mut supports, &active)?;
        let digests = evaluation_digests(descriptor, &relations);
        Ok(Self {
            descriptor,
            basis: snapshot.basis,
            relations,
            supports,
            digests,
            marker: PhantomData,
        })
    }

    /// Evaluate an empty input snapshot.
    pub fn empty(basis: SourceBasis) -> Result<Self, StateError> {
        Self::from_snapshot(Snapshot::new(basis))
    }

    /// Current exact host source basis.
    #[must_use]
    pub const fn basis(&self) -> SourceBasis {
        self.basis
    }

    /// Current canonical program/input/output digests.
    #[must_use]
    pub const fn digests(&self) -> EvaluationDigests {
        self.digests
    }

    /// Immutable validated descriptor embedded by the program marker.
    #[must_use]
    pub const fn program(&self) -> &'static ProgramDescriptor {
        self.descriptor
    }

    /// Query one relation through its generated row and pattern types.
    pub fn query<R>(&self, pattern: &R::Pattern) -> Result<Vec<R::Row>, QueryError>
    where
        R: Relation<Program = P>,
    {
        let lowered = pattern.to_pattern();
        let arity = self
            .descriptor
            .relation(R::ID)
            .ok_or(QueryError::UnknownRelation(R::ID))?
            .fields
            .len();
        if lowered.len() != arity {
            return Err(QueryError::PatternArity {
                expected: arity,
                found: lowered.len(),
            });
        }
        self.relations[&R::ID]
            .iter()
            .filter(|row| pattern_matches(row, &lowered))
            .cloned()
            .map(|row| R::Row::from_values(row).map_err(QueryError::Decode))
            .collect()
    }

    /// Return the finite proof graph for one currently visible typed row.
    #[must_use]
    pub fn explain<R>(&self, row: R::Row) -> Option<Explanation>
    where
        R: Relation<Program = P>,
    {
        let fact = FactReference::new(R::ID, row.into_values());
        self.supports
            .contains_key(&fact)
            .then(|| Explanation::new(self.basis, self.digests, fact, &self.supports))
    }

    /// Count distinct immediate supports for one visible typed row.
    #[must_use]
    pub fn support_count<R>(&self, row: R::Row) -> usize
    where
        R: Relation<Program = P>,
    {
        self.supports
            .get(&FactReference::new(R::ID, row.into_values()))
            .map_or(0, BTreeSet::len)
    }

    /// Apply one atomic typed input delta using scoped dependency invalidation.
    pub fn apply(&mut self, delta: Delta<P>) -> Result<Applied<P>, StateError> {
        if delta.expected_basis != self.basis {
            return Err(StateError::StaleBasis {
                current: self.basis,
                supplied: delta.expected_basis,
            });
        }
        if let Some(conflict) = delta.insertions.intersection(&delta.retractions).next() {
            return Err(StateError::ConflictingChange(conflict.clone()));
        }
        let descriptor = self.descriptor;
        let previous_basis = self.basis;
        let previous_digests = self.digests;
        for fact in delta.insertions.iter().chain(&delta.retractions) {
            validate_input_fact(descriptor, fact)?;
        }

        let old_relations = self.relations.clone();
        let mut relations = self.relations.clone();
        let mut changed_inputs = BTreeSet::new();
        for fact in delta.retractions {
            if relations
                .get_mut(&fact.relation)
                .expect("validated relation must have storage")
                .remove(&fact.values)
            {
                changed_inputs.insert(fact.relation);
            }
        }
        for fact in delta.insertions {
            if relations
                .get_mut(&fact.relation)
                .expect("validated relation must have storage")
                .insert(fact.values)
            {
                changed_inputs.insert(fact.relation);
            }
        }

        let active = affected_derived(descriptor, &changed_inputs);
        let mut supports = self.supports.clone();
        if !active.is_empty() {
            for relation in &active {
                relations
                    .get_mut(relation)
                    .expect("active relation must have storage")
                    .clear();
            }
            supports.retain(|fact, _| !active.contains(&fact.relation));
        }
        supports.retain(|fact, _| {
            descriptor
                .relation(fact.relation)
                .is_some_and(|relation| relation.kind == RelationKind::Derived)
        });
        seed_input_supports(descriptor, &relations, &mut supports);
        evaluate(descriptor, &mut relations, &mut supports, &active)?;

        let changes = diff_relations::<P>(descriptor, &old_relations, &relations);
        let digests = evaluation_digests(descriptor, &relations);
        self.basis = delta.next_basis;
        self.relations = relations;
        self.supports = supports;
        self.digests = digests;
        Ok(Applied {
            previous_basis,
            basis: self.basis,
            previous_digests,
            digests,
            changes,
        })
    }

    /// Independently rebuild the complete closure from current inputs.
    ///
    /// This is a correctness oracle and does not mutate the machine.
    pub fn rebuilt(&self) -> Result<Self, StateError> {
        let descriptor = self.descriptor;
        let mut snapshot = Snapshot::new(self.basis);
        for relation in &descriptor.image().relations {
            if relation.kind != RelationKind::Input {
                continue;
            }
            for row in &self.relations[&relation.id] {
                snapshot
                    .facts
                    .insert(FactReference::new(relation.id, row.clone()));
            }
        }
        Self::from_snapshot_with_descriptor(snapshot, descriptor)
    }

    pub(crate) fn raw_relation(&self, relation: RelationId) -> &RelationSet {
        &self.relations[&relation]
    }

    pub(crate) const fn descriptor(&self) -> &'static ProgramDescriptor {
        self.descriptor
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct BodyMatch {
    bindings: BTreeMap<u16, Value>,
    premises: BTreeSet<FactReference>,
    absences: BTreeSet<AbsenceReference>,
}

fn evaluate(
    descriptor: &ProgramDescriptor,
    relations: &mut Relations,
    supports: &mut SupportMap,
    active: &BTreeSet<RelationId>,
) -> Result<(), StateError> {
    for stratum in &descriptor.image().strata {
        let rules = stratum
            .iter()
            .filter_map(|id| descriptor.rule(*id))
            .filter(|rule| active.contains(&rule.head.relation))
            .collect::<Vec<_>>();
        if rules.is_empty() {
            continue;
        }
        loop {
            let mut added = false;
            for rule in &rules {
                let derivations = evaluate_rule(rule, relations)?;
                for (row, support) in derivations {
                    let fact = FactReference::new(rule.head.relation, row.clone());
                    supports.entry(fact).or_default().insert(support);
                    added |= relations
                        .get_mut(&rule.head.relation)
                        .expect("validated head relation must have storage")
                        .insert(row);
                }
            }
            if !added {
                break;
            }
        }
    }
    Ok(())
}

fn evaluate_rule(
    rule: &RuleImage,
    relations: &Relations,
) -> Result<Vec<(Row, Support)>, StateError> {
    let matches = solve_body(rule, relations);
    if rule
        .head
        .terms
        .iter()
        .any(|term| matches!(term, TermImage::Aggregate(..)))
    {
        evaluate_aggregate(rule, matches)
    } else {
        Ok(matches
            .into_iter()
            .map(|matched| {
                let row = lower_head(&rule.head, &matched.bindings)
                    .expect("validated nonaggregate head must be bound");
                let support = Support::Rule {
                    rule: rule.id,
                    premises: matched.premises.into_iter().collect(),
                    absences: matched.absences.into_iter().collect(),
                };
                (row, support)
            })
            .collect())
    }
}

fn solve_body(rule: &RuleImage, relations: &Relations) -> BTreeSet<BodyMatch> {
    let mut matches = BTreeSet::from([BodyMatch {
        bindings: BTreeMap::new(),
        premises: BTreeSet::new(),
        absences: BTreeSet::new(),
    }]);
    for atom in rule.body.iter().filter_map(|literal| match literal {
        LiteralImage::Positive(atom) => Some(atom),
        _ => None,
    }) {
        let mut next = BTreeSet::new();
        for matched in &matches {
            for row in &relations[&atom.relation] {
                if let Some(bindings) = unify(atom, row, &matched.bindings) {
                    let mut candidate = matched.clone();
                    candidate.bindings = bindings;
                    candidate
                        .premises
                        .insert(FactReference::new(atom.relation, row.clone()));
                    next.insert(candidate);
                }
            }
        }
        matches = next;
        if matches.is_empty() {
            return matches;
        }
    }

    for literal in &rule.body {
        match literal {
            LiteralImage::Positive(_) => {}
            LiteralImage::Negative(atom) => {
                matches.retain(|matched| {
                    let pattern = lower_pattern(atom, &matched.bindings)
                        .expect("validated negative variables must be bound");
                    if relations[&atom.relation]
                        .iter()
                        .any(|row| pattern_matches(row, &pattern))
                    {
                        false
                    } else {
                        // BTreeSet::retain cannot mutate the item. Record absence below.
                        true
                    }
                });
                matches = matches
                    .into_iter()
                    .map(|mut matched| {
                        let pattern = lower_pattern(atom, &matched.bindings)
                            .expect("validated negative variables must be bound");
                        matched.absences.insert(AbsenceReference {
                            relation: atom.relation,
                            pattern,
                        });
                        matched
                    })
                    .collect();
            }
            LiteralImage::Compare {
                left,
                comparison,
                right,
            } => matches.retain(|matched| {
                let left = lower_term(left, &matched.bindings);
                let right = lower_term(right, &matched.bindings);
                left.zip(right)
                    .is_some_and(|(left, right)| compare(&left, *comparison, &right))
            }),
        }
    }
    matches
}

fn evaluate_aggregate(
    rule: &RuleImage,
    matches: BTreeSet<BodyMatch>,
) -> Result<Vec<(Row, Support)>, StateError> {
    let mut groups = BTreeMap::<Vec<Option<Value>>, Vec<BodyMatch>>::new();
    for matched in matches {
        let key = rule
            .head
            .terms
            .iter()
            .map(|term| match term {
                TermImage::Aggregate(..) => None,
                _ => lower_term(term, &matched.bindings),
            })
            .collect();
        groups.entry(key).or_default().push(matched);
    }

    let mut output = Vec::new();
    for (key, contributors) in groups {
        let mut row = Vec::with_capacity(rule.head.terms.len());
        for (index, term) in rule.head.terms.iter().enumerate() {
            let value = match term {
                TermImage::Aggregate(aggregate, variable) => {
                    aggregate_value(rule, *aggregate, *variable, &contributors)?
                }
                _ => key[index]
                    .clone()
                    .expect("nonaggregate group key must contain a value"),
            };
            row.push(value);
        }
        let premises = contributors
            .iter()
            .flat_map(|matched| matched.premises.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let absences = contributors
            .iter()
            .flat_map(|matched| matched.absences.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let match_count =
            u64::try_from(contributors.len()).map_err(|_| StateError::AggregateOverflow {
                rule: rule.id,
                aggregate: Aggregate::Count,
            })?;
        output.push((
            row,
            Support::Aggregate {
                rule: rule.id,
                contributors: premises,
                absences,
                match_count,
            },
        ));
    }
    Ok(output)
}

fn aggregate_value(
    rule: &RuleImage,
    aggregate: Aggregate,
    variable: u16,
    matches: &[BodyMatch],
) -> Result<Value, StateError> {
    if aggregate == Aggregate::Count {
        return u64::try_from(matches.len()).map(Value::U64).map_err(|_| {
            StateError::AggregateOverflow {
                rule: rule.id,
                aggregate,
            }
        });
    }
    let values = matches
        .iter()
        .map(|matched| {
            matched
                .bindings
                .get(&variable)
                .expect("validated aggregate variable must be bound")
        })
        .collect::<Vec<_>>();
    match aggregate {
        Aggregate::Count => unreachable!("count handled above"),
        Aggregate::Min => Ok((*values.iter().min().expect("aggregate group is nonempty")).clone()),
        Aggregate::Max => Ok((*values.iter().max().expect("aggregate group is nonempty")).clone()),
        Aggregate::Sum => match values.first().expect("aggregate group is nonempty") {
            Value::I64(_) => values
                .into_iter()
                .try_fold(0_i64, |sum, value| match value {
                    Value::I64(value) => sum.checked_add(*value),
                    _ => None,
                })
                .map(Value::I64)
                .ok_or(StateError::AggregateOverflow {
                    rule: rule.id,
                    aggregate,
                }),
            Value::U64(_) => values
                .into_iter()
                .try_fold(0_u64, |sum, value| match value {
                    Value::U64(value) => sum.checked_add(*value),
                    _ => None,
                })
                .map(Value::U64)
                .ok_or(StateError::AggregateOverflow {
                    rule: rule.id,
                    aggregate,
                }),
            _ => Err(StateError::AggregateOverflow {
                rule: rule.id,
                aggregate,
            }),
        },
    }
}

fn unify(
    atom: &AtomImage,
    row: &[Value],
    prior: &BTreeMap<u16, Value>,
) -> Option<BTreeMap<u16, Value>> {
    let mut bindings = prior.clone();
    for (term, value) in atom.terms.iter().zip(row) {
        match term {
            TermImage::Variable(variable) => match bindings.get(variable) {
                Some(bound) if bound != value => return None,
                Some(_) => {}
                None => {
                    bindings.insert(*variable, value.clone());
                }
            },
            TermImage::Wildcard => {}
            TermImage::Constant(constant) if constant == value => {}
            TermImage::Constant(_) | TermImage::Aggregate(..) => return None,
        }
    }
    Some(bindings)
}

fn lower_head(atom: &AtomImage, bindings: &BTreeMap<u16, Value>) -> Option<Row> {
    atom.terms
        .iter()
        .map(|term| lower_term(term, bindings))
        .collect()
}

fn lower_pattern(atom: &AtomImage, bindings: &BTreeMap<u16, Value>) -> Option<Vec<Option<Value>>> {
    atom.terms
        .iter()
        .map(|term| match term {
            TermImage::Wildcard => Some(None),
            _ => lower_term(term, bindings).map(Some),
        })
        .collect()
}

fn lower_term(term: &TermImage, bindings: &BTreeMap<u16, Value>) -> Option<Value> {
    match term {
        TermImage::Variable(variable) => bindings.get(variable).cloned(),
        TermImage::Constant(value) => Some(value.clone()),
        TermImage::Wildcard | TermImage::Aggregate(..) => None,
    }
}

fn compare(left: &Value, comparison: Comparison, right: &Value) -> bool {
    match comparison {
        Comparison::Eq => left == right,
        Comparison::Ne => left != right,
        Comparison::Lt => left < right,
        Comparison::Le => left <= right,
        Comparison::Gt => left > right,
        Comparison::Ge => left >= right,
    }
}

fn pattern_matches(row: &[Value], pattern: &[Option<Value>]) -> bool {
    row.len() == pattern.len()
        && row
            .iter()
            .zip(pattern)
            .all(|(value, expected)| expected.as_ref().is_none_or(|expected| expected == value))
}

fn validate_input_fact(
    descriptor: &ProgramDescriptor,
    fact: &FactReference,
) -> Result<(), StateError> {
    let Some(relation) = descriptor.relation(fact.relation) else {
        return Err(StateError::InvalidFact {
            relation: fact.relation,
            detail: "unknown relation".to_owned(),
        });
    };
    if relation.kind != RelationKind::Input {
        return Err(StateError::InvalidFact {
            relation: fact.relation,
            detail: "host transitions may target only input relations".to_owned(),
        });
    }
    if relation.fields.len() != fact.values.len() {
        return Err(StateError::InvalidFact {
            relation: fact.relation,
            detail: format!(
                "row has arity {}, expected {}",
                fact.values.len(),
                relation.fields.len()
            ),
        });
    }
    if let Some((index, _)) = fact
        .values
        .iter()
        .zip(&relation.fields)
        .enumerate()
        .find(|(_, (value, field))| !value.conforms_to(&field.value_type))
    {
        return Err(StateError::InvalidFact {
            relation: fact.relation,
            detail: format!("field {index} has the wrong canonical value type"),
        });
    }
    Ok(())
}

fn empty_relations(descriptor: &ProgramDescriptor) -> Relations {
    descriptor
        .image()
        .relations
        .iter()
        .map(|relation| (relation.id, RelationSet::new()))
        .collect()
}

fn seed_input_supports(
    descriptor: &ProgramDescriptor,
    relations: &Relations,
    supports: &mut SupportMap,
) {
    for relation in &descriptor.image().relations {
        if relation.kind != RelationKind::Input {
            continue;
        }
        for row in &relations[&relation.id] {
            supports
                .entry(FactReference::new(relation.id, row.clone()))
                .or_default()
                .insert(Support::Input);
        }
    }
}

fn affected_derived(
    descriptor: &ProgramDescriptor,
    changed: &BTreeSet<RelationId>,
) -> BTreeSet<RelationId> {
    let mut active = BTreeSet::new();
    let mut pending = changed.iter().copied().collect::<VecDeque<_>>();
    let mut visited = changed.clone();
    while let Some(relation) = pending.pop_front() {
        for dependent in descriptor.dependents(relation) {
            if visited.insert(*dependent) {
                pending.push_back(*dependent);
            }
            if descriptor
                .relation(*dependent)
                .is_some_and(|item| item.kind == RelationKind::Derived)
            {
                active.insert(*dependent);
            }
        }
    }
    active
}

fn diff_relations<P: Program>(
    descriptor: &'static ProgramDescriptor,
    old: &Relations,
    new: &Relations,
) -> ChangeBatch<P> {
    let mut changes = Vec::new();
    for (relation, before) in old {
        let after = &new[relation];
        changes.extend(before.difference(after).cloned().map(|row| Change {
            relation: *relation,
            kind: ChangeKind::Retracted,
            row,
        }));
        changes.extend(after.difference(before).cloned().map(|row| Change {
            relation: *relation,
            kind: ChangeKind::Added,
            row,
        }));
    }
    changes.sort();
    ChangeBatch {
        descriptor,
        changes,
        marker: PhantomData,
    }
}

fn evaluation_digests(descriptor: &ProgramDescriptor, relations: &Relations) -> EvaluationDigests {
    EvaluationDigests {
        program: descriptor.digest(),
        input: digest_relations(descriptor, relations, RelationKind::Input),
        output: digest_relations(descriptor, relations, RelationKind::Derived),
    }
}

fn digest_relations(
    descriptor: &ProgramDescriptor,
    relations: &Relations,
    kind: RelationKind,
) -> Digest {
    let mut bytes = Vec::new();
    let mut declarations = descriptor.image().relations.iter().collect::<Vec<_>>();
    declarations.sort_by_key(|relation| relation.id);
    for relation in declarations {
        if relation.kind != kind {
            continue;
        }
        bytes.extend_from_slice(&relation.id.value().to_be_bytes());
        bytes.extend_from_slice(&(relations[&relation.id].len() as u64).to_be_bytes());
        for row in &relations[&relation.id] {
            bytes.extend_from_slice(&(row.len() as u64).to_be_bytes());
            for value in row {
                value.canonical_bytes(&mut bytes);
            }
        }
    }
    Digest::of_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_exact_columns_and_wildcards() {
        let row = vec![Value::Text("a".to_owned()), Value::I64(2)];
        assert!(pattern_matches(&row, &[None, Some(Value::I64(2))]));
        assert!(!pattern_matches(
            &row,
            &[Some(Value::Text("b".to_owned())), None]
        ));
    }

    #[test]
    fn sum_is_checked() {
        let rule = RuleImage {
            id: crate::RuleId::new(0),
            identity: "r".to_owned(),
            name: "r".to_owned(),
            head: AtomImage {
                relation: RelationId::new(0),
                terms: vec![],
            },
            body: vec![],
            stratum: 0,
        };
        let matches = [i64::MAX, 1]
            .into_iter()
            .map(|value| BodyMatch {
                bindings: BTreeMap::from([(0, Value::I64(value))]),
                premises: BTreeSet::new(),
                absences: BTreeSet::new(),
            })
            .collect::<Vec<_>>();
        assert!(matches!(
            aggregate_value(&rule, Aggregate::Sum, 0, &matches),
            Err(StateError::AggregateOverflow { .. })
        ));
    }

    #[test]
    fn type_helper_is_closed() {
        assert!(
            Value::Tuple(vec![Value::Bool(true)])
                .conforms_to(&crate::ValueType::Tuple(vec![crate::ValueType::Bool]))
        );
    }
}
