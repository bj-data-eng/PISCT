//! Renamed source remains observable through both names and classifications.

use std::path::Path;
use std::process::Command;

use pisct_loc::{DiffOptions, FilterConfig, WorkdirDiffMode, diff_revspec, diff_workdir};
use tempfile::TempDir;

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "LOC tests")
        .env("GIT_AUTHOR_EMAIL", "loc@example.invalid")
        .env("GIT_COMMITTER_NAME", "LOC tests")
        .env("GIT_COMMITTER_EMAIL", "loc@example.invalid")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn pending_renamed_source(destination: &str) -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q", "--initial-branch=main"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    let original: String = (0..10).map(|n| format!("fn item_{n}() {{}}\n")).collect();
    std::fs::write(root.join("before.rs"), &original).unwrap();
    git(root, &["add", "before.rs"]);
    git(root, &["commit", "-qm", "base"]);
    if let Some(parent) = root.join(destination).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    git(root, &["mv", "before.rs", destination]);
    std::fs::write(
        root.join(destination),
        format!("{original}fn added() {{}}\n"),
    )
    .unwrap();
    git(root, &["add", "-A"]);
    temp
}

fn renamed_source(destination: &str) -> TempDir {
    let temp = pending_renamed_source(destination);
    let root = temp.path();
    git(root, &["commit", "-qm", "rename with addition"]);
    // Git independently recognizes a rename with precisely one added source line.
    let oracle = git(root, &["diff", "--numstat", "HEAD~1", "HEAD"]);
    assert!(oracle.starts_with("1\t0\t"), "{oracle}");
    assert!(oracle.contains("=>"), "{oracle}");
    temp
}

#[test]
fn pending_rename_with_changes_matches_committed_textual_churn() {
    let temp = pending_renamed_source("after.rs");
    let oracle = git(temp.path(), &["diff", "--cached", "--numstat"]);
    assert!(oracle.starts_with("1\t0\t"), "{oracle}");
    assert!(oracle.contains("=>"), "{oracle}");
    for mode in [WorkdirDiffMode::Staged, WorkdirDiffMode::All] {
        let report = diff_workdir(temp.path(), mode, DiffOptions::new()).unwrap();
        assert_eq!(report.total.added.code, 1, "{mode:?}");
        assert_eq!(report.total.removed.code, 0, "{mode:?}");
        assert_eq!(report.file_count, 1, "{mode:?}");
    }
}

#[test]
fn pending_rename_without_changes_has_zero_textual_churn() {
    let temp = pending_renamed_source("after.rs");
    let original: String = (0..10).map(|n| format!("fn item_{n}() {{}}\n")).collect();
    std::fs::write(temp.path().join("after.rs"), original).unwrap();
    git(temp.path(), &["add", "-A"]);
    let oracle = git(temp.path(), &["diff", "--cached", "--numstat"]);
    assert!(oracle.starts_with("0\t0\t"), "{oracle}");
    assert!(oracle.contains("=>"), "{oracle}");
    for mode in [WorkdirDiffMode::Staged, WorkdirDiffMode::All] {
        let report = diff_workdir(temp.path(), mode, DiffOptions::new()).unwrap();
        assert_eq!(report.total.added.total, 0, "{mode:?}");
        assert_eq!(report.total.removed.total, 0, "{mode:?}");
    }
}

#[test]
fn pending_rename_uses_original_and_destination_classifications() {
    let temp = pending_renamed_source("tests/after.rs");
    for mode in [WorkdirDiffMode::Staged, WorkdirDiffMode::All] {
        let report = diff_workdir(temp.path(), mode, DiffOptions::new()).unwrap();
        assert_eq!(report.total.removed.code, 10, "{mode:?}");
        assert_eq!(report.total.added.tests, 11, "{mode:?}");
        assert_eq!(report.total.added.code, 0, "{mode:?}");
        assert_eq!(report.total.removed.tests, 0, "{mode:?}");
    }
}

#[test]
fn pending_rename_matches_original_name_without_mutating_inspected_storage() {
    let temp = pending_renamed_source("after.rs");
    let snapshot = |root: &Path| {
        walkdir::WalkDir::new(root)
            .into_iter()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.path().strip_prefix(root).unwrap().to_path_buf(),
                    entry
                        .file_type()
                        .is_file()
                        .then(|| std::fs::read(entry.path()).unwrap()),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = snapshot(temp.path());
    for mode in [WorkdirDiffMode::Staged, WorkdirDiffMode::All] {
        let options = DiffOptions::new().filter(FilterConfig::new().include("before.rs").unwrap());
        let report = diff_workdir(temp.path(), mode, options).unwrap();
        assert_eq!(report.total.added.code, 1, "{mode:?}");
        assert_eq!(report.total.removed.code, 0, "{mode:?}");
        assert!(report.unmatched_globs.is_empty());
    }
    assert_eq!(before, snapshot(temp.path()));
}

#[test]
fn pending_copy_counts_destination_as_added_source() {
    let temp = pending_renamed_source("after.rs");
    let original: String = (0..10).map(|n| format!("fn item_{n}() {{}}\n")).collect();
    std::fs::write(temp.path().join("before.rs"), original).unwrap();
    git(temp.path(), &["add", "-A"]);
    for mode in [WorkdirDiffMode::Staged, WorkdirDiffMode::All] {
        let report = diff_workdir(temp.path(), mode, DiffOptions::new()).unwrap();
        assert_eq!(report.total.added.code, 11, "{mode:?}");
        assert_eq!(report.total.removed.code, 0, "{mode:?}");
    }
}

#[test]
fn modified_rename_preserves_textual_changes() {
    let temp = renamed_source("after.rs");
    let report = diff_revspec(temp.path(), "HEAD~1..HEAD", DiffOptions::new()).unwrap();
    assert_eq!(report.total.added.code, 1);
    assert_eq!(report.total.removed.code, 0);
    assert_eq!(report.file_count, 1);
}

#[test]
fn modified_rename_matches_the_original_name_in_globs() {
    let temp = renamed_source("after.rs");
    let options = DiffOptions::new().filter(FilterConfig::new().include("before.rs").unwrap());
    let report = diff_revspec(temp.path(), "HEAD~1..HEAD", options).unwrap();
    assert_eq!(report.total.added.code, 1);
    assert_eq!(report.total.removed.code, 0);
    assert!(report.unmatched_globs.is_empty());
}

#[test]
fn renamed_source_uses_each_names_code_and_test_classification() {
    let temp = renamed_source("tests/after.rs");
    let report = diff_revspec(temp.path(), "HEAD~1..HEAD", DiffOptions::new()).unwrap();
    assert_eq!(report.total.removed.code, 10);
    assert_eq!(report.total.added.tests, 11);
    assert_eq!(report.total.added.code, 0);
    assert_eq!(report.total.removed.tests, 0);
}
