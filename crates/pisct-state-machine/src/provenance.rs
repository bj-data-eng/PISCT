//! Finite, deterministic proof data for visible facts.

use crate::{EvaluationDigests, RelationId, RuleId, SourceBasis, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical reference to one relation row.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FactReference {
    /// Relation containing the row.
    pub relation: RelationId,
    /// Declaration-ordered row values.
    pub values: Vec<Value>,
}

/// Canonical ground-or-wildcard pattern whose absence supported a rule.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AbsenceReference {
    /// Relation tested by negation.
    pub relation: RelationId,
    /// One optional value per field; `None` is an existential wildcard.
    pub pattern: Vec<Option<Value>>,
}

impl FactReference {
    pub(crate) fn new(relation: RelationId, values: Vec<Value>) -> Self {
        Self { relation, values }
    }
}

/// One immediate, non-recursively-expanded reason that a fact is visible.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Support {
    /// The host supplied this input fact.
    Input,
    /// A nonaggregate rule matched these premises and absences.
    Rule {
        /// Rule that produced the fact.
        rule: RuleId,
        /// Visible positive premises.
        premises: Vec<FactReference>,
        /// Ground tuples whose absence was required.
        absences: Vec<AbsenceReference>,
    },
    /// An aggregate rule folded these distinct contributing matches.
    Aggregate {
        /// Rule that produced the fact.
        rule: RuleId,
        /// Canonical positive contributors across all matches.
        contributors: Vec<FactReference>,
        /// Ground absences required by the matches.
        absences: Vec<AbsenceReference>,
        /// Number of distinct body matches folded into the output.
        match_count: u64,
    },
}

/// The finite reachable proof graph for one fact.
///
/// Nodes carry only immediate supports. Consumers can follow fact references in
/// the node map without recursive expansion or cycle risk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Explanation {
    basis: SourceBasis,
    digests: EvaluationDigests,
    root: FactReference,
    nodes: BTreeMap<FactReference, Vec<Support>>,
}

impl Explanation {
    pub(crate) fn new(
        basis: SourceBasis,
        digests: EvaluationDigests,
        root: FactReference,
        supports: &BTreeMap<FactReference, BTreeSet<Support>>,
    ) -> Self {
        let mut pending = vec![root.clone()];
        let mut seen = BTreeSet::new();
        let mut nodes = BTreeMap::new();
        while let Some(fact) = pending.pop() {
            if !seen.insert(fact.clone()) {
                continue;
            }
            let immediate = supports
                .get(&fact)
                .map(|items| items.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            for support in &immediate {
                match support {
                    Support::Input => {}
                    Support::Rule { premises, .. } => pending.extend(premises.iter().cloned()),
                    Support::Aggregate { contributors, .. } => {
                        pending.extend(contributors.iter().cloned());
                    }
                }
            }
            nodes.insert(fact, immediate);
        }
        Self {
            basis,
            digests,
            root,
            nodes,
        }
    }

    /// Exact external source basis in which the proof was valid.
    #[must_use]
    pub const fn basis(&self) -> SourceBasis {
        self.basis
    }

    /// Program/input/output membership identities in which the proof was valid.
    #[must_use]
    pub const fn digests(&self) -> EvaluationDigests {
        self.digests
    }

    /// Root fact requested by the caller.
    #[must_use]
    pub fn root(&self) -> &FactReference {
        &self.root
    }

    /// Canonically ordered immediate-support nodes.
    #[must_use]
    pub fn nodes(&self) -> &BTreeMap<FactReference, Vec<Support>> {
        &self.nodes
    }
}
