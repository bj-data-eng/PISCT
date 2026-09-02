mod support;

use std::{fs, path::Path, process::Command as ProcessCommand};

use pisct_core::{
    Command, CommandResult, ConfirmRepository, Query, QueryResult, RepositoryKey, RepositoryName,
    RepositoryPreviewQuery, RepositoryQuery, WorkspaceName,
};
use serde_json::json;

use support::{HostProcess, command_request, domain_value, query_request};

fn git(repository: &Path, arguments: &[&str]) {
    let output = ProcessCommand::new("git")
        .current_dir(repository)
        .args(arguments)
        .output()
        .expect("run Git fixture command");
    assert!(
        output.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn repository_fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary repository");
    git(directory.path(), &["init", "-q"]);
    fs::write(directory.path().join("tracked.txt"), b"tracked\n").expect("write fixture");
    git(directory.path(), &["add", "tracked.txt"]);
    git(
        directory.path(),
        &[
            "-c",
            "user.name=PISCT Host Test",
            "-c",
            "user.email=pisct-host@example.invalid",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    );
    directory
}

#[test]
fn repository_preview_confirm_and_restart_read_use_passive_host_routing() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let repository = repository_fixture();
    let worktree = fs::canonicalize(repository.path()).expect("canonical worktree");
    let key = RepositoryKey::new(
        WorkspaceName::new("repository-host").expect("workspace"),
        RepositoryName::new("source").expect("repository name"),
    );
    let mut host = HostProcess::spawn(&state);

    let preview_query = Query::RepositoryPreview(
        RepositoryPreviewQuery::new(key.clone(), worktree.clone()).expect("preview query"),
    );
    let preview_response = host.call(
        "repository",
        json!({"action": "preview", "request": query_request(&preview_query)}),
    );
    let QueryResult::RepositoryPreview(preview) =
        serde_json::from_value(domain_value(&preview_response)).expect("preview result")
    else {
        panic!("unexpected repository preview result");
    };
    let confirmation = Command::ConfirmRepository(
        ConfirmRepository::new(preview, worktree).expect("repository confirmation"),
    );
    let confirmation_response = host.call(
        "repository",
        json!({"action": "confirm", "request": command_request(&confirmation)}),
    );
    let CommandResult::RepositoryConfirmed(confirmed) =
        serde_json::from_value(domain_value(&confirmation_response)).expect("confirmation result")
    else {
        panic!("unexpected confirmation result");
    };
    host.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let read = Query::Repository(RepositoryQuery::new(key));
    let read_response = restarted.call(
        "inspect",
        json!({"action": "repository", "request": query_request(&read)}),
    );
    let QueryResult::Repository(attachment) =
        serde_json::from_value(domain_value(&read_response)).expect("attachment result")
    else {
        panic!("unexpected attachment result");
    };
    assert_eq!(attachment, *confirmed.attachment());
    restarted.close_input_and_wait();
}
