use super::*;
use crate::WorkspaceName;

impl WorktreeLocation {
    fn from_stored_identity_path(path: &Path) -> Result<Self> {
        let authored = path.to_str().ok_or_else(|| {
            invalid("repository worktree root must have a portable UTF-8 spelling")
        })?;
        let normalized = authored.replace('\\', "/");
        let bytes = normalized.as_bytes();
        let platform = if normalized.starts_with("//")
            || (bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'/')
        {
            WorktreePlatform::Windows
        } else {
            WorktreePlatform::Unix
        };
        Self::new(platform, normalized)
    }
}

fn repository_name() -> RepositoryName {
    RepositoryName::new("core").expect("repository")
}

fn scope(selector: GitSelector) -> GitScope {
    GitScope::new(repository_name(), selector)
}

#[test]
fn source_basis_is_scope_local_and_strict_on_the_wire() {
    let task = scope(GitSelector::Subtree(
        RepoPath::parse("src/task").expect("path"),
    ));
    let docs = scope(GitSelector::Exact(
        RepoPath::parse("README.md").expect("path"),
    ));
    let authority = SourceBasis::new(vec![
        SourceRevision::new(task.clone(), RepositoryRevision::new(2).expect("revision")),
        SourceRevision::new(docs.clone(), RepositoryRevision::INITIAL),
    ])
    .expect("basis");
    let required = SourceBasis::new(vec![SourceRevision::new(
        task.clone(),
        RepositoryRevision::new(2).expect("revision"),
    )])
    .expect("required");
    assert!(authority.covers(&required));
    let stale = SourceBasis::new(vec![SourceRevision::new(task, RepositoryRevision::INITIAL)])
        .expect("stale");
    assert!(!authority.covers(&stale));

    let mut wire = serde_json::to_value(&authority).expect("serialize");
    wire["revisions"]
        .as_array_mut()
        .expect("revisions")
        .reverse();
    assert!(serde_json::from_value::<SourceBasis>(wire).is_err());
}

#[test]
fn source_basis_preserves_explicit_overlap_across_planning_snapshots() {
    let repository = repository_name();
    let entire = GitScope::new(repository.clone(), GitSelector::EntireRepository);
    let task = GitScope::new(
        repository,
        GitSelector::Subtree(RepoPath::parse("src/task").expect("path")),
    );
    let basis = SourceBasis::new(vec![
        SourceRevision::new(entire.clone(), RepositoryRevision::INITIAL),
        SourceRevision::new(task.clone(), RepositoryRevision::new(2).expect("revision")),
    ])
    .expect("overlapping before/current scopes remain explicit");
    assert_eq!(
        basis.revision_for(&entire),
        Some(RepositoryRevision::INITIAL)
    );
    assert_eq!(
        basis.revision_for(&task),
        Some(RepositoryRevision::new(2).expect("revision"))
    );
}

#[test]
fn scope_normalization_rejects_redundant_descendants() {
    let repository = repository_name();
    let parent = GitScope::new(
        repository.clone(),
        GitSelector::Subtree(RepoPath::parse("src").expect("path")),
    );
    let child = GitScope::new(
        repository,
        GitSelector::Exact(RepoPath::parse("src/lib.rs").expect("path")),
    );
    assert!(normalize_scopes(vec![parent.clone(), child]).is_err());
    assert!(
        SourceBasis::new(vec![
            SourceRevision::new(parent.clone(), RepositoryRevision::INITIAL),
            SourceRevision::new(parent, RepositoryRevision::INITIAL),
        ])
        .is_err()
    );
}

#[test]
fn repository_key_remains_logical_across_physical_reattachment() {
    let key = RepositoryKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        repository_name(),
    );
    let encoded = serde_json::to_value(&key).expect("serialize");
    assert_eq!(
        serde_json::from_value::<RepositoryKey>(encoded).expect("round trip"),
        key
    );
    assert_eq!(RepositoryRevision::INITIAL.get(), 1);
    assert!(RepositoryRevision::new(0).is_err());
}

#[test]
fn worktree_locations_are_canonical_portable_and_strict() {
    for location in [
        WorktreeLocation::new(WorktreePlatform::Unix, "/").expect("Unix root"),
        WorktreeLocation::new(WorktreePlatform::Unix, "/workspace/repository").expect("Unix path"),
        WorktreeLocation::new(WorktreePlatform::Windows, "C:/").expect("drive root"),
        WorktreeLocation::new(WorktreePlatform::Windows, "//server/share/repository")
            .expect("UNC path"),
    ] {
        let wire = serde_json::to_value(&location).expect("serialize");
        assert_eq!(
            serde_json::from_value::<WorktreeLocation>(wire).expect("round trip"),
            location
        );
    }
    for invalid in [
        (WorktreePlatform::Unix, "/workspace//repository"),
        (WorktreePlatform::Unix, "/workspace/../repository"),
        (WorktreePlatform::Windows, "C://repository"),
        (WorktreePlatform::Windows, "//server"),
        (WorktreePlatform::Windows, "C:/repository\nother"),
    ] {
        assert!(WorktreeLocation::new(invalid.0, invalid.1).is_err());
    }
    assert_eq!(
        WorktreeLocation::from_stored_identity_path(Path::new("C:\\workspace\\repository"))
            .expect("foreign Windows identity"),
        WorktreeLocation::new(WorktreePlatform::Windows, "C:/workspace/repository")
            .expect("portable Windows identity")
    );
    let foreign = WorktreeLocation::new(
        if WorktreePlatform::current() == WorktreePlatform::Unix {
            WorktreePlatform::Windows
        } else {
            WorktreePlatform::Unix
        },
        if WorktreePlatform::current() == WorktreePlatform::Unix {
            "C:/workspace/repository"
        } else {
            "/workspace/repository"
        },
    )
    .expect("foreign location");
    assert_eq!(
        foreign
            .native_path()
            .expect_err("reattachment required")
            .kind(),
        ErrorKind::Unavailable
    );

    let mut wire = serde_json::to_value(&foreign).expect("serialize");
    wire["extra"] = serde_json::json!(true);
    assert!(serde_json::from_value::<WorktreeLocation>(wire).is_err());
}
