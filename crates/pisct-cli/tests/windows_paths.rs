#![cfg(windows)]

use std::{path::Path, process::Command};

fn clean_environment() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pisct"));
    for name in ["HOME", "XDG_DATA_HOME", "PISCT_REGISTRY", "LOCALAPPDATA"] {
        command.env_remove(name);
    }
    command
}

fn create_at_default(root: &Path) {
    let output = clean_environment()
        .env("LOCALAPPDATA", root)
        .args(["--workspace", "fresh", "workspace", "create", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(root.join("pisct/ledger/registry.db").is_file());
    assert!(
        root.join("pisct/ledger/workspaces/fresh/state.db")
            .is_file()
    );
}

#[test]
fn local_app_data_supports_spaces_unicode_and_extended_paths_without_home() {
    let directory = tempfile::tempdir().unwrap();
    for extended in [false, true] {
        let root = directory.path().join(format!("Local data 🦀 {extended}"));
        std::fs::create_dir(&root).unwrap();
        let root = if extended {
            root.canonicalize().unwrap()
        } else {
            root
        };
        create_at_default(&root);
        let alias = root
            .join("pisct/ledger/registry.db")
            .to_str()
            .unwrap()
            .to_uppercase();
        let output = clean_environment()
            .args(["--registry", &alias, "workspace", "list", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "case alias: {output:?}");
        let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(listed["workspaces"][0]["name"], "fresh");
    }
}

#[test]
fn explicit_and_environment_registry_then_xdg_override_local_app_data() {
    let directory = tempfile::tempdir().unwrap();
    let unused = directory.path().join("unused");
    for (index, selection) in ["explicit", "environment", "xdg"].into_iter().enumerate() {
        let root = directory.path().join(index.to_string());
        let path = root.join("registry.db");
        let mut command = clean_environment();
        command.env("LOCALAPPDATA", &unused);
        let expected = match selection {
            "explicit" => {
                command.args(["--registry", path.to_str().unwrap()]);
                command.env("PISCT_REGISTRY", "relative-poison.db");
                path
            }
            "environment" => {
                command.env("PISCT_REGISTRY", &path);
                command.env("XDG_DATA_HOME", "relative-poison");
                path
            }
            _ => {
                command.env("XDG_DATA_HOME", &root);
                root.join("pisct/ledger/registry.db")
            }
        };
        let output = command
            .args(["--workspace", "fresh", "workspace", "create", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{selection}: {output:?}");
        assert!(expected.is_file(), "{selection}: {expected:?}");
    }
    assert!(!unused.exists());
}

#[test]
fn missing_or_relative_local_app_data_is_diagnosed_without_creating_storage() {
    let directory = tempfile::tempdir().unwrap();
    for local_app_data in [None, Some("relative-data"), Some(r"C:relative-data")] {
        let mut command = clean_environment();
        if let Some(path) = local_app_data {
            command.env("LOCALAPPDATA", path);
        }
        let output = command
            .current_dir(directory.path())
            .args(["workspace", "list"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("LOCALAPPDATA"),
            "{output:?}"
        );
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn default_registry_listing_and_discovery_do_not_create_storage() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [vec!["workspace", "list"], vec!["--help"], vec!["--version"]] {
        let output = clean_environment()
            .env("LOCALAPPDATA", directory.path())
            .args(&arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "{arguments:?}: {output:?}");
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
