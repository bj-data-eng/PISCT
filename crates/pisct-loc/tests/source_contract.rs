//! Discovery contracts independent of the counting implementation.

use std::{fs, path::Path, process::Command};

use pisct_loc::source::discover_files;
use pisct_loc::{FilterConfig, WorkspaceInfo};

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn loc_source_discovery_honors_ignores_but_keeps_tracked_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    write(root, ".gitignore", "ignored/\n.hidden/\n");
    write(root, "src/lib.rs", "pub fn production() {}\n");
    write(root, "ignored/tracked.rs", "pub fn tracked() {}\n");
    write(root, "ignored/untracked.rs", "pub fn excluded() {}\n");
    write(root, ".hidden/tracked.rs", "pub fn tracked_hidden() {}\n");
    write(root, ".git/forbidden.rs", "pub fn forbidden() {}\n");
    git(
        root,
        &["add", "--force", "ignored/tracked.rs", ".hidden/tracked.rs"],
    );

    let files = discover_files(root, &FilterConfig::new()).unwrap();
    let relative: Vec<_> = files
        .iter()
        .map(|path| path.strip_prefix(root).unwrap())
        .collect();
    assert_eq!(
        relative,
        [
            Path::new(".hidden/tracked.rs"),
            Path::new("ignored/tracked.rs"),
            Path::new("src/lib.rs")
        ]
    );
}

#[cfg(unix)]
#[test]
fn loc_source_discovery_reports_traversal_failure() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "lib.rs", "pub fn visible() {}\n");
    std::os::unix::fs::symlink(temp.path(), temp.path().join("cycle")).unwrap();
    assert!(discover_files(temp.path(), &FilterConfig::new()).is_err());
}

#[test]
fn loc_source_workspace_membership_does_not_resolve_dependencies_or_write_storage() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, ".cargo/config.toml", "[net]\noffline = true\n");
    let manifest = "[package]\nname = \"offline-member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\npisct_missing_dependency_for_discovery = \"=999.0.0\"\n";
    write(root, "Cargo.toml", manifest);
    write(root, "src/lib.rs", "pub fn production() {}\n");

    let workspace = WorkspaceInfo::discover(root).unwrap();
    assert_eq!(workspace.crate_names(), ["offline-member"]);
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap(),
        manifest
    );
    assert!(!root.join("Cargo.lock").exists());
    assert!(!root.join("target").exists());
}
