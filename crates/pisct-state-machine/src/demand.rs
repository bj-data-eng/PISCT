//! Read-only typed demand queries and observable dependency scope.

use crate::{Machine, Program, QueryError, Relation, RelationId};
use std::collections::{BTreeSet, VecDeque};

/// Deterministic scope evidence for one demand query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DemandStats {
    relevant_relations: Vec<RelationId>,
    visible_rows_in_scope: usize,
}

impl DemandStats {
    /// The target relation and every transitive rule dependency.
    #[must_use]
    pub fn relevant_relations(&self) -> &[RelationId] {
        &self.relevant_relations
    }

    /// Rows present across the declarative dependency scope at query time.
    #[must_use]
    pub const fn visible_rows_in_scope(&self) -> usize {
        self.visible_rows_in_scope
    }
}

/// Rows and scope evidence from a nonmutating demand query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DemandResult<T> {
    rows: Vec<T>,
    stats: DemandStats,
}

impl<T> DemandResult<T> {
    /// Canonically ordered matching rows.
    #[must_use]
    pub fn rows(&self) -> &[T] {
        &self.rows
    }

    /// Consume the result and return its rows.
    #[must_use]
    pub fn into_rows(self) -> Vec<T> {
        self.rows
    }

    /// Observable dependency scope. It excludes unrelated relation families.
    #[must_use]
    pub const fn stats(&self) -> &DemandStats {
        &self.stats
    }
}

impl<P: Program> Machine<P> {
    /// Query a typed pattern while reporting its exact declarative dependency scope.
    ///
    /// Demand is a read-only projection over the machine's current closure. It
    /// cannot install rules, consume pending work, advance a basis, or mutate a
    /// change feed.
    pub fn demand<R>(&self, pattern: &R::Pattern) -> Result<DemandResult<R::Row>, QueryError>
    where
        R: Relation<Program = P>,
    {
        let descriptor = self.descriptor();
        let rows = self.query::<R>(pattern)?;
        let mut relevant = BTreeSet::from([R::ID]);
        let mut pending = VecDeque::from([R::ID]);
        while let Some(relation) = pending.pop_front() {
            for dependency in descriptor.dependencies(relation) {
                if relevant.insert(*dependency) {
                    pending.push_back(*dependency);
                }
            }
        }
        let visible_rows_in_scope = relevant
            .iter()
            .map(|relation| self.raw_relation(*relation).len())
            .sum();
        Ok(DemandResult {
            rows,
            stats: DemandStats {
                relevant_relations: relevant.into_iter().collect(),
                visible_rows_in_scope,
            },
        })
    }
}
