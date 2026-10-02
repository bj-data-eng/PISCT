//! Renamed source remains observable through both names and classifications.

use std::path::Path;
use std::process::Command;

use pisct_loc::{DiffOptions, FilterConfig, diff_revspec};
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

fn renamed_source(destination: &str) -> TempDir {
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
    git(root, &["commit", "-qm", "rename with addition"]);
    // Git independently recognizes a rename with precisely one added source line.
    let oracle = git(root, &["diff", "--numstat", "HEAD~1", "HEAD"]);
    assert!(oracle.starts_with("1\t0\t"), "{oracle}");
    assert!(oracle.contains("=>"), "{oracle}");
    temp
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
