use std::{fs, path::Path, process::Command};

fn host() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pisct-host"));
    for variable in ["PISCT_STATE", "XDG_DATA_HOME", "HOME", "LOCALAPPDATA"] {
        command.env_remove(variable);
    }
    command
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn help_and_version_are_successful_without_starting_the_host() {
    let help = host().arg("--help").output().expect("run host help");
    assert!(help.status.success(), "{}", stderr(&help));
    assert!(String::from_utf8_lossy(&help.stdout).contains("pisct-host serve"));

    let version = host().arg("--version").output().expect("run host version");
    assert!(version.status.success(), "{}", stderr(&version));
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        concat!("pisct-host ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn serve_prefers_explicit_state_over_environment_state() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let explicit_parent = root.path().join("missing-explicit-parent");
    let explicit = explicit_parent.join("state.db");

    let output = host()
        .args(["serve", "--state"])
        .arg(&explicit)
        .env("PISCT_STATE", "relative-environment.db")
        .output()
        .expect("run host with explicit state");

    assert!(!output.status.success());
    assert!(!stderr(&output).contains("PISCT_STATE must be absolute"));
    assert!(!explicit_parent.exists());
}

#[test]
fn serve_prefers_pisct_state_over_xdg_default() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let selected_parent = root.path().join("missing-selected-parent");
    let selected = selected_parent.join("state.db");
    let xdg = root.path().join("xdg");
    fs::create_dir(&xdg).expect("XDG base");
    let xdg = xdg.canonicalize().expect("canonical XDG base");

    let output = host()
        .arg("serve")
        .env("PISCT_STATE", &selected)
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run host with environment state");

    assert!(!output.status.success());
    assert!(!selected_parent.exists());
    assert!(!xdg.join("pisct").exists());
}

#[test]
fn serve_creates_only_the_private_xdg_application_directory() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let xdg = root.path().join("xdg");
    fs::create_dir(&xdg).expect("XDG base");
    let xdg = xdg.canonicalize().expect("canonical XDG base");

    let output = host()
        .arg("serve")
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run host with XDG default");

    if !output.status.success() {
        assert!(
            stderr(&output).contains("listener binding failed"),
            "{}",
            stderr(&output)
        );
    }
    let application = xdg.join("pisct");
    assert!(application.is_dir());
    assert_private_directory(&application);
}

#[test]
fn serve_does_not_create_an_explicit_state_parent() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let missing_parent = root.path().join("missing");
    let output = host()
        .args(["serve", "--state"])
        .arg(missing_parent.join("state.db"))
        .output()
        .expect("run host with missing explicit parent");

    assert!(!output.status.success());
    assert!(!missing_parent.exists());
}

#[test]
fn relative_environment_state_is_rejected_without_falling_back() {
    let root = tempfile::tempdir().expect("private temporary directory");
    let xdg = root.path().join("xdg");
    fs::create_dir(&xdg).expect("XDG base");
    let xdg = xdg.canonicalize().expect("canonical XDG base");
    let output = host()
        .arg("serve")
        .env("PISCT_STATE", "relative.db")
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run host with relative environment state");

    assert!(!output.status.success());
    assert!(stderr(&output).contains("PISCT_STATE must be absolute"));
    assert!(!xdg.join("pisct").exists());
}

#[cfg(unix)]
fn assert_private_directory(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let mode = fs::symlink_metadata(path)
        .expect("application directory metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700);
}

#[cfg(not(unix))]
fn assert_private_directory(_path: &Path) {}
