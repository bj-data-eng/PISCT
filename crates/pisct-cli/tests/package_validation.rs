#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(windows)]
const TARGET: &str = "x86_64-pc-windows-msvc";
#[cfg(not(windows))]
const TARGET: &str = "aarch64-apple-darwin";
const BINARY: &str = if cfg!(windows) { "pisct.exe" } else { "pisct" };
const BINARY_PATH: &str = if cfg!(windows) {
    "bin/pisct.exe"
} else {
    "bin/pisct"
};

fn mode(path: &Path, value: u32) {
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(value)).unwrap();
    #[cfg(windows)]
    let _ = (path, value);
}

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

fn call(home: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pisct"))
        .args(args)
        .env("HOME", home)
        .env("PISCT_REGISTRY", home.join("unusable/registry.db"))
        .env("PATH", "")
        .output()
        .unwrap()
}
fn fixture(root: &Path) -> Value {
    let mut files = BTreeMap::new();
    for name in [
        "README.md",
        "LICENSE",
        "NOTICE.md",
        "docs/getting-started.md",
        "docs/how-to.md",
        "docs/reference.md",
        "docs/explanation.md",
        "skills/example/SKILL.md",
        "licenses/example/LICENSE",
        BINARY_PATH,
    ] {
        files.insert(name, b"not executable code\n".to_vec());
    }
    files.insert(
        ".codex-plugin/plugin.json",
        br#"{"name":"pisct","version":"1.2.3","skills":"./skills/"}"#.to_vec(),
    );
    let mut rows = Vec::new();
    for (name, bytes) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &bytes).unwrap();
        let payload_mode = if name == BINARY_PATH { 0o755 } else { 0o644 };
        mode(&path, payload_mode);
        rows.push(json!({"path":name,"size":bytes.len(),"mode":payload_mode,"sha256":Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>()}));
    }
    let components = [
        "pisct-cli",
        "pisct-commit",
        "pisct-dashboard",
        "pisct-db",
        "pisct-host",
        "pisct-ledger",
        "pisct-process",
    ]
    .into_iter()
    .map(|name| (name, "1.0.0"))
    .collect::<BTreeMap<_, _>>();
    let metadata = json!({"schemaVersion":1,"sourceCommit":"a".repeat(40),"target":TARGET,"bundle":{"name":"pisct","version":"1.2.3"},"components":components,"files":rows});
    let path = root.join("RELEASE-METADATA.json");
    fs::write(&path, serde_json::to_vec(&metadata).unwrap()).unwrap();
    mode(&path, 0o644);
    metadata
}
#[test]
fn validation_returns_metadata_without_executing_payload_or_opening_storage() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("absent-home");
    let root = temp.path().join("package");
    let expected = fixture(&root);
    let args = [
        "self",
        "package",
        "validate",
        "--directory",
        root.to_str().unwrap(),
        "--json",
    ];
    let output = call(&home, &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        expected
    );
    assert!(output.stderr.is_empty());
    let mut global = vec!["--json"];
    global.extend_from_slice(&args[..args.len() - 1]);
    assert_eq!(call(&home, &global).stdout, output.stdout);
    fs::write(root.join("README.md"), "modified").unwrap();
    let output = call(&home, &args);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(!home.exists());
}
#[test]
fn contract_and_invocation_are_available_without_storage() {
    let temp = tempfile::tempdir().unwrap();
    let output = call(temp.path(), &["self", "package", "contract", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let contract: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(contract["binary_names"], json!([BINARY]));
    assert_eq!(contract["component_names"], json!([]));
    assert_eq!(contract["target"], TARGET);
    assert_eq!(contract["max_bytes"], 512 * 1024 * 1024);
    for args in [
        vec!["self", "package", "validate"],
        vec![
            "self",
            "package",
            "validate",
            "--archive",
            "a",
            "--directory",
            "b",
        ],
        vec![
            "self",
            "package",
            "validate",
            "--directory",
            "a",
            "--version",
            "bad",
        ],
    ] {
        assert_eq!(call(temp.path(), &args).status.code(), Some(2));
    }
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}
