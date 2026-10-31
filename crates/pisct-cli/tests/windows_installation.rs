#![cfg(windows)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn executable() -> PathBuf {
    std::env::var_os("PISCT_TEST_CLI")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_BIN_EXE_pisct").map(PathBuf::from))
        .expect("native CLI test executable")
}

fn call(source: &Path, data: &Path, uninstall: bool) -> Output {
    Command::new(source)
        .args(["self", if uninstall { "uninstall" } else { "install" }])
        .env("LOCALAPPDATA", data)
        .env("PISCT_REGISTRY", data.join("unopened/registry.db"))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn native_install_is_owned_repeatable_and_preserves_unrelated_data() {
    let temporary = tempfile::tempdir().unwrap();
    let data = temporary.path();
    fs::write(data.join("sentinel"), b"unrelated data").unwrap();
    let source = executable();
    let output = call(&source, data, false);
    assert!(output.status.success(), "{output:?}");
    let destination = data.join("pisct/bin/pisct.exe");
    assert_eq!(fs::read(&destination).unwrap(), fs::read(&source).unwrap());
    assert!(data.join("pisct/state/ownership.json").is_file());
    assert!(call(&source, data, false).status.success());
    assert!(call(&source, data, true).status.success());
    assert!(!destination.exists());
    assert!(!data.join("pisct/state/ownership.json").exists());
    assert!(data.join("pisct/state/install.lock").is_file());
    assert_eq!(fs::read(data.join("sentinel")).unwrap(), b"unrelated data");
    assert!(!data.join("unopened").exists());
}

#[test]
fn native_install_never_adopts_a_foreign_destination() {
    let temporary = tempfile::tempdir().unwrap();
    let destination = temporary.path().join("pisct/bin/pisct.exe");
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&destination, b"foreign executable").unwrap();
    let output = call(&executable(), temporary.path(), false);
    assert!(!output.status.success());
    assert_eq!(fs::read(destination).unwrap(), b"foreign executable");
    assert!(!temporary.path().join("pisct/state/ownership.json").exists());
}

#[test]
fn running_installed_image_is_retired_until_an_explicit_retry_cleans_it() {
    let temporary = tempfile::tempdir().unwrap();
    let data = temporary.path();
    let source = executable();
    let output = call(&source, data, false);
    assert!(output.status.success(), "{output:?}");
    let installed = data.join("pisct/bin/pisct.exe");
    let output = call(&installed, data, true);
    assert!(output.status.success(), "{output:?}");
    assert!(!installed.exists());
    // Deletion of a mapped image can be deferred by Windows. Its identity must
    // remain recorded until a later explicit invocation verifies removal.
    let output = call(&source, data, true);
    assert!(output.status.success(), "{output:?}");
    assert!(!data.join("pisct/state/ownership.json").exists());
    assert_eq!(fs::read_dir(data.join("pisct/bin")).unwrap().count(), 0);
}
