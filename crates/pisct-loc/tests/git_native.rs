//! Native Git analysis, independent of an external Git executable at runtime.

use std::path::Path;
use std::process::{Command, Output};

use pisct_loc::data::diff::diff_commit;

use pisct_loc::{
    DiffOptions, WorkdirDiffMode, diff_by_commit, diff_revspec, diff_workdir, sat_sub_u64,
};
use tempfile::TempDir;

fn git_output(root: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "LOC tests")
        .env("GIT_AUTHOR_EMAIL", "loc@example.invalid")
        .env("GIT_COMMITTER_NAME", "LOC tests")
        .env("GIT_COMMITTER_EMAIL", "loc@example.invalid")
        .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
        .output()
        .expect("Git fixture command")
}

fn git(root: &Path, args: &[&str]) {
    let output = git_output(root, args);
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn repository() -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    git(temp.path(), &["init", "-q", "--initial-branch=main"]);
    git(temp.path(), &["config", "commit.gpgsign", "false"]);
    std::fs::write(temp.path().join("a.rs"), "fn a() {}\n").unwrap();
    git(temp.path(), &["add", "a.rs"]);
    git(temp.path(), &["commit", "-qm", "base"]);
    temp
}

#[test]
fn native_git_runtime_needs_no_git_on_path() {
    let temp = repository();
    std::fs::write(temp.path().join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
    git(temp.path(), &["add", "a.rs"]);
    git(temp.path(), &["commit", "-qm", "second"]);
    let absent_path = temp.path().join("no-programs");
    std::fs::create_dir(&absent_path).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_git_child", "--nocapture"])
        .env("PISCT_LOC_NATIVE_GIT_ROOT", temp.path())
        .env("PATH", absent_path)
        .output()
        .unwrap();
    assert!(output.status.success(), "native Git child: {output:?}");
}

#[test]
fn native_git_child() {
    let Some(root) = std::env::var_os("PISCT_LOC_NATIVE_GIT_ROOT") else {
        return;
    };
    let root = Path::new(&root);
    let endpoints = diff_revspec(root, "HEAD~1..HEAD", DiffOptions::new()).unwrap();
    assert_eq!(endpoints.total.added.code, 1);
    assert_eq!(endpoints.total.removed.code, 0);
    let history = diff_by_commit(root, "HEAD~1..HEAD", DiffOptions::new()).unwrap();
    assert_eq!(history.commits.len(), 1);
    assert_eq!(history.commits[0].subject, "second");
    assert_eq!(history.total.added.code, 1);
}

#[test]
fn native_git_workdir_includes_untracked_source_and_honors_ignores() {
    let temp = repository();
    std::fs::write(temp.path().join(".gitignore"), "ignored.rs\na.rs\n").unwrap();
    git(temp.path(), &["add", ".gitignore"]);
    git(temp.path(), &["commit", "-qm", "ignore patterns"]);
    std::fs::write(temp.path().join("new.rs"), "fn new() {}\n").unwrap();
    std::fs::write(temp.path().join("ignored.rs"), "fn ignored() {}\n").unwrap();
    std::fs::write(temp.path().join("a.rs"), "fn a() {}\nfn tracked() {}\n").unwrap();
    let result = diff_workdir(temp.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap();
    assert_eq!(result.total.added.code, 2);
    assert_eq!(result.total.removed.code, 0);
    assert_eq!(result.file_count, 2);
}

#[test]
fn native_git_staged_conflicts_are_rejected() {
    let temp = repository();
    git(temp.path(), &["checkout", "-qb", "feature"]);
    std::fs::write(temp.path().join("a.rs"), "fn feature() {}\n").unwrap();
    git(temp.path(), &["add", "a.rs"]);
    git(temp.path(), &["commit", "-qm", "feature"]);
    git(temp.path(), &["checkout", "-q", "main"]);
    std::fs::write(temp.path().join("a.rs"), "fn main_branch() {}\n").unwrap();
    git(temp.path(), &["add", "a.rs"]);
    git(temp.path(), &["commit", "-qm", "main"]);
    assert!(
        !git_output(temp.path(), &["merge", "--no-edit", "feature"])
            .status
            .success()
    );
    let error = diff_workdir(temp.path(), WorkdirDiffMode::Staged, DiffOptions::new()).unwrap_err();
    assert!(error.to_string().contains("unmerged"), "{error}");
}

#[test]
fn native_git_unreadable_source_is_reported_instead_of_omitted() {
    let temp = repository();
    std::fs::write(temp.path().join("a.rs"), [0xff]).unwrap();
    let error = diff_workdir(temp.path(), WorkdirDiffMode::All, DiffOptions::new()).unwrap_err();
    assert!(error.to_string().contains("a.rs"), "{error}");
}

#[test]
fn native_git_signed_counts_preserve_close_unsigned_extremes() {
    assert_eq!(sat_sub_u64(u64::MAX, u64::MAX - 1), 1);
    assert_eq!(sat_sub_u64(u64::MAX - 1, u64::MAX), -1);
}

#[test]
fn native_git_root_commit_compares_with_empty_tree() {
    let temp = repository();
    let result = diff_commit(temp.path(), "HEAD", DiffOptions::new()).unwrap();
    assert_eq!(result.from_commit, "empty tree");
    assert_eq!(result.total.added.code, 1);
    assert_eq!(result.total.removed.code, 0);
    assert_eq!(result.file_count, 1);
}

#[test]
fn native_git_merge_commit_compares_with_first_parent() {
    let temp = repository();
    git(temp.path(), &["checkout", "-qb", "feature"]);
    std::fs::write(temp.path().join("feature.rs"), "fn feature() {}\n").unwrap();
    git(temp.path(), &["add", "feature.rs"]);
    git(temp.path(), &["commit", "-qm", "feature"]);
    git(temp.path(), &["checkout", "-q", "main"]);
    std::fs::write(temp.path().join("main.rs"), "fn main_branch() {}\n").unwrap();
    git(temp.path(), &["add", "main.rs"]);
    git(temp.path(), &["commit", "-qm", "main"]);
    git(
        temp.path(),
        &["merge", "-q", "--no-ff", "-m", "merge", "feature"],
    );
    let result = diff_commit(temp.path(), "HEAD", DiffOptions::new()).unwrap();
    assert_eq!(result.from_commit, "HEAD^1");
    assert_eq!(result.total.added.code, 1);
    assert_eq!(result.total.removed.code, 0);
    assert_eq!(result.file_count, 1);
}

#[test]
fn native_git_rename_and_deletion_preserve_endpoint_counts() {
    let temp = repository();
    git(temp.path(), &["mv", "a.rs", "renamed.rs"]);
    git(temp.path(), &["commit", "-qm", "rename"]);
    let oracle = git_output(temp.path(), &["diff", "--numstat", "HEAD~1", "HEAD"]);
    assert!(oracle.status.success());
    assert!(
        String::from_utf8(oracle.stdout)
            .unwrap()
            .starts_with("0\t0\t")
    );
    let renamed = diff_revspec(temp.path(), "HEAD~1..HEAD", DiffOptions::new()).unwrap();
    assert_eq!(renamed.total.added.code, 0);
    assert_eq!(renamed.total.removed.code, 0);
    git(temp.path(), &["rm", "-q", "renamed.rs"]);
    git(temp.path(), &["commit", "-qm", "delete"]);
    let deleted = diff_commit(temp.path(), "HEAD", DiffOptions::new()).unwrap();
    assert_eq!(deleted.total.added.code, 0);
    assert_eq!(deleted.total.removed.code, 1);
}

#[test]
fn native_git_annotated_tags_and_regex_revisions_are_peeled() {
    let temp = repository();
    git(temp.path(), &["tag", "-a", "base-tag", "-m", "tag"]);
    std::fs::write(temp.path().join("a.rs"), "fn a() {}\nfn added() {}\n").unwrap();
    git(temp.path(), &["add", "a.rs"]);
    git(temp.path(), &["commit", "-qm", "second"]);
    for revision in ["base-tag", ":/base", "HEAD~1"] {
        let result = diff_revspec(temp.path(), revision, DiffOptions::new()).unwrap();
        assert_eq!(result.total.added.code, 1, "{revision}");
        assert_eq!(result.total.removed.code, 0, "{revision}");
    }
}
