use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

use pisct_git::{
    BlobRequirement, ErrorKind, GitLimits, GitRuntime, ObjectId, Phase, RepoPath, SymlinkPolicy,
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("pisct-git-{label}-{}-{serial}", std::process::id()));
        fs::create_dir(&root).expect("create fixture root");
        let root = fs::canonicalize(root).expect("canonical fixture root");
        Self { root }
    }

    fn init(label: &str, format: Option<&str>) -> Self {
        let fixture = Self::new(label);
        let mut args = vec!["init", "-q", "-b", "main"];
        let format_arg;
        if let Some(format) = format {
            format_arg = format!("--object-format={format}");
            args.push(&format_arg);
        }
        fixture.git(&args);
        fixture.git(&["config", "user.name", "PISCT Test"]);
        fixture.git(&["config", "user.email", "pisct@example.invalid"]);
        fixture
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null_device())
            .output()
            .expect("run git fixture command");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("UTF-8 fixture output")
            .trim()
            .to_owned()
    }

    fn git_input(&self, args: &[&str], input: &[u8]) -> String {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null_device())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run git fixture command");
        child
            .stdin
            .take()
            .expect("git stdin")
            .write_all(input)
            .expect("write git input");
        let output = child.wait_with_output().expect("wait for git fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("UTF-8 fixture output")
            .trim()
            .to_owned()
    }

    fn commit_file(&self, path: &str, content: &[u8], subject: &str) -> String {
        let absolute = self.root.join(path);
        if let Some(parent) = absolute.parent() {
            fs::create_dir_all(parent).expect("create file parent");
        }
        fs::write(&absolute, content).expect("write fixture file");
        self.git(&["add", "--", path]);
        self.git(&["commit", "-q", "-m", subject]);
        self.git(&["rev-parse", "HEAD"])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn observes_and_reads_loose_then_packed_sha1_objects_without_mutation() {
    let fixture = Fixture::init("sha1", None);
    let head = fixture.commit_file("src/lib.rs", b"pub fn answer() -> u8 { 42 }\n", "initial");
    let before = administration_snapshot(&fixture.root.join(".git"));
    let runtime = GitRuntime::new(Default::default()).expect("runtime");

    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("observation");
    assert!(observation.status().is_clean());
    assert_eq!(observation.head().commit().as_str(), head);
    assert!(
        runtime
            .contains_commit(observation.identity(), observation.head().commit())
            .await
            .expect("contains")
    );
    let blob = runtime
        .read_blob_at(
            observation.identity(),
            observation.head().commit(),
            &RepoPath::parse("src/lib.rs").expect("path"),
            BlobRequirement::Regular,
        )
        .await
        .expect("blob");
    assert_eq!(blob.content(), b"pub fn answer() -> u8 { 42 }\n");
    assert_eq!(administration_snapshot(&fixture.root.join(".git")), before);

    runtime.shutdown().await.expect("shutdown");
    fixture.git(&["gc", "--prune=now"]);
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let packed = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("packed observation");
    assert_eq!(packed.head().commit().as_str(), head);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn observes_a_real_sha256_repository() {
    let fixture = Fixture::init("sha256", Some("sha256"));
    let head = fixture.commit_file("README.md", b"sha256\n", "sha256");
    assert_eq!(head.len(), 64);
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("sha256 observation");
    assert_eq!(
        observation.identity().object_format(),
        pisct_git::ObjectFormat::Sha256
    );
    assert_eq!(observation.head().commit().as_str(), head);
    fixture.git(&["gc", "--prune=now"]);
    let packed = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("packed sha256 observation");
    assert_eq!(packed.head().commit().as_str(), head);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn dirty_status_and_blob_modes_are_owned_and_stable() {
    let fixture = Fixture::init("status", None);
    fixture.commit_file("tracked.txt", b"old\n", "initial");
    fs::write(fixture.root.join("tracked.txt"), b"new\n").expect("modify");
    fs::write(fixture.root.join("untracked.txt"), b"new\n").expect("untracked");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let first = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("status");
    let second = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("status repeat");
    assert_eq!(first.status(), second.status());
    assert_eq!(first.status().entries().len(), 2);
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn staged_contents_change_index_evidence_without_changing_status_classification() {
    let fixture = Fixture::init("index-evidence", None);
    fixture.commit_file("tracked.txt", b"base\n", "initial");
    fs::write(fixture.root.join("tracked.txt"), b"staged-a\n").expect("write staged A");
    fixture.git(&["add", "--", "tracked.txt"]);
    fs::write(fixture.root.join("tracked.txt"), b"same-worktree\n").expect("write worktree");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let first = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("first staged observation");

    fs::write(fixture.root.join("tracked.txt"), b"staged-b\n").expect("write staged B");
    fixture.git(&["add", "--", "tracked.txt"]);
    fs::write(fixture.root.join("tracked.txt"), b"same-worktree\n").expect("restore worktree");
    let second = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("second staged observation");

    let first_entry = &first.status().entries()[0];
    let second_entry = &second.status().entries()[0];
    assert_eq!(first_entry.index(), second_entry.index());
    assert_eq!(first_entry.worktree(), second_entry.worktree());
    assert_eq!(
        first_entry.worktree_digest(),
        second_entry.worktree_digest()
    );
    assert_ne!(first_entry.index_digest(), second_entry.index_digest());
    assert_ne!(first.status().digest(), second.status().digest());
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn conflict_stage_contents_are_part_of_index_evidence() {
    let fixture = Fixture::init("conflict-index-evidence", None);
    fixture.commit_file("conflict.txt", b"base\n", "initial");
    let base = fixture.git(&["rev-parse", "HEAD:conflict.txt"]);
    let ours = fixture.git_input(&["hash-object", "-w", "--stdin"], b"ours\n");
    let theirs_a = fixture.git_input(&["hash-object", "-w", "--stdin"], b"theirs-a\n");
    let theirs_b = fixture.git_input(&["hash-object", "-w", "--stdin"], b"theirs-b\n");
    let null = "0".repeat(base.len());
    let set_conflict = |theirs: &str| {
        format!(
            "0 {null}\tconflict.txt\n100644 {base} 1\tconflict.txt\n100644 {ours} 2\tconflict.txt\n100644 {theirs} 3\tconflict.txt\n"
        )
    };
    fixture.git_input(
        &["update-index", "--index-info"],
        set_conflict(&theirs_a).as_bytes(),
    );

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let first = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("first conflict observation");
    fs::write(fixture.root.join("conflict.txt"), b"worktree-only\n")
        .expect("change conflict worktree");
    let worktree_changed = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("worktree conflict observation");
    let first_entry = &first.status().entries()[0];
    let worktree_entry = &worktree_changed.status().entries()[0];
    assert_eq!(first_entry.index_digest(), worktree_entry.index_digest());
    assert_ne!(
        first_entry.worktree_digest(),
        worktree_entry.worktree_digest()
    );
    assert_ne!(first.status().digest(), worktree_changed.status().digest());

    fixture.git_input(
        &["update-index", "--index-info"],
        set_conflict(&theirs_b).as_bytes(),
    );
    let second = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("second conflict observation");
    let second_entry = &second.status().entries()[0];
    assert_eq!(first_entry.index(), Some(pisct_git::StatusState::Conflict));
    assert_eq!(second_entry.index(), first_entry.index());
    assert_ne!(worktree_entry.index_digest(), second_entry.index_digest());
    assert_eq!(
        worktree_entry.worktree_digest(),
        second_entry.worktree_digest()
    );
    assert_ne!(worktree_changed.status().digest(), second.status().digest());
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn a_superproject_reports_seventeen_gitlinks_without_inspecting_nested_dirtiness() {
    let fixture = Fixture::init("gitlinks", None);
    fixture.commit_file("root.txt", b"root\n", "root");
    let child_root = fixture.root.join("modules/mod00");
    fs::create_dir_all(&child_root).expect("child root");
    let child = Fixture { root: child_root };
    child.git(&["init", "-q", "-b", "main"]);
    child.git(&["config", "user.name", "PISCT Test"]);
    child.git(&["config", "user.email", "pisct@example.invalid"]);
    let child_head = child.commit_file("child.txt", b"clean\n", "child");
    for index in 0..17 {
        let path = format!("modules/mod{index:02}");
        fixture.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000",
            &child_head,
            &path,
        ]);
    }
    fixture.git(&["commit", "-q", "-m", "gitlinks"]);

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let superproject = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("superproject");
    assert_eq!(superproject.gitlinks().len(), 17);
    let initial_status = superproject.status().clone();
    fs::write(child.root.join("child.txt"), b"dirty\n").expect("dirty child");
    let unchanged_superproject = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("superproject repeat");
    assert_eq!(unchanged_superproject.status(), &initial_status);
    let child_observation = runtime
        .inspect_worktree(&child.root)
        .await
        .expect("independent submodule");
    assert!(!child_observation.status().is_clean());
    runtime.shutdown().await.expect("shutdown");
    std::mem::forget(child);
}

#[tokio::test]
async fn an_absorbed_submodule_gitfile_opens_as_its_own_repository() {
    let source = Fixture::init("submodule-source", None);
    let child_head = source.commit_file("child.txt", b"child\n", "child");
    let parent = Fixture::init("absorbed-submodule", None);
    parent.commit_file("root.txt", b"root\n", "root");
    let source_path = source.root.to_str().expect("UTF-8 source path");
    parent.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        source_path,
        "modules/child",
    ]);
    parent.git(&["commit", "-q", "-m", "submodule"]);
    let child_root = fs::canonicalize(parent.root.join("modules/child")).expect("child root");
    assert!(child_root.join(".git").is_file(), "absorbed gitfile");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&child_root)
        .await
        .expect("absorbed submodule observation");
    assert_eq!(observation.head().commit().as_str(), child_head);
    assert!(
        observation
            .identity()
            .git_directory()
            .starts_with(parent.root.join(".git/modules"))
    );
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn file_references_require_an_explicit_internal_symlink_policy() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::init("file-reference", None);
    fixture.commit_file("target.txt", b"target\n", "initial");
    symlink("target.txt", fixture.root.join("link.txt")).expect("internal symlink");
    let outside = fixture
        .root
        .parent()
        .expect("parent")
        .join("pisct-git-outside-target");
    fs::write(&outside, b"outside\n").expect("outside target");
    symlink(&outside, fixture.root.join("outside.txt")).expect("outside symlink");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("observation");
    let link = RepoPath::parse("link.txt").expect("path");
    let rejected = runtime
        .inspect_file_reference(observation.identity(), &link, SymlinkPolicy::Reject)
        .await
        .expect_err("reject symlink");
    assert_eq!(rejected.kind(), ErrorKind::Unsupported);
    let allowed = runtime
        .inspect_file_reference(observation.identity(), &link, SymlinkPolicy::AllowInternal)
        .await
        .expect("allow internal");
    assert_eq!(allowed.resolved().as_str(), "target.txt");
    let escaped = runtime
        .inspect_file_reference(
            observation.identity(),
            &RepoPath::parse("outside.txt").expect("path"),
            SymlinkPolicy::AllowInternal,
        )
        .await
        .expect_err("reject escape");
    assert_eq!(escaped.kind(), ErrorKind::Unsupported);
    runtime.shutdown().await.expect("shutdown");
    fs::remove_file(outside).expect("remove outside target");
}

#[cfg(unix)]
#[tokio::test]
async fn file_references_reject_leave_reenter_admin_and_non_utf8_symlink_paths() {
    use std::os::{unix::ffi::OsStringExt, unix::fs::symlink};

    let fixture = Fixture::init("file-reference-adversarial", None);
    fixture.commit_file("target.txt", b"target\n", "initial");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("observation");
    let outside = fixture
        .root
        .parent()
        .expect("fixture parent")
        .join(format!("pisct-git-reentry-{}", std::process::id()));
    fs::create_dir(&outside).expect("outside directory");
    symlink(fixture.root.join("target.txt"), outside.join("back")).expect("reentry link");
    symlink(
        PathBuf::from("..")
            .join(outside.file_name().expect("outside name"))
            .join("back"),
        fixture.root.join("leave-and-reenter"),
    )
    .expect("escape link");
    symlink(".git/config", fixture.root.join("admin-link")).expect("admin link");
    fs::create_dir_all(fixture.root.join("nested/.git")).expect("nested repository marker");
    symlink("../target.txt", fixture.root.join("nested/back")).expect("nested reentry link");
    symlink(
        std::ffi::OsString::from_vec(vec![0xff, b'x']),
        fixture.root.join("non-utf8-link"),
    )
    .expect("non-UTF-8 link");

    for path in [
        "leave-and-reenter",
        "admin-link",
        "nested/back",
        "non-utf8-link",
    ] {
        let error = runtime
            .inspect_file_reference(
                observation.identity(),
                &RepoPath::parse(path).expect("path"),
                SymlinkPolicy::AllowInternal,
            )
            .await
            .expect_err("unsafe symlink must be rejected");
        assert_eq!(error.kind(), ErrorKind::Unsupported, "path {path}");
    }
    runtime.shutdown().await.expect("shutdown");
    fs::remove_dir_all(outside).expect("remove outside directory");
}

#[tokio::test]
async fn file_references_reject_nested_bare_repositories_without_opening_them() {
    let fixture = Fixture::init("nested-bare-reference", None);
    fixture.commit_file("tracked.txt", b"tracked\n", "initial");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("observation");
    fixture.git(&["init", "-q", "--bare", "nested.git"]);

    let error = runtime
        .inspect_file_reference(
            observation.identity(),
            &RepoPath::parse("nested.git/description").expect("path"),
            SymlinkPolicy::Reject,
        )
        .await
        .expect_err("nested bare repository must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::FileReference);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn committed_symlink_blob_targets_require_utf8_and_the_path_limit() {
    use std::os::{unix::ffi::OsStringExt, unix::fs::symlink};

    let fixture = Fixture::init("committed-symlink", None);
    symlink("long-target", fixture.root.join("link")).expect("symlink");
    fixture.git(&["add", "--", "link"]);
    fixture.git(&["commit", "-q", "-m", "symlink"]);
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect("observation");
    let tiny =
        GitRuntime::new(GitLimits::new(1, 8, 64, 64, 64, 8, 8, 8, 8, 4, 16).expect("tiny limits"))
            .expect("tiny runtime");
    let error = tiny
        .read_blob_at(
            observation.identity(),
            observation.head().commit(),
            &RepoPath::parse("link").expect("path"),
            BlobRequirement::Symlink,
        )
        .await
        .expect_err("oversize committed target");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    tiny.shutdown().await.expect("shutdown tiny");
    runtime.shutdown().await.expect("shutdown");

    let malformed = Fixture::init("committed-non-utf8-symlink", None);
    symlink(
        std::ffi::OsString::from_vec(vec![0xff, b'x']),
        malformed.root.join("link"),
    )
    .expect("non-UTF-8 symlink");
    malformed.git(&["add", "--", "link"]);
    malformed.git(&["commit", "-q", "-m", "symlink"]);
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let observation = runtime
        .inspect_worktree(&malformed.root)
        .await
        .expect("observation");
    let error = runtime
        .read_blob_at(
            observation.identity(),
            observation.head().commit(),
            &RepoPath::parse("link").expect("path"),
            BlobRequirement::Symlink,
        )
        .await
        .expect_err("non-UTF-8 committed target");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn administration_config_symlink_is_rejected_before_repository_open() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::init("admin-config-symlink", None);
    fixture.commit_file("value.txt", b"value\n", "initial");
    let config = fixture.root.join(".git/config");
    let outside = fixture.root.join("outside-config");
    fs::rename(&config, &outside).expect("move config");
    symlink(&outside, &config).expect("config symlink");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("symlinked config must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn shared_index_symlink_is_rejected_before_status() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::init("shared-index-symlink", None);
    fixture.commit_file("tracked.txt", b"tracked\n", "initial");
    let outside = fixture.root.parent().expect("sandbox parent").join(format!(
        "pisct-git-shared-index-outside-{}",
        std::process::id()
    ));
    fs::write(&outside, b"outside index bytes").expect("outside index");
    let shared_index = fixture
        .root
        .join(".git/sharedindex.0000000000000000000000000000000000000000");
    symlink(&outside, &shared_index).expect("shared index symlink");

    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("symlinked shared index must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Identity);
    runtime.shutdown().await.expect("shutdown");
    fs::remove_file(outside).expect("remove outside index");
}

#[tokio::test]
async fn promisor_pack_markers_are_rejected_without_promisor_configuration() {
    let fixture = Fixture::init("promisor-marker", None);
    fixture.commit_file("tracked.txt", b"tracked\n", "initial");
    fs::write(
        fixture.root.join(".git/objects/pack/canary.promisor"),
        b"promisor marker\n",
    )
    .expect("promisor marker");

    let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("promisor marker must be rejected");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(error.phase(), Phase::Configuration);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn repository_pattern_source_symlinks_are_rejected_before_status() {
    use std::os::unix::fs::symlink;

    for (case, relative) in [
        ("root-ignore", ".gitignore"),
        ("nested-attributes", "nested/.gitattributes"),
        ("info-exclude", ".git/info/exclude"),
        ("info-attributes", ".git/info/attributes"),
    ] {
        let fixture = Fixture::init(case, None);
        fixture.commit_file("tracked.txt", b"tracked\n", "initial");
        let source = fixture.root.join(relative);
        fs::create_dir_all(source.parent().expect("pattern-source parent"))
            .expect("pattern-source parent");
        let outside = fixture.root.parent().expect("sandbox parent").join(format!(
            "{}-{case}-outside-pattern",
            fixture
                .root
                .file_name()
                .expect("fixture name")
                .to_string_lossy()
        ));
        if source.exists() {
            fs::rename(&source, &outside).expect("move existing pattern source outside");
        } else {
            fs::write(&outside, b"*\n").expect("outside pattern source");
        }
        symlink(&outside, &source).expect("pattern-source symlink");

        let runtime = GitRuntime::new(GitLimits::default()).expect("runtime");
        let error = runtime
            .inspect_worktree(&fixture.root)
            .await
            .expect_err("symlinked pattern source must be rejected");
        assert_eq!(error.kind(), ErrorKind::Unsupported, "case {case}");
        assert!(
            matches!(error.phase(), Phase::Configuration | Phase::Identity),
            "case {case}"
        );
        runtime.shutdown().await.expect("shutdown");
        fs::remove_file(outside).expect("remove outside pattern source");
    }
}

#[tokio::test]
async fn configured_filter_is_rejected_without_executing_its_program() {
    let fixture = Fixture::init("filter", None);
    fixture.commit_file("data.txt", b"data\n", "initial");
    let sentinel = fixture.root.join("filter-ran");
    fixture.git(&[
        "config",
        "filter.adversary.clean",
        &format!("touch {}", sentinel.display()),
    ]);
    fixture.git(&["config", "filter.adversary.required", "true"]);
    fs::write(
        fixture.root.join(".gitattributes"),
        b"*.txt filter=adversary\n",
    )
    .expect("attributes");

    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("reject filter");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert!(!sentinel.exists());
    runtime.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn replacement_refs_are_rejected_before_evidence_is_read() {
    let fixture = Fixture::init("replace", None);
    let first = fixture.commit_file("value.txt", b"one\n", "one");
    let second = fixture.commit_file("value.txt", b"two\n", "two");
    fixture.git(&["replace", &first, &second]);
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("reject replacement");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    runtime.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn object_store_symlinks_are_rejected_before_head_lookup() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::init("object-symlink", None);
    let head = fixture.commit_file("value.txt", b"one\n", "one");
    let object = fixture
        .root
        .join(".git/objects")
        .join(&head[..2])
        .join(&head[2..]);
    let outside = fixture.root.join("outside-object");
    fs::rename(&object, &outside).expect("move loose object");
    symlink(&outside, &object).expect("object symlink");
    let runtime = GitRuntime::new(Default::default()).expect("runtime");
    let error = runtime
        .inspect_worktree(&fixture.root)
        .await
        .expect_err("reject object symlink");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    runtime.shutdown().await.expect("shutdown");
}

fn administration_snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, current: &Path, output: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries = fs::read_dir(current)
            .expect("read administration directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("read entries");
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).expect("metadata");
            if metadata.is_dir() {
                walk(root, &path, output);
            } else if metadata.is_file() {
                output.insert(
                    path.strip_prefix(root).expect("relative").to_path_buf(),
                    fs::read(path).expect("read admin file"),
                );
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

#[test]
fn object_id_fixture_inputs_remain_exact() {
    assert!(ObjectId::parse("a".repeat(40)).is_ok());
}
