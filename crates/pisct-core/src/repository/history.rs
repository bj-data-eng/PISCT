use std::{collections::BTreeSet, fmt, num::NonZeroU64};

use pisct_git::{ChangeScope, RepositoryObservation, SpanBasis, SpanEvidence};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{CompletionReference, CoreError, ErrorKind, Phase, RepositoryKey, Result};

use super::{
    GitScope, PortableRepositorySnapshot, PortableSpanBasis, PortableSpanEvidence,
    RepositoryHeadIdentity, RepositoryImpact, RepositoryRevision, RepositorySpanBasis,
    RepositorySpanEvidence, SourceBasis, SourceRevision, WorkspaceEpoch, WorktreeLocation,
    advance_source_basis_for_impact, portable_span_impact, span_impact,
};

/// Why one immutable logical repository revision was established.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub enum RepositoryChangeKind {
    Attach,
    Adopt,
    Reattach,
}

/// Exact lifecycle completion whose terminal return established a revision.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(crate) struct RepositoryChangeProvenance(CompletionReference);

impl RepositoryChangeProvenance {
    pub(crate) const fn new(completion: CompletionReference) -> Self {
        Self(completion)
    }

    pub(crate) const fn completion(&self) -> &CompletionReference {
        &self.0
    }
}

#[derive(Clone, Eq, PartialEq)]
enum RepositoryOwnership {
    Active(RepositoryChangeProvenance),
    Retired,
}

/// One immutable Git-basis document in a repository's contiguous history.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub(crate) struct RepositoryBasis {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    predecessor: Option<RepositoryRevision>,
    established_workspace_epoch: WorkspaceEpoch,
    kind: RepositoryChangeKind,
    whole_repository_basis: PortableSpanBasis,
    impact: RepositoryImpact,
    #[serde(skip)]
    ownership: Option<RepositoryOwnership>,
    span_proof: Option<PortableSpanEvidence>,
}

impl fmt::Debug for RepositoryBasis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryBasis")
            .field("repository", &self.repository)
            .field("revision", &self.revision)
            .field("predecessor", &self.predecessor)
            .field(
                "established_workspace_epoch",
                &self.established_workspace_epoch,
            )
            .field("kind", &self.kind)
            .field("impact", &self.impact)
            .field("provenance", &self.provenance())
            .field("owner_retired", &self.owner_retired())
            .finish_non_exhaustive()
    }
}

/// Grouped constructor input for one immutable repository basis.
///
/// Physical observations are deliberately crate-private: callers outside the
/// core receive only the portable logical revision established from them.
pub(crate) struct RepositoryBasisParts {
    pub(crate) repository: RepositoryKey,
    pub(crate) revision: RepositoryRevision,
    pub(crate) predecessor: Option<RepositoryRevision>,
    pub(crate) established_workspace_epoch: WorkspaceEpoch,
    pub(crate) kind: RepositoryChangeKind,
    pub(crate) observation: RepositoryObservation,
    pub(crate) impact: RepositoryImpact,
    pub(crate) provenance: Option<RepositoryChangeProvenance>,
}

impl RepositoryBasis {
    pub(crate) fn new(parts: RepositoryBasisParts) -> Result<Self> {
        Self::new_with_span_proof(parts, None)
    }

    pub(crate) fn new_with_span_proof(
        parts: RepositoryBasisParts,
        span_proof: Option<SpanEvidence>,
    ) -> Result<Self> {
        let RepositoryBasisParts {
            repository,
            revision,
            predecessor,
            established_workspace_epoch,
            kind,
            observation,
            impact,
            provenance,
        } = parts;
        let expected_predecessor = revision
            .get()
            .checked_sub(1)
            .and_then(NonZeroU64::new)
            .map(RepositoryRevision);
        if predecessor != expected_predecessor {
            return Err(invalid(
                "repository basis predecessor must be the exact prior revision",
            ));
        }
        if provenance.as_ref().is_some_and(|owner| {
            owner.completion().execution().project().workspace() != repository.workspace()
        }) {
            return Err(invalid(
                "repository owner completion belongs to another workspace",
            ));
        }
        let shape_is_valid = match (kind, &impact, revision, &provenance, &span_proof) {
            (
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                RepositoryRevision::INITIAL,
                None,
                None,
            ) => true,
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, None, Some(_))
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, Some(_), Some(_))
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, Some(_), None)
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::EntireRepository, _, None, None)
                if revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository,
                _,
                None,
                None,
            ) if revision != RepositoryRevision::INITIAL => true,
            _ => false,
        };
        if !shape_is_valid {
            return Err(invalid(
                "repository change kind, impact, revision, and provenance contradict one another",
            ));
        }
        let snapshot = PortableRepositorySnapshot::from_observation(&observation)?;
        if let Some(proof) = span_proof.as_ref()
            && (!snapshot.matches_span_end(proof) || span_impact(proof)? != impact)
        {
            return Err(invalid(
                "repository span proof does not exactly prove its adopted observation and path impact",
            ));
        }
        let whole_repository_basis = PortableSpanBasis::from_native(
            &SpanBasis::capture(&observation, ChangeScope::entire_repository()).map_err(
                |error| {
                    CoreError::with_source(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "repository basis requires a clean complete observation",
                        error,
                    )
                },
            )?,
        )?;
        let span_proof = span_proof
            .as_ref()
            .map(PortableSpanEvidence::from_native)
            .transpose()?;
        Ok(Self {
            repository,
            revision,
            predecessor,
            established_workspace_epoch,
            kind,
            whole_repository_basis,
            impact,
            ownership: provenance.map(RepositoryOwnership::Active),
            span_proof,
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn revision(&self) -> RepositoryRevision {
        self.revision
    }

    #[must_use]
    pub const fn predecessor(&self) -> Option<RepositoryRevision> {
        self.predecessor
    }

    #[must_use]
    pub const fn established_workspace_epoch(&self) -> WorkspaceEpoch {
        self.established_workspace_epoch
    }

    #[must_use]
    pub const fn kind(&self) -> RepositoryChangeKind {
        self.kind
    }

    pub(crate) fn snapshot(&self) -> Result<PortableRepositorySnapshot> {
        Ok(self.whole_repository_basis.observation.snapshot.clone())
    }

    pub(crate) fn head_identity(&self) -> RepositoryHeadIdentity {
        self.whole_repository_basis
            .observation
            .snapshot
            .head_identity()
    }

    pub(crate) fn location(&self) -> WorktreeLocation {
        self.whole_repository_basis
            .observation
            .identity
            .worktree_root
            .clone()
    }

    pub(crate) fn native_span_basis(&self) -> Result<SpanBasis> {
        self.whole_repository_basis.native()
    }

    #[must_use]
    pub const fn impact(&self) -> &RepositoryImpact {
        &self.impact
    }

    #[must_use]
    pub fn provenance(&self) -> Option<&RepositoryChangeProvenance> {
        match &self.ownership {
            Some(RepositoryOwnership::Active(provenance)) => Some(provenance),
            Some(RepositoryOwnership::Retired) | None => None,
        }
    }

    pub(crate) fn attach_provenance(
        &mut self,
        provenance: RepositoryChangeProvenance,
    ) -> Result<()> {
        if self.ownership.is_some()
            || self.kind != RepositoryChangeKind::Adopt
            || !matches!(self.impact, RepositoryImpact::Paths(_))
            || self.revision == RepositoryRevision::INITIAL
            || provenance.completion().execution().project().workspace()
                != self.repository.workspace()
        {
            return Err(corrupt(
                "repository owner provenance contradicts its Git-basis revision",
            ));
        }
        self.ownership = Some(RepositoryOwnership::Active(provenance));
        Ok(())
    }

    pub(crate) fn retire_owner(&mut self) -> Result<()> {
        if self.ownership.is_some()
            || self.kind != RepositoryChangeKind::Adopt
            || !matches!(self.impact, RepositoryImpact::Paths(_))
            || self.revision == RepositoryRevision::INITIAL
        {
            return Err(corrupt(
                "retired repository ownership contradicts its Git-basis revision",
            ));
        }
        self.ownership = Some(RepositoryOwnership::Retired);
        Ok(())
    }

    pub(crate) fn retire_provenance(&mut self) -> Result<()> {
        if !matches!(
            self.ownership.as_ref(),
            Some(RepositoryOwnership::Active(_))
        ) || self.kind != RepositoryChangeKind::Adopt
            || !matches!(self.impact, RepositoryImpact::Paths(_))
            || self.revision == RepositoryRevision::INITIAL
        {
            return Err(corrupt(
                "repository ownership retirement requires one live owner",
            ));
        }
        self.ownership = Some(RepositoryOwnership::Retired);
        Ok(())
    }

    #[must_use]
    pub(crate) const fn owner_retired(&self) -> bool {
        matches!(self.ownership.as_ref(), Some(RepositoryOwnership::Retired))
    }

    const fn span_proof(&self) -> Option<&PortableSpanEvidence> {
        self.span_proof.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryBasisWire {
    repository: RepositoryKey,
    revision: RepositoryRevision,
    predecessor: Option<RepositoryRevision>,
    established_workspace_epoch: WorkspaceEpoch,
    kind: RepositoryChangeKind,
    whole_repository_basis: PortableSpanBasis,
    impact: RepositoryImpact,
    span_proof: Option<PortableSpanEvidence>,
}

impl<'de> Deserialize<'de> for RepositoryBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryBasisWire::deserialize(deserializer)?;
        let expected_predecessor = wire
            .revision
            .get()
            .checked_sub(1)
            .and_then(NonZeroU64::new)
            .map(RepositoryRevision);
        if wire.predecessor != expected_predecessor {
            return Err(de::Error::custom(
                "repository basis predecessor must be the exact prior revision",
            ));
        }
        let shape_is_valid = match (wire.kind, &wire.impact, wire.revision, &wire.span_proof) {
            (
                RepositoryChangeKind::Attach,
                RepositoryImpact::EntireRepository,
                RepositoryRevision::INITIAL,
                None,
            ) => true,
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, Some(_))
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            // Owner provenance is stored in its own retractable relation and is
            // joined after every Git-basis document has decoded.
            (RepositoryChangeKind::Adopt, RepositoryImpact::Paths(_), _, None)
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (RepositoryChangeKind::Adopt, RepositoryImpact::EntireRepository, _, None)
                if wire.revision != RepositoryRevision::INITIAL =>
            {
                true
            }
            (
                RepositoryChangeKind::Reattach,
                RepositoryImpact::None | RepositoryImpact::EntireRepository,
                _,
                None,
            ) if wire.revision != RepositoryRevision::INITIAL => true,
            _ => false,
        };
        if !shape_is_valid {
            return Err(de::Error::custom(
                "repository basis change shape is not canonical",
            ));
        }
        let snapshot = &wire.whole_repository_basis.observation.snapshot;
        let proof_is_invalid = wire.span_proof.as_ref().is_some_and(|proof| {
            !snapshot.matches_portable_span_end(proof)
                || !matches!(portable_span_impact(proof), Ok(ref impact) if impact == &wire.impact)
        });
        if !wire.whole_repository_basis.scope.is_entire_repository() || proof_is_invalid {
            return Err(de::Error::custom(
                "repository basis physical evidence is internally inconsistent",
            ));
        }
        Ok(Self {
            repository: wire.repository,
            revision: wire.revision,
            predecessor: wire.predecessor,
            established_workspace_epoch: wire.established_workspace_epoch,
            kind: wire.kind,
            whole_repository_basis: wire.whole_repository_basis,
            impact: wire.impact,
            ownership: None,
            span_proof: wire.span_proof,
        })
    }
}

/// Compact public pointer to the current logical repository attachment.
///
/// Physical locations and Git observations remain private immutable evidence
/// in [`RepositoryBasis`]; queries never serialize them as public authority.
#[derive(Clone, Eq, PartialEq, Serialize)]
pub struct RepositoryAttachment {
    repository: RepositoryKey,
    current_revision: RepositoryRevision,
    result_workspace_epoch: WorkspaceEpoch,
}

impl fmt::Debug for RepositoryAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryAttachment")
            .field("repository", &self.repository)
            .field("current_revision", &self.current_revision)
            .field("result_workspace_epoch", &self.result_workspace_epoch)
            .finish_non_exhaustive()
    }
}

impl RepositoryAttachment {
    #[must_use]
    pub(crate) fn from_basis(basis: &RepositoryBasis) -> Self {
        Self {
            repository: basis.repository.clone(),
            current_revision: basis.revision,
            result_workspace_epoch: basis.established_workspace_epoch,
        }
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        &self.repository
    }

    #[must_use]
    pub const fn current_revision(&self) -> RepositoryRevision {
        self.current_revision
    }

    #[must_use]
    pub const fn result_workspace_epoch(&self) -> WorkspaceEpoch {
        self.result_workspace_epoch
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
struct RepositoryAttachmentWire {
    repository: RepositoryKey,
    current_revision: RepositoryRevision,
    result_workspace_epoch: WorkspaceEpoch,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    RepositoryAttachment,
    RepositoryAttachmentWire,
    "RepositoryAttachment"
);

impl<'de> Deserialize<'de> for RepositoryAttachment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RepositoryAttachmentWire::deserialize(deserializer)?;
        Ok(Self {
            repository: wire.repository,
            current_revision: wire.current_revision,
            result_workspace_epoch: wire.result_workspace_epoch,
        })
    }
}

/// Complete contiguous logical history for one repository attachment.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct RepositoryLedger {
    attachment: RepositoryAttachment,
    history: Box<[RepositoryBasis]>,
}

impl fmt::Debug for RepositoryLedger {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RepositoryLedger")
            .field("attachment", &self.attachment)
            .field("history_len", &self.history.len())
            .finish()
    }
}

impl RepositoryLedger {
    pub fn new(attachment: RepositoryAttachment, history: Vec<RepositoryBasis>) -> Result<Self> {
        if history.is_empty() {
            return Err(corrupt(
                "an attached repository has no immutable basis history",
            ));
        }
        for (index, basis) in history.iter().enumerate() {
            let expected = RepositoryRevision::new(
                u64::try_from(index)
                    .ok()
                    .and_then(|value| value.checked_add(1))
                    .ok_or_else(|| corrupt("basis history index overflowed"))?,
            )
            .map_err(|_| corrupt("basis history revision overflowed"))?;
            if basis.repository() != attachment.repository() || basis.revision() != expected {
                return Err(corrupt(
                    "repository basis history is not contiguous for its attachment",
                ));
            }
            if let Some(previous) = index.checked_sub(1).and_then(|index| history.get(index)) {
                if previous.established_workspace_epoch() >= basis.established_workspace_epoch() {
                    return Err(corrupt(
                        "repository basis workspace epochs are not strictly increasing",
                    ));
                }
                match basis.kind() {
                    RepositoryChangeKind::Attach => {
                        return Err(corrupt(
                            "only the first repository basis can attach the repository",
                        ));
                    }
                    RepositoryChangeKind::Adopt => {
                        if basis.location() != previous.location()
                            || basis.snapshot()? == previous.snapshot()?
                        {
                            return Err(corrupt(
                                "repository adoption must change source at the current attachment",
                            ));
                        }
                        if let RepositoryImpact::Paths(_) = basis.impact() {
                            let proof = basis.span_proof();
                            if basis.provenance().is_none()
                                && !basis.owner_retired()
                                && proof.is_none()
                            {
                                return Err(corrupt(
                                    "path-scoped repository adoption lacks span proof",
                                ));
                            }
                            if let Some(proof) = proof
                                && (proof.base() != &previous.snapshot()?.commit
                                    || proof.reference() != &previous.snapshot()?.reference
                                    || proof.identity
                                        != previous.whole_repository_basis.observation.identity
                                    || basis.whole_repository_basis.observation.identity
                                        != proof.identity
                                    || !basis.snapshot()?.matches_portable_span_end(proof)
                                    || basis.snapshot()?.status != previous.snapshot()?.status
                                    || portable_span_impact(proof).map_err(as_corrupt)?
                                        != *basis.impact())
                            {
                                return Err(corrupt(
                                    "path-scoped repository adoption proof contradicts its predecessor or result",
                                ));
                            }
                        }
                        if basis.owner_retired() && basis.provenance().is_some() {
                            return Err(corrupt(
                                "retired repository ownership has contradictory evidence",
                            ));
                        }
                    }
                    RepositoryChangeKind::Reattach => {
                        if basis.location() == previous.location() {
                            return Err(corrupt(
                                "repository reattachment must change the physical worktree location",
                            ));
                        }
                        let equivalent = basis.snapshot()? == previous.snapshot()?;
                        if equivalent != matches!(basis.impact(), RepositoryImpact::None) {
                            return Err(corrupt(
                                "repository reattachment impact contradicts portable source equivalence",
                            ));
                        }
                    }
                }
            } else if basis.kind() != RepositoryChangeKind::Attach {
                return Err(corrupt("first repository basis is not an attachment"));
            }
        }
        let latest = history.last().expect("history is nonempty");
        if latest.revision() != attachment.current_revision()
            || latest.established_workspace_epoch() != attachment.result_workspace_epoch()
        {
            return Err(corrupt(
                "repository attachment pointer disagrees with its latest immutable basis",
            ));
        }
        Ok(Self {
            attachment,
            history: history.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn repository(&self) -> &RepositoryKey {
        self.attachment.repository()
    }

    #[must_use]
    pub const fn attachment(&self) -> &RepositoryAttachment {
        &self.attachment
    }

    #[must_use]
    pub fn current_basis(&self) -> &RepositoryBasis {
        self.history
            .last()
            .expect("ledger construction requires a basis")
    }

    #[must_use]
    pub fn history(&self) -> &[RepositoryBasis] {
        &self.history
    }

    #[must_use]
    pub fn basis(&self, revision: RepositoryRevision) -> Option<&RepositoryBasis> {
        usize::try_from(revision.get() - 1)
            .ok()
            .and_then(|index| self.history.get(index))
    }

    /// Returns the newest logical revision whose adopted content can affect
    /// this exact authored scope. Equivalent reattachments do not advance
    /// scope currentness, while the initial attachment establishes all paths.
    pub fn effective_revision(&self, scope: &GitScope) -> Result<RepositoryRevision> {
        self.effective_revision_through(scope, self.attachment.current_revision())
    }

    fn effective_revision_through(
        &self,
        scope: &GitScope,
        through: RepositoryRevision,
    ) -> Result<RepositoryRevision> {
        if scope.repository() != self.repository().repository() {
            return Err(invalid(
                "Git scope belongs to a different repository attachment",
            ));
        }
        let count = usize::try_from(through.get())
            .map_err(|_| corrupt("repository revision does not fit history indexing"))?;
        if count > self.history.len() {
            return Err(corrupt(
                "repository effective-revision query exceeds immutable history",
            ));
        }
        Ok(self
            .history
            .iter()
            .take(count)
            .rev()
            .find(|basis| {
                basis.revision() == RepositoryRevision::INITIAL || basis.impact().intersects(scope)
            })
            .map_or(RepositoryRevision::INITIAL, RepositoryBasis::revision))
    }

    /// Proves that one persisted logical source revision was an effective
    /// authority point for its exact scope in this immutable ledger. The
    /// revision may be stale today; it may not be nonexistent or a
    /// reattachment/path adoption that never affected the scope.
    pub(crate) fn validate_historical_source_revision(
        &self,
        source: &SourceRevision,
    ) -> Result<()> {
        if source.scope().repository() != self.repository().repository()
            || self.basis(source.repository_revision()).is_none()
            || self.effective_revision_through(source.scope(), source.repository_revision())?
                != source.repository_revision()
        {
            return Err(corrupt(
                "persisted source revision is not effective in its repository history",
            ));
        }
        Ok(())
    }

    /// Validates a frozen physical assignment basis even when its owner is
    /// still live or returns without an adopted span. The baseline must be an
    /// exact historical repository observation, and each logical scope must
    /// have been effective at that observation's ledger revision.
    pub(crate) fn validate_assignment_span(&self, assignment: &RepositorySpanBasis) -> Result<()> {
        if assignment.repository() != self.repository() {
            return Err(corrupt(
                "repository assignment span belongs to another repository",
            ));
        }
        let mut matched_effective_baseline = false;
        for captured in self.history.iter().filter(|basis| {
            basis.whole_repository_basis.observation == assignment.portable_basis().observation
        }) {
            let mut all_sources_were_effective = true;
            for source in assignment.source_basis().revisions() {
                if source.scope().repository() != self.repository().repository()
                    || self.effective_revision_through(source.scope(), captured.revision())?
                        != source.repository_revision()
                {
                    all_sources_were_effective = false;
                    break;
                }
            }
            if all_sources_were_effective {
                matched_effective_baseline = true;
                break;
            }
        }
        if !matched_effective_baseline {
            return Err(corrupt(
                "repository assignment span has no historical physical baseline at which its source was effective",
            ));
        }
        Ok(())
    }

    /// Cross-validates the repository-history half of one completed worker
    /// span. The lifecycle assignment and result are immutable, but only the
    /// repository ledger can prove that their logical successor was adopted
    /// with the exact physical start/end and path impact.
    pub(crate) fn validate_completion_span(
        &self,
        assignment: &RepositorySpanBasis,
        evidence: &RepositorySpanEvidence,
        completion: &CompletionReference,
    ) -> Result<()> {
        self.validate_owner_span(
            assignment,
            evidence,
            &RepositoryChangeProvenance::new(completion.clone()),
        )
    }

    /// Cross-validates a repository adoption performed while accepting one
    /// source-reconciling attestation. The assignment freezes the exact
    /// authored scopes, while the repository basis retains the whole-repository
    /// span needed to prove that no sibling path was hidden by projection.
    pub(crate) fn validate_attestation_completion(
        &self,
        before: &SourceBasis,
        after: &SourceBasis,
        declared_scopes: &[GitScope],
        completion: &CompletionReference,
    ) -> Result<Option<RepositoryRevision>> {
        if !before.has_same_scopes(after) {
            return Err(corrupt(
                "attestation repository adoption changed its source-scope identity",
            ));
        }
        let owned = self
            .history
            .iter()
            .filter(|basis| {
                basis
                    .provenance()
                    .is_some_and(|owner| owner.completion() == completion)
            })
            .collect::<Vec<_>>();
        if owned.len() > 1 {
            return Err(corrupt(
                "one attestation completion adopted one repository more than once",
            ));
        }

        let before_revisions = before
            .revisions()
            .iter()
            .filter(|revision| revision.scope().repository() == self.repository().repository())
            .collect::<Vec<_>>();
        let mut changed = BTreeSet::new();
        for revision in &before_revisions {
            let after_revision = after.revision_for(revision.scope()).ok_or_else(|| {
                corrupt("attestation post-source authority omitted a frozen scope")
            })?;
            if after_revision != revision.repository_revision() {
                changed.insert(after_revision);
            }
        }
        let Some(adopted) = owned.first().copied() else {
            if !changed.is_empty() {
                return Err(corrupt(
                    "attestation source authority advanced without an owned repository basis",
                ));
            }
            return Ok(None);
        };
        if before_revisions.is_empty()
            || changed != BTreeSet::from([adopted.revision()])
            || adopted.span_proof().is_none()
        {
            return Err(corrupt(
                "attestation repository adoption lacks its exact source transition or span proof",
            ));
        }
        let RepositoryImpact::Paths(paths) = adopted.impact() else {
            return Err(corrupt(
                "attestation repository adoption is not path-scoped",
            ));
        };
        let allowed = declared_scopes
            .iter()
            .filter(|scope| scope.repository() == self.repository().repository())
            .collect::<Vec<_>>();
        if allowed.is_empty()
            || paths.paths().iter().any(|path| {
                !allowed
                    .iter()
                    .any(|scope| scope.contains_path(self.repository().repository(), path))
            })
        {
            return Err(corrupt(
                "attestation repository adoption exceeds its exact authored scopes",
            ));
        }
        let predecessor = adopted
            .predecessor()
            .and_then(|revision| self.basis(revision))
            .ok_or_else(|| corrupt("attestation repository adoption lacks its predecessor"))?;
        for revision in before_revisions {
            if self.effective_revision_through(revision.scope(), predecessor.revision())?
                != revision.repository_revision()
            {
                return Err(corrupt(
                    "attestation repository adoption did not start from frozen source authority",
                ));
            }
            let expected = if adopted.impact().intersects(revision.scope()) {
                adopted.revision()
            } else {
                revision.repository_revision()
            };
            if after.revision_for(revision.scope()) != Some(expected) {
                return Err(corrupt(
                    "attestation repository adoption contradicts its post-source authority",
                ));
            }
        }
        Ok(Some(adopted.revision()))
    }

    fn validate_owner_span(
        &self,
        assignment: &RepositorySpanBasis,
        evidence: &RepositorySpanEvidence,
        provenance: &RepositoryChangeProvenance,
    ) -> Result<()> {
        let assignment_basis = assignment.portable_basis();
        let span = evidence.portable_evidence();
        if assignment.repository() != self.repository()
            || evidence.repository() != self.repository()
            || assignment.source_basis() != evidence.before_basis()
            || assignment_basis.observation.identity != span.identity
            || &assignment_basis.observation.snapshot.commit != span.base()
            || &assignment_basis.scope != span.scope()
            || &assignment_basis.observation.snapshot.reference != span.reference()
        {
            return Err(corrupt(
                "repository span disagrees with its frozen physical assignment basis",
            ));
        }
        let revision = evidence.adopted_revision().map_err(as_corrupt)?;
        let adopted = self
            .basis(revision)
            .ok_or_else(|| corrupt("repository span references a missing adopted basis"))?;
        let predecessor = adopted
            .predecessor()
            .and_then(|revision| self.basis(revision))
            .ok_or_else(|| corrupt("repository span lacks its predecessor basis"))?;
        let impact = evidence.impact().map_err(as_corrupt)?;
        for before in assignment.source_basis().revisions() {
            if self.effective_revision_through(before.scope(), predecessor.revision())?
                != before.repository_revision()
            {
                return Err(corrupt(
                    "repository span did not start from the effective predecessor authority",
                ));
            }
        }
        let expected_after =
            advance_source_basis_for_impact(assignment.source_basis(), revision, &impact)?;
        if adopted.kind() != RepositoryChangeKind::Adopt
            || adopted.provenance() != Some(provenance)
            || adopted.impact() != &impact
            || evidence.after_basis() != &expected_after
            || adopted.span_proof().is_some()
            || predecessor.snapshot()? != assignment_basis.observation.snapshot
            || predecessor.whole_repository_basis.observation.identity
                != assignment_basis.observation.identity
            || adopted.whole_repository_basis.observation.identity != span.identity
            || !adopted.snapshot()?.matches_portable_span_end(span)
            || adopted.snapshot()?.status != assignment_basis.observation.snapshot.status
        {
            return Err(corrupt(
                "adopted repository basis contradicts its exact owner span evidence",
            ));
        }
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Repository, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn as_corrupt(error: CoreError) -> CoreError {
    CoreError::with_source(
        ErrorKind::CorruptState,
        Phase::Decode,
        "persisted repository evidence violates its domain contract",
        error,
    )
}
