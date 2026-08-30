use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_git::{
    ChangeScope, ErrorKind, GitLimits, GitRuntime, PathChangeKind, PathSelector, RepoPath,
    SpanBasis, SpanEvidence, TreeEntryMode,
};

static NEXT_REPOSITORY: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
enum SnapshotNode {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
}

struct TestRepository {
    root: PathBuf,
}

impl TestRepository {
    fn new() -> Self {
        let sequence = NEXT_REPOSITORY.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("pisct-git-span-{}-{sequence}", std::process::id()));
        fs::create_dir(&root).expect("create test repository");
        git(&root, ["init", "--initial-branch=main"]);
        git(&root, ["config", "user.name", "PISCT Test"]);
        git(&root, ["config", "user.email", "pisct@example.invalid"]);
        Self {
            root: fs::canonicalize(root).expect("canonical test repository"),
        }
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().expect("file parent")).expect("create file parent");
        fs::write(path, content).expect("write fixture");
    }

    fn commit_all(&self, subject: &str) {
        git(&self.root, ["add", "--all"]);
        git(&self.root, ["commit", "--message", subject]);
    }

    fn head(&self) -> String {
        git(&self.root, ["rev-parse", "HEAD"])
    }

    fn tree(&self) -> String {
        git(&self.root, ["rev-parse", "HEAD^{tree}"])
    }
}

impl Drop for TestRepository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git<const N: usize>(root: &Path, arguments: [&str; N]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .expect("run git fixture command");
    assert!(
        output.status.success(),
        "git command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8 git fixture output")
        .trim()
        .to_owned()
}

fn git_fails<const N: usize>(root: &Path, arguments: [&str; N]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .expect("run failing git fixture command");
    assert!(
        !output.status.success(),
        "git command unexpectedly succeeded"
    );
}

fn commit_tree(
    root: &Path,
    tree: &str,
    parents: &[&str],
    subject: &str,
    timestamp: &str,
) -> String {
    let mut command = Command::new("git");
    command.arg("commit-tree").arg(tree);
    for parent in parents {
        command.arg("-p").arg(parent);
    }
    let output = command
        .args(["-m", subject])
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env("GIT_AUTHOR_DATE", timestamp)
        .env("GIT_COMMITTER_DATE", timestamp)
        .output()
        .expect("create commit-tree fixture");
    assert!(
        output.status.success(),
        "commit-tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8 commit ID")
        .trim()
        .to_owned()
}

const fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn tight_limits(
    span_commits: usize,
    parents: usize,
    changes_per_parent: usize,
    total_changes: usize,
    path_bytes: usize,
    subject_bytes: usize,
) -> GitLimits {
    GitLimits::new(
        1,
        128,
        1024 * 1024,
        4 * 1024 * 1024,
        1024 * 1024,
        span_commits,
        parents,
        changes_per_parent,
        total_changes,
        path_bytes,
        subject_bytes,
    )
    .expect("valid focused limits")
}

fn repository_snapshot(root: &Path) -> Vec<(PathBuf, SnapshotNode)> {
    fn walk(root: &Path, directory: &Path, output: &mut Vec<(PathBuf, SnapshotNode)>) {
        let mut entries = fs::read_dir(directory)
            .expect("read snapshot directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("read snapshot entries");
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let relative = path.strip_prefix(root).expect("snapshot prefix").to_owned();
            let metadata = fs::symlink_metadata(&path).expect("snapshot metadata");
            if metadata.file_type().is_symlink() {
                output.push((
                    relative,
                    SnapshotNode::Symlink(fs::read_link(path).expect("snapshot symlink")),
                ));
            } else if metadata.is_dir() {
                output.push((relative, SnapshotNode::Directory));
                walk(root, &path, output);
            } else if metadata.is_file() {
                output.push((
                    relative,
                    SnapshotNode::File(fs::read(path).expect("snapshot file")),
                ));
            } else {
                panic!("snapshot encountered a special filesystem entry");
            }
        }
    }

    let mut output = Vec::new();
    walk(root, root, &mut output);
    output.sort_by(|left, right| left.0.cmp(&right.0));
    output
}

#[tokio::test]
async fn merge_span_is_topological_and_preserves_every_parent_diff() {
    let repository = TestRepository::new();
    repository.write("base.txt", "base\n");
    repository.commit_all("base");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis =
        SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("clean basis");

    git(&repository.root, ["switch", "--create", "feature"]);
    repository.write("feature.txt", "feature\n");
    repository.commit_all("feature");
    git(&repository.root, ["switch", "main"]);
    repository.write("main.txt", "main\n");
    repository.commit_all("main");
    git(
        &repository.root,
        ["merge", "--no-ff", "feature", "--message", "merge"],
    );

    let before = repository_snapshot(&repository.root);
    let evidence = runtime
        .derive_span(&basis)
        .await
        .expect("derive merge span");
    assert_eq!(evidence.commits().len(), 3);
    let positions = evidence
        .commits()
        .iter()
        .enumerate()
        .map(|(index, commit)| (commit.object().as_str(), index))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (index, commit) in evidence.commits().iter().enumerate() {
        for parent in commit.parents() {
            if let Some(parent_index) = positions.get(parent.as_str()) {
                assert!(*parent_index < index, "parents precede children");
            }
        }
    }
    let merge = evidence.commits().last().expect("merge commit");
    assert_eq!(merge.subject(), "merge");
    assert_eq!(merge.parents().len(), 2);
    assert_eq!(merge.parent_diffs().len(), 2);
    assert_eq!(merge.parent_diffs()[0].parent(), Some(&merge.parents()[0]));
    assert_eq!(merge.parent_diffs()[1].parent(), Some(&merge.parents()[1]));
    assert!(
        merge
            .parent_diffs()
            .iter()
            .all(|diff| !diff.changes().is_empty())
    );
    runtime
        .verify_span(&basis, &evidence)
        .await
        .expect("exact verification");
    assert_eq!(repository_snapshot(&repository.root), before);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn one_out_of_scope_parent_change_rejects_the_entire_span() {
    let repository = TestRepository::new();
    repository.write("src/lib.rs", "pub fn baseline() {}\n");
    repository.commit_all("base");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let scope = ChangeScope::paths([PathSelector::subtree(
        RepoPath::parse("src").expect("scope path"),
    )])
    .expect("scope");
    let basis = SpanBasis::capture(&observed, scope).expect("basis");

    repository.write("docs/guide.md", "outside\n");
    repository.commit_all("outside scope");
    let error = runtime.derive_span(&basis).await.expect_err("out of scope");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn dirty_owned_paths_cannot_be_captured() {
    let repository = TestRepository::new();
    repository.write("src/lib.rs", "pub fn baseline() {}\n");
    repository.commit_all("base");
    repository.write("src/lib.rs", "pub fn dirty() {}\n");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("dirty observation");
    let scope = ChangeScope::paths([PathSelector::subtree(
        RepoPath::parse("src").expect("scope path"),
    )])
    .expect("scope");
    let error = SpanBasis::capture(&observed, scope).expect_err("dirty basis");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn serialized_commit_reordering_is_not_accepted() {
    let repository = TestRepository::new();
    repository.write("one.txt", "one\n");
    repository.commit_all("base");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("two.txt", "two\n");
    repository.commit_all("two");
    repository.write("three.txt", "three\n");
    repository.commit_all("three");

    let evidence = runtime.derive_span(&basis).await.expect("evidence");
    let mut json = serde_json::to_value(&evidence).expect("serialize evidence");
    json["commits"]
        .as_array_mut()
        .expect("commit array")
        .reverse();
    assert!(serde_json::from_value::<SpanEvidence>(json).is_err());

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn octopus_merge_retains_commit_header_parent_order() {
    let repository = TestRepository::new();
    repository.write("base.txt", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");

    git(&repository.root, ["switch", "--create", "one"]);
    repository.write("one.txt", "one\n");
    repository.commit_all("one");
    let one = repository.head();
    git(&repository.root, ["switch", "main"]);
    git(&repository.root, ["switch", "--create", "two"]);
    repository.write("two.txt", "two\n");
    repository.commit_all("two");
    let two = repository.head();
    git(&repository.root, ["switch", "main"]);
    repository.write("main.txt", "main\n");
    repository.commit_all("main");
    let main = repository.head();
    git(
        &repository.root,
        ["merge", "--no-ff", "one", "two", "--message", "octopus"],
    );

    let evidence = runtime.derive_span(&basis).await.expect("octopus span");
    let merge = evidence.commits().last().expect("octopus commit");
    assert_eq!(merge.subject(), "octopus");
    assert_eq!(
        merge
            .parents()
            .iter()
            .map(|parent| parent.as_str())
            .collect::<Vec<_>>(),
        [main.as_str(), one.as_str(), two.as_str()]
    );
    assert_eq!(merge.parent_diffs().len(), 3);
    for (parent, diff) in merge.parents().iter().zip(merge.parent_diffs()) {
        assert_eq!(diff.parent(), Some(parent));
    }

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn criss_cross_style_ready_sets_use_object_ids_not_timestamps() {
    let repository = TestRepository::new();
    repository.write("base.txt", "base\n");
    repository.commit_all("base");
    let base = repository.head();
    let tree = repository.tree();
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");

    let late = commit_tree(
        &repository.root,
        &tree,
        &[&base],
        "late timestamp",
        "2035-01-01T00:00:00Z",
    );
    let early = commit_tree(
        &repository.root,
        &tree,
        &[&base],
        "early timestamp",
        "2001-01-01T00:00:00Z",
    );
    let merge_one = commit_tree(
        &repository.root,
        &tree,
        &[&late, &early],
        "merge one",
        "2040-01-01T00:00:00Z",
    );
    let merge_two = commit_tree(
        &repository.root,
        &tree,
        &[&early, &late],
        "merge two",
        "1999-01-01T00:00:00Z",
    );
    let head = commit_tree(
        &repository.root,
        &tree,
        &[&merge_one, &merge_two],
        "head",
        "2020-01-01T00:00:00Z",
    );
    git(&repository.root, ["update-ref", "refs/heads/main", &head]);

    let evidence = runtime.derive_span(&basis).await.expect("DAG evidence");
    let observed_ids = evidence
        .commits()
        .iter()
        .map(|commit| commit.object().as_str())
        .collect::<Vec<_>>();
    let mut first_ready = [late.as_str(), early.as_str()];
    first_ready.sort_unstable();
    let mut second_ready = [merge_one.as_str(), merge_two.as_str()];
    second_ready.sort_unstable();
    assert_eq!(&observed_ids[..2], &first_ready);
    assert_eq!(&observed_ids[2..4], &second_ready);
    assert_eq!(observed_ids[4], head);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn conflicting_merge_resolution_is_preserved_per_parent() {
    let repository = TestRepository::new();
    repository.write("conflict.txt", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");

    git(&repository.root, ["switch", "--create", "side"]);
    repository.write("conflict.txt", "side\n");
    repository.commit_all("side");
    git(&repository.root, ["switch", "main"]);
    repository.write("conflict.txt", "main\n");
    repository.commit_all("main");
    git_fails(
        &repository.root,
        ["merge", "--no-ff", "side", "--message", "conflict"],
    );
    repository.write("conflict.txt", "resolved\n");
    repository.commit_all("resolved merge");

    let evidence = runtime.derive_span(&basis).await.expect("merge evidence");
    let merge = evidence.commits().last().expect("merge commit");
    assert_eq!(merge.parent_diffs().len(), 2);
    let left = &merge.parent_diffs()[0].changes()[0];
    let right = &merge.parent_diffs()[1].changes()[0];
    assert_eq!(left.path().as_str(), "conflict.txt");
    assert_eq!(right.path().as_str(), "conflict.txt");
    assert_ne!(left.before(), right.before());
    assert_eq!(left.after(), right.after());

    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn structural_modes_gitlinks_and_rename_lowering_are_exact() {
    use std::os::unix::{fs::PermissionsExt, fs::symlink};

    let submodule = TestRepository::new();
    submodule.write("lib.rs", "one\n");
    submodule.commit_all("submodule one");
    let submodule_one = submodule.head();
    submodule.write("lib.rs", "two\n");
    submodule.commit_all("submodule two");
    let submodule_two = submodule.head();

    let repository = TestRepository::new();
    repository.write("script.sh", "#!/bin/sh\n");
    repository.write("old.txt", "rename me\n");
    repository.write("link", "regular first\n");
    repository.commit_all("files");
    let submodule_path = submodule.root.to_str().expect("UTF-8 fixture path");
    git(
        &repository.root,
        [
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            submodule_path,
            "vendor/sub",
        ],
    );
    git(
        &repository.root.join("vendor/sub"),
        ["checkout", &submodule_one],
    );
    repository.commit_all("add gitlink");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");

    let script = repository.root.join("script.sh");
    let mut permissions = fs::metadata(&script)
        .expect("script metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script, permissions).expect("make executable");
    fs::rename(
        repository.root.join("old.txt"),
        repository.root.join("new.txt"),
    )
    .expect("rename fixture");
    fs::remove_file(repository.root.join("link")).expect("remove regular file");
    symlink("new.txt", repository.root.join("link")).expect("create symlink");
    git(
        &repository.root.join("vendor/sub"),
        ["checkout", &submodule_two],
    );
    repository.commit_all("structural transitions");

    let evidence = runtime
        .derive_span(&basis)
        .await
        .expect("structural evidence");
    let changes = evidence.commits()[0].parent_diffs()[0]
        .changes()
        .iter()
        .map(|change| (change.path().as_str(), change))
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(changes["script.sh"].kind(), PathChangeKind::TypeChanged);
    assert_eq!(
        changes["script.sh"].before().expect("before").mode(),
        TreeEntryMode::Regular
    );
    assert_eq!(
        changes["script.sh"].after().expect("after").mode(),
        TreeEntryMode::Executable
    );
    assert_eq!(changes["old.txt"].kind(), PathChangeKind::Deleted);
    assert_eq!(changes["new.txt"].kind(), PathChangeKind::Added);
    assert_eq!(changes["link"].kind(), PathChangeKind::TypeChanged);
    assert_eq!(
        changes["link"].after().expect("after").mode(),
        TreeEntryMode::Symlink
    );
    assert_eq!(changes["vendor/sub"].kind(), PathChangeKind::Modified);
    assert_eq!(
        changes["vendor/sub"].before().expect("before").mode(),
        TreeEntryMode::Gitlink
    );
    assert_eq!(
        changes["vendor/sub"]
            .before()
            .expect("before")
            .object()
            .as_str(),
        submodule_one
    );
    assert_eq!(
        changes["vendor/sub"]
            .after()
            .expect("after")
            .object()
            .as_str(),
        submodule_two
    );

    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn committed_non_utf8_symlink_target_is_rejected_from_span_evidence() {
    use std::{
        ffi::OsStr,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");

    symlink(
        OsStr::from_bytes(&[0xff]),
        repository.root.join("non-utf8-link"),
    )
    .expect("non-UTF-8 symlink target");
    repository.commit_all("non-UTF-8 symlink");
    let error = runtime
        .derive_span(&basis)
        .await
        .expect_err("non-UTF-8 target");
    assert_eq!(error.kind(), ErrorKind::Unsupported);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn empty_and_non_descendant_histories_are_rejected() {
    let repository = TestRepository::new();
    repository.write("root.txt", "root\n");
    repository.commit_all("root");
    let root = repository.head();
    repository.write("main.txt", "main\n");
    repository.commit_all("basis");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    let empty = runtime.derive_span(&basis).await.expect_err("empty span");
    assert_eq!(empty.kind(), ErrorKind::InvalidInput);

    git(&repository.root, ["reset", "--hard", &root]);
    repository.write("sibling.txt", "sibling\n");
    repository.commit_all("sibling");
    let non_descendant = runtime
        .derive_span(&basis)
        .await
        .expect_err("non-descendant");
    assert_eq!(non_descendant.kind(), ErrorKind::InvalidInput);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn subtree_scope_cannot_enter_a_gitlink_but_exact_pointer_scope_can() {
    let submodule = TestRepository::new();
    submodule.write("lib.rs", "submodule\n");
    submodule.commit_all("submodule");
    let repository = TestRepository::new();
    repository.write("root.txt", "root\n");
    repository.commit_all("root");
    git(
        &repository.root,
        [
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            submodule.root.to_str().expect("UTF-8 fixture path"),
            "vendor/sub",
        ],
    );
    repository.commit_all("gitlink");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let subtree = ChangeScope::paths([PathSelector::subtree(
        RepoPath::parse("vendor/sub").expect("gitlink path"),
    )])
    .expect("scope model");
    assert!(SpanBasis::capture(&observed, subtree).is_err());
    let nested = ChangeScope::paths([PathSelector::exact(
        RepoPath::parse("vendor/sub/lib.rs").expect("nested path"),
    )])
    .expect("scope model");
    assert!(SpanBasis::capture(&observed, nested).is_err());
    let exact = ChangeScope::paths([PathSelector::exact(
        RepoPath::parse("vendor/sub").expect("gitlink path"),
    )])
    .expect("scope model");
    SpanBasis::capture(&observed, exact).expect("exact gitlink pointer ownership");

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn newly_added_gitlink_is_revalidated_against_the_captured_scope() {
    let submodule = TestRepository::new();
    submodule.write("lib.rs", "submodule\n");
    submodule.commit_all("submodule");
    let repository = TestRepository::new();
    repository.write("root", "root\n");
    repository.commit_all("root");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation without gitlink");
    let scope = ChangeScope::paths([PathSelector::subtree(
        RepoPath::parse("vendor/sub").expect("future gitlink path"),
    )])
    .expect("scope");
    let basis = SpanBasis::capture(&observed, scope).expect("basis before gitlink exists");

    git(
        &repository.root,
        [
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            submodule.root.to_str().expect("UTF-8 fixture path"),
            "vendor/sub",
        ],
    );
    repository.commit_all("new gitlink");
    let error = runtime
        .derive_span(&basis)
        .await
        .expect_err("new gitlink crosses subtree scope");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn configured_span_commit_limit_fails_at_limit_plus_one() {
    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(tight_limits(1, 4, 8, 8, 128, 128)).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("one", "one\n");
    repository.commit_all("one");
    repository.write("two", "two\n");
    repository.commit_all("two");
    let error = runtime.derive_span(&basis).await.expect_err("commit limit");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn deep_non_root_basis_does_not_consume_span_or_parent_limits() {
    let repository = TestRepository::new();
    repository.write("history", "0\n");
    repository.commit_all("history 0");
    for index in 1..=16 {
        repository.write("history", &format!("{index}\n"));
        repository.commit_all(&format!("history {index}"));
    }
    let runtime = GitRuntime::new(tight_limits(1, 1, 1, 1, 128, 128)).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("deep basis observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("one", "one\n");
    repository.commit_all("one new commit");
    let evidence = runtime
        .derive_span(&basis)
        .await
        .expect("one-commit span after deep basis");
    assert_eq!(evidence.commits().len(), 1);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn configured_parent_limit_fails_at_limit_plus_one() {
    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(tight_limits(8, 1, 8, 16, 128, 128)).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    git(&repository.root, ["switch", "--create", "side"]);
    repository.write("side", "side\n");
    repository.commit_all("side");
    git(&repository.root, ["switch", "main"]);
    repository.write("main", "main\n");
    repository.commit_all("main");
    git(
        &repository.root,
        ["merge", "--no-ff", "side", "--message", "merge"],
    );
    let error = runtime.derive_span(&basis).await.expect_err("parent limit");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn configured_per_parent_and_total_change_limits_fail_at_plus_one() {
    for (per_parent, total) in [(1, 8), (8, 1)] {
        let repository = TestRepository::new();
        repository.write("base", "base\n");
        repository.commit_all("base");
        let runtime =
            GitRuntime::new(tight_limits(4, 4, per_parent, total, 128, 128)).expect("runtime");
        let observed = runtime
            .inspect_worktree(&repository.root)
            .await
            .expect("observation");
        let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
        repository.write("one", "one\n");
        repository.write("two", "two\n");
        repository.commit_all("two changes");
        let error = runtime.derive_span(&basis).await.expect_err("change limit");
        assert_eq!(error.kind(), ErrorKind::ResourceLimit);
        runtime.shutdown().await.expect("shutdown");
    }
}

#[tokio::test]
async fn exact_leaf_change_limit_succeeds_despite_internal_tree_callbacks() {
    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(tight_limits(4, 4, 2, 2, 128, 128)).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("nested/one", "one\n");
    repository.write("nested/two", "two\n");
    repository.commit_all("exactly two leaves");
    let evidence = runtime.derive_span(&basis).await.expect("exact limit");
    assert_eq!(evidence.commits()[0].parent_diffs()[0].changes().len(), 2);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn configured_path_and_subject_limits_fail_at_plus_one() {
    for subject_limited in [false, true] {
        let repository = TestRepository::new();
        repository.write("b", "base\n");
        repository.commit_all("b");
        let (path_bytes, subject_bytes) = if subject_limited { (128, 1) } else { (1, 128) };
        let runtime =
            GitRuntime::new(tight_limits(4, 4, 8, 8, path_bytes, subject_bytes)).expect("runtime");
        let observed = runtime
            .inspect_worktree(&repository.root)
            .await
            .expect("observation");
        let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
        repository.write("xx", "change\n");
        repository.commit_all("xx");
        let error = runtime.derive_span(&basis).await.expect_err("text limit");
        assert_eq!(error.kind(), ErrorKind::ResourceLimit);
        runtime.shutdown().await.expect("shutdown");
    }
}

#[tokio::test]
async fn configured_path_limit_applies_to_scope_before_derivation() {
    let repository = TestRepository::new();
    repository.write("b", "base\n");
    repository.commit_all("b");
    let runtime = GitRuntime::new(tight_limits(4, 4, 8, 8, 1, 128)).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let scope = ChangeScope::paths([PathSelector::exact(
        RepoPath::parse("xx").expect("intrinsically valid path"),
    )])
    .expect("scope");
    let basis = SpanBasis::capture(&observed, scope).expect("pure basis capture");
    let error = runtime
        .derive_span(&basis)
        .await
        .expect_err("selector limit");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn canonical_deserialization_rejects_kind_format_and_unknown_field_tampering() {
    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("added", "added\n");
    repository.commit_all("added");
    let evidence = runtime.derive_span(&basis).await.expect("evidence");
    let original = serde_json::to_value(&evidence).expect("serialize");

    let mut kind = original.clone();
    kind["commits"][0]["parent_diffs"][0]["changes"][0]["kind"] = serde_json::json!("deleted");
    assert!(serde_json::from_value::<SpanEvidence>(kind).is_err());

    let mut format = original.clone();
    format["commits"][0]["tree"] = serde_json::json!("11".repeat(32));
    assert!(serde_json::from_value::<SpanEvidence>(format).is_err());

    let mut unknown = original;
    unknown["commits"][0]["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<SpanEvidence>(unknown).is_err());

    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn verification_rejects_changed_evidence_and_a_changed_repository() {
    let repository = TestRepository::new();
    repository.write("base", "base\n");
    repository.commit_all("base");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observed = runtime
        .inspect_worktree(&repository.root)
        .await
        .expect("observation");
    let basis = SpanBasis::capture(&observed, ChangeScope::entire_repository()).expect("basis");
    repository.write("one", "one\n");
    repository.commit_all("one");
    let evidence = runtime.derive_span(&basis).await.expect("evidence");

    let mut changed_json = serde_json::to_value(&evidence).expect("serialize");
    changed_json["commits"][0]["subject"] = serde_json::json!("different but valid");
    let changed =
        serde_json::from_value::<SpanEvidence>(changed_json).expect("structural evidence");
    let mismatch = runtime
        .verify_span(&basis, &changed)
        .await
        .expect_err("changed evidence");
    assert_eq!(mismatch.kind(), ErrorKind::IdentityChanged);

    repository.write("two", "two\n");
    repository.commit_all("two");
    let moved = runtime
        .verify_span(&basis, &evidence)
        .await
        .expect_err("changed repository");
    assert_eq!(moved.kind(), ErrorKind::IdentityChanged);

    runtime.shutdown().await.expect("shutdown");
}
