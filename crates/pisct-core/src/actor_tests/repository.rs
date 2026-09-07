use super::*;

#[tokio::test]
async fn repository_preview_file_is_strict_and_never_turns_authored_evidence_into_authority() {
    let (_directory, mut owner) = owner().await;
    let repository = repository();
    let root = repository_path(&repository);
    let key = repository_key();
    let file = owner.reader.preview_repository(&key, &root).await.unwrap();
    let wire = serde_json::to_value(&file).unwrap();
    for changed in [
        {
            let mut value = wire.clone();
            value["unexpected"] = serde_json::json!(true);
            value
        },
        {
            let mut value = wire.clone();
            value.as_object_mut().unwrap().remove("observation");
            value
        },
        {
            let mut value = wire.clone();
            value["preview"]["head"]["commit"] = serde_json::json!("1".repeat(40));
            value
        },
    ] {
        assert!(serde_json::from_value::<crate::RepositoryPreviewFile>(changed).is_err());
    }
    let mut changed = wire;
    changed["observation"]["head"]["tree"] = serde_json::json!("1".repeat(40));
    let changed: crate::RepositoryPreviewFile = serde_json::from_value(changed).unwrap();
    assert_eq!(
        owner
            .confirm_repository(changed.clone())
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::Stale,
        "typed evidence files remain untrusted until fresh observation agrees"
    );
    assert!(owner.reader.repositories.is_empty());
    owner.confirm_repository(file.clone()).await.unwrap();
    assert_eq!(
        owner.confirm_repository(changed).await.unwrap_err().kind(),
        ErrorKind::Conflict,
        "lost-ack retry compares the complete frozen evidence, not just its HEAD"
    );
    owner
        .confirm_repository(file)
        .await
        .expect("unchanged retry recovers original result");
    owner.reader.shutdown().await.unwrap();
}

#[tokio::test]
async fn repository_preview_can_be_confirmed_after_owner_restart() {
    let (database_directory, first) = owner().await;
    let repository_directory = repository();
    let worktree = repository_path(&repository_directory);
    let key = repository_key();
    let preview = first
        .reader
        .preview_repository(&key, &worktree)
        .await
        .expect("first invocation captures exact preview");
    let encoded = serde_json::to_vec(&preview).expect("preview survives an explicit file boundary");
    first
        .reader
        .git
        .shutdown()
        .await
        .expect("close first invocation's Git jobs");
    drop(first);

    let database = Database::open_existing(database_directory.path().join("core.db"))
        .await
        .expect("second invocation opens existing database");
    let mut second = CoreOwner::open(
        database,
        GitRuntime::new(GitLimits::default()).expect("second Git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("second invocation rebuilds authority");
    let preview = serde_json::from_slice(&encoded).expect("decode exact first-invocation preview");
    let outcome = second.confirm_repository(preview).await;
    second
        .reader
        .git
        .shutdown()
        .await
        .expect("close second invocation's Git jobs");
    let CommandResult::RepositoryConfirmed(confirmed) =
        outcome.expect("an unchanged exact preview does not depend on process-local cache")
    else {
        panic!("unexpected confirmation result");
    };
    assert_eq!(confirmed.attachment().repository(), &key);
    assert_eq!(
        confirmed.attachment().current_revision(),
        RepositoryRevision::INITIAL
    );
}

fn attestation_assignment(
    action: crate::ActionKind,
    target: crate::RevisionPath,
    source: SourceBasis,
    declared_scopes: Vec<crate::GitScope>,
) -> crate::lifecycle::AttestationAssignment {
    let spec = *crate::workflow::action_spec(action).expect("active attestation action");
    let contract = spec.completion_contract();
    let definition = contract
        .resolve()
        .and_then(|contract| contract.attestation())
        .expect("attestation completion contract");
    let prompt = definition
        .prompt(action, crate::ActionTarget::Revision(target))
        .expect("attestation prompt");
    let evidence = EvidenceBasis::new(
        vec![target],
        crate::ProjectRevision::INITIAL,
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    )
    .expect("attestation evidence basis");
    crate::lifecycle::AttestationAssignment::new(
        prompt,
        crate::EvidencePackage::new(evidence, Vec::new()).expect("attestation evidence package"),
        declared_scopes,
        contract,
        spec.target(),
    )
    .expect("attestation assignment")
}

async fn attestation_repository_fixture(
    action: crate::ActionKind,
    target: crate::RevisionPath,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    CoreOwner,
    ProjectKey,
    std::path::PathBuf,
    crate::lifecycle::AttestationAssignment,
    crate::CompletionReference,
    LifecycleBasisAuthority,
) {
    attestation_repository_fixture_with_scopes(action, target, &["tracked.txt"], &["tracked.txt"])
        .await
}

async fn attestation_repository_fixture_with_scopes(
    action: crate::ActionKind,
    target: crate::RevisionPath,
    evidence_paths: &[&str],
    declared_paths: &[&str],
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    CoreOwner,
    ProjectKey,
    std::path::PathBuf,
    crate::lifecycle::AttestationAssignment,
    crate::CompletionReference,
    LifecycleBasisAuthority,
) {
    let (database_directory, mut owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let attach = owner
        .reader
        .preview_repository(&key, &repository_path)
        .await
        .expect("attachment preview");
    owner
        .confirm_repository(attach)
        .await
        .expect("attach repository");
    let scope = |path: &str| {
        crate::GitScope::new(
            key.repository().clone(),
            crate::GitSelector::Exact(RepoPath::parse(path).expect("repository path")),
        )
    };
    let source = SourceBasis::new(
        evidence_paths
            .iter()
            .map(|path| SourceRevision::new(scope(path), RepositoryRevision::INITIAL))
            .collect(),
    )
    .expect("source basis");
    let declared_scopes = declared_paths.iter().map(|path| scope(path)).collect();
    let authority = LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source.clone(),
        None,
    );
    let projection = crate::LifecycleProjection::new(
        target.path().project(),
        LifecycleBasisState::Current(authority.clone()),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("lifecycle projection");
    let project = ProjectKey::new(key.workspace().clone(), target.path().project());
    owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(
                project.clone(),
                draft_plan(&project, "Passive attestation source-observation fixture."),
            )
            .expect("project draft request"),
        ))
        .await
        .expect("create project authority before installing isolated lifecycle fixture");
    owner.reader.lifecycles.insert(
        project.clone(),
        LifecycleState::from_projection(&projection, &crate::CoreLimits::default())
            .expect("lifecycle state"),
    );
    let assignment = attestation_assignment(action, target, source, declared_scopes);
    let completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        project.clone(),
        ProjectEpoch::INITIAL,
    ));
    (
        database_directory,
        repository_directory,
        owner,
        project,
        repository_path,
        assignment,
        completion,
        authority,
    )
}

#[tokio::test]
async fn repository_preview_confirmation_and_explicit_reads_are_exact() {
    let (_database_directory, owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    #[cfg(unix)]
    let repository_alias_directory = tempfile::tempdir().expect("repository alias directory");
    #[cfg(unix)]
    let repository_request_path = {
        let alias = repository_alias_directory.path().join("repository-link");
        std::os::unix::fs::symlink(&repository_path, &alias).expect("repository symlink");
        alias
    };
    #[cfg(not(unix))]
    let repository_request_path = repository_path.clone();
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let key = repository_key();

    let preview = match handle
        .query(Query::RepositoryPreview(
            RepositoryPreviewQuery::new(key.clone(), repository_request_path.clone())
                .expect("preview request"),
        ))
        .await
        .expect("preview")
    {
        QueryResult::RepositoryPreview(preview) => preview,
        _ => panic!("unexpected preview result"),
    };
    assert_eq!(preview.preview().kind(), RepositoryChangeKind::Attach);
    assert_eq!(
        preview.preview().next_revision(),
        RepositoryRevision::INITIAL
    );
    let preview: crate::RepositoryPreviewFile = serde_json::from_value(
        serde_json::to_value(preview).expect("serialize repository preview"),
    )
    .expect("deserialize repository preview");

    let confirmation = Command::ConfirmRepository(
        ConfirmRepository::new(preview.clone()).expect("confirmation request"),
    );
    let first = handle
        .command(confirmation.clone())
        .await
        .expect("confirm attachment");
    let CommandResult::RepositoryConfirmed(first) = first else {
        panic!("unexpected confirmation result");
    };
    assert_eq!(
        first.attachment().current_revision(),
        RepositoryRevision::INITIAL
    );
    let attachment_wire =
        serde_json::to_value(first.attachment()).expect("serialize compact attachment");
    let attachment_fields = attachment_wire
        .as_object()
        .expect("attachment is an object")
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        attachment_fields,
        BTreeSet::from(["current_revision", "repository", "result_workspace_epoch",])
    );
    let preview_wire = serde_json::to_value(preview.preview()).expect("serialize compact preview");
    assert!(
        !preview_wire
            .to_string()
            .contains(repository_path.to_str().expect("UTF-8 repository path")),
        "public preview leaked the physical worktree path"
    );
    let preview_fields = preview_wire.as_object().expect("preview is an object");
    for private_field in [
        "observation",
        "span_proof",
        "object_format",
        "commit",
        "tree",
        "status",
    ] {
        assert!(
            !preview_fields.contains_key(private_field),
            "public preview leaked {private_field}"
        );
    }

    let retried = handle.command(confirmation).await.expect("exact retry");
    let CommandResult::RepositoryConfirmed(retried) = retried else {
        panic!("unexpected retry result");
    };
    assert_eq!(retried, first);

    let path = RepoPath::parse("tracked.txt").expect("path");
    assert!(matches!(
        handle
            .query(Query::RepositoryFileReference(
                RepositoryFileReferenceQuery::new(
                    key.clone(),
                    RepositoryRevision::INITIAL,
                    path.clone(),
                    SymlinkPolicy::Reject,
                ),
            ))
            .await
            .expect("file reference"),
        QueryResult::RepositoryFileReference(_)
    ));
    let blob = handle
        .query(Query::RepositoryBlob(RepositoryBlobQuery::new(
            key.clone(),
            RepositoryRevision::INITIAL,
            path,
            BlobRequirement::Regular,
        )))
        .await
        .expect("blob");
    let QueryResult::RepositoryBlob(blob) = blob else {
        panic!("unexpected blob result");
    };
    assert_eq!(blob.content(), b"tracked\n");
    let blob_wire = serde_json::to_value(&blob).expect("serialize compact blob result");
    assert!(
        !blob_wire
            .as_object()
            .expect("blob result object")
            .contains_key("blob"),
        "public blob result leaked its Git object ID"
    );
    let round_trip: crate::RepositoryBlobEvidence =
        serde_json::from_value(blob_wire).expect("round-trip compact blob result");
    assert_eq!(round_trip, blob);

    assert_eq!(
        handle
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(key, repository_request_path).expect("preview request"),
            ))
            .await
            .expect_err("unchanged repository is a no-op")
            .kind(),
        ErrorKind::Conflict
    );

    shutdown.cancel();
    assert_eq!(
        serving.await.expect("owner task").expect("shutdown"),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn repository_confirmation_rejects_changed_meaning_and_changed_observation() {
    let (_database_directory, mut owner) = owner().await;
    let first_repository = repository();
    let other_repository = repository();
    std::fs::write(other_repository.path().join("tracked.txt"), b"different\n")
        .expect("change alternate repository");
    commit_all(other_repository.path(), "different fixture");
    let first_path = repository_path(&first_repository);
    let other_path = repository_path(&other_repository);
    let key = repository_key();

    let accepted = owner
        .reader
        .preview_repository(&key, &first_path)
        .await
        .expect("first preview");
    let conflicting = owner
        .reader
        .preview_repository(&key, &other_path)
        .await
        .expect("alternate preview");
    owner
        .confirm_repository(accepted)
        .await
        .expect("first confirmation");
    assert_eq!(
        owner
            .confirm_repository(conflicting)
            .await
            .expect_err("one natural identity cannot acquire changed meaning")
            .kind(),
        ErrorKind::Conflict
    );

    let current = owner
        .reader
        .preview_repository(&key, &other_path)
        .await
        .expect("reattachment preview");
    std::fs::write(
        other_repository.path().join("tracked.txt"),
        b"changed again\n",
    )
    .expect("invalidate preview");
    commit_all(other_repository.path(), "invalidate preview");
    assert_eq!(
        owner
            .confirm_repository(current)
            .await
            .expect_err("changed observation must invalidate confirmation")
            .kind(),
        ErrorKind::Stale
    );

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn repository_confirmation_retry_binds_the_exact_commit_identity() {
    let (_database_directory, mut owner) = owner().await;
    let repository = repository();
    let path = repository_path(&repository);
    let key = repository_key();
    let attach = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("attachment preview");
    owner.confirm_repository(attach).await.expect("attachment");

    std::fs::write(repository.path().join("tracked.txt"), b"candidate-a\n")
        .expect("write candidate A");
    commit_all(repository.path(), "candidate A");
    let preview_a = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("candidate A preview");

    std::fs::write(repository.path().join("tracked.txt"), b"candidate-b\n")
        .expect("write candidate B");
    commit_all(repository.path(), "candidate B");
    let preview_b = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("candidate B preview");
    assert_eq!(preview_a.preview().impact(), preview_b.preview().impact());
    assert_ne!(preview_a.preview().head(), preview_b.preview().head());
    let confirmed_b = owner
        .confirm_repository(preview_b.clone())
        .await
        .expect("confirm candidate B");

    std::fs::write(repository.path().join("tracked.txt"), b"candidate-c\n")
        .expect("write candidate C");
    commit_all(repository.path(), "candidate C");
    let preview_c = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("candidate C preview");
    owner
        .confirm_repository(preview_c)
        .await
        .expect("confirm candidate C");
    assert_eq!(
        owner
            .confirm_repository(preview_b)
            .await
            .expect("historical exact retry"),
        confirmed_b,
    );
    assert_eq!(
        owner
            .confirm_repository(preview_a)
            .await
            .expect_err("candidate A cannot alias candidate B's retry identity")
            .kind(),
        ErrorKind::Conflict
    );

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn manual_repository_retry_does_not_alias_owner_provenance() {
    let (_database_directory, mut owner) = owner().await;
    let repository = repository();
    let path = repository_path(&repository);
    let key = repository_key();
    let attach = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("attachment preview");
    owner.confirm_repository(attach).await.expect("attachment");

    std::fs::write(repository.path().join("tracked.txt"), b"owned change\n")
        .expect("write owned change");
    commit_all(repository.path(), "owned change");
    let preview = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("manual preview");
    let attempt = "P01/I01/S01/C01/T01/V01/W01"
        .parse::<crate::RoleAttemptPath>()
        .expect("worker attempt");
    let completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        ProjectKey::new(key.workspace().clone(), attempt.revision().path().project()),
        ProjectEpoch::INITIAL,
    ));
    let owned = RepositoryBasis::new(RepositoryBasisParts {
        repository: key.clone(),
        revision: preview.preview().next_revision(),
        predecessor: preview.preview().previous_revision(),
        established_workspace_epoch: preview
            .preview()
            .guard()
            .result_epoch()
            .expect("result epoch"),
        kind: preview.preview().kind(),
        observation: preview.observation().clone(),
        impact: preview.preview().impact().clone(),
        provenance: Some(RepositoryChangeProvenance::new(completion)),
    })
    .expect("owner-provenanced basis");
    let mut history = owner
        .reader
        .repository(&key)
        .expect("repository ledger")
        .history()
        .to_vec();
    history.push(owned.clone());
    owner.reader.repositories.insert(
        key,
        RepositoryLedger::new(crate::RepositoryAttachment::from_basis(&owned), history)
            .expect("owned repository ledger"),
    );

    assert_eq!(
        owner
            .confirm_repository(preview)
            .await
            .expect_err("manual retry cannot claim owner provenance")
            .kind(),
        ErrorKind::Conflict,
    );
    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn historical_repository_retry_survives_a_missing_canonical_worktree() {
    let (_database_directory, mut owner) = owner().await;
    let repository = repository();
    let path = repository_path(&repository);
    let key = repository_key();
    let preview = owner
        .reader
        .preview_repository(&key, &path)
        .await
        .expect("attachment preview");
    let confirmed = owner
        .confirm_repository(preview.clone())
        .await
        .expect("attachment confirmation");

    let moved_parent = tempfile::tempdir().expect("moved repository parent");
    let moved = moved_parent.path().join("moved-repository");
    std::fs::rename(&path, moved).expect("move canonical worktree away");
    assert!(!path.exists());
    assert_eq!(
        owner
            .confirm_repository(preview)
            .await
            .expect("missing-path historical retry"),
        confirmed,
    );
    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn equivalent_reattachment_and_changed_adoption_are_distinct() {
    let (_database_directory, mut owner) = owner().await;
    let original = repository();
    let original_path = repository_path(&original);
    let clone_parent = tempfile::tempdir().expect("clone parent");
    let clone = clone_parent.path().join("equivalent");
    let output = ProcessCommand::new("git")
        .args(["clone", "-q", "--no-hardlinks"])
        .arg(&original_path)
        .arg(&clone)
        .output()
        .expect("clone fixture repository");
    assert!(
        output.status.success(),
        "Git clone failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let clone = std::fs::canonicalize(clone).expect("canonical clone path");
    let key = repository_key();

    let attach = owner
        .reader
        .preview_repository(&key, &original_path)
        .await
        .expect("attachment preview");
    owner.confirm_repository(attach).await.expect("attachment");
    let original_observation = owner
        .reader
        .git
        .inspect_worktree(&original_path)
        .await
        .expect("original observation");
    let assignment_scope = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let assignment_source = SourceBasis::new(vec![SourceRevision::new(
        assignment_scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("assignment source");
    let assignment = RepositorySpanBasis::new(
        key.clone(),
        assignment_source,
        pisct_git::SpanBasis::capture(
            &original_observation,
            crate::repository::change_scope(std::slice::from_ref(&assignment_scope))
                .expect("assignment physical scope"),
        )
        .expect("assignment physical basis"),
    )
    .expect("assignment span");
    let equivalent = owner
        .reader
        .preview_repository(&key, &clone)
        .await
        .expect("equivalent reattachment preview");
    assert_eq!(equivalent.preview().kind(), RepositoryChangeKind::Reattach);
    assert_eq!(equivalent.preview().impact(), &RepositoryImpact::None);
    owner
        .confirm_repository(equivalent)
        .await
        .expect("equivalent reattachment");

    let back_to_original = owner
        .reader
        .preview_repository(&key, &original_path)
        .await
        .expect("equivalent return preview");
    assert_eq!(back_to_original.preview().impact(), &RepositoryImpact::None);
    owner
        .confirm_repository(back_to_original)
        .await
        .expect("equivalent return to original");
    owner
        .reader
        .repository(&key)
        .expect("repository ledger")
        .validate_assignment_span(&assignment)
        .expect("repeated physical observation remains a valid assignment baseline");

    let back_to_clone = owner
        .reader
        .preview_repository(&key, &clone)
        .await
        .expect("second equivalent clone preview");
    owner
        .confirm_repository(back_to_clone)
        .await
        .expect("second equivalent clone reattachment");

    std::fs::write(clone.join("tracked.txt"), b"adopted\n").expect("change attached worktree");
    let dirty = owner
        .reader
        .preview_repository(&key, &clone)
        .await
        .expect_err("manual adoption cannot freeze a dirty worktree");
    assert_eq!(dirty.kind(), ErrorKind::InvalidTransition);
    assert_eq!(dirty.phase(), Phase::Repository);
    commit_all(&clone, "adopt change");
    let changed = owner
        .reader
        .preview_repository(&key, &clone)
        .await
        .expect("adoption preview");
    assert_eq!(changed.preview().kind(), RepositoryChangeKind::Adopt);
    assert!(matches!(
        changed.preview().impact(),
        RepositoryImpact::Paths(_)
    ));
    owner.confirm_repository(changed).await.expect("adoption");

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn path_adoption_advances_only_intersecting_source_authority() {
    let (database_directory, mut owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let attach = owner
        .reader
        .preview_repository(&key, &repository_path)
        .await
        .expect("attachment preview");
    owner.confirm_repository(attach).await.expect("attachment");

    let tracked = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let disjoint = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("disjoint path")),
    );
    let before = source_basis_from_repositories(
        &owner.reader.repositories,
        key.workspace(),
        [&tracked, &disjoint],
    )
    .expect("initial source authority");
    assert!(
        before
            .revisions()
            .iter()
            .all(|revision| { revision.repository_revision() == RepositoryRevision::INITIAL })
    );

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"adopted\n",
    )
    .expect("change selected path");
    commit_all(repository_directory.path(), "path adoption");
    let next = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next repository revision");
    let preview = owner
        .reader
        .preview_repository(&key, &repository_path)
        .await
        .expect("path adoption preview");
    assert_eq!(
        preview.preview().impact(),
        &RepositoryImpact::Paths(
            crate::RepositoryPaths::new(vec![
                RepoPath::parse("tracked.txt").expect("tracked path"),
            ])
            .expect("path impact"),
        )
    );
    owner
        .confirm_repository(preview)
        .await
        .expect("path adoption");

    let after = source_basis_from_repositories(
        &owner.reader.repositories,
        key.workspace(),
        [&tracked, &disjoint],
    )
    .expect("updated source authority");
    assert_eq!(after.revision_for(&tracked), Some(next));
    assert_eq!(
        after.revision_for(&disjoint),
        Some(RepositoryRevision::INITIAL)
    );
    let ledger = owner
        .reader
        .repositories
        .get(&key)
        .expect("repository ledger");
    ledger
        .validate_historical_source_revision(&SourceRevision::new(
            tracked.clone(),
            RepositoryRevision::INITIAL,
        ))
        .expect("retained lifecycle evidence may cite an older effective revision after adoption");
    ledger
        .validate_historical_source_revision(&SourceRevision::new(tracked.clone(), next))
        .expect("intersecting adopted revision is historical authority");
    assert_eq!(
        ledger
            .validate_historical_source_revision(&SourceRevision::new(disjoint.clone(), next,))
            .expect_err("a path adoption cannot fabricate authority for another scope")
            .kind(),
        ErrorKind::CorruptState
    );
    assert_eq!(
        ledger
            .validate_historical_source_revision(&SourceRevision::new(
                tracked.clone(),
                RepositoryRevision::new(99).expect("tampered revision"),
            ))
            .expect_err("nonexistent repository revision is not historical authority")
            .kind(),
        ErrorKind::CorruptState
    );

    owner.reader.git.shutdown().await.expect("Git shutdown");
    drop(owner);
    let database = Database::open(database_directory.path().join("core.db"))
        .await
        .expect("reopen database");
    let git = GitRuntime::new(GitLimits::default()).expect("Git runtime");
    let reopened = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("reopen core");
    let after_reload = source_basis_from_repositories(
        &reopened.reader.repositories,
        key.workspace(),
        [&tracked, &disjoint],
    )
    .expect("reloaded source authority");
    assert_eq!(after_reload.revision_for(&tracked), Some(next));
    assert_eq!(
        after_reload.revision_for(&disjoint),
        Some(RepositoryRevision::INITIAL)
    );
    reopened.reader.git.shutdown().await.expect("Git shutdown");
}

#[test]
fn worker_span_advances_only_scopes_intersecting_derived_paths() {
    let key = repository_key();
    let tracked = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let disjoint = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("disjoint path")),
    );
    let before = SourceBasis::new(vec![
        SourceRevision::new(tracked.clone(), RepositoryRevision::INITIAL),
        SourceRevision::new(disjoint.clone(), RepositoryRevision::INITIAL),
    ])
    .expect("source basis");
    let next = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next repository revision");
    let impact = RepositoryImpact::Paths(
        crate::RepositoryPaths::new(vec![RepoPath::parse("tracked.txt").expect("tracked path")])
            .expect("path impact"),
    );

    let after = advance_source_basis_for_impact(&before, next, &impact)
        .expect("impact-scoped source advance");

    assert_eq!(after.revision_for(&tracked), Some(next));
    assert_eq!(
        after.revision_for(&disjoint),
        Some(RepositoryRevision::INITIAL)
    );
}

#[tokio::test]
async fn completed_multi_repository_worker_retains_only_changed_span_evidence() {
    let (_database_directory, mut owner) = owner().await;
    let first_repository = repository();
    let second_repository = repository();
    let first_path = repository_path(&first_repository);
    let second_path = repository_path(&second_repository);
    let workspace = WorkspaceName::new("workspace").expect("workspace");
    let first_key = RepositoryKey::new(
        workspace.clone(),
        RepositoryName::new("source-a").expect("repository"),
    );
    let second_key = RepositoryKey::new(
        workspace,
        RepositoryName::new("source-b").expect("repository"),
    );
    let first_scope = crate::GitScope::new(
        first_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let second_scope = crate::GitScope::new(
        second_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let first_source = SourceBasis::new(vec![SourceRevision::new(
        first_scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("first source");
    let second_source = SourceBasis::new(vec![SourceRevision::new(
        second_scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("second source");
    let before = SourceBasis::new(vec![
        SourceRevision::new(first_scope, RepositoryRevision::INITIAL),
        SourceRevision::new(second_scope, RepositoryRevision::INITIAL),
    ])
    .expect("combined source");
    let first_observation = owner
        .reader
        .git
        .inspect_worktree(&first_path)
        .await
        .expect("first observation");
    let second_observation = owner
        .reader
        .git
        .inspect_worktree(&second_path)
        .await
        .expect("second observation");
    let first_physical = pisct_git::SpanBasis::capture(
        &first_observation,
        crate::repository::change_scope(&first_source.scopes().cloned().collect::<Vec<_>>())
            .expect("first scope"),
    )
    .expect("first physical basis");
    let second_physical = pisct_git::SpanBasis::capture(
        &second_observation,
        crate::repository::change_scope(&second_source.scopes().cloned().collect::<Vec<_>>())
            .expect("second scope"),
    )
    .expect("second physical basis");
    let assignment_spans = vec![
        RepositorySpanBasis::new(
            first_key.clone(),
            first_source.clone(),
            first_physical.clone(),
        )
        .expect("first assignment span"),
        RepositorySpanBasis::new(second_key, second_source, second_physical)
            .expect("second assignment span"),
    ];
    let target = "P01/I01/S01/C01/T01/V01"
        .parse::<crate::RevisionPath>()
        .expect("task revision");
    let mut selected_paths = Vec::new();
    let mut selected_path = Some(target.path());
    while let Some(path) = selected_path {
        selected_paths.push(path);
        selected_path = path.parent();
    }
    selected_paths.sort_unstable();
    let selected = selected_paths
        .iter()
        .copied()
        .map(|path| crate::RevisionPath::new(path, crate::PathVersion::INITIAL))
        .collect::<Vec<_>>();
    let project_revision = crate::RevisionPath::new(
        crate::PlanningPath::Project(target.path().project()),
        crate::PathVersion::INITIAL,
    );
    let planning_review = crate::RoleAttemptPath::new(
        project_revision,
        crate::RoleKind::Reviewer,
        AttemptNumber::INITIAL,
    );
    let expected_candidate =
        crate::CandidateReference::new(target.path().project(), crate::ProjectRevision::INITIAL);
    let planning_prerequisite =
        crate::PrerequisiteEvidence::planning_review(expected_candidate, planning_review)
            .expect("planning prerequisite");
    let frozen_basis = EvidenceBasis::new(
        selected.clone(),
        crate::ProjectRevision::INITIAL,
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        before.clone(),
        None,
    )
    .expect("frozen basis");
    let package = crate::EvidencePackage::new(frozen_basis.clone(), vec![planning_prerequisite])
        .expect("base evidence package")
        .with_repository_spans(assignment_spans)
        .expect("package with two repository spans");
    let attempt =
        crate::RoleAttemptPath::new(target, crate::RoleKind::Worker, AttemptNumber::INITIAL);
    let assignment = RoleAssignment::for_action(
        attempt,
        crate::ActionKind::TaskImplementation,
        crate::ActionTarget::Revision(target),
        AssignmentEvidence::Lifecycle(package),
    )
    .expect("worker assignment");
    let public_assignment = serde_json::to_string(&assignment).expect("public assignment wire");
    assert!(!public_assignment.contains("repository_spans"));
    assert!(!public_assignment.contains(first_path.to_str().expect("UTF-8 path")));

    std::fs::write(first_repository.path().join("tracked.txt"), b"changed\n")
        .expect("change first repository");
    commit_all(first_repository.path(), "first repository only");
    let span = owner
        .reader
        .git
        .derive_span(&first_physical)
        .await
        .expect("first derived span");
    let next = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next repository revision");
    let first_after = SourceBasis::new(vec![SourceRevision::new(
        first_source.revisions()[0].scope().clone(),
        next,
    )])
    .expect("first after source");
    let after = before
        .replacing(&first_after)
        .expect("combined after source");
    let current_source = after.clone();
    let evidence = RepositorySpanEvidence::new(first_key, first_source, first_after, span)
        .expect("changed repository evidence");
    let verification_basis = EvidenceBasis::new(
        frozen_basis.revisions().to_vec(),
        frozen_basis.target_impact_generation(),
        frozen_basis.check_policy().clone(),
        frozen_basis.toolchain().clone(),
        frozen_basis.configuration().clone(),
        after.clone(),
        None,
    )
    .expect("verification basis");
    let verification = VerificationEvidence::new(
        crate::VerificationProfile::Task,
        verification_basis,
        crate::EvidenceIdentity::new("task-green").expect("evidence identity"),
    )
    .expect("verification");
    let outcome = ImplementationOutcome::with_repository_spans(
        attempt,
        ImplementationStatus::Completed,
        Some(verification),
        vec![evidence],
    )
    .expect("completed outcome");
    let authority = LifecycleBasisAuthority::new(
        frozen_basis.check_policy().clone(),
        frozen_basis.toolchain().clone(),
        frozen_basis.configuration().clone(),
        after,
        None,
    );
    let submission = RoleSubmission::Implementation(outcome);
    let public_submission = serde_json::to_string(&submission).expect("public submission wire");
    assert!(public_submission.contains("repository_spans"));
    assert!(public_submission.contains("commits"));
    assert!(public_submission.contains(first_path.to_str().expect("UTF-8 path")));
    assert_eq!(
        serde_json::from_str::<RoleSubmission>(&public_submission)
            .expect("completed implementation output remains readable"),
        submission
    );
    let completed_record = crate::RoleAttemptRecord::new(
        assignment.clone(),
        Some(submission.clone()),
        Some(BasisObservation::Known(authority.clone())),
    )
    .expect("completed implementation record");
    // Routine navigation is an output-only completion summary. The originating
    // record above remains the independent authority for exact span evidence.
    let routine = crate::RoleContextView::new(
        ProjectKey::new(
            WorkspaceName::new("workspace").expect("workspace"),
            target.path().project(),
        ),
        ProjectEpoch::new(2).expect("completion epoch"),
        &completed_record,
        crate::RoleDisposition::Terminal,
        Box::new([]),
    );
    let routine = serde_json::to_value(routine).expect("routine role JSON");
    let summary = &routine["submission"]["implementation"];
    assert!(
        summary.is_object(),
        "existing external variant tag is preserved"
    );
    assert_eq!(summary["attempt"], serde_json::json!(attempt));
    assert_eq!(summary["status"], "completed");
    assert_eq!(summary["span_count"], 1);
    assert_eq!(
        summary["verification"]["identity"], "task-green",
        "routine summaries retain the submitted verification identity"
    );
    assert!(
        summary.get("repository_spans").is_none(),
        "routine completion never repeats full commit/tree/blob evidence"
    );
    let query_result = crate::QueryResult::RoleAttempt(Box::new(completed_record));
    assert_eq!(
        serde_json::from_slice::<crate::QueryResult>(
            &serde_json::to_vec(&query_result)
                .expect("serialize implementation record query result")
        )
        .expect("implementation record query result remains readable"),
        query_result
    );
    let command_result = crate::CommandResult::RoleSubmitted(crate::RoleSubmitted::new(
        ProjectEpoch::new(2).expect("completion epoch"),
        submission.clone(),
        Some(BasisObservation::Known(authority.clone())),
    ));
    assert_eq!(
        serde_json::from_slice::<crate::CommandResult>(
            &serde_json::to_vec(&command_result).expect("serialize implementation command result")
        )
        .expect("implementation command result remains readable"),
        command_result
    );
    let private_payload = crate::projection::encode_role_outcome_document(
        &submission,
        Some(&BasisObservation::Known(authority.clone())),
    )
    .expect("private persisted outcome");
    let pisct_state_machine::Value::Record { fields, .. } = private_payload else {
        panic!("persisted outcome must use the canonical JSON byte codec");
    };
    let [pisct_state_machine::Value::Bytes(private_payload)] = fields.as_slice() else {
        panic!("persisted outcome must contain one canonical JSON byte payload");
    };
    let private_payload = private_payload.clone();
    let private_payload = String::from_utf8(private_payload).expect("canonical UTF-8 JSON");
    assert_eq!(private_payload.matches("\"commits\":").count(), 1);

    let record = crate::RoleAttemptRecord::new(
        assignment,
        Some(submission),
        Some(BasisObservation::Known(authority.clone())),
    )
    .expect("unchanged assigned repository needs no fabricated span evidence");

    let impacts = selected
        .iter()
        .map(|revision| (revision.path(), crate::ProjectRevision::INITIAL))
        .collect::<Vec<_>>();
    let target_scopes = current_source.scopes().cloned().collect::<Vec<_>>();
    let git_scopes = selected
        .iter()
        .map(|revision| {
            (
                revision.path(),
                if revision.path() == target.path() {
                    target_scopes.clone().into_boxed_slice()
                } else {
                    Box::new([])
                },
            )
        })
        .collect::<Vec<_>>();
    let planning_entities = selected_paths
        .iter()
        .copied()
        .map(|path| {
            let document = PlanningDocument::new(
                Heading::new(format!("{path}")).expect("planning title"),
                vec![DocumentSection::new(
                    Heading::new("Purpose").expect("section heading"),
                    MarkdownBody::new("Lifecycle source-currentness regression fixture.")
                        .expect("section body"),
                    Vec::new(),
                )],
                &crate::CoreLimits::default(),
            )
            .expect("planning document");
            DraftEntity::scoped(
                path,
                document,
                if path == target.path() {
                    target_scopes.clone()
                } else {
                    Vec::new()
                },
            )
            .expect("scoped planning entity")
        })
        .collect::<Vec<_>>();
    let planning_draft = DraftPlan::new(
        target.path().project(),
        planning_entities,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("planning draft");
    let mut planning = crate::ProjectPlanning::new(
        target.path().project(),
        planning_draft,
        crate::CoreLimits::default(),
    )
    .expect("project planning");
    let planning_candidate = planning
        .publish_with_source(
            crate::DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            before,
        )
        .expect("planning candidate");
    assert_eq!(planning_candidate, expected_candidate);
    let planning_assignment = RoleAssignment::for_action(
        planning_review,
        crate::ActionKind::PlanningReview,
        crate::ActionTarget::Candidate(planning_candidate),
        AssignmentEvidence::Candidate(
            crate::CandidateAssignmentEvidence::new(
                planning
                    .candidate()
                    .expect("frozen candidate")
                    .review_package()
                    .clone(),
                Vec::new(),
            )
            .expect("candidate assignment evidence"),
        ),
    )
    .expect("planning-review assignment");
    let planning_submission = RoleSubmission::Review(
        crate::ReviewDecision::new(
            planning_review,
            crate::ReviewVerdict::Accepted,
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("accepted planning review"),
    );
    let planning_record =
        crate::RoleAttemptRecord::new(planning_assignment, Some(planning_submission), None)
            .expect("planning-review record");
    let context = crate::LifecycleContext::new(
        crate::LifecyclePlanningContext::new(
            target.path().project(),
            selected,
            impacts,
            Vec::new(),
            Vec::new(),
            vec![(crate::ProjectRevision::INITIAL, planning_review)],
            None,
        )
        .with_source(git_scopes, current_source),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("source-aware lifecycle context");
    let projection = crate::LifecycleProjection::new(
        target.path().project(),
        LifecycleBasisState::Current(authority),
        vec![planning_record, record],
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("completed implementation projection");
    let state = LifecycleState::from_projection(&projection, &crate::CoreLimits::default())
        .expect("completed implementation lifecycle");
    let project_key = ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        target.path().project(),
    );
    let review_authority = state
        .authority(
            &project_key,
            &context,
            crate::ActionKind::TaskReview,
            crate::ActionTarget::Revision(target),
        )
        .expect("task-review authority");
    let implementation_authority = state
        .authority(
            &project_key,
            &context,
            crate::ActionKind::TaskImplementation,
            crate::ActionTarget::Revision(target),
        )
        .expect("implementation authority");
    assert!(
        review_authority.is_ready(),
        "core-derived post-span implementation basis must unlock task review: review={:?}, implementation={:?}",
        review_authority.blockers(),
        implementation_authority.blockers(),
    );

    // Install the independently built frozen record through the in-memory
    // actor fixture seam, with a real project epoch for the public read guard.
    owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(
                project_key.clone(),
                draft_plan(&project_key, "Exact retained implementation evidence."),
            )
            .expect("fixture project request"),
        ))
        .await
        .expect("fixture project epoch");
    owner.reader.projects.insert(project_key.clone(), planning);
    owner.reader.lifecycles.insert(project_key.clone(), state);
    let query = crate::NavigationQuery::RoleEvidence(crate::RoleContextQuery::new(
        project_key.workspace().clone(),
        attempt,
    ));
    let crate::NavigationResult::RoleEvidence(frozen) = owner
        .reader
        .execute_navigation(query.clone())
        .expect("explicit frozen implementation evidence")
    else {
        panic!("exact evidence result");
    };
    let frozen = serde_json::to_value(frozen).expect("exact evidence JSON");
    assert_eq!(
        frozen["submission"],
        serde_json::from_str::<serde_json::Value>(&public_submission)
            .expect("independent submitted evidence JSON")
    );
    assert_eq!(frozen["assignment"], routine["assignment"]);
    assert_eq!(
        frozen["submission"]["implementation"]["repository_spans"]
            .as_array()
            .expect("full span evidence")
            .len(),
        1
    );

    std::fs::write(
        first_repository.path().join("tracked.txt"),
        b"later unrelated work\n",
    )
    .expect("later repository change");
    commit_all(first_repository.path(), "later work after completion");
    let later_span = owner
        .reader
        .git
        .derive_span(&first_physical)
        .await
        .expect("later span");
    assert_eq!(
        frozen["submission"]["implementation"]["repository_spans"][0]["evidence"]["commits"]
            .as_array()
            .expect("one frozen commit")
            .len(),
        1
    );
    assert_eq!(later_span.commits().len(), 2);
    assert_ne!(
        serde_json::to_value(later_span.head()).expect("later observed head"),
        frozen["submission"]["implementation"]["repository_spans"][0]["evidence"]["head"],
        "the repository now has different physical evidence"
    );
    owner.reader.git.shutdown().await.expect("Git shutdown");
    let crate::NavigationResult::RoleEvidence(retained) = owner
        .reader
        .execute_navigation(query)
        .expect("frozen evidence does not require a running Git observer")
    else {
        panic!("exact evidence result");
    };
    assert_eq!(
        serde_json::to_value(retained).expect("retained evidence JSON"),
        frozen,
        "later Git commits never replace the submitted frozen payload"
    );
}

#[test]
fn project_source_observation_deduplicates_unchanged_candidate_scopes() {
    let project = "P01".parse::<ProjectPath>().expect("project");
    let scope = crate::GitScope::new(
        RepositoryName::new("source").expect("repository"),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let plan = |body: &str| {
        let document = PlanningDocument::new(
            Heading::new("Project").expect("title"),
            vec![DocumentSection::new(
                Heading::new("Scope").expect("heading"),
                MarkdownBody::new(body).expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("document");
        DraftPlan::new(
            project,
            vec![
                DraftEntity::scoped(project.into(), document, vec![scope.clone()])
                    .expect("scoped entity"),
            ],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("scoped plan")
    };
    let source = SourceBasis::new(vec![SourceRevision::new(
        scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("source basis");
    let mut planning =
        ProjectPlanning::new(project, plan("accepted"), crate::CoreLimits::default())
            .expect("planning");
    let candidate = planning
        .publish_with_source(
            crate::DraftRevision::INITIAL,
            None,
            &[],
            SourceBasis::empty(),
            source.clone(),
        )
        .expect("initial publication");
    let review_target = planning
        .candidate()
        .expect("candidate")
        .selection()
        .find_map(|(path, revision)| (path == project.into()).then_some(revision))
        .expect("project revision");
    let decision = crate::ReviewDecision::new(
        crate::RoleAttemptPath::new(
            review_target,
            crate::RoleKind::Reviewer,
            AttemptNumber::INITIAL,
        ),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("review decision");
    planning
        .record_planning_review(
            crate::PlanningReviewEvidence::new(candidate, decision)
                .expect("planning review evidence"),
        )
        .expect("record review");
    let preview = planning
        .preview_confirmation(candidate, &[])
        .expect("confirmation preview");
    planning.confirm(&preview, &[]).expect("confirm planning");

    let draft = planning
        .start_draft(Some(crate::ProjectRevision::INITIAL))
        .expect("start replacement draft");
    let draft = planning
        .replace_draft(draft, plan("candidate change"))
        .expect("replace draft");
    planning
        .publish_with_source(
            draft,
            Some(crate::ProjectRevision::INITIAL),
            &[],
            source.clone(),
            source,
        )
        .expect("replacement publication");

    assert_eq!(project_git_scope_union(&planning), vec![scope]);
}

#[tokio::test]
async fn candidate_confirmation_reconciles_changed_scope_selection_atomically() {
    let (database_directory, mut owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let repository = repository_key();
    let attach = owner
        .reader
        .preview_repository(&repository, &repository_path)
        .await
        .expect("attachment preview");
    owner
        .confirm_repository(attach)
        .await
        .expect("attach repository");

    let project = ProjectKey::new(
        repository.workspace().clone(),
        "P01".parse().expect("project"),
    );
    let tracked = crate::GitScope::new(
        repository.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let replacement = crate::GitScope::new(
        repository.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("other.txt").expect("other path")),
    );
    let CommandResult::DraftCurrent(created) = owner
        .execute(Command::CreateProjectDraft(
            CreateProjectDraft::new(
                project.clone(),
                scoped_draft_plan(&project, "Initial scope.", vec![tracked.clone()]),
            )
            .expect("create scoped project"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected create result");
    };
    let first = review_and_confirm_current_draft(
        &mut owner,
        &project,
        created.epoch(),
        created.draft(),
        None,
    )
    .await;
    let initial_source = owner
        .reader
        .observed_accepted_source_basis(&project)
        .await
        .expect("initial accepted source");
    assert_eq!(initial_source.scopes().collect::<Vec<_>>(), vec![&tracked]);
    let authority = LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        initial_source,
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = owner
        .execute(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), first.epoch(), authority)
                .expect("initial lifecycle basis"),
        ))
        .await
        .expect("establish lifecycle")
    else {
        panic!("unexpected lifecycle result");
    };

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"out-of-band adoption\n",
    )
    .expect("change accepted scope");
    commit_all(repository_directory.path(), "adopt accepted scope");
    let adoption = owner
        .reader
        .preview_repository(&repository, &repository_path)
        .await
        .expect("adoption preview");
    owner
        .confirm_repository(adoption)
        .await
        .expect("adoption retains now-stale lifecycle evidence");
    let LifecycleBasisState::Current(stale) = owner
        .reader
        .lifecycle(&project)
        .expect("lifecycle")
        .basis_state()
    else {
        panic!("lifecycle authority is not current");
    };
    assert_eq!(
        stale.implementation_source().revision_for(&tracked),
        Some(RepositoryRevision::INITIAL),
        "repository adoption must not rewrite retained lifecycle evidence"
    );

    let CommandResult::DraftCurrent(started) = owner
        .execute(Command::StartDraft(crate::StartDraft::new(
            project.clone(),
            established.epoch(),
            Some(first.accepted()),
        )))
        .await
        .expect("start replacement draft")
    else {
        panic!("unexpected start result");
    };
    let CommandResult::DraftCurrent(replaced) = owner
        .execute(Command::ReplaceDraft(
            ReplaceDraft::new(
                project.clone(),
                started.epoch(),
                started.draft(),
                scoped_draft_plan(&project, "Replacement scope.", vec![replacement.clone()]),
            )
            .expect("replace draft"),
        ))
        .await
        .expect("replace draft")
    else {
        panic!("unexpected replacement result");
    };
    let second = review_and_confirm_current_draft(
        &mut owner,
        &project,
        replaced.epoch(),
        replaced.draft(),
        Some(first.accepted()),
    )
    .await;
    let LifecycleBasisState::Current(current) = owner
        .reader
        .lifecycle(&project)
        .expect("lifecycle")
        .basis_state()
    else {
        panic!("lifecycle authority is not current");
    };
    assert_eq!(
        current.implementation_source().scopes().collect::<Vec<_>>(),
        vec![&replacement]
    );
    assert!(current.finalization_source().is_none());
    assert_eq!(
        owner.reader.current_epoch(&project).expect("epoch"),
        second.epoch()
    );

    owner.reader.git.shutdown().await.expect("Git shutdown");
    drop(owner);
    let database = Database::open(database_directory.path().join("core.db"))
        .await
        .expect("reopen database");
    let git = GitRuntime::new(GitLimits::default()).expect("Git runtime");
    let reopened = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("reopen reconciled core");
    let LifecycleBasisState::Current(current) = reopened
        .reader
        .lifecycle(&project)
        .expect("reloaded lifecycle")
        .basis_state()
    else {
        panic!("reloaded lifecycle authority is not current");
    };
    assert_eq!(
        current.implementation_source().scopes().collect::<Vec<_>>(),
        vec![&replacement]
    );
    reopened.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn reload_rejects_an_unclaimed_role_owned_repository_basis() {
    let (_database_directory, owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let first_observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("initial observation");
    let first = RepositoryBasis::new(RepositoryBasisParts {
        repository: key.clone(),
        revision: RepositoryRevision::INITIAL,
        predecessor: None,
        established_workspace_epoch: WorkspaceEpoch::INITIAL,
        kind: RepositoryChangeKind::Attach,
        observation: first_observation,
        impact: RepositoryImpact::EntireRepository,
        provenance: None,
    })
    .expect("attachment basis");

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"changed\n",
    )
    .expect("change fixture");
    commit_all(repository_directory.path(), "role-owned change");
    let second_observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("changed observation");
    let next_revision = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next repository revision");
    let next_epoch = WorkspaceEpoch::INITIAL
        .checked_next()
        .expect("next workspace epoch");
    let attempt = "P01/I01/S01/C01/T01/V01/W01"
        .parse::<crate::RoleAttemptPath>()
        .expect("worker attempt");
    let completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        ProjectKey::new(key.workspace().clone(), attempt.revision().path().project()),
        ProjectEpoch::INITIAL,
    ));
    let adopted = RepositoryBasis::new(RepositoryBasisParts {
        repository: key.clone(),
        revision: next_revision,
        predecessor: Some(RepositoryRevision::INITIAL),
        established_workspace_epoch: next_epoch,
        kind: RepositoryChangeKind::Adopt,
        observation: second_observation,
        impact: RepositoryImpact::Paths(
            crate::RepositoryPaths::new(vec![
                RepoPath::parse("tracked.txt").expect("tracked path"),
            ])
            .expect("path impact"),
        ),
        provenance: Some(RepositoryChangeProvenance::new(completion)),
    })
    .expect("role-owned basis");
    let ledger = RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(&adopted),
        vec![first, adopted],
    )
    .expect("repository ledger");
    let repositories = BTreeMap::from([(key, ledger)]);

    let error =
        validate_repository_span_bijection(&owner.reader.domain, &BTreeMap::new(), &repositories)
            .expect_err("role-owned basis must be claimed by lifecycle span evidence");
    assert_eq!(error.kind(), ErrorKind::CorruptState);

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn equivalent_reattachment_blocks_a_live_physical_worker_owner() {
    let (_database_directory, mut owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("repository observation");
    let scope = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let source = SourceBasis::new(vec![SourceRevision::new(
        scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("source basis");
    let physical = pisct_git::SpanBasis::capture(
        &observation,
        crate::repository::change_scope(std::slice::from_ref(&scope)).expect("physical scope"),
    )
    .expect("span basis");
    let repository_span = RepositorySpanBasis::new(key.clone(), source.clone(), physical)
        .expect("repository span basis");
    let revision = "P01/I01/S01/C01/T01/V01"
        .parse::<crate::RevisionPath>()
        .expect("task revision");
    let evidence_basis = EvidenceBasis::new(
        vec![revision],
        crate::ProjectRevision::INITIAL,
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source.clone(),
        None,
    )
    .expect("evidence basis");
    let package = crate::EvidencePackage::new(evidence_basis, Vec::new())
        .expect("base evidence package")
        .with_repository_spans(vec![repository_span])
        .expect("package with physical span");
    let attempt =
        crate::RoleAttemptPath::new(revision, crate::RoleKind::Worker, AttemptNumber::INITIAL);
    let assignment = RoleAssignment::for_action(
        attempt,
        crate::ActionKind::TaskImplementation,
        crate::ActionTarget::Revision(revision),
        AssignmentEvidence::Lifecycle(package),
    )
    .expect("source-mutating assignment");
    let record = crate::RoleAttemptRecord::new(assignment, None, None).expect("live role record");
    let authority = LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration"),
        source,
        None,
    );
    let projection = crate::LifecycleProjection::new(
        revision.path().project(),
        LifecycleBasisState::Current(authority),
        vec![record],
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("lifecycle projection");
    let project = ProjectKey::new(key.workspace().clone(), revision.path().project());
    let execution = crate::ExecutionReference::new(project.clone(), ProjectEpoch::INITIAL);
    let mut lifecycle = LifecycleState::from_projection(&projection, &crate::CoreLimits::default())
        .expect("lifecycle state");
    lifecycle
        .bind_execution_reference(
            crate::lifecycle::CompatibilityExecutionIdentity::Role(attempt),
            execution.clone(),
        )
        .expect("bind provider-neutral execution identity");
    owner.reader.lifecycles.insert(project, lifecycle);

    let (affected, blockers) = owner
        .reader
        .repository_impact(&key, &RepositoryImpact::None)
        .expect("repository impact");
    assert!(affected.is_empty());
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].execution(), &execution);
    RepositoryChangePreview::new(RepositoryChangePreviewParts {
        repository: key,
        guard: WorkspaceGuard::Exact(WorkspaceEpoch::INITIAL),
        previous_revision: Some(RepositoryRevision::INITIAL),
        next_revision: RepositoryRevision::INITIAL
            .checked_next()
            .expect("next revision"),
        kind: RepositoryChangeKind::Reattach,
        head: crate::RepositoryHeadIdentity::new(
            observation.head().reference().clone(),
            observation.head().commit().clone(),
        ),
        impact: RepositoryImpact::None,
        affected_projects: affected,
        blockers,
    })
    .expect("equivalent reattachment may report physical-only blockers");

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn require_unchanged_attestation_accepts_exact_source_and_rejects_physical_changes() {
    let target = "P01/I01/S01/C01/V01"
        .parse::<crate::RevisionPath>()
        .expect("cycle revision");
    let (
        _database_directory,
        repository,
        owner,
        project,
        repository_path,
        assignment,
        completion,
        authority,
    ) = attestation_repository_fixture(crate::ActionKind::CycleVerification, target).await;

    let exact = owner
        .reader
        .prepare_attestation_observation(&project, &assignment, &completion)
        .await
        .expect("unchanged source satisfies the attestation policy");
    assert!(exact.repository_updates.is_empty());
    assert_eq!(exact.basis_after, Some(BasisObservation::Known(authority)));

    std::fs::write(repository.path().join("tracked.txt"), b"dirty\n").expect("dirty tracked file");
    let Err(dirty) = owner
        .reader
        .prepare_attestation_observation(&project, &assignment, &completion)
        .await
    else {
        panic!("dirty source cannot satisfy require-unchanged");
    };
    assert_eq!(dirty.kind(), ErrorKind::Stale);

    commit_all(&repository_path, "committed source change");
    let Err(changed) = owner
        .reader
        .prepare_attestation_observation(&project, &assignment, &completion)
        .await
    else {
        panic!("committed source change cannot satisfy require-unchanged");
    };
    assert_eq!(changed.kind(), ErrorKind::Stale);

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn reconcile_attestation_rejects_recursive_evidence_outside_exact_action_scopes() {
    let target = "P01/V01"
        .parse::<crate::RevisionPath>()
        .expect("project revision");
    let (
        _database_directory,
        repository,
        owner,
        project,
        repository_path,
        assignment,
        completion,
        _authority,
    ) = attestation_repository_fixture_with_scopes(
        crate::ActionKind::ProjectFinalization,
        target,
        &["finalization.txt", "tracked.txt"],
        &["finalization.txt"],
    )
    .await;

    let finalization_scope = crate::GitScope::new(
        repository_key().repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("finalization.txt").expect("finalization path")),
    );
    let tracked_scope = crate::GitScope::new(
        repository_key().repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    assert_eq!(assignment.declared_scopes(), &[finalization_scope]);
    let recursive_source = assignment.evidence().basis().implementation_source();
    assert_eq!(
        recursive_source.revision_for(&tracked_scope),
        Some(RepositoryRevision::INITIAL),
        "recursive evidence retains the descendant/prerequisite scope"
    );
    assert_eq!(recursive_source.revisions().len(), 2);

    let repository_revision = owner
        .reader
        .repository(&repository_key())
        .expect("repository ledger")
        .attachment()
        .current_revision();
    std::fs::write(repository.path().join("tracked.txt"), b"recursive only\n")
        .expect("write recursively evidenced change");
    commit_all(
        &repository_path,
        "recursive evidence is not action authority",
    );
    let Err(out_of_scope) = owner
        .reader
        .prepare_attestation_observation(&project, &assignment, &completion)
        .await
    else {
        panic!("recursive evidence outside the action's exact scope cannot be adopted");
    };
    assert_eq!(out_of_scope.kind(), ErrorKind::Stale);
    let repository_ledger = owner
        .reader
        .repository(&repository_key())
        .expect("repository ledger remains available");
    assert_eq!(
        repository_ledger.attachment().current_revision(),
        repository_revision,
        "failed preparation cannot adopt a repository basis"
    );
    assert_eq!(repository_ledger.history().len(), 1);

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn reconcile_attestation_adopts_exact_action_scope_with_span_proof() {
    let target = "P01/V01"
        .parse::<crate::RevisionPath>()
        .expect("project revision");
    let (
        _database_directory,
        repository,
        owner,
        project,
        repository_path,
        assignment,
        completion,
        authority,
    ) = attestation_repository_fixture_with_scopes(
        crate::ActionKind::ProjectFinalization,
        target,
        &["finalization.txt", "tracked.txt"],
        &["finalization.txt"],
    )
    .await;

    let finalization_scope = crate::GitScope::new(
        repository_key().repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("finalization.txt").expect("finalization path")),
    );
    let tracked_scope = crate::GitScope::new(
        repository_key().repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    assert_eq!(
        assignment.declared_scopes(),
        std::slice::from_ref(&finalization_scope)
    );
    assert_eq!(
        assignment
            .evidence()
            .basis()
            .implementation_source()
            .scopes()
            .cloned()
            .collect::<Vec<_>>(),
        vec![finalization_scope.clone(), tracked_scope.clone()],
        "recursive evidence is broader than the exact action scope"
    );

    let predecessor = owner
        .reader
        .repository(&repository_key())
        .expect("repository ledger")
        .current_basis()
        .clone();
    std::fs::write(
        repository.path().join("finalization.txt"),
        b"finalization\n",
    )
    .expect("write exact finalization change");
    commit_all(&repository_path, "exact finalization change");

    let reconciled = owner
        .reader
        .prepare_attestation_observation(&project, &assignment, &completion)
        .await
        .expect("exact action-scoped source change is reconcilable");
    assert_eq!(reconciled.repository_updates.len(), 1);
    let adopted = &reconciled.repository_updates[0];
    assert_eq!(
        adopted.provenance(),
        Some(&RepositoryChangeProvenance::new(completion.clone()))
    );
    assert_eq!(
        adopted.impact(),
        &RepositoryImpact::Paths(
            crate::RepositoryPaths::new(vec![
                RepoPath::parse("finalization.txt").expect("finalization path"),
            ])
            .expect("path impact"),
        )
    );
    assert!(
        !serde_json::to_value(adopted).expect("repository basis wire")["span_proof"].is_null(),
        "attestation-owned adoption retains its whole-repository span proof"
    );
    let Some(BasisObservation::Known(after)) = reconciled.basis_after else {
        panic!("reconciliation must return known lifecycle authority");
    };
    assert_eq!(
        after.implementation_source(),
        authority.implementation_source()
    );
    let finalization = after
        .finalization_source()
        .expect("reconciliation advances finalization source only");
    assert_eq!(finalization.revisions().len(), 2);
    let adopted_revision = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next repository revision");
    assert_eq!(
        finalization.revision_for(&finalization_scope),
        Some(adopted_revision)
    );
    assert_eq!(
        finalization.revision_for(&tracked_scope),
        Some(RepositoryRevision::INITIAL),
        "recursive evidence outside the exact action scope remains on its prior basis"
    );

    let ledger = RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(adopted),
        vec![predecessor.clone(), adopted.clone()],
    )
    .expect("attestation repository history");
    assert_eq!(
        ledger
            .validate_attestation_completion(
                assignment.evidence().basis().implementation_source(),
                finalization,
                assignment.declared_scopes(),
                &completion,
            )
            .expect("exact attestation transition validates"),
        Some(adopted_revision)
    );

    let wrong_completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        project,
        ProjectEpoch::new(2).expect("different completion epoch"),
    ));
    assert_eq!(
        ledger
            .validate_attestation_completion(
                assignment.evidence().basis().implementation_source(),
                finalization,
                assignment.declared_scopes(),
                &wrong_completion,
            )
            .expect_err("another completion cannot claim the adopted basis")
            .kind(),
        ErrorKind::CorruptState,
    );
    assert_eq!(
        ledger
            .validate_attestation_completion(
                assignment.evidence().basis().implementation_source(),
                assignment.evidence().basis().implementation_source(),
                assignment.declared_scopes(),
                &completion,
            )
            .expect_err("an adopted basis requires its exact post-source transition")
            .kind(),
        ErrorKind::CorruptState,
    );

    let observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("post-attestation observation");
    let no_proof = RepositoryBasis::new(RepositoryBasisParts {
        repository: adopted.repository().clone(),
        revision: adopted.revision(),
        predecessor: adopted.predecessor(),
        established_workspace_epoch: adopted.established_workspace_epoch(),
        kind: RepositoryChangeKind::Adopt,
        observation,
        impact: adopted.impact().clone(),
        provenance: adopted.provenance().cloned(),
    })
    .expect("intrinsically valid owner basis without a span proof");
    let no_proof_ledger = RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(&no_proof),
        vec![predecessor, no_proof],
    )
    .expect("owner history without an attestation proof");
    assert_eq!(
        no_proof_ledger
            .validate_attestation_completion(
                assignment.evidence().basis().implementation_source(),
                finalization,
                assignment.declared_scopes(),
                &completion,
            )
            .expect_err("attestation completion cannot omit its span proof")
            .kind(),
        ErrorKind::CorruptState,
    );

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn completion_owned_git_basis_retires_and_reopens_without_the_purged_identity() {
    let (database_directory, mut owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let attach = owner
        .reader
        .preview_repository(&key, &repository_path)
        .await
        .expect("attachment preview");
    owner
        .confirm_repository(attach)
        .await
        .expect("attach repository");

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"completion\n",
    )
    .expect("write completion change");
    commit_all(repository_directory.path(), "completion-owned change");
    let observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("changed observation");
    let completion = crate::CompletionReference::new(crate::ExecutionReference::new(
        ProjectKey::new(
            key.workspace().clone(),
            "P01".parse().expect("project path"),
        ),
        ProjectEpoch::INITIAL,
    ));
    let adopted = RepositoryBasis::new(RepositoryBasisParts {
        repository: key.clone(),
        revision: RepositoryRevision::INITIAL
            .checked_next()
            .expect("next revision"),
        predecessor: Some(RepositoryRevision::INITIAL),
        established_workspace_epoch: WorkspaceEpoch::INITIAL
            .checked_next()
            .expect("next workspace epoch"),
        kind: RepositoryChangeKind::Adopt,
        observation,
        impact: RepositoryImpact::Paths(
            crate::RepositoryPaths::new(vec![
                RepoPath::parse("tracked.txt").expect("tracked path"),
            ])
            .expect("path impact"),
        ),
        provenance: Some(RepositoryChangeProvenance::new(completion.clone())),
    })
    .expect("completion-owned basis");
    let prepared = crate::projection::prepare_repository_update(
        &owner.persistence,
        &owner.reader.domain,
        &adopted,
    )
    .expect("prepare completion-owned basis");
    let (mutation, expected) = prepared.into_parts();
    let committed = owner
        .persistence
        .commit(&owner.reader.domain, mutation)
        .await
        .expect("commit completion-owned basis");
    owner.reader.domain = committed.into_state();
    owner.reader.repositories = crate::projection::rebuild_repositories(&owner.reader.domain)
        .expect("rebuild completion-owned basis");
    assert_eq!(owner.reader.repositories, expected);

    let owner_fact = owner
        .reader
        .domain
        .facts()
        .find(|fact| fact.relation() == crate::codec::Relation::GitBasisOwner)
        .expect("Git-basis owner fact");
    let owner_document =
        crate::state::DocumentReference::from_value(&owner_fact.fields()[3], "Git-basis owner")
            .expect("owner document reference");
    let pisct_state_machine::Value::Record { fields, .. } = owner
        .reader
        .domain
        .document(owner_document)
        .expect("owner document")
    else {
        panic!("owner document is a record");
    };
    let [pisct_state_machine::Value::Bytes(owner_json)] = fields.as_slice() else {
        panic!("owner document has one byte field");
    };
    let owner_wire: serde_json::Value = serde_json::from_slice(owner_json).expect("owner JSON");
    assert_eq!(
        owner_wire,
        serde_json::to_value(&completion).expect("completion JSON")
    );
    let owner_json = String::from_utf8(owner_json.clone()).expect("owner JSON is UTF-8");
    assert!(!owner_json.contains("role"));
    assert!(!owner_json.contains("effect"));

    let prepared = crate::projection::prepare_repository_owner_purge(
        &owner.reader.domain,
        &BTreeSet::from([completion]),
    )
    .expect("prepare completion-owner retirement");
    let (mutation, expected) = prepared.into_parts();
    let committed = owner
        .persistence
        .commit(&owner.reader.domain, mutation)
        .await
        .expect("commit completion-owner retirement");
    owner.reader.domain = committed.into_state();
    owner.reader.repositories = crate::projection::rebuild_repositories(&owner.reader.domain)
        .expect("rebuild retired completion owner");
    assert_eq!(owner.reader.repositories, expected);
    let retired = owner
        .reader
        .repository(&key)
        .expect("repository ledger")
        .basis(adopted.revision())
        .expect("retired basis");
    assert!(retired.owner_retired());
    assert_eq!(retired.provenance(), None);

    owner.reader.git.shutdown().await.expect("Git shutdown");
    drop(owner);
    let database = Database::open(database_directory.path().join("core.db"))
        .await
        .expect("reopen database");
    let git = GitRuntime::new(GitLimits::default()).expect("reopen Git runtime");
    let reopened = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("cold reopen retired completion owner");
    let retired = reopened
        .reader
        .repository(&key)
        .expect("reopened repository ledger")
        .basis(adopted.revision())
        .expect("reopened retired basis");
    assert!(retired.owner_retired());
    assert_eq!(retired.provenance(), None);
    reopened.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn empty_commit_span_cannot_fabricate_repository_impact() {
    let (_database_directory, owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("basis observation");
    let basis =
        pisct_git::SpanBasis::capture(&observation, pisct_git::ChangeScope::entire_repository())
            .expect("span basis");
    git(
        repository_directory.path(),
        &[
            "-c",
            "user.name=PISCT Test",
            "-c",
            "user.email=pisct@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "empty",
        ],
    );
    let evidence = owner
        .reader
        .git
        .derive_span(&basis)
        .await
        .expect("empty span");
    let error = span_changed_paths(&evidence).expect_err("empty commits have no path impact");
    assert_eq!(error.kind(), ErrorKind::InvalidTransition);
    assert_eq!(error.phase(), Phase::Repository);

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn persisted_physical_spans_decode_without_native_foreign_paths() {
    fn make_identity_foreign(identity: &mut serde_json::Value) {
        let (platform, root) = if cfg!(windows) {
            ("unix", "/foreign/repository")
        } else {
            ("windows", "C:/foreign/repository")
        };
        for (field, suffix) in [
            ("repository_directory", "/.git"),
            ("worktree_root", ""),
            ("git_directory", "/.git"),
        ] {
            identity[field] = serde_json::json!({
                "platform": platform,
                "path": format!("{root}{suffix}"),
            });
        }
    }

    let (_database_directory, owner) = owner().await;
    let repository_directory = repository();
    let repository_path = repository_path(&repository_directory);
    let key = repository_key();
    let scope = crate::GitScope::new(
        key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let before_source = SourceBasis::new(vec![SourceRevision::new(
        scope.clone(),
        RepositoryRevision::INITIAL,
    )])
    .expect("before source");
    let before_observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("before observation");
    let physical = pisct_git::SpanBasis::capture(
        &before_observation,
        crate::repository::change_scope(std::slice::from_ref(&scope)).expect("physical scope"),
    )
    .expect("physical basis");
    let assignment = RepositorySpanBasis::new(key.clone(), before_source.clone(), physical.clone())
        .expect("assignment span");

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"changed\n",
    )
    .expect("change fixture");
    commit_all(repository_directory.path(), "portable span");
    let evidence = owner
        .reader
        .git
        .derive_span(&physical)
        .await
        .expect("span evidence");
    let after_observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("after observation");
    let next = RepositoryRevision::INITIAL
        .checked_next()
        .expect("next revision");
    let after_source =
        SourceBasis::new(vec![SourceRevision::new(scope, next)]).expect("after source");
    let returned =
        RepositorySpanEvidence::new(key.clone(), before_source, after_source, evidence.clone())
            .expect("returned span");

    let mut assignment_wire = serde_json::to_value(&assignment).expect("assignment wire");
    make_identity_foreign(&mut assignment_wire["basis"]["observation"]["identity"]);
    let foreign_assignment = serde_json::from_value::<RepositorySpanBasis>(assignment_wire)
        .expect("foreign assignment history decodes");
    assert_eq!(
        foreign_assignment
            .native_basis()
            .expect_err("foreign operation requires reattachment")
            .kind(),
        ErrorKind::Unavailable
    );

    let mut returned_wire = serde_json::to_value(&returned).expect("returned wire");
    make_identity_foreign(&mut returned_wire["evidence"]["identity"]);
    serde_json::from_value::<RepositorySpanEvidence>(returned_wire)
        .expect("foreign returned-span history decodes");

    let first = RepositoryBasis::new(RepositoryBasisParts {
        repository: key.clone(),
        revision: RepositoryRevision::INITIAL,
        predecessor: None,
        established_workspace_epoch: WorkspaceEpoch::INITIAL,
        kind: RepositoryChangeKind::Attach,
        observation: before_observation,
        impact: RepositoryImpact::EntireRepository,
        provenance: None,
    })
    .expect("initial basis");
    let adopted = RepositoryBasis::new_with_span_proof(
        RepositoryBasisParts {
            repository: key,
            revision: next,
            predecessor: Some(RepositoryRevision::INITIAL),
            established_workspace_epoch: WorkspaceEpoch::INITIAL
                .checked_next()
                .expect("next epoch"),
            kind: RepositoryChangeKind::Adopt,
            observation: after_observation.clone(),
            impact: crate::repository::span_impact(&evidence).expect("path impact"),
            provenance: None,
        },
        Some(evidence),
    )
    .expect("manual path basis");
    let mut history_wire = serde_json::to_value(vec![first, adopted]).expect("history wire");
    for basis in history_wire.as_array_mut().expect("history array") {
        make_identity_foreign(&mut basis["whole_repository_basis"]["observation"]["identity"]);
        if !basis["span_proof"].is_null() {
            make_identity_foreign(&mut basis["span_proof"]["identity"]);
        }
    }
    let mut tampered_history_wire = history_wire.clone();
    tampered_history_wire[1]["whole_repository_basis"]["observation"]["identity"]["git_directory"]
        ["path"] = serde_json::json!(if cfg!(windows) {
        "/foreign/other.reader.git"
    } else {
        "C:/foreign/other.reader.git"
    });
    let tampered_history = serde_json::from_value::<Vec<RepositoryBasis>>(tampered_history_wire)
        .expect("each portable basis remains intrinsically valid");
    assert_eq!(
        RepositoryLedger::new(
            crate::RepositoryAttachment::from_basis(
                tampered_history.last().expect("adopted basis exists"),
            ),
            tampered_history,
        )
        .expect_err("path proof must bind the adopted physical identity")
        .kind(),
        ErrorKind::CorruptState,
    );
    let history = serde_json::from_value::<Vec<RepositoryBasis>>(history_wire)
        .expect("foreign repository proof history decodes");
    RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(history.last().expect("adopted basis exists")),
        history.clone(),
    )
    .expect("foreign portable history validates without native access");

    let third = next.checked_next().expect("third repository revision");
    let third_epoch = WorkspaceEpoch::INITIAL
        .checked_next()
        .and_then(WorkspaceEpoch::checked_next)
        .expect("third workspace epoch");
    let equivalent = RepositoryBasis::new(RepositoryBasisParts {
        repository: assignment.repository().clone(),
        revision: third,
        predecessor: Some(next),
        established_workspace_epoch: third_epoch,
        kind: RepositoryChangeKind::Reattach,
        observation: after_observation.clone(),
        impact: RepositoryImpact::None,
        provenance: None,
    })
    .expect("native equivalent reattachment");
    let mut equivalent_history = history.clone();
    equivalent_history.push(equivalent);
    let equivalent_wire =
        serde_json::to_value(&equivalent_history).expect("portable equivalent history");
    let equivalent_reload = serde_json::from_value::<Vec<RepositoryBasis>>(equivalent_wire)
        .expect("equivalent reattachment reload");
    let equivalent_ledger = RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(
            equivalent_reload.last().expect("equivalent basis"),
        ),
        equivalent_reload,
    )
    .expect("foreign-to-native equivalent history remains valid");
    assert!(matches!(
        equivalent_ledger.current_basis().impact(),
        RepositoryImpact::None
    ));

    std::fs::write(
        repository_directory.path().join("tracked.txt"),
        b"diverged\n",
    )
    .expect("write divergent fixture");
    commit_all(repository_directory.path(), "divergent native reattachment");
    let divergent_observation = owner
        .reader
        .git
        .inspect_worktree(&repository_path)
        .await
        .expect("divergent observation");
    let divergent = RepositoryBasis::new(RepositoryBasisParts {
        repository: assignment.repository().clone(),
        revision: third,
        predecessor: Some(next),
        established_workspace_epoch: third_epoch,
        kind: RepositoryChangeKind::Reattach,
        observation: divergent_observation,
        impact: RepositoryImpact::EntireRepository,
        provenance: None,
    })
    .expect("native divergent reattachment");
    let mut divergent_history = history;
    divergent_history.push(divergent);
    let divergent_ledger = RepositoryLedger::new(
        crate::RepositoryAttachment::from_basis(divergent_history.last().expect("divergent basis")),
        divergent_history,
    )
    .expect("foreign-to-native divergent history remains valid");
    assert!(matches!(
        divergent_ledger.current_basis().impact(),
        RepositoryImpact::EntireRepository
    ));

    owner.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn foreign_current_attachment_reattaches_through_public_core_flow() {
    let database_directory = tempfile::tempdir().expect("temporary database directory");
    let database_path = database_directory.path().join("core.db");
    let native_repository = repository();
    let native_path = repository_path(&native_repository);
    let repository_key = repository_key();
    let project = ProjectKey::new(
        repository_key.workspace().clone(),
        "P01".parse().expect("project path"),
    );
    let scope = crate::GitScope::new(
        repository_key.repository().clone(),
        crate::GitSelector::Exact(RepoPath::parse("tracked.txt").expect("tracked path")),
    );
    let (plan, task_path) = single_task_scoped_draft_plan(&project, scope.clone());
    let limits = crate::CoreLimits::default();
    let config = CoreConfig::new(limits.clone()).expect("configuration");

    let database = Database::open(&database_path).await.expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, config.clone())
        .await
        .expect("core owner");
    let handle = owner.handle();
    let serving = tokio::spawn(owner.run());

    let QueryResult::RepositoryPreview(attach) = handle
        .query(Query::RepositoryPreview(
            RepositoryPreviewQuery::new(repository_key.clone(), native_path.clone())
                .expect("attachment preview request"),
        ))
        .await
        .expect("attachment preview")
    else {
        panic!("unexpected attachment preview result");
    };
    assert_eq!(attach.preview().kind(), RepositoryChangeKind::Attach);
    let CommandResult::RepositoryConfirmed(attached) = handle
        .command(Command::ConfirmRepository(
            ConfirmRepository::new(attach).expect("attachment confirmation"),
        ))
        .await
        .expect("attach repository")
    else {
        panic!("unexpected attachment result");
    };
    assert_eq!(
        attached.attachment().current_revision(),
        RepositoryRevision::INITIAL
    );

    let CommandResult::DraftCurrent(created) = handle
        .command(Command::CreateProjectDraft(
            CreateProjectDraft::new(project.clone(), plan).expect("project draft"),
        ))
        .await
        .expect("create project")
    else {
        panic!("unexpected project creation result");
    };
    let confirmed =
        accept_draft_through_handle(&handle, &project, created.epoch(), created.draft()).await;
    let basis = LifecycleBasisAuthority::new(
        crate::CheckPolicyBasis::new("checks-v1").expect("check policy"),
        crate::ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        crate::ConfigurationBasis::new("configuration-v1").expect("configuration basis"),
        SourceBasis::new(vec![SourceRevision::new(
            scope,
            RepositoryRevision::INITIAL,
        )])
        .expect("source basis"),
        None,
    );
    let CommandResult::LifecycleBasisEstablished(established) = handle
        .command(Command::EstablishLifecycleBasis(
            crate::EstablishLifecycleBasis::new(project.clone(), confirmed.epoch(), basis)
                .expect("lifecycle basis request"),
        ))
        .await
        .expect("establish lifecycle basis")
    else {
        panic!("unexpected lifecycle-basis result");
    };

    let QueryResult::AcceptedPlanning(initial_planning) = handle
        .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
            project.clone(),
            established.epoch(),
        )))
        .await
        .expect("accepted planning")
    else {
        panic!("unexpected accepted-planning result");
    };
    let task_revision = initial_planning
        .selection()
        .iter()
        .find_map(|(path, revision)| (*path == task_path).then_some(*revision))
        .expect("selected task revision");
    let QueryResult::Lifecycle(initial_lifecycle) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("initial lifecycle")
    else {
        panic!("unexpected lifecycle result");
    };
    let QueryResult::ActionAuthority(initial_authority) = handle
        .query(Query::ActionAuthority(
            crate::ActionAuthorityQuery::new(
                project.clone(),
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(task_revision),
            )
            .expect("task authority request"),
        ))
        .await
        .expect("initial task authority")
    else {
        panic!("unexpected action-authority result");
    };
    assert!(initial_authority.is_ready());

    handle.shutdown().cancel();
    serving.await.expect("owner task").expect("clean shutdown");

    let foreign_revision =
        seed_foreign_current_attachment(&database_path, &repository_key, limits.clone()).await;

    let database = Database::open(&database_path)
        .await
        .expect("database reopens");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, config.clone())
        .await
        .expect("core opens with foreign current attachment");
    let handle = owner.handle();
    let serving = tokio::spawn(owner.run());

    let QueryResult::AcceptedPlanning(foreign_planning) = handle
        .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
            project.clone(),
            established.epoch(),
        )))
        .await
        .expect("planning survives foreign reload")
    else {
        panic!("unexpected accepted-planning result");
    };
    assert_eq!(foreign_planning, initial_planning);
    let QueryResult::Lifecycle(foreign_lifecycle) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("lifecycle query uses persisted authority without probing physical Git")
    else {
        panic!("unexpected lifecycle result");
    };
    assert_eq!(foreign_lifecycle, initial_lifecycle);
    let QueryResult::ActionAuthority(foreign_authority) = handle
        .query(Query::ActionAuthority(
            crate::ActionAuthorityQuery::new(
                project.clone(),
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(task_revision),
            )
            .expect("task authority request"),
        ))
        .await
        .expect("action authority query uses persisted authority without probing physical Git")
    else {
        panic!("unexpected action-authority result");
    };
    assert_eq!(foreign_authority, initial_authority);

    let QueryResult::RepositoryPreview(equivalent) = handle
        .query(Query::RepositoryPreview(
            RepositoryPreviewQuery::new(repository_key.clone(), native_path.clone())
                .expect("equivalent reattachment request"),
        ))
        .await
        .expect("equivalent reattachment preview")
    else {
        panic!("unexpected repository-preview result");
    };
    assert_eq!(equivalent.preview().kind(), RepositoryChangeKind::Reattach);
    assert_eq!(equivalent.preview().impact(), &RepositoryImpact::None);
    assert!(equivalent.preview().affected_projects().is_empty());
    let CommandResult::RepositoryConfirmed(equivalent_confirmation) = handle
        .command(Command::ConfirmRepository(
            ConfirmRepository::new(equivalent).expect("equivalent confirmation request"),
        ))
        .await
        .expect("confirm equivalent native reattachment")
    else {
        panic!("unexpected repository confirmation result");
    };
    assert_eq!(
        equivalent_confirmation.attachment().current_revision(),
        foreign_revision
            .checked_next()
            .expect("equivalent repository revision")
    );

    let QueryResult::AcceptedPlanning(equivalent_planning) = handle
        .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
            project.clone(),
            established.epoch(),
        )))
        .await
        .expect("planning survives equivalent reattachment")
    else {
        panic!("unexpected accepted-planning result");
    };
    let QueryResult::Lifecycle(equivalent_lifecycle) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("evidence survives equivalent reattachment")
    else {
        panic!("unexpected lifecycle result");
    };
    assert_eq!(equivalent_planning, initial_planning);
    assert_eq!(equivalent_lifecycle, initial_lifecycle);

    handle.shutdown().cancel();
    serving.await.expect("owner task").expect("clean shutdown");

    let database = Database::open(&database_path)
        .await
        .expect("database reopens");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, config)
        .await
        .expect("core reloads after equivalent native reattachment");
    let handle = owner.handle();
    let serving = tokio::spawn(owner.run());
    let QueryResult::AcceptedPlanning(reloaded_planning) = handle
        .query(Query::AcceptedPlanning(crate::AcceptedPlanningQuery::new(
            project.clone(),
            established.epoch(),
        )))
        .await
        .expect("reload preserves planning")
    else {
        panic!("unexpected accepted-planning result");
    };
    let QueryResult::Lifecycle(reloaded_lifecycle) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(
            project.clone(),
        )))
        .await
        .expect("reload preserves evidence")
    else {
        panic!("unexpected lifecycle result");
    };
    assert_eq!(reloaded_planning, initial_planning);
    assert_eq!(reloaded_lifecycle, initial_lifecycle);

    let divergent_repository = repository();
    std::fs::write(
        divergent_repository.path().join("tracked.txt"),
        b"divergent native target\n",
    )
    .expect("write divergent target");
    commit_all(divergent_repository.path(), "divergent native target");
    let divergent_path = repository_path(&divergent_repository);
    let QueryResult::RepositoryPreview(divergent) = handle
        .query(Query::RepositoryPreview(
            RepositoryPreviewQuery::new(repository_key.clone(), divergent_path.clone())
                .expect("divergent reattachment request"),
        ))
        .await
        .expect("divergent reattachment preview")
    else {
        panic!("unexpected repository-preview result");
    };
    assert_eq!(divergent.preview().kind(), RepositoryChangeKind::Reattach);
    assert_eq!(
        divergent.preview().impact(),
        &RepositoryImpact::EntireRepository
    );
    assert_eq!(
        divergent.preview().affected_projects(),
        std::slice::from_ref(&project)
    );
    let CommandResult::RepositoryConfirmed(_) = handle
        .command(Command::ConfirmRepository(
            ConfirmRepository::new(divergent).expect("divergent confirmation request"),
        ))
        .await
        .expect("confirm divergent native reattachment")
    else {
        panic!("unexpected repository confirmation result");
    };

    let QueryResult::ActionAuthority(stale_authority) = handle
        .query(Query::ActionAuthority(
            crate::ActionAuthorityQuery::new(
                project.clone(),
                crate::ActionKind::TaskImplementation,
                crate::ActionTarget::Revision(task_revision),
            )
            .expect("task authority request"),
        ))
        .await
        .expect("stale task authority")
    else {
        panic!("unexpected action-authority result");
    };
    assert!(
        stale_authority
            .blockers()
            .contains(&crate::LifecycleBlocker::StaleEvidence),
        "whole-repository divergence must stale the affected lifecycle authority: {:?}",
        stale_authority.blockers()
    );
    let QueryResult::Lifecycle(stale_lifecycle) = handle
        .query(Query::Lifecycle(crate::LifecycleQuery::new(project)))
        .await
        .expect("stale lifecycle remains readable")
    else {
        panic!("unexpected lifecycle result");
    };
    assert_eq!(
        stale_lifecycle.basis(),
        initial_lifecycle.basis(),
        "adoption records new repository authority without fabricating lifecycle evidence"
    );

    handle.shutdown().cancel();
    serving.await.expect("owner task").expect("clean shutdown");
}
