//! Repository persistence projection tests.

use std::process::Command as ProcessCommand;

use pisct_db::Database;
use pisct_git::{GitLimits, GitRuntime, RepositoryObservation};
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::repository::WorktreePlatform;
use crate::{CoreLimits, RepositoryChangeKind, RepositoryImpact, repository::RepositoryBasisParts};

async fn persistence() -> (TempDir, Persistence, DomainState) {
    let directory = tempfile::tempdir().expect("temporary database directory");
    let database = Database::open(directory.path().join("core.db"))
        .await
        .expect("database opens");
    let (persistence, state) = Persistence::open(
        database,
        CoreLimits::default(),
        crate::StorageRecordLimit::default(),
    )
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
    let canonical = std::fs::canonicalize(repository.path()).expect("canonical repository path");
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
