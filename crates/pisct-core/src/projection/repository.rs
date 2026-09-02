//! Normalized persistence projection for portable repository authority.

use std::collections::{BTreeMap, BTreeSet};

use pisct_state_machine::Value;

use crate::{
    CoreError, EffectCheckout, ErrorKind, Phase, RepositoryAttachment, RepositoryKey,
    RepositoryName, RepositoryRevision, Result, RoleAttemptPath, WorkspaceEpoch, WorkspaceName,
    codec::{self, Relation},
    persistence::{Persistence, StateMutation},
    repository::{RepositoryBasis, RepositoryChangeProvenance, RepositoryLedger},
    state::{AuthoritativeFact, DocumentReference, DomainState, referenced_documents_in_facts},
};

const GIT_BASIS_DOCUMENT: &str = "pisct.core.v2.git_basis";
const GIT_BASIS_OWNER_DOCUMENT: &str = "pisct.core.v2.git_basis_owner";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct DecodedRepositoryRows {
    attachments: BTreeMap<RepositoryKey, (RepositoryRevision, WorkspaceEpoch, AuthoritativeFact)>,
    bases: BTreeMap<
        (RepositoryKey, RepositoryRevision),
        (
            RepositoryBasis,
            WorkspaceEpoch,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    owners: BTreeMap<
        (RepositoryKey, RepositoryRevision),
        (
            RepositoryChangeProvenance,
            DocumentReference,
            AuthoritativeFact,
        ),
    >,
    retired: BTreeMap<(RepositoryKey, RepositoryRevision), AuthoritativeFact>,
}

/// One prevalidated repository mutation and its exact rebuilt registry.
pub(crate) struct PreparedRepositoryProjection {
    mutation: StateMutation,
    repositories: BTreeMap<RepositoryKey, RepositoryLedger>,
}

impl PreparedRepositoryProjection {
    pub(crate) fn into_parts(self) -> (StateMutation, BTreeMap<RepositoryKey, RepositoryLedger>) {
        (self.mutation, self.repositories)
    }
}

/// Rebuilds every attached repository from its current pointer and immutable
/// contiguous history. No filesystem access occurs during replay.
pub(crate) fn rebuild_repositories(
    domain: &DomainState,
) -> Result<BTreeMap<RepositoryKey, RepositoryLedger>> {
    rebuild_repositories_with_epoch_policy(domain, true)
}

fn rebuild_repositories_with_epoch_policy(
    domain: &DomainState,
    require_committed_epoch: bool,
) -> Result<BTreeMap<RepositoryKey, RepositoryLedger>> {
    let rows = decode_repository_rows(domain, require_committed_epoch)?;
    let mut repositories = BTreeMap::new();
    for (key, (current_revision, result_epoch, _)) in &rows.attachments {
        let history = rows
            .bases
            .range((key.clone(), RepositoryRevision::INITIAL)..)
            .take_while(|((candidate, _), _)| candidate == key)
            .map(|(_, (basis, _, _, _))| basis.clone())
            .collect::<Vec<_>>();
        let latest = history
            .last()
            .ok_or_else(|| corrupt("repository attachment has no immutable basis history"))?;
        let attachment = RepositoryAttachment::from_basis(latest);
        if attachment.current_revision() != *current_revision
            || attachment.result_workspace_epoch() != *result_epoch
        {
            return Err(corrupt(
                "repository attachment tuple disagrees with its latest immutable basis",
            ));
        }
        let ledger = RepositoryLedger::new(attachment, history)?;
        if repositories.insert(key.clone(), ledger).is_some() {
            return Err(corrupt("duplicate rebuilt repository identity"));
        }
    }
    Ok(repositories)
}

/// Prepares one exact next immutable repository basis under the workspace CAS.
pub(crate) fn prepare_repository_update(
    persistence: &Persistence,
    domain: &DomainState,
    desired: &RepositoryBasis,
) -> Result<PreparedRepositoryProjection> {
    prepare_repository_updates(persistence, domain, std::slice::from_ref(desired))
}

/// Prepares a multi-repository adoption as one all-or-nothing workspace-
/// guarded mutation. This is the worker-return seam: one failed span can never
/// leave another named repository partially advanced.
pub(crate) fn prepare_repository_updates(
    persistence: &Persistence,
    domain: &DomainState,
    desired: &[RepositoryBasis],
) -> Result<PreparedRepositoryProjection> {
    if desired.is_empty() {
        return Err(conflict("repository update set cannot be empty"));
    }
    if desired
        .windows(2)
        .any(|pair| pair[0].repository() >= pair[1].repository())
    {
        return Err(conflict(
            "repository updates must be strictly key-sorted and unique",
        ));
    }

    let current = rebuild_repositories(domain)?;
    let rows = decode_repository_rows(domain, true)?;
    let mut mutation = StateMutation::new();
    let mut facts = domain.cloned_facts();
    let mut documents = domain.cloned_documents();
    let mut expected = current.clone();

    for desired in desired {
        let key = desired.repository();
        let expected_revision = current
            .get(key)
            .map_or(Some(RepositoryRevision::INITIAL), |ledger| {
                ledger.attachment().current_revision().checked_next()
            })
            .ok_or_else(|| resource_limit("repository revision is exhausted"))?;
        if desired.revision() != expected_revision {
            return Err(stale(
                "repository update is not the exact next immutable revision",
            ));
        }
        let expected_predecessor = current
            .get(key)
            .map(|ledger| ledger.attachment().current_revision());
        if desired.predecessor() != expected_predecessor {
            return Err(stale("repository update predecessor is no longer current"));
        }
        let expected_epoch = next_workspace_epoch(domain, key.workspace())?;
        if desired.established_workspace_epoch() != expected_epoch {
            return Err(stale(
                "repository update was prepared against a different workspace epoch",
            ));
        }

        let document =
            persistence.prepare_document(codec::canonical_json(GIT_BASIS_DOCUMENT, desired)?)?;
        let owner_document = desired
            .provenance()
            .map(|owner| {
                persistence
                    .prepare_document(codec::canonical_json(GIT_BASIS_OWNER_DOCUMENT, &owner)?)
            })
            .transpose()?;
        if let Some((_, _, previous)) = rows.attachments.get(key) {
            mutation.retract_fact(previous.clone())?;
            facts.remove(previous);
        }
        let pointer = repository_attachment_fact(key, desired.revision(), expected_epoch)?;
        let basis = git_basis_fact(
            key,
            desired.revision(),
            expected_epoch,
            document.reference(),
        )?;
        mutation.assert_fact(pointer.clone())?;
        mutation.assert_fact(basis.clone())?;
        mutation.create_document(document.clone())?;
        if let Some(owner_document) = owner_document.as_ref() {
            let owner = git_basis_owner_fact(key, desired.revision(), owner_document.reference())?;
            mutation.assert_fact(owner.clone())?;
            mutation.create_document(owner_document.clone())?;
            facts.insert(owner);
        }
        mutation.touch_workspace(key.workspace().clone());
        facts.insert(pointer);
        facts.insert(basis);
        if documents
            .insert(document.reference(), document.value().clone())
            .is_some()
        {
            return Err(conflict(
                "repository update prepared a duplicate document identity",
            ));
        }
        if let Some(owner_document) = owner_document
            && documents
                .insert(owner_document.reference(), owner_document.value().clone())
                .is_some()
        {
            return Err(conflict(
                "repository update prepared a duplicate owner document identity",
            ));
        }

        let mut history = expected
            .get(key)
            .map_or_else(Vec::new, |ledger| ledger.history().to_vec());
        history.push(desired.clone());
        expected.insert(
            key.clone(),
            RepositoryLedger::new(RepositoryAttachment::from_basis(desired), history)?,
        );
    }

    let referenced = referenced_documents_in_facts(&facts)?;
    documents.retain(|reference, _| referenced.contains(reference));
    let proposed = DomainState::from_parts(domain.limits().clone(), facts, documents)?;
    let rebuilt = rebuild_repositories_with_epoch_policy(&proposed, false)?;
    if rebuilt != expected {
        return Err(corrupt(
            "normalized repository rows do not rebuild proposed authority exactly",
        ));
    }

    Ok(PreparedRepositoryProjection {
        mutation,
        repositories: expected,
    })
}

/// Retracts lifecycle-owner cross-relations whose exact role/effect identity
/// is removed by semantic purge. The immutable Git-basis document and logical
/// repository revision remain unchanged; a neutral retirement relation keeps
/// the history shape explicit without retaining the purged path identity.
pub(crate) fn prepare_repository_owner_purge(
    domain: &DomainState,
    removed_roles: &BTreeSet<RoleAttemptPath>,
    removed_effects: &BTreeSet<EffectCheckout>,
) -> Result<PreparedRepositoryProjection> {
    let current = rebuild_repositories(domain)?;
    let rows = decode_repository_rows(domain, true)?;
    let mut mutation = StateMutation::new();
    let mut facts = domain.cloned_facts();
    let mut expected = current.clone();

    for ((key, revision), (owner, _, owner_fact)) in &rows.owners {
        let removed = match owner {
            RepositoryChangeProvenance::Role(attempt) => removed_roles.contains(attempt),
            RepositoryChangeProvenance::Effect(checkout) => removed_effects.contains(checkout),
        };
        if !removed {
            continue;
        }
        let retired_fact = git_basis_retired_fact(key, *revision)?;
        mutation.retract_fact(owner_fact.clone())?;
        mutation.assert_fact(retired_fact.clone())?;
        mutation.touch_workspace(key.workspace().clone());
        facts.remove(owner_fact);
        facts.insert(retired_fact);

        let ledger = expected
            .get(key)
            .ok_or_else(|| corrupt("Git-basis owner has no repository ledger"))?;
        let mut history = ledger.history().to_vec();
        history
            .iter_mut()
            .find(|basis| basis.revision() == *revision)
            .ok_or_else(|| corrupt("Git-basis owner has no immutable basis"))?
            .retire_provenance()?;
        expected.insert(
            key.clone(),
            RepositoryLedger::new(ledger.attachment().clone(), history)?,
        );
    }

    let referenced = referenced_documents_in_facts(&facts)?;
    let mut documents = domain.cloned_documents();
    documents.retain(|reference, _| referenced.contains(reference));
    let proposed = DomainState::from_parts(domain.limits().clone(), facts, documents)?;
    let rebuilt = rebuild_repositories(&proposed)?;
    if rebuilt != expected {
        return Err(corrupt(
            "repository owner purge does not rebuild its exact expected authority",
        ));
    }
    Ok(PreparedRepositoryProjection {
        mutation,
        repositories: expected,
    })
}

fn decode_repository_rows(
    domain: &DomainState,
    require_committed_epoch: bool,
) -> Result<DecodedRepositoryRows> {
    let mut rows = DecodedRepositoryRows::default();
    for fact in domain.facts() {
        let fields = fact.fields();
        match fact.relation() {
            Relation::RepositoryAttachment => {
                let key = repository_key(&fields[0], &fields[1], "repository attachment")?;
                let revision = repository_revision(&fields[2], "repository attachment revision")?;
                let epoch = workspace_epoch(&fields[3], "repository attachment epoch")?;
                if rows
                    .attachments
                    .insert(key, (revision, epoch, fact.clone()))
                    .is_some()
                {
                    return Err(corrupt(
                        "repository has contradictory current attachment pointers",
                    ));
                }
            }
            Relation::GitBasis => {
                let key = repository_key(&fields[0], &fields[1], "Git basis")?;
                let revision = repository_revision(&fields[2], "Git basis revision")?;
                let epoch = workspace_epoch(&fields[3], "Git basis epoch")?;
                let reference = DocumentReference::from_value(&fields[4], "Git basis")?;
                let value = domain
                    .document(reference)
                    .ok_or_else(|| corrupt("Git-basis document is missing"))?;
                let basis = codec::decode_canonical_json::<RepositoryBasis>(
                    value,
                    GIT_BASIS_DOCUMENT,
                    "Git basis",
                )?;
                if basis.repository() != &key
                    || basis.revision() != revision
                    || basis.established_workspace_epoch() != epoch
                {
                    return Err(corrupt("Git-basis tuple and document disagree"));
                }
                if rows
                    .bases
                    .insert((key, revision), (basis, epoch, reference, fact.clone()))
                    .is_some()
                {
                    return Err(corrupt("duplicate immutable Git-basis revision"));
                }
            }
            Relation::GitBasisOwner => {
                let key = repository_key(&fields[0], &fields[1], "Git-basis owner")?;
                let revision = repository_revision(&fields[2], "Git-basis owner revision")?;
                let reference = DocumentReference::from_value(&fields[3], "Git-basis owner")?;
                let value = domain
                    .document(reference)
                    .ok_or_else(|| corrupt("Git-basis owner document is missing"))?;
                let owner = codec::decode_canonical_json::<RepositoryChangeProvenance>(
                    value,
                    GIT_BASIS_OWNER_DOCUMENT,
                    "Git-basis owner",
                )?;
                if rows
                    .owners
                    .insert((key, revision), (owner, reference, fact.clone()))
                    .is_some()
                {
                    return Err(corrupt("duplicate Git-basis owner relation"));
                }
            }
            Relation::GitBasisRetired => {
                let key = repository_key(&fields[0], &fields[1], "retired Git-basis owner")?;
                let revision = repository_revision(&fields[2], "retired Git-basis owner revision")?;
                if rows.retired.insert((key, revision), fact.clone()).is_some() {
                    return Err(corrupt("duplicate retired Git-basis owner relation"));
                }
            }
            _ => {}
        }
    }

    if rows
        .owners
        .keys()
        .any(|identity| rows.retired.contains_key(identity))
    {
        return Err(corrupt(
            "one Git-basis revision cannot have both live and retired ownership",
        ));
    }
    for (identity, (owner, _, _)) in &rows.owners {
        rows.bases
            .get_mut(identity)
            .ok_or_else(|| corrupt("Git-basis owner references a missing basis"))?
            .0
            .attach_provenance(*owner)?;
    }
    for identity in rows.retired.keys() {
        rows.bases
            .get_mut(identity)
            .ok_or_else(|| corrupt("retired Git-basis owner references a missing basis"))?
            .0
            .retire_owner()?;
    }

    for (key, (current, pointer_epoch, _)) in &rows.attachments {
        let history = rows
            .bases
            .range((key.clone(), RepositoryRevision::INITIAL)..)
            .take_while(|((candidate, _), _)| candidate == key)
            .map(|((_, revision), (_, epoch, _, _))| (*revision, *epoch))
            .collect::<Vec<_>>();
        if history.is_empty() {
            return Err(corrupt(
                "repository attachment has no immutable Git-basis history",
            ));
        }
        let expected_len = u64::try_from(history.len())
            .map_err(|_| corrupt("repository history length exceeds u64"))?;
        if history
            .iter()
            .map(|(revision, _)| revision.get())
            .ne(1..=expected_len)
        {
            return Err(corrupt("repository basis history is not contiguous"));
        }
        if history.last().map(|(revision, _)| revision) != Some(current) {
            return Err(corrupt(
                "repository attachment does not point to its latest basis",
            ));
        }
        if history.last().map(|(_, epoch)| epoch) != Some(pointer_epoch) {
            return Err(corrupt(
                "repository attachment and latest basis epochs disagree",
            ));
        }
        if history.windows(2).any(|pair| pair[0].1 >= pair[1].1) {
            return Err(corrupt(
                "repository basis workspace epochs are not strictly increasing",
            ));
        }
        let committed = domain
            .workspace_epoch(key.workspace())
            .map(|anchor| anchor.epoch());
        match committed {
            Some(epoch)
                if require_committed_epoch
                    && history
                        .iter()
                        .any(|(_, basis_epoch)| basis_epoch.get() > epoch) =>
            {
                return Err(corrupt(
                    "repository basis was established after the current workspace epoch",
                ));
            }
            Some(epoch)
                if !require_committed_epoch
                    && history
                        .iter()
                        .any(|(_, basis_epoch)| basis_epoch.get() > epoch.saturating_add(1)) =>
            {
                return Err(corrupt(
                    "proposed repository basis skips the next workspace epoch",
                ));
            }
            None if require_committed_epoch => {
                return Err(corrupt("attached repository has no workspace epoch"));
            }
            None if history
                .iter()
                .any(|(_, basis_epoch)| *basis_epoch != WorkspaceEpoch::INITIAL) =>
            {
                return Err(corrupt(
                    "first repository basis does not establish workspace epoch one",
                ));
            }
            _ => {}
        }
    }
    if rows
        .bases
        .keys()
        .any(|(key, _)| !rows.attachments.contains_key(key))
    {
        return Err(corrupt(
            "Git-basis history exists without a current repository attachment",
        ));
    }
    Ok(rows)
}

fn repository_attachment_fact(
    key: &RepositoryKey,
    revision: RepositoryRevision,
    epoch: WorkspaceEpoch,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::RepositoryAttachment,
        [
            Value::Text(key.workspace().as_str().to_owned()),
            Value::Text(key.repository().as_str().to_owned()),
            Value::U64(revision.get()),
            Value::U64(epoch.get()),
        ],
    )
}

fn git_basis_fact(
    key: &RepositoryKey,
    revision: RepositoryRevision,
    epoch: WorkspaceEpoch,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::GitBasis,
        [
            Value::Text(key.workspace().as_str().to_owned()),
            Value::Text(key.repository().as_str().to_owned()),
            Value::U64(revision.get()),
            Value::U64(epoch.get()),
            document.to_value(),
        ],
    )
}

fn git_basis_owner_fact(
    key: &RepositoryKey,
    revision: RepositoryRevision,
    document: DocumentReference,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::GitBasisOwner,
        [
            Value::Text(key.workspace().as_str().to_owned()),
            Value::Text(key.repository().as_str().to_owned()),
            Value::U64(revision.get()),
            document.to_value(),
        ],
    )
}

fn git_basis_retired_fact(
    key: &RepositoryKey,
    revision: RepositoryRevision,
) -> Result<AuthoritativeFact> {
    AuthoritativeFact::new(
        Relation::GitBasisRetired,
        [
            Value::Text(key.workspace().as_str().to_owned()),
            Value::Text(key.repository().as_str().to_owned()),
            Value::U64(revision.get()),
        ],
    )
}

fn repository_key(
    workspace_value: &Value,
    repository_value: &Value,
    label: &str,
) -> Result<RepositoryKey> {
    let workspace = WorkspaceName::new(text(workspace_value, label)?.to_owned())
        .map_err(|error| corrupt(format!("invalid {label} workspace: {error}")))?;
    let repository = RepositoryName::new(text(repository_value, label)?.to_owned())
        .map_err(|error| corrupt(format!("invalid {label} repository: {error}")))?;
    Ok(RepositoryKey::new(workspace, repository))
}

fn repository_revision(value: &Value, label: &str) -> Result<RepositoryRevision> {
    RepositoryRevision::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn workspace_epoch(value: &Value, label: &str) -> Result<WorkspaceEpoch> {
    WorkspaceEpoch::new(unsigned(value, label)?)
        .map_err(|error| corrupt(format!("invalid {label}: {error}")))
}

fn next_workspace_epoch(domain: &DomainState, workspace: &WorkspaceName) -> Result<WorkspaceEpoch> {
    let next = domain
        .workspace_epoch(workspace)
        .map_or(Some(1), |anchor| anchor.epoch().checked_add(1))
        .ok_or_else(|| resource_limit("workspace epoch is exhausted"))?;
    WorkspaceEpoch::new(next)
}

fn text<'value>(value: &'value Value, label: &str) -> Result<&'value str> {
    match value {
        Value::Text(value) => Ok(value),
        _ => Err(corrupt(format!("{label} is not text"))),
    }
}

fn unsigned(value: &Value, label: &str) -> Result<u64> {
    match value {
        Value::U64(value) => Ok(*value),
        _ => Err(corrupt(format!("{label} is not an unsigned integer"))),
    }
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Repository, message)
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Repository, message)
}

fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Repository, message)
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
