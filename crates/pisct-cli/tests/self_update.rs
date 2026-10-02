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

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod lifecycle {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeMap,
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
    };

    fn digest(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    fn write(path: &Path, bytes: &[u8], mode: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    fn package(root: &Path, version: &str) {
        let mut files = BTreeMap::new();
        if version == "0.1.0" {
            files.insert("hooks/hooks.json", b"{\"hooks\":{}}".to_vec());
        }
        for path in [
            "README.md",
            "LICENSE",
            "NOTICE.md",
            "docs/getting-started.md",
            "docs/how-to.md",
            "docs/reference.md",
            "docs/explanation.md",
            "skills/example/SKILL.md",
            "licenses/example/LICENSE",
        ] {
            files.insert(path, b"fixture\n".to_vec());
        }
        files.insert(
            ".codex-plugin/plugin.json",
            serde_json::to_vec(&json!({"name":"pisct","version":version,"skills":"./skills/"}))
                .unwrap(),
        );
        // Faithful executable-install edge: copy this exact target into the managed slot.
        // Ownership protection itself is exercised by the real install integration suite.
        files.insert("bin/pisct", b"#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'pisct 1.0.0'; exit 0; fi\nif [ -f \"$HOME/fail-install\" ]; then echo simulated-install-failure >&2; exit 1; fi\n/bin/mkdir -p \"$HOME/.local/bin\"\n/bin/cp \"$0\" \"$HOME/.local/bin/pisct\"\n".to_vec());
        let mut rows = Vec::new();
        for (path, bytes) in files {
            let mode = if path.starts_with("bin/") {
                0o755
            } else {
                0o644
            };
            write(&root.join(path), &bytes, mode);
            rows.push(json!({"path":path,"size":bytes.len(),"sha256":digest(&bytes),"mode":mode}));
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
        .map(|s| (s, "1.0.0"))
        .collect::<BTreeMap<_, _>>();
        write(&root.join("RELEASE-METADATA.json"), &serde_json::to_vec(&json!({"schemaVersion":1,"sourceCommit":"a".repeat(40),"target":"aarch64-apple-darwin","bundle":{"name":"pisct","version":version},"components":components,"files":rows})).unwrap(),0o644);
    }
    struct Fixture {
        temp: tempfile::TempDir,
        home: PathBuf,
        tools: PathBuf,
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            Self::with_target_metadata(|_| {})
        }
        fn with_target_metadata(edit: impl FnOnce(&mut serde_json::Value)) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path().canonicalize().unwrap();
            let home = base.join("home");
            let tools = base.join("tools");
            let root = home.join(".local/share/pisct/marketplace");
            package(&root.join("plugins/pisct"), "0.1.0");
            let market = json!({"name":"pisct","interface":{"displayName":"PISCT"},"plugins":[{"name":"pisct","source":{"source":"local","path":"./plugins/pisct"},"policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"},"category":"Developer Tools"}]});
            write(
                &root.join(".agents/plugins/marketplace.json"),
                &serde_json::to_vec(&market).unwrap(),
                0o644,
            );
            let state = home.join(".local/share/pisct/.plugin-install");
            write(
                &state.join("INSTALLER.json"),
                br#"{"schemaVersion":2,"owner":"pisct-release-installer"}"#,
                0o644,
            );
            write(&state.join("install.lock"), b"", 0o600);
            fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
            write(&home.join("version"), b"0.1.0", 0o644);
            write(
                &home.join("config"),
                b"preserve trust and unrelated configuration",
                0o644,
            );
            write(
                &home.join("ledger/registry.db"),
                b"preserve database",
                0o644,
            );
            let source = base.join("source");
            package(&source, "0.2.0");
            let metadata_path = source.join("RELEASE-METADATA.json");
            let mut metadata: serde_json::Value =
                serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
            edit(&mut metadata);
            fs::write(&metadata_path, serde_json::to_vec(&metadata).unwrap()).unwrap();
            let stem = "pisct-0.2.0-aarch64-apple-darwin";
            let archive = base.join(format!("{stem}.tar.gz"));
            let encoder = flate2::write::GzEncoder::new(
                fs::File::create(&archive).unwrap(),
                flate2::Compression::fast(),
            );
            let mut builder = tar::Builder::new(encoder);
            builder.mode(tar::HeaderMode::Deterministic);
            builder.append_dir_all(stem, &source).unwrap();
            builder.into_inner().unwrap().finish().unwrap();
            let bytes = fs::read(&archive).unwrap();
            write(
                &base.join(format!("{stem}.tar.gz.sha256")),
                format!("{}  {stem}.tar.gz\n", digest(&bytes)).as_bytes(),
                0o644,
            );
            let release = json!({"tagName":"v0.2.0","isDraft":false,"isPrerelease":false,"assets":[{"name":format!("{stem}.tar.gz"),"size":bytes.len()},{"name":format!("{stem}.tar.gz.sha256"),"size":110}]});
            write(
                &home.join("release.json"),
                &serde_json::to_vec(&release).unwrap(),
                0o644,
            );
            write(&tools.join("gh"), b"#!/bin/sh\ncase \"$1 $2\" in\n'release view') /bin/cat \"$HOME/release.json\";;\n'release download') while [ \"$1\" != --dir ]; do shift; done; shift; /bin/cp \"$FIXTURE_ROOT/\"*.tar.gz* \"$1/\";;\n*) exit 2;;\nesac\n",0o755);
            let codex = format!(
                "#!/bin/sh\ncase \"$1 $2 $3\" in\n'plugin marketplace list') echo '{{\"marketplaces\":[{{\"name\":\"pisct\",\"root\":\"{}\"}}]}}';;\n'plugin list --json') v=$(/bin/cat \"$HOME/version\"); echo \"{{\\\"installed\\\":[{{\\\"pluginId\\\":\\\"pisct@pisct\\\",\\\"name\\\":\\\"pisct\\\",\\\"installed\\\":true,\\\"enabled\\\":true,\\\"version\\\":\\\"$v\\\",\\\"source\\\":{{\\\"source\\\":\\\"local\\\",\\\"path\\\":\\\"{}/plugins/pisct\\\"}}}}]}}\";;\n'plugin add pisct@pisct') echo 0.2.0 > \"$HOME/version\"; echo '{{}}';;\n*) exit 2;;\nesac\n",
                root.display(),
                root.display()
            );
            write(&tools.join("codex"), codex.as_bytes(), 0o755);
            Self {
                temp,
                home,
                tools,
                root,
            }
        }
        fn call(&self, args: &[&str]) -> std::process::Output {
            let mut command = vec!["self", "update"];
            command.extend(args);
            self.call_command(&command)
        }
        fn call_command(&self, args: &[&str]) -> std::process::Output {
            self.call_with_umask(args, None)
        }
        fn call_with_umask(&self, args: &[&str], umask: Option<&str>) -> std::process::Output {
            let mut command = if let Some(umask) = umask {
                let mut command = Command::new("/bin/sh");
                command.args([
                    "-c",
                    "umask \"$1\"; shift; exec \"$@\"",
                    "pisct-test",
                    umask,
                    env!("CARGO_BIN_EXE_pisct"),
                ]);
                command
            } else {
                Command::new(env!("CARGO_BIN_EXE_pisct"))
            };
            command
                .args(args)
                .env("HOME", &self.home)
                .env("CODEX_HOME", self.home.join(".codex"))
                .env("XDG_DATA_HOME", self.home.join(".local/share"))
                .env("XDG_STATE_HOME", self.home.join(".local/state"))
                .env("PATH", &self.tools)
                .env("FIXTURE_ROOT", self.temp.path().canonicalize().unwrap())
                .env("PISCT_REGISTRY", self.home.join("ledger/registry.db"))
                .output()
                .unwrap()
        }
        fn unchanged_data(&self) {
            assert_eq!(
                fs::read(self.home.join("config")).unwrap(),
                b"preserve trust and unrelated configuration"
            );
            assert_eq!(
                fs::read(self.home.join("ledger/registry.db")).unwrap(),
                b"preserve database"
            );
        }
    }
    #[test]
    fn update_completes_without_relying_on_component_metadata() {
        for components in [
            None,
            Some(json!({"pisct-cli": "wrong", "pisct-loc": "future"})),
            Some(json!({})),
        ] {
            let fixture = Fixture::with_target_metadata(|metadata| {
                if let Some(components) = components {
                    metadata["components"] = components;
                } else {
                    metadata.as_object_mut().unwrap().remove("components");
                }
            });
            let update = fixture.call(&["--json"]);
            assert!(update.status.success(), "{update:?}");
            let report: serde_json::Value = serde_json::from_slice(&update.stdout).unwrap();
            assert_eq!(report["installed_version"], "0.2.0");
            assert_eq!(
                fs::read(fixture.home.join(".local/bin/pisct")).unwrap(),
                fs::read(fixture.root.join("plugins/pisct/bin/pisct")).unwrap()
            );
            assert!(
                !fixture
                    .home
                    .join(".local/share/pisct/.plugin-install/transaction.json")
                    .exists()
            );
            fixture.unchanged_data();
        }
    }
    #[test]
    fn changed_installed_executable_blocks_completion_and_retains_recovery() {
        let fixture = Fixture::new();
        let codex = fs::read_to_string(fixture.tools.join("codex")).unwrap();
        write(
            &fixture.tools.join("codex"),
            codex.replacen(
                "#!/bin/sh\n",
                "#!/bin/sh\nif [ -f \"$HOME/.local/bin/pisct\" ]; then echo corruption >> \"$HOME/.local/bin/pisct\"; fi\n",
                1,
            ).as_bytes(),
            0o755,
        );
        let failed = fixture.call(&[]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(
            String::from_utf8_lossy(&failed.stderr)
                .contains("installed executable does not match target release"),
            "{failed:?}"
        );
        assert!(
            fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
        fixture.unchanged_data();
    }
    #[test]
    fn check_is_read_only_and_update_verifies_both_components() {
        let fixture = Fixture::new();
        let check = fixture.call(&["--check", "--json"]);
        assert!(check.status.success(), "{check:?}");
        let report: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
        assert_eq!(report["update_available"], true);
        let leading = fixture.call_command(&["--json", "self", "update", "--check"]);
        assert!(leading.status.success(), "{leading:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&leading.stdout).unwrap(),
            report
        );
        assert!(!fixture.home.join(".local/bin/pisct").exists());
        assert_eq!(
            fs::read_to_string(fixture.home.join("version")).unwrap(),
            "0.1.0"
        );
        let updated = fixture.call(&["--json"]);
        assert!(updated.status.success(), "{updated:?}");
        assert!(!fixture.root.join("plugins/pisct/hooks").exists());
        assert_eq!(
            fs::read(fixture.home.join(".local/bin/pisct")).unwrap(),
            fs::read(fixture.root.join("plugins/pisct/bin/pisct")).unwrap()
        );
        assert!(
            !fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
        let repeated = fixture.call(&["--json"]);
        assert!(repeated.status.success(), "{repeated:?}");
        fixture.unchanged_data();
    }
    #[test]
    fn finder_metadata_allows_update_and_offline_recovery() {
        let fixture = Fixture::new();
        let base = fixture.home.join(".local/share/pisct/.plugin-install");
        fs::write(base.join(".DS_Store"), b"Finder preferences").unwrap();
        for dir in [
            "",
            "plugins",
            "plugins/pisct",
            "plugins/pisct/skills/example",
        ] {
            fs::write(
                fixture.root.join(dir).join(".DS_Store"),
                b"Finder preferences",
            )
            .unwrap();
        }
        let check = fixture.call(&["--check"]);
        assert!(check.status.success(), "{check:?}");
        assert!(
            fixture.root.join(".DS_Store").is_file(),
            "check must not remove metadata"
        );
        fs::write(fixture.home.join("fail-install"), b"fail").unwrap();
        let failed = fixture.call(&[]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(
            String::from_utf8_lossy(&failed.stderr).contains("simulated-install-failure"),
            "{failed:?}"
        );
        for root in [&fixture.root, &base.join("rollback")] {
            fs::write(root.join("plugins/pisct/.DS_Store"), b"Finder preferences").unwrap();
        }
        fs::remove_file(fixture.home.join("fail-install")).unwrap();
        fs::remove_file(fixture.tools.join("gh")).unwrap();
        let retry = fixture.call(&[]);
        assert!(retry.status.success(), "{retry:?}");
        assert!(!base.join("transaction.json").exists());
        assert!(!base.join("rollback").exists());
        assert!(base.join(".DS_Store").is_file());
        fixture.unchanged_data();
    }

    #[test]
    fn partial_update_retains_recovery_and_retry_finishes_same_release() {
        let fixture = Fixture::new();
        fs::write(fixture.home.join("fail-install"), b"fail").unwrap();
        let failed = fixture.call(&[]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(
            fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
        assert!(
            fixture
                .home
                .join(".local/share/pisct/.plugin-install/rollback")
                .exists()
        );
        fs::remove_file(fixture.home.join("fail-install")).unwrap();
        fs::remove_file(fixture.tools.join("gh")).unwrap();
        // Exercise the rename gap against a Codex double that, like real Codex,
        // refuses to list a marketplace whose root is missing.
        let codex = fs::read_to_string(fixture.tools.join("codex")).unwrap();
        write(
            &fixture.tools.join("codex"),
            codex
                .replacen(
                    "#!/bin/sh\n",
                    "#!/bin/sh\n[ -d \"$HOME/.local/share/pisct/marketplace\" ] || exit 1\n",
                    1,
                )
                .as_bytes(),
            0o755,
        );
        fs::rename(
            &fixture.root,
            fixture
                .home
                .join(".local/share/pisct/.plugin-install/stage"),
        )
        .unwrap();
        let retry = fixture.call(&[]);
        assert!(retry.status.success(), "{retry:?}");
        fixture.unchanged_data();
    }

    #[test]
    fn changed_managed_files_are_preserved_as_conflicts() {
        let fixture = Fixture::new();
        let readme = fixture.root.join("plugins/pisct/README.md");
        fs::write(&readme, b"user changes").unwrap();
        let failed = fixture.call(&[]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert_eq!(fs::read(&readme).unwrap(), b"user changes");
        assert!(
            !fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
    }

    #[test]
    #[ignore = "requires PISCT_TEST_CODEX; installs only in an isolated temporary HOME"]
    fn real_codex_and_executable_update_in_an_isolated_home() {
        real_codex_installation(false);
    }
    #[test]
    #[ignore = "requires PISCT_TEST_CODEX; installs only in an isolated temporary HOME"]
    fn real_codex_and_executable_fresh_install_in_an_isolated_home() {
        real_codex_installation(true);
    }
    fn real_codex_installation(fresh: bool) {
        let codex = PathBuf::from(std::env::var_os("PISCT_TEST_CODEX").expect("PISCT_TEST_CODEX"));
        assert!(codex.is_absolute());
        let fixture = if fresh {
            Fixture::fresh()
        } else {
            Fixture::new()
        };
        fs::remove_file(fixture.tools.join("codex")).unwrap();
        std::os::unix::fs::symlink(&codex, fixture.tools.join("codex")).unwrap();
        let source = fixture.temp.path().join("source");
        let executable = fs::read(env!("CARGO_BIN_EXE_pisct")).unwrap();
        write(&source.join("bin/pisct"), &executable, 0o755);
        let metadata_path = source.join("RELEASE-METADATA.json");
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
        metadata["components"]["pisct-cli"] = env!("CARGO_PKG_VERSION").into();
        for row in metadata["files"].as_array_mut().unwrap() {
            if row["path"] == "bin/pisct" {
                row["size"] = executable.len().into();
                row["sha256"] = digest(&executable).into();
            }
        }
        write(
            &metadata_path,
            &serde_json::to_vec(&metadata).unwrap(),
            0o644,
        );
        let stem = "pisct-0.2.0-aarch64-apple-darwin";
        let archive = fixture.temp.path().join(format!("{stem}.tar.gz"));
        let encoder = flate2::write::GzEncoder::new(
            fs::File::create(&archive).unwrap(),
            flate2::Compression::fast(),
        );
        let mut builder = tar::Builder::new(encoder);
        builder.mode(tar::HeaderMode::Deterministic);
        builder.append_dir_all(stem, &source).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        write(
            &fixture.temp.path().join(format!("{stem}.tar.gz.sha256")),
            format!("{}  {stem}.tar.gz\n", digest(&fs::read(&archive).unwrap())).as_bytes(),
            0o644,
        );
        fs::create_dir_all(fixture.home.join(".codex")).unwrap();
        if !fresh {
            for args in [
                vec![
                    "plugin",
                    "marketplace",
                    "add",
                    fixture.root.to_str().unwrap(),
                    "--json",
                ],
                vec!["plugin", "add", "pisct@pisct", "--json"],
            ] {
                let result = Command::new(&codex)
                    .args(args)
                    .env("HOME", &fixture.home)
                    .env("CODEX_HOME", fixture.home.join(".codex"))
                    .output()
                    .unwrap();
                assert!(result.status.success(), "{result:?}");
            }
        }
        let config_path = fixture.home.join(".codex/config.toml");
        let config_before = fs::read(&config_path).ok();
        let updated = if fresh {
            fixture.call_command(&["self", "install", "--version", "0.2.0", "--json"])
        } else {
            fixture.call(&["--json"])
        };
        assert!(updated.status.success(), "{updated:?}");
        assert_eq!(
            fs::read(fixture.home.join(".local/bin/pisct")).unwrap(),
            executable
        );
        if let Some(config_before) = config_before {
            assert_eq!(fs::read(config_path).unwrap(), config_before);
        }
        fixture.unchanged_data();
    }
    impl Fixture {
        fn fresh() -> Self {
            let fixture = Self::new();
            fs::remove_dir_all(&fixture.root).unwrap();
            fs::remove_dir_all(fixture.home.join(".local/share/pisct/.plugin-install")).unwrap();
            fs::remove_file(fixture.home.join("version")).unwrap();
            let script = format!(
                r#"#!/bin/sh
case "$1 $2 $3" in
'plugin marketplace list') if [ -f "$HOME/market-added" ]; then echo '{{"marketplaces":[{{"name":"pisct","root":"{root}"}}]}}'; else echo '{{"marketplaces":[]}}'; fi;;
'plugin list --json') if [ -f "$HOME/version" ]; then echo '{{"installed":[{{"pluginId":"pisct@pisct","name":"pisct","installed":true,"enabled":true,"version":"0.2.0","source":{{"source":"local","path":"{root}/plugins/pisct"}}}}]}}'; else echo '{{"installed":[]}}'; fi;;
'plugin marketplace add') echo added > "$HOME/market-added"; echo '{{}}';;
'plugin add pisct@pisct') echo 0.2.0 > "$HOME/version"; if [ -f "$HOME/lose-add-ack" ]; then exit 1; fi; echo '{{}}';;
*) exit 2;;
esac
"#,
                root = fixture.root.display()
            );
            write(&fixture.tools.join("codex"), script.as_bytes(), 0o755);
            fixture
        }
    }
    #[test]
    fn fresh_archive_installs_all_components_and_preserves_data() {
        let fixture = Fixture::fresh();
        let archive = fixture
            .temp
            .path()
            .join("pisct-0.2.0-aarch64-apple-darwin.tar.gz");
        let output = fixture.call_command(&[
            "self",
            "install",
            "--archive",
            archive.to_str().unwrap(),
            "--json",
        ]);
        assert!(output.status.success(), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result,
            json!({"action":"installed","installed_version":"0.2.0","restart_required":true})
        );
        assert_eq!(
            fs::read(fixture.home.join(".local/bin/pisct")).unwrap(),
            fs::read(fixture.root.join("plugins/pisct/bin/pisct")).unwrap()
        );
        fixture.unchanged_data();
        let duplicate =
            fixture.call_command(&["self", "install", "--archive", archive.to_str().unwrap()]);
        assert_eq!(duplicate.status.code(), Some(1));
        assert!(
            !fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
    }
    #[test]
    fn finder_metadata_allows_fresh_retry_after_executable_failure() {
        let fixture = Fixture::fresh();
        write(&fixture.home.join("fail-install"), b"fail", 0o644);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(
            fixture
                .home
                .join(".local/share/pisct/.plugin-install/transaction.json")
                .exists()
        );
        fs::write(fixture.root.join(".DS_Store"), b"Finder preferences").unwrap();
        fs::write(
            fixture.root.join("plugins/pisct/.DS_Store"),
            b"Finder preferences",
        )
        .unwrap();
        fs::remove_file(fixture.home.join("fail-install")).unwrap();
        fs::remove_file(fixture.tools.join("gh")).unwrap();
        let retry = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert!(retry.status.success(), "{retry:?}");
        fixture.unchanged_data();
    }
    #[test]
    fn fresh_unowned_marketplace_collision_preserves_contents() {
        let fixture = Fixture::fresh();
        write(&fixture.root.join("foreign"), b"preserve", 0o644);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert_eq!(fs::read(fixture.root.join("foreign")).unwrap(), b"preserve");
        assert!(!fixture.home.join("market-added").exists());
    }
    #[test]
    fn fresh_retry_recovers_lost_codex_add_acknowledgment() {
        let fixture = Fixture::fresh();
        write(&fixture.home.join("lose-add-ack"), b"fail", 0o644);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(fixture.home.join("version").exists());
        fs::remove_file(fixture.home.join("lose-add-ack")).unwrap();
        fs::remove_file(fixture.tools.join("gh")).unwrap();
        let retry = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert!(retry.status.success(), "{retry:?}");
        fixture.unchanged_data();
    }
    #[test]
    fn fresh_invalid_archive_fails_before_codex_or_installer_storage() {
        let fixture = Fixture::fresh();
        let archive = fixture
            .temp
            .path()
            .join("pisct-0.2.0-aarch64-apple-darwin.tar.gz");
        fs::write(&archive, b"corrupted").unwrap();
        write(
            &fixture.tools.join("codex"),
            b"#!/bin/sh\necho called > \"$HOME/codex-called\"\nexit 1\n",
            0o755,
        );
        let failed =
            fixture.call_command(&["self", "install", "--archive", archive.to_str().unwrap()]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(!fixture.home.join("codex-called").exists());
        assert!(
            !fixture
                .home
                .join(".local/share/pisct/.plugin-install")
                .exists()
        );
    }
    #[test]
    fn fresh_existing_codex_plugin_identity_is_rejected_before_writes() {
        let fixture = Fixture::fresh();
        write(&fixture.tools.join("codex"),b"#!/bin/sh\nif [ \"$2\" = marketplace ]; then echo '{\"marketplaces\":[]}'; else echo '{\"installed\":[{\"pluginId\":\"pisct@other\",\"name\":\"pisct\"}]}'; fi\n",0o755);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert!(
            !fixture
                .home
                .join(".local/share/pisct/.plugin-install")
                .exists()
        );
        assert!(!fixture.root.exists());
    }
    #[test]
    fn fresh_archive_retry_rejects_changed_payload_at_same_version() {
        let fixture = Fixture::fresh();
        write(&fixture.home.join("fail-install"), b"fail", 0o644);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        let source = fixture.temp.path().join("source");
        let changed = b"changed valid same-version payload\n";
        write(&source.join("README.md"), changed, 0o644);
        let metadata_path = source.join("RELEASE-METADATA.json");
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
        for row in metadata["files"].as_array_mut().unwrap() {
            if row["path"] == "README.md" {
                row["size"] = changed.len().into();
                row["sha256"] = digest(changed).into();
            }
        }
        write(
            &metadata_path,
            &serde_json::to_vec(&metadata).unwrap(),
            0o644,
        );
        let stem = "pisct-0.2.0-aarch64-apple-darwin";
        let archive = fixture.temp.path().join(format!("{stem}.tar.gz"));
        let encoder = flate2::write::GzEncoder::new(
            fs::File::create(&archive).unwrap(),
            flate2::Compression::fast(),
        );
        let mut builder = tar::Builder::new(encoder);
        builder.mode(tar::HeaderMode::Deterministic);
        builder.append_dir_all(stem, &source).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        write(
            &fixture.temp.path().join(format!("{stem}.tar.gz.sha256")),
            format!("{}  {stem}.tar.gz\n", digest(&fs::read(&archive).unwrap())).as_bytes(),
            0o644,
        );
        fs::remove_file(fixture.home.join("fail-install")).unwrap();
        let rejected =
            fixture.call_command(&["self", "install", "--archive", archive.to_str().unwrap()]);
        assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("exact same package"));
        assert_eq!(
            fs::read(fixture.root.join("plugins/pisct/README.md")).unwrap(),
            b"fixture\n"
        );
        assert!(!fixture.home.join(".local/bin/pisct").exists());
    }
    #[test]
    fn fresh_install_creates_private_directories_under_group_writable_umask() {
        let fixture = Fixture::fresh();
        fs::remove_dir(fixture.home.join(".local/share/pisct")).unwrap();
        let result =
            fixture.call_with_umask(&["self", "install", "--version", "0.2.0"], Some("0002"));
        assert!(result.status.success(), "{result:?}");
        for name in [".local/share/pisct", ".local/share/pisct/.plugin-install"] {
            assert_eq!(
                fs::metadata(fixture.home.join(name))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }
    #[test]
    fn fresh_malformed_codex_entries_fail_before_installer_writes() {
        for malformed in ["marketplace", "plugin"] {
            let fixture = Fixture::fresh();
            let script = if malformed == "marketplace" {
                "#!/bin/sh\nif [ \"$2\" = marketplace ]; then echo '{\"marketplaces\":[{}]}'; else echo '{\"installed\":[]}'; fi\n"
            } else {
                "#!/bin/sh\nif [ \"$2\" = marketplace ]; then echo '{\"marketplaces\":[]}'; else echo '{\"installed\":[{}]}'; fi\n"
            };
            write(&fixture.tools.join("codex"), script.as_bytes(), 0o755);
            let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
            assert_eq!(failed.status.code(), Some(1), "{failed:?}");
            assert!(
                !fixture
                    .home
                    .join(".local/share/pisct/.plugin-install")
                    .exists()
            );
            assert!(!fixture.root.exists());
        }
    }
    #[test]
    fn fresh_duplicate_recovery_plugins_fail_without_installing_executable() {
        let fixture = Fixture::fresh();
        write(&fixture.home.join("fail-install"), b"fail", 0o644);
        let failed = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        fs::remove_file(fixture.home.join("fail-install")).unwrap();
        let plugin = json!({"name":"pisct","pluginId":"pisct@pisct","source":{"source":"local","path":fixture.root.join("plugins/pisct")}});
        let script = format!(
            "#!/bin/sh\nif [ \"$2\" = marketplace ]; then echo '{}'; else echo '{}'; fi\n",
            json!({"marketplaces":[{"name":"pisct","root":fixture.root}]}),
            json!({"installed":[plugin.clone(),plugin]})
        );
        write(&fixture.tools.join("codex"), script.as_bytes(), 0o755);
        let retry = fixture.call_command(&["self", "install", "--version", "0.2.0"]);
        assert_eq!(retry.status.code(), Some(1), "{retry:?}");
        assert!(String::from_utf8_lossy(&retry.stderr).contains("duplicate PISCT"));
        assert!(!fixture.home.join(".local/bin/pisct").exists());
    }
}
