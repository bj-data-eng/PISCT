use std::{collections::BTreeSet, fmt};

use pisct_git::{CommitEvidence, SpanBasis, SpanEvidence};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{CoreError, ErrorKind, Phase, RepositoryKey, Result};

use super::{
    PortableSpanBasis, PortableSpanEvidence, RepositoryImpact, RepositoryPaths, RepositoryRevision,
    SourceBasis, SourceRevision, validate_operational_scopes,
};

/// Physical checkout basis supplied only to a source-mutating assignment.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub(crate) struct RepositorySpanBasis {
    repository: RepositoryKey,
    source_basis: SourceBasis,
    basis: PortableSpanBasis,
}

impl fmt::Debug for RepositorySpanBasis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositorySpanBasis")
            .field("repository", &self.repository)
            .field("source_basis", &self.source_basis)
            .finish_non_exhaustive()
    }
}

impl RepositorySpanBasis {
    pub(crate) fn new(
        repository: RepositoryKey,
        source_basis: SourceBasis,
        basis: SpanBasis,
    ) -> Result<Self> {
        validate_operational_scopes(
            &repository,
            source_basis.scopes().cloned().collect(),
            basis.scope(),
        )?;
        Ok(Self {
            repository,
            source_basis,
            basis: PortableSpanBasis::from_native(&basis)?,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }

    #[must_use]
    pub(super) const fn portable_basis(&self) -> &PortableSpanBasis {
        &self.basis
    }

    pub(crate) fn native_basis(&self) -> Result<SpanBasis> {
        self.basis.native()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositorySpanBasisWire {
    repository: RepositoryKey,
    source_basis: SourceBasis,
    basis: PortableSpanBasis,
}

impl<'de> Deserialize<'de> for RepositorySpanBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositorySpanBasisWire::deserialize(deserializer)?;
        validate_operational_scopes(
            &wire.repository,
            wire.source_basis.scopes().cloned().collect(),
            &wire.basis.scope,
        )
        .map_err(de::Error::custom)?;
        Ok(Self {
            repository: wire.repository,
            source_basis: wire.source_basis,
            basis: wire.basis,
        })
    }
}

/// Repository-explicit evidence for one successfully derived physical span.
#[derive(Clone, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub(crate) struct RepositorySpanEvidence {
    repository: RepositoryKey,
    before_basis: SourceBasis,
    after_basis: SourceBasis,
    evidence: PortableSpanEvidence,
}

impl fmt::Debug for RepositorySpanEvidence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositorySpanEvidence")
            .field("repository", &self.repository)
            .field("before_basis", &self.before_basis)
            .field("after_basis", &self.after_basis)
            .finish_non_exhaustive()
    }
}

impl RepositorySpanEvidence {
    pub(crate) fn new(
        repository: RepositoryKey,
        before_basis: SourceBasis,
        after_basis: SourceBasis,
        evidence: SpanEvidence,
    ) -> Result<Self> {
        Self::from_portable(
            repository,
            before_basis,
            after_basis,
            PortableSpanEvidence::from_native(&evidence)?,
        )
    }

    fn from_portable(
        repository: RepositoryKey,
        before_basis: SourceBasis,
        after_basis: SourceBasis,
        evidence: PortableSpanEvidence,
    ) -> Result<Self> {
        if !before_basis.has_same_scopes(&after_basis)
            || before_basis == after_basis
            || before_basis.revisions().iter().any(|before| {
                after_basis
                    .revision_for(before.scope())
                    .is_none_or(|after| after < before.repository_revision())
            })
        {
            return Err(invalid(
                "repository span evidence must establish changed authority for the same exact scopes",
            ));
        }
        validate_operational_scopes(
            &repository,
            before_basis.scopes().cloned().collect(),
            evidence.scope(),
        )?;
        let value = Self {
            repository,
            before_basis,
            after_basis,
            evidence,
        };
        value.validate_logical_impact()?;
        Ok(value)
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn before_basis(&self) -> &SourceBasis {
        &self.before_basis
    }

    #[must_use]
    pub const fn after_basis(&self) -> &SourceBasis {
        &self.after_basis
    }

    #[must_use]
    pub(super) const fn portable_evidence(&self) -> &PortableSpanEvidence {
        &self.evidence
    }

    pub(super) fn impact(&self) -> Result<RepositoryImpact> {
        portable_span_impact(&self.evidence)
    }

    pub(super) fn adopted_revision(&self) -> Result<RepositoryRevision> {
        let revisions = self
            .before_basis
            .revisions()
            .iter()
            .filter_map(|before| {
                self.after_basis
                    .revision_for(before.scope())
                    .filter(|after| *after != before.repository_revision())
            })
            .collect::<BTreeSet<_>>();
        if revisions.len() != 1 {
            return Err(invalid(
                "repository span evidence must establish one exact adopted revision",
            ));
        }
        Ok(*revisions.iter().next().expect("one revision exists"))
    }

    fn validate_logical_impact(&self) -> Result<()> {
        let impact = self.impact()?;
        let adopted = self.adopted_revision()?;
        for before in self.before_basis.revisions() {
            let after = self
                .after_basis
                .revision_for(before.scope())
                .expect("equal scope sets were checked");
            let changed = after != before.repository_revision();
            if changed != impact.intersects(before.scope()) || changed && after != adopted {
                return Err(invalid(
                    "repository span logical revisions do not exactly match its changed paths",
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn span_impact(evidence: &SpanEvidence) -> Result<RepositoryImpact> {
    impact_from_commits(evidence.commits())
}

pub(super) fn portable_span_impact(evidence: &PortableSpanEvidence) -> Result<RepositoryImpact> {
    impact_from_commits(evidence.commits())
}

fn impact_from_commits(commits: &[CommitEvidence]) -> Result<RepositoryImpact> {
    let paths = commits
        .iter()
        .flat_map(|commit| commit.parent_diffs())
        .flat_map(|diff| diff.changes())
        .map(|change| change.path().clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(RepositoryImpact::Paths(RepositoryPaths::new(paths)?))
}

pub(super) fn advance_source_basis_for_impact(
    before: &SourceBasis,
    next: RepositoryRevision,
    impact: &RepositoryImpact,
) -> Result<SourceBasis> {
    SourceBasis::new(
        before
            .revisions()
            .iter()
            .map(|revision| {
                SourceRevision::new(
                    revision.scope().clone(),
                    if impact.intersects(revision.scope()) {
                        next
                    } else {
                        revision.repository_revision()
                    },
                )
            })
            .collect(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositorySpanEvidenceWire {
    repository: RepositoryKey,
    before_basis: SourceBasis,
    after_basis: SourceBasis,
    evidence: PortableSpanEvidence,
}

impl<'de> Deserialize<'de> for RepositorySpanEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositorySpanEvidenceWire::deserialize(deserializer)?;
        Self::from_portable(
            wire.repository,
            wire.before_basis,
            wire.after_basis,
            wire.evidence,
        )
        .map_err(de::Error::custom)
    }
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Repository, message)
}
