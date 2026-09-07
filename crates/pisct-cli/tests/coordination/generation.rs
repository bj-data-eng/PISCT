use super::*;
use std::{fs, path::Path};

pub(super) fn git(root: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "user.name=CLI Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
}

pub(super) fn repository() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    initialize(root.path());
    root
}

pub(super) fn initialize(root: &Path) {
    git(root, &["init", "-q"]);
    fs::write(root.join("tracked.txt"), "unrelated source\n").unwrap();
    git(root, &["add", "tracked.txt"]);
    git(root, &["commit", "-qm", "fixture source"]);
}

#[test]
fn generation_uses_accepted_sparse_documents_and_only_the_named_repository() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "generation", "workspace", "create"]);
    let source = repository();
    let other = repository();
    let initial_attachment = fixture.attach("generation", "source", source.path());
    let other_attachment = fixture.attach("generation", "other", other.path());
    let body = fixture.text("body.md", "The accepted source survives generation.");
    let created = fixture.success(&[
        "--workspace",
        "generation",
        "plan",
        "create",
        "P07",
        "--title",
        "Accepted planning",
        "--body",
        &body,
    ]);
    let sparse = fixture.success(&[
        "--workspace",
        "generation",
        "plan",
        "add-document",
        "P07/I03",
        "--epoch",
        &created["value"]["epoch"].to_string(),
        "--draft",
        &created["value"]["draft"].to_string(),
        "--title",
        "Sparse initiative",
    ]);
    let attachment_revision = initial_attachment["value"]["current_revision"].to_string();
    let before_accepted = fixture.call(&[
        "--workspace",
        "generation",
        "plan",
        "generate",
        "P07",
        "--epoch",
        &sparse["value"]["epoch"].to_string(),
        "--repository",
        "source",
        "--attachment-revision",
        &attachment_revision,
    ]);
    assert!(!before_accepted.status.success());
    assert!(!source.path().join("plans").exists());
    let published = fixture.publish("generation", "P07", &sparse);
    let confirmed = fixture.accept("generation", "P07", &published);
    let epoch = confirmed["value"]["epoch"].to_string();
    let arguments = [
        "--workspace",
        "generation",
        "plan",
        "generate",
        "P07",
        "--epoch",
        &epoch,
        "--repository",
        "source",
        "--attachment-revision",
        &attachment_revision,
    ];
    let before = fixture.success(&["--workspace", "generation", "status", "P07"]);
    let first = fixture.success(&arguments);
    assert_eq!(first["outcome"], "written");
    assert_eq!(first["destination"], "plans/generation/P07.md");
    assert_eq!(first["documents"], 2);
    let path = source.path().join("plans/generation/P07.md");
    let bytes = fs::read(&path).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.contains("# Accepted planning\n"));
    assert!(text.contains("*`P07/V01`*"));
    assert!(text.contains("## 1 Overview\n"));
    assert!(text.contains("The accepted source survives generation."));
    assert!(text.contains("*`P07/I03/V01`*"));
    assert_eq!(first["bytes"], bytes.len());
    assert!(!other.path().join("plans").exists());
    assert_eq!(fixture.success(&arguments)["outcome"], "unchanged");
    fs::write(&path, "local edits deliberately replaced\n").unwrap();
    assert_eq!(fixture.success(&arguments)["outcome"], "written");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        fixture.success(&arguments)["outcome"],
        "unchanged",
        "a new process recovers a lost acknowledgement"
    );
    assert_eq!(
        fixture.success(&["--workspace", "generation", "status", "P07"]),
        before
    );
    assert_eq!(
        fixture.success(&["--workspace", "generation", "read", "repository", "source"]),
        initial_attachment
    );
    assert_eq!(
        fs::read_to_string(source.path().join("tracked.txt")).unwrap(),
        "unrelated source\n"
    );
    let other_revision = other_attachment["value"]["current_revision"].to_string();
    let second = fixture.success(&[
        "--workspace",
        "generation",
        "plan",
        "generate",
        "P07",
        "--epoch",
        &epoch,
        "--repository",
        "other",
        "--attachment-revision",
        &other_revision,
    ]);
    assert_eq!(second["outcome"], "written");
    assert_eq!(
        fs::read(other.path().join("plans/generation/P07.md")).unwrap(),
        bytes
    );
    let stale_revision = (initial_attachment["value"]["current_revision"]
        .as_u64()
        .unwrap()
        + 1)
    .to_string();
    let stale = fixture.call(&[
        "--workspace",
        "generation",
        "plan",
        "generate",
        "P07",
        "--epoch",
        &epoch,
        "--repository",
        "source",
        "--attachment-revision",
        &stale_revision,
    ]);
    assert_eq!(stale.status.code(), Some(3));
    let mut arbitrary = arguments.to_vec();
    arbitrary.extend(["--output-path", "/not-authorized.md"]);
    assert_eq!(fixture.call(&arbitrary).status.code(), Some(2));
    fixture.success(&[
        "--workspace",
        "generation",
        "plan",
        "archive",
        "P07",
        "--epoch",
        &epoch,
        "--accepted",
        &confirmed["value"]["accepted"].to_string(),
    ]);
    assert_eq!(fixture.call(&arguments).status.code(), Some(3));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[cfg(unix)]
#[test]
fn generation_rejects_redirection_without_mutating_unrelated_targets() {
    let fixture = Fixture::new();
    fixture.success(&["--workspace", "safe", "workspace", "create"]);
    let root = repository();
    let attachment = fixture.attach("safe", "source", root.path());
    let draft = fixture.success(&[
        "--workspace",
        "safe",
        "plan",
        "create",
        "P01",
        "--title",
        "Safe export",
    ]);
    let published = fixture.publish("safe", "P01", &draft);
    let confirmed = fixture.accept("safe", "P01", &published);
    let epoch = confirmed["value"]["epoch"].to_string();
    let revision = attachment["value"]["current_revision"].to_string();
    let args = [
        "--workspace",
        "safe",
        "plan",
        "generate",
        "P01",
        "--epoch",
        &epoch,
        "--repository",
        "source",
        "--attachment-revision",
        &revision,
    ];
    let canary = fixture.directory.path().join("unrelated.md");
    fs::write(&canary, "unrelated canary\n").unwrap();
    let directory = root.path().join("plans/safe");
    fs::create_dir_all(&directory).unwrap();
    let destination = directory.join("P01.md");
    std::os::unix::fs::symlink(&canary, &destination).unwrap();
    assert!(!fixture.call(&args).status.success());
    assert!(destination.is_symlink());
    assert_eq!(fs::read_to_string(&canary).unwrap(), "unrelated canary\n");
    fs::remove_file(&destination).unwrap();
    fs::hard_link(&canary, &destination).unwrap();
    assert!(!fixture.call(&args).status.success());
    assert_eq!(fs::read_to_string(&canary).unwrap(), "unrelated canary\n");
    assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
}
