use std::process::Command;

#[test]
fn every_command_level_explains_its_own_usage() {
    for args in [
        vec!["--help"],
        vec!["run", "--help"],
        vec!["commit", "--help"],
        vec!["commit", "validate", "--help"],
        vec!["self", "--help"],
        vec!["self", "install", "--help"],
        vec!["self", "uninstall", "--help"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn the_one_binary_reports_its_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"pisct 0.3.0\n");
}

#[test]
fn unknown_or_surplus_input_is_rejected() {
    for args in [
        vec![],
        vec!["unknown"],
        vec!["--help", "extra"],
        vec!["--version", "extra"],
        vec!["run", "--help", "extra"],
        vec!["commit", "--help", "extra"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pisct"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    }
}
