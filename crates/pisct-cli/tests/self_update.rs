use std::process::Command;

#[test]
fn update_help_explains_full_distribution_and_dependencies() {
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(["self", "update", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "--version",
        "--check",
        "--json",
        "gh",
        "codex",
        "databases",
        "Restart",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert!(output.stderr.is_empty());
}

#[test]
fn invalid_update_arguments_fail_before_storage_or_network() {
    let home = tempfile::tempdir().unwrap();
    for arguments in [
        vec!["--version", "../bad"],
        vec!["--version", "1.2"],
        vec!["--check", "extra"],
        vec!["--unknown"],
        vec!["--version"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(["self", "update"])
            .args(arguments)
            .env("HOME", home.path())
            .env("PATH", "")
            .env("PISCT_REGISTRY", home.path().join("must-not-exist"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
    }
}
