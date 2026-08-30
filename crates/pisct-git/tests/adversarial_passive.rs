use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_git::{
    BlobRequirement, ErrorKind, GitLimits, GitRuntime, ObjectId, Phase, RepoPath,
    RepositoryObservation, SymlinkPolicy,
};

static NEXT_SANDBOX: AtomicU64 = AtomicU64::new(1);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        for _ in 0..16 {
            let serial = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "pisct-git-adversarial-{label}-{}-{serial}",
                std::process::id()
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    return Self {
                        root: fs::canonicalize(root).expect("canonical sandbox"),
                    };
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create sandbox: {error}"),
            }
        }
        panic!("could not allocate a unique test sandbox");
    }

    fn init_repo(&self, name: &str) -> PathBuf {
        let repository = self.root.join(name);
        fs::create_dir(&repository).expect("create repository directory");
        git(&repository, &["init", "-q", "-b", "main"]);
        git(&repository, &["config", "user.name", "PISCT Test"]);
        git(
            &repository,
            &["config", "user.email", "pisct@example.invalid"],
        );
        repository
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn lifecycle_edges_are_rejected_and_a_symbolic_linked_worktree_is_supported() {
    let sandbox = Sandbox::new("lifecycle");
    let unborn = sandbox.init_repo("unborn");
    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let unborn_error = runtime
        .inspect_worktree(&unborn)
        .await
        .expect_err("unborn HEAD cannot provide commit evidence");
    assert_eq!(unborn_error.phase(), Phase::Identity);

    let main = sandbox.init_repo("main");
    commit_file(&main, "tracked.txt", b"tracked\n", "initial");
    git(&main, &["checkout", "-q", "--detach"]);
    let detached_error = runtime
        .inspect_worktree(&main)
        .await
        .expect_err("detached HEAD has no reference identity");
    assert_eq!(detached_error.kind(), ErrorKind::Unsupported);
    assert_eq!(detached_error.phase(), Phase::Identity);
    git(&main, &["checkout", "-q", "main"]);

    let linked = sandbox.root.join("linked");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked-branch",
            linked.to_str().expect("UTF-8 linked path"),
        ],
    );
    let linked = fs::canonicalize(linked).expect("canonical linked worktree");
    let before = tree_snapshot(&sandbox.root);
    let linked_observation = runtime
        .inspect_worktree(&linked)
        .await
        .expect("linked worktree observation");
    assert_eq!(
        linked_observation.head().reference().as_str(),
        "refs/heads/linked-branch"
    );
    assert_ne!(
        linked_observation.identity().repository_directory(),
        linked_observation.identity().git_directory()
    );
    assert_eq!(tree_snapshot(&sandbox.root), before);

    let bare = sandbox.root.join("bare.git");
    fs::create_dir(&bare).expect("create bare directory");
    git(&bare, &["init", "--bare", "-q"]);
    assert!(runtime.inspect_worktree(&bare).await.is_err());
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn every_configured_execution_surface_and_external_config_path_is_rejected() {
    let sandbox = Sandbox::new("config");
    let repository = sandbox.init_repo("repository");
    commit_file(&repository, "tracked.txt", b"tracked\n", "initial");
    let sentinel = sandbox.root.join("command-ran");
    let command = format!("touch {}", sentinel.display());
    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");

    for (key, value) in [
        ("filter.adversary.process", command.as_str()),
        ("core.fsmonitor", command.as_str()),
        ("core.hooksPath", command.as_str()),
        ("diff.adversary.textconv", command.as_str()),
        ("diff.adversary.external", command.as_str()),
        ("merge.adversary.driver", command.as_str()),
        ("credential.adversary.helper", command.as_str()),
        ("remote.origin.promisor", "true"),
        ("submodule.adversary.update", command.as_str()),
    ] {
        git(&repository, &["config", key, value]);
        let error = runtime
            .inspect_worktree(&repository)
            .await
            .expect_err("configured command must be rejected");
        assert_eq!(error.kind(), ErrorKind::Unsupported, "key {key}");
        assert_eq!(error.phase(), Phase::Configuration, "key {key}");
        assert!(!sentinel.exists(), "configuration executed {key}");
        git(&repository, &["config", "--unset-all", key]);
    }

    let external_attributes = sandbox.root.join("external-attributes");
    fs::write(&external_attributes, b"*.txt filter=adversary\n").expect("attributes");
    git(
        &repository,
        &[
            "config",
            "core.attributesFile",
            external_attributes.to_str().expect("UTF-8 path"),
        ],
    );
    let error = runtime
        .inspect_worktree(&repository)
        .await
        .expect_err("external attributes path must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Configuration);
    git(
        &repository,
        &["config", "--unset-all", "core.attributesFile"],
    );

    let included = sandbox.root.join("included-config");
    fs::write(&included, format!("[core]\n\tfsmonitor = {command}\n")).expect("included config");
    git(
        &repository,
        &[
            "config",
            "include.path",
            included.to_str().expect("UTF-8 path"),
        ],
    );
    let error = runtime
        .inspect_worktree(&repository)
        .await
        .expect_err("configuration includes must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Configuration);
    assert!(!sentinel.exists());
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn alternates_are_rejected_and_never_contribute_objects() {
    let sandbox = Sandbox::new("alternates");
    let repository = sandbox.init_repo("repository");
    commit_file(&repository, "tracked.txt", b"tracked\n", "initial");
    let alternate = sandbox.init_repo("alternate");
    commit_file(&alternate, "secret.txt", b"secret\n", "secret");
    fs::write(
        repository.join(".git/objects/info/alternates"),
        format!("{}\n", alternate.join(".git/objects").display()),
    )
    .expect("alternates file");

    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&repository)
        .await
        .expect_err("alternate object stores must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Configuration);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn shallow_history_is_rejected_even_when_all_referenced_objects_are_local() {
    let sandbox = Sandbox::new("shallow");
    let repository = sandbox.init_repo("repository");
    let head = commit_file(&repository, "tracked.txt", b"tracked\n", "initial");
    fs::write(repository.join(".git/shallow"), format!("{head}\n")).expect("shallow boundary");

    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&repository)
        .await
        .expect_err("shallow repository must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Configuration);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn status_blob_entry_and_path_limits_return_no_partial_evidence() {
    let sandbox = Sandbox::new("limits");
    let repository = sandbox.init_repo("repository");
    commit_file(&repository, "blob.txt", b"four", "initial");
    let default_runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let clean = default_runtime
        .inspect_worktree(&repository)
        .await
        .expect("identity");

    let tiny_blob = GitRuntime::new(
        GitLimits::new(1, 8, 8, 16, 3, 8, 8, 8, 8, 8, 8).expect("tiny blob limits"),
    )
    .expect("tiny blob runtime");
    let blob_error = tiny_blob
        .read_blob_at(
            clean.identity(),
            clean.head().commit(),
            &RepoPath::parse("blob.txt").expect("path"),
            BlobRequirement::Regular,
        )
        .await
        .expect_err("blob limit");
    assert_eq!(blob_error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(blob_error.phase(), Phase::Object);
    tiny_blob.shutdown().await.expect("shutdown");

    fs::write(repository.join("large.txt"), b"four").expect("large status file");
    let tiny_status = GitRuntime::new(
        GitLimits::new(1, 8, 3, 3, 8, 8, 8, 8, 8, 16, 8).expect("tiny status limits"),
    )
    .expect("tiny status runtime");
    let status_error = tiny_status
        .inspect_worktree(&repository)
        .await
        .expect_err("status byte limit");
    assert_eq!(status_error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(status_error.phase(), Phase::Status);
    tiny_status.shutdown().await.expect("shutdown");
    fs::remove_file(repository.join("large.txt")).expect("remove first untracked file");

    fs::write(repository.join("sum-one.txt"), b"12").expect("first aggregate status file");
    fs::write(repository.join("sum-two.txt"), b"34").expect("second aggregate status file");
    let tiny_status_total = GitRuntime::new(
        GitLimits::new(1, 8, 2, 3, 8, 8, 8, 8, 8, 16, 8).expect("tiny aggregate status limits"),
    )
    .expect("tiny aggregate status runtime");
    let total_status_error = tiny_status_total
        .inspect_worktree(&repository)
        .await
        .expect_err("aggregate status byte limit");
    assert_eq!(total_status_error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(total_status_error.phase(), Phase::Status);
    tiny_status_total.shutdown().await.expect("shutdown");
    fs::remove_file(repository.join("sum-one.txt")).expect("remove aggregate status file");
    fs::remove_file(repository.join("sum-two.txt")).expect("remove aggregate status file");

    fs::write(repository.join("one.txt"), b"1").expect("first untracked file");
    fs::write(repository.join("two.txt"), b"2").expect("second untracked file");
    let one_entry = GitRuntime::new(
        GitLimits::new(1, 1, 8, 16, 8, 8, 8, 8, 8, 16, 8).expect("one-entry limits"),
    )
    .expect("one-entry runtime");
    let entry_error = one_entry
        .inspect_worktree(&repository)
        .await
        .expect_err("status entry limit");
    assert_eq!(entry_error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(entry_error.phase(), Phase::Status);
    one_entry.shutdown().await.expect("shutdown");

    let short_paths =
        GitRuntime::new(GitLimits::new(1, 8, 8, 16, 8, 8, 8, 8, 8, 3, 8).expect("path limits"))
            .expect("short-path runtime");
    let path_error = short_paths
        .inspect_file_reference(
            clean.identity(),
            &RepoPath::parse("blob.txt").expect("path"),
            SymlinkPolicy::Reject,
        )
        .await
        .expect_err("path limit");
    assert_eq!(path_error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(path_error.phase(), Phase::FileReference);
    short_paths.shutdown().await.expect("shutdown");
    default_runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn serialized_observations_reject_unknown_unsorted_duplicate_and_tampered_evidence() {
    let sandbox = Sandbox::new("serde");
    let repository = sandbox.init_repo("repository");
    commit_file(&repository, "tracked.txt", b"tracked\n", "initial");
    fs::write(repository.join("b.txt"), b"b").expect("dirty b");
    fs::write(repository.join("a.txt"), b"a").expect("dirty a");
    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&repository)
        .await
        .expect("observation");
    let canonical = serde_json::to_value(&observation).expect("serialize");
    serde_json::from_value::<RepositoryObservation>(canonical.clone()).expect("round trip");

    let mut unknown = canonical.clone();
    unknown
        .as_object_mut()
        .expect("object")
        .insert("unknown".to_owned(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<RepositoryObservation>(unknown).is_err());

    let mut duplicate = canonical.clone();
    let entries = duplicate["status"]["entries"]
        .as_array_mut()
        .expect("status entries");
    entries.push(entries[0].clone());
    assert!(serde_json::from_value::<RepositoryObservation>(duplicate).is_err());

    let mut unsorted = canonical.clone();
    unsorted["status"]["entries"]
        .as_array_mut()
        .expect("status entries")
        .reverse();
    assert!(serde_json::from_value::<RepositoryObservation>(unsorted).is_err());

    let mut bad_digest = canonical.clone();
    bad_digest["status"]["digest"] = serde_json::Value::String("a".repeat(64));
    assert!(serde_json::from_value::<RepositoryObservation>(bad_digest).is_err());

    let mut relative_identity = canonical;
    relative_identity["identity"]["worktree_root"] =
        serde_json::Value::String("relative".to_owned());
    assert!(serde_json::from_value::<RepositoryObservation>(relative_identity).is_err());

    assert!(ObjectId::parse("A".repeat(40)).is_err());
    assert!(ObjectId::parse("a".repeat(39)).is_err());
    let mixed_format = ObjectId::parse("a".repeat(64)).expect("full SHA-256 ID");
    let mixed_error = runtime
        .contains_commit(observation.identity(), &mixed_format)
        .await
        .expect_err("mixed object formats");
    assert_eq!(mixed_error.kind(), ErrorKind::InvalidInput);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn non_utf8_status_paths_and_symlinked_path_ancestors_are_not_followed() {
    use std::os::{unix::ffi::OsStringExt, unix::fs::symlink};

    let sandbox = Sandbox::new("path-safety");
    let repository = sandbox.init_repo("repository");
    commit_file(&repository, "directory/tracked.txt", b"inside\n", "initial");
    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");

    let non_utf8 = OsString::from_vec(b"invalid-\xff".to_vec());
    let non_utf8_path = repository.join(&non_utf8);
    if fs::write(&non_utf8_path, b"invalid").is_ok() {
        let error = runtime
            .inspect_worktree(&repository)
            .await
            .expect_err("non-UTF-8 status path");
        assert_eq!(error.kind(), ErrorKind::Unsupported);
        assert_eq!(error.phase(), Phase::Status);
        fs::remove_file(non_utf8_path).expect("remove non-UTF-8 path");
    }

    let outside = sandbox.root.join("outside");
    fs::create_dir(&outside).expect("outside directory");
    fs::write(outside.join("tracked.txt"), b"outside\n").expect("outside file");
    fs::remove_file(repository.join("directory/tracked.txt")).expect("remove tracked file");
    fs::remove_dir(repository.join("directory")).expect("remove tracked directory");
    symlink(&outside, repository.join("directory")).expect("symlinked ancestor");
    let error = runtime
        .inspect_worktree(&repository)
        .await
        .expect_err("status must not follow a symlinked path ancestor");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Status);
    runtime.shutdown().await.expect("shutdown");
}

fn commit_file(repository: &Path, path: &str, content: &[u8], subject: &str) -> String {
    let absolute = repository.join(path);
    if let Some(parent) = absolute.parent() {
        fs::create_dir_all(parent).expect("create file parent");
    }
    fs::write(&absolute, content).expect("write committed file");
    git(repository, &["add", "--", path]);
    git(repository, &["commit", "-q", "-m", subject]);
    git(repository, &["rev-parse", "HEAD"])
}

fn git(repository: &Path, arguments: &[&str]) -> String {
    let output = git_output(repository, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8 Git output")
        .trim()
        .to_owned()
}

fn git_output(repository: &Path, arguments: &[&str]) -> Output {
    Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .expect("run Git fixture command")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SnapshotNode {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
}

fn tree_snapshot(root: &Path) -> BTreeMap<PathBuf, SnapshotNode> {
    fn walk(root: &Path, directory: &Path, output: &mut BTreeMap<PathBuf, SnapshotNode>) {
        let mut entries = fs::read_dir(directory)
            .expect("read snapshot directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("read snapshot entries");
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .expect("relative path")
                .to_path_buf();
            let metadata = fs::symlink_metadata(&path).expect("snapshot metadata");
            if metadata.file_type().is_symlink() {
                output.insert(
                    relative,
                    SnapshotNode::Symlink(fs::read_link(&path).expect("symlink target")),
                );
            } else if metadata.is_dir() {
                output.insert(relative, SnapshotNode::Directory);
                walk(root, &path, output);
            } else if metadata.is_file() {
                output.insert(relative, SnapshotNode::File(fs::read(path).expect("file")));
            } else {
                panic!("unexpected fixture node at {}", path.display());
            }
        }
    }

    let mut output = BTreeMap::new();
    walk(root, root, &mut output);
    output
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}
