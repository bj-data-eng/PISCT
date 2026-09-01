//! Normalized persistence projection for portable repository authority.

use std::collections::BTreeMap;

use pisct_state_machine::Value;

use crate::{
    CoreError, ErrorKind, Phase, RepositoryAttachment, RepositoryKey, RepositoryName,
    RepositoryRevision, Result, WorkspaceEpoch, WorkspaceName,
    codec::{self, Relation},
    persistence::{Persistence, StateMutation},
    repository::{RepositoryBasis, RepositoryLedger},
    state::{AuthoritativeFact, DocumentReference, DomainState, referenced_documents_in_facts},
};

const GIT_BASIS_DOCUMENT: &str = "pisct.core.v1.git_basis";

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
            _ => {}
        }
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
mod tests {
    use std::process::Command as ProcessCommand;

    use pisct_db::Database;
    use pisct_git::{GitLimits, GitRuntime, RepositoryObservation};
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::repository::WorktreePlatform;
    use crate::{
        CoreLimits, RepositoryChangeKind, RepositoryImpact, repository::RepositoryBasisParts,
    };

    async fn persistence() -> (TempDir, Persistence, DomainState) {
        let directory = tempfile::tempdir().expect("temporary database directory");
        let database = Database::open(directory.path().join("core.db"))
            .await
            .expect("database opens");
        let (persistence, state) = Persistence::open(database, CoreLimits::default())
            .await
            .expect("core persistence opens");
        (directory, persistence, state)
    }

    fn repository() -> TempDir {
        let directory = tempfile::tempdir().expect("temporary repository");
        git(directory.path(), &["init", "-q"]);
        std::fs::write(directory.path().join("tracked.txt"), b"tracked\n")
            .expect("write tracked fixture");
        git(directory.path(), &["add", "tracked.txt"]);
        git(
            directory.path(),
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "-m",
                "fixture",
            ],
        );
        directory
    }

    fn git(repository: &std::path::Path, arguments: &[&str]) {
        let output = ProcessCommand::new("git")
            .current_dir(repository)
            .args(arguments)
            .output()
            .expect("run Git fixture command");
        assert!(
            output.status.success(),
            "Git fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    async fn observation(runtime: &GitRuntime, repository: &TempDir) -> RepositoryObservation {
        let canonical =
            std::fs::canonicalize(repository.path()).expect("canonical repository path");
        runtime
            .inspect_worktree(canonical)
            .await
            .expect("inspect repository fixture")
    }

    fn key(workspace: &str, repository: &str) -> RepositoryKey {
        RepositoryKey::new(
            WorkspaceName::new(workspace).expect("workspace name"),
            RepositoryName::new(repository).expect("repository name"),
        )
    }

    fn basis(
        repository: RepositoryKey,
        revision: u64,
        epoch: u64,
        kind: RepositoryChangeKind,
        observation: &RepositoryObservation,
        impact: RepositoryImpact,
    ) -> RepositoryBasis {
        let revision = RepositoryRevision::new(revision).expect("repository revision");
        RepositoryBasis::new(RepositoryBasisParts {
            repository,
            revision,
            predecessor: revision
                .get()
                .checked_sub(1)
                .filter(|value| *value != 0)
                .map(|value| RepositoryRevision::new(value).expect("predecessor")),
            established_workspace_epoch: WorkspaceEpoch::new(epoch).expect("workspace epoch"),
            kind,
            observation: observation.clone(),
            impact,
            provenance: None,
        })
        .expect("valid repository basis")
    }

    async fn commit_basis(
        persistence: &Persistence,
        state: &DomainState,
        basis: &RepositoryBasis,
    ) -> DomainState {
        let (mutation, expected) = prepare_repository_update(persistence, state, basis)
            .expect("prepare repository update")
            .into_parts();
        let committed = persistence
            .commit(state, mutation)
            .await
            .expect("commit repository update")
            .into_state();
        assert_eq!(
            rebuild_repositories(&committed).expect("rebuild committed repositories"),
            expected
        );
        committed
    }

    fn replace_fact(
        state: &DomainState,
        original: &AuthoritativeFact,
        replacement: AuthoritativeFact,
    ) -> DomainState {
        let mut facts = state.cloned_facts();
        assert!(facts.remove(original));
        assert!(facts.insert(replacement));
        DomainState::from_parts(state.limits().clone(), facts, state.cloned_documents())
            .expect("structurally valid altered domain state")
    }

    #[tokio::test]
    async fn first_attachment_establishes_one_immutable_revision() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let observed = observation(&runtime, &repository).await;
        let key = key("workspace", "source");
        let attached = basis(
            key.clone(),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );

        let committed = commit_basis(&persistence, &initial, &attached).await;
        let repositories = rebuild_repositories(&committed).expect("repository projection");
        let ledger = repositories.get(&key).expect("attached repository");
        assert_eq!(ledger.history(), [attached]);
        assert_eq!(ledger.attachment().current_revision().get(), 1);
        assert_eq!(
            committed
                .workspace_epoch(key.workspace())
                .expect("workspace epoch")
                .epoch(),
            1
        );

        runtime.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn contiguous_history_rebuilds_exactly_after_reload() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let key = key("workspace", "source");
        let first_observation = observation(&runtime, &repository).await;
        let first = basis(
            key.clone(),
            1,
            1,
            RepositoryChangeKind::Attach,
            &first_observation,
            RepositoryImpact::EntireRepository,
        );
        let first_state = commit_basis(&persistence, &initial, &first).await;

        std::fs::write(repository.path().join("tracked.txt"), b"adopted\n")
            .expect("change repository fixture");
        git(repository.path(), &["add", "tracked.txt"]);
        git(
            repository.path(),
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "-m",
                "adopted fixture",
            ],
        );
        let second_observation = observation(&runtime, &repository).await;
        let second = basis(
            key.clone(),
            2,
            2,
            RepositoryChangeKind::Adopt,
            &second_observation,
            RepositoryImpact::EntireRepository,
        );
        let second_state = commit_basis(&persistence, &first_state, &second).await;
        let reloaded = persistence
            .load()
            .await
            .expect("reload persisted authority");
        assert_eq!(reloaded, second_state);

        let repositories = rebuild_repositories(&reloaded).expect("exact repository rebuild");
        let ledger = repositories.get(&key).expect("repository ledger");
        assert_eq!(ledger.history(), [first, second]);
        assert_eq!(
            ledger
                .basis(RepositoryRevision::INITIAL)
                .expect("initial basis")
                .revision(),
            RepositoryRevision::INITIAL
        );
        assert_eq!(ledger.current_basis().revision().get(), 2);

        runtime.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn workspace_epoch_is_an_exact_projection_guard() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let observed = observation(&runtime, &repository).await;
        let first_key = key("workspace", "alpha");
        let first = basis(
            first_key,
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        let attached = commit_basis(&persistence, &initial, &first).await;

        let second_key = key("workspace", "beta");
        let stale_epoch = basis(
            second_key.clone(),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        assert_eq!(
            prepare_repository_update(&persistence, &attached, &stale_epoch)
                .err()
                .expect("old workspace epoch must be stale")
                .kind(),
            ErrorKind::Stale
        );

        let exact_epoch = basis(
            second_key.clone(),
            1,
            2,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        let (stale_mutation, _) = prepare_repository_update(&persistence, &attached, &exact_epoch)
            .expect("prepare against exact observed epoch")
            .into_parts();
        let mut racing_mutation = StateMutation::new();
        racing_mutation.touch_workspace(second_key.workspace().clone());
        let raced = persistence
            .commit(&attached, racing_mutation)
            .await
            .expect("advance workspace epoch concurrently")
            .into_state();
        let stale_commit = persistence
            .commit(&attached, stale_mutation)
            .await
            .expect("stale CAS returns authoritative readback");
        assert_eq!(
            stale_commit.disposition(),
            crate::persistence::CommitDisposition::Diverged(ErrorKind::Stale)
        );
        assert_eq!(stale_commit.state(), &raced);
        assert!(
            !rebuild_repositories(&raced)
                .expect("racing state rebuild")
                .contains_key(&second_key)
        );

        let current_epoch = basis(
            second_key.clone(),
            1,
            3,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        let updated = commit_basis(&persistence, &raced, &current_epoch).await;
        assert_eq!(
            updated
                .workspace_epoch(second_key.workspace())
                .expect("workspace epoch")
                .epoch(),
            3
        );

        runtime.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn multi_repository_updates_are_sorted_and_atomic() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let observed = observation(&runtime, &repository).await;
        let alpha = basis(
            key("workspace", "alpha"),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        let beta = basis(
            key("workspace", "beta"),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        assert_eq!(
            prepare_repository_updates(&persistence, &initial, &[beta.clone(), alpha.clone()])
                .err()
                .expect("unsorted update set")
                .kind(),
            ErrorKind::Conflict
        );
        assert_eq!(
            prepare_repository_updates(&persistence, &initial, &[alpha.clone(), alpha.clone()])
                .err()
                .expect("duplicate update set")
                .kind(),
            ErrorKind::Conflict
        );

        let wrong_epoch = basis(
            key("workspace", "beta"),
            1,
            2,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        assert_eq!(
            prepare_repository_updates(&persistence, &initial, &[alpha.clone(), wrong_epoch])
                .err()
                .expect("one invalid member rejects the complete update")
                .kind(),
            ErrorKind::Stale
        );
        assert!(
            rebuild_repositories(&initial)
                .expect("unchanged projection")
                .is_empty()
        );

        let (mutation, expected) =
            prepare_repository_updates(&persistence, &initial, &[alpha.clone(), beta.clone()])
                .expect("prepare atomic update")
                .into_parts();
        let committed = persistence
            .commit(&initial, mutation)
            .await
            .expect("commit atomic update")
            .into_state();
        assert_eq!(
            committed
                .workspace_epoch(alpha.repository().workspace())
                .expect("one workspace guard")
                .epoch(),
            1
        );
        assert_eq!(
            rebuild_repositories(&committed).expect("rebuild both repositories"),
            expected
        );
        assert_eq!(expected.len(), 2);

        runtime.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn malformed_gapped_and_tuple_document_mismatched_rows_fail_closed() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let observed = observation(&runtime, &repository).await;
        let key = key("workspace", "source");
        let first = basis(
            key.clone(),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );
        let first_state = commit_basis(&persistence, &initial, &first).await;

        let pointer = first_state
            .facts()
            .find(|fact| fact.relation() == Relation::RepositoryAttachment)
            .expect("attachment pointer")
            .clone();
        let malformed_pointer = AuthoritativeFact::new(
            Relation::RepositoryAttachment,
            [
                Value::Text(key.workspace().as_str().to_owned()),
                Value::Text(key.repository().as_str().to_owned()),
                Value::Bool(true),
                Value::U64(1),
            ],
        )
        .expect("shape-valid malformed pointer");
        let malformed = replace_fact(&first_state, &pointer, malformed_pointer);
        assert_eq!(
            rebuild_repositories(&malformed)
                .expect_err("malformed field type")
                .kind(),
            ErrorKind::CorruptState
        );

        let basis_fact = first_state
            .facts()
            .find(|fact| fact.relation() == Relation::GitBasis)
            .expect("Git-basis row")
            .clone();
        let mismatched_basis = git_basis_fact(
            &key,
            RepositoryRevision::INITIAL,
            WorkspaceEpoch::new(2).expect("different epoch"),
            DocumentReference::from_value(&basis_fact.fields()[4], "fixture")
                .expect("document reference"),
        )
        .expect("mismatched row");
        let mismatched = replace_fact(&first_state, &basis_fact, mismatched_basis);
        assert_eq!(
            rebuild_repositories(&mismatched)
                .expect_err("tuple and document disagree")
                .kind(),
            ErrorKind::CorruptState
        );

        std::fs::write(repository.path().join("tracked.txt"), b"adopted\n")
            .expect("change repository fixture");
        git(repository.path(), &["add", "tracked.txt"]);
        git(
            repository.path(),
            &[
                "-c",
                "user.name=PISCT Test",
                "-c",
                "user.email=pisct@example.invalid",
                "commit",
                "-q",
                "-m",
                "adopted fixture",
            ],
        );
        let changed = observation(&runtime, &repository).await;
        let second = basis(
            key.clone(),
            2,
            2,
            RepositoryChangeKind::Adopt,
            &changed,
            RepositoryImpact::EntireRepository,
        );
        let second_state = commit_basis(&persistence, &first_state, &second).await;
        let first_basis_fact = second_state
            .facts()
            .find(|fact| {
                fact.relation() == Relation::GitBasis
                    && fact.fields()[2] == Value::U64(RepositoryRevision::INITIAL.get())
            })
            .expect("initial Git-basis row")
            .clone();
        let first_document =
            DocumentReference::from_value(&first_basis_fact.fields()[4], "initial Git-basis row")
                .expect("initial document reference");
        let mut facts = second_state.cloned_facts();
        assert!(facts.remove(&first_basis_fact));
        let mut documents = second_state.cloned_documents();
        assert!(documents.remove(&first_document).is_some());
        let gapped = DomainState::from_parts(second_state.limits().clone(), facts, documents)
            .expect("structurally valid gapped state");
        assert_eq!(
            rebuild_repositories(&gapped)
                .expect_err("gapped immutable history")
                .kind(),
            ErrorKind::CorruptState
        );

        runtime.shutdown().await.expect("Git shutdown");
    }

    #[tokio::test]
    async fn portable_history_decodes_foreign_platform_locations_without_native_access() {
        let (_database_directory, persistence, initial) = persistence().await;
        let repository = repository();
        let runtime = GitRuntime::new(GitLimits::default()).expect("Git runtime");
        let observed = observation(&runtime, &repository).await;
        let key = key("workspace", "source");
        let native_template = basis(
            key.clone(),
            1,
            1,
            RepositoryChangeKind::Attach,
            &observed,
            RepositoryImpact::EntireRepository,
        );

        let mut unix_wire = serde_json::to_value(&native_template).expect("serialize basis");
        unix_wire["whole_repository_basis"]["observation"]["identity"] = json!({
            "repository_directory": {"platform": "unix", "path": "/portable/source/.git"},
            "worktree_root": {"platform": "unix", "path": "/portable/source"},
            "git_directory": {"platform": "unix", "path": "/portable/source/.git"},
            "object_format": observed.identity().object_format(),
        });
        let unix = serde_json::from_value::<RepositoryBasis>(unix_wire)
            .expect("decode portable Unix attachment");
        let unix_state = commit_basis(&persistence, &initial, &unix).await;

        let mut windows_wire = serde_json::to_value(&unix).expect("serialize portable basis");
        windows_wire["revision"] = json!(2);
        windows_wire["predecessor"] = json!(1);
        windows_wire["established_workspace_epoch"] = json!(2);
        windows_wire["kind"] = json!("reattach");
        windows_wire["whole_repository_basis"]["observation"]["identity"] = json!({
            "repository_directory": {
                "platform": "windows",
                "path": "C:/portable/source/.git"
            },
            "worktree_root": {"platform": "windows", "path": "C:/portable/source"},
            "git_directory": {"platform": "windows", "path": "C:/portable/source/.git"},
            "object_format": observed.identity().object_format(),
        });
        windows_wire["impact"] = json!("none");
        let windows = serde_json::from_value::<RepositoryBasis>(windows_wire)
            .expect("decode portable Windows reattachment");
        let windows_state = commit_basis(&persistence, &unix_state, &windows).await;

        let reloaded = persistence.load().await.expect("reload portable history");
        assert_eq!(reloaded, windows_state);
        let repositories = rebuild_repositories(&reloaded).expect("portable history rebuilds");
        let history = repositories.get(&key).expect("portable ledger").history();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].location().platform(), WorktreePlatform::Unix);
        assert_eq!(history[0].location().as_str(), "/portable/source");
        assert_eq!(history[1].location().platform(), WorktreePlatform::Windows);
        assert_eq!(history[1].location().as_str(), "C:/portable/source");

        let foreign = history
            .iter()
            .find(|basis| basis.location().platform() != WorktreePlatform::current())
            .expect("history contains a foreign-platform location");
        assert_eq!(
            foreign
                .location()
                .native_path()
                .expect_err("foreign path needs explicit reattachment")
                .kind(),
            ErrorKind::Unavailable
        );

        runtime.shutdown().await.expect("Git shutdown");
    }
}
