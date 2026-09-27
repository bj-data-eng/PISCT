use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn dashboard(fixture: &Fixture) -> PathBuf {
    fixture.target().with_file_name("pisct-dashboard")
}

// These fixtures describe the published v1/v2 ownership protocol independently
// of the current install path, which must no longer produce a companion.
fn identity(path: &std::path::Path) -> Value {
    let metadata = fs::metadata(path).unwrap();
    json!({
        "device": metadata.dev(),
        "inode": metadata.ino(),
        "size": metadata.len(),
        "sha256": Sha256::digest(fs::read(path).unwrap()).iter()
            .map(|byte| format!("{byte:02x}")).collect::<String>(),
    })
}

fn write_receipt(fixture: &Fixture, value: &Value) {
    let path = receipt_path(fixture);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn read_receipt(fixture: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(receipt_path(fixture)).unwrap()).unwrap()
}

fn legacy_install(fixture: &Fixture, version: u8, companion: bool) -> Value {
    fs::create_dir_all(fixture.target().parent().unwrap()).unwrap();
    fs::copy(&fixture.config.source, fixture.target()).unwrap();
    fs::set_permissions(fixture.target(), fs::Permissions::from_mode(0o755)).unwrap();
    let mut value =
        json!({"version": version, "current": identity(&fixture.target()), "pending": null});
    if version == 2 {
        value["dashboard"] = Value::Null;
        value["pending_dashboard"] = Value::Null;
        if companion {
            fs::write(dashboard(fixture), b"legacy dashboard executable").unwrap();
            fs::set_permissions(dashboard(fixture), fs::Permissions::from_mode(0o755)).unwrap();
            value["dashboard"] = identity(&dashboard(fixture));
        }
    }
    write_receipt(fixture, &value);
    value
}

fn assert_single_binary_receipt(fixture: &Fixture) {
    let value = read_receipt(fixture);
    assert_eq!(value["version"], 2);
    assert_eq!(value["current"], identity(&fixture.target()));
    for field in ["pending", "dashboard", "pending_dashboard"] {
        assert!(value[field].is_null(), "{field}: {value}");
    }
    assert!(!dashboard(fixture).exists());
}

#[test]
fn lone_bundled_executable_installs_without_a_companion_and_repeats_quietly() {
    let fixture = Fixture::new();
    assert!(
        !fixture
            .config
            .source
            .with_file_name("pisct-dashboard")
            .exists()
    );
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Installed);
    assert_eq!(fs::read(fixture.target()).unwrap(), b"first executable");
    assert_single_binary_receipt(&fixture);
    let inode = fs::metadata(fixture.target()).unwrap().ino();
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
    assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
    assert!(
        diagnostics::message(&fixture.config, Change::Unchanged, false, true)
            .unwrap()
            .is_none()
    );
}

#[test]
fn v1_cli_ownership_can_update_from_a_lone_executable() {
    let fixture = Fixture::new();
    legacy_install(&fixture, 1, false);
    fs::write(&fixture.config.source, b"combined executable").unwrap();
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
    assert_eq!(fs::read(fixture.target()).unwrap(), b"combined executable");
    assert_single_binary_receipt(&fixture);
}

#[test]
fn v2_pair_upgrade_retires_the_owned_companion_even_when_cli_bytes_are_unchanged() {
    for update_cli in [false, true] {
        let fixture = Fixture::new();
        legacy_install(&fixture, 2, true);
        let inode = fs::metadata(fixture.target()).unwrap().ino();
        if update_cli {
            fs::write(&fixture.config.source, b"combined executable").unwrap();
        }
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
        assert_single_binary_receipt(&fixture);
        assert_eq!(
            fs::read(fixture.target()).unwrap(),
            fs::read(&fixture.config.source).unwrap()
        );
        if !update_cli {
            assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
        }
        let lock = receipt_path(&fixture).with_file_name("install.lock");
        let lock_inode = fs::metadata(&lock).unwrap().ino();
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
        assert_eq!(run(&fixture.config, true).unwrap(), Change::Uninstalled);
        assert_eq!(run(&fixture.config, true).unwrap(), Change::Unchanged);
        assert_eq!(fs::metadata(lock).unwrap().ino(), lock_inode);
        assert!(!receipt_path(&fixture).exists());
        assert!(!fixture.target().exists());
    }
}

#[test]
fn an_unowned_companion_is_ignored_by_fresh_and_legacy_cli_installations() {
    for version in [None, Some(1), Some(2)] {
        for kind in ["regular", "symlink", "hardlink", "directory"] {
            let fixture = Fixture::new();
            if let Some(version) = version {
                legacy_install(&fixture, version, false);
            }
            fs::create_dir_all(fixture.target().parent().unwrap()).unwrap();
            let foreign = fixture.config.home.join("foreign-dashboard");
            fs::write(&foreign, b"foreign dashboard").unwrap();
            let companion = dashboard(&fixture);
            match kind {
                "regular" => {
                    fs::copy(&foreign, &companion).unwrap();
                }
                "symlink" => std::os::unix::fs::symlink(&foreign, &companion).unwrap(),
                "hardlink" => fs::hard_link(&foreign, &companion).unwrap(),
                _ => fs::create_dir(&companion).unwrap(),
            }
            let inode = fs::symlink_metadata(&companion).unwrap().ino();
            run(&fixture.config, false).unwrap();
            assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
            assert_eq!(run(&fixture.config, true).unwrap(), Change::Uninstalled);
            assert_eq!(run(&fixture.config, true).unwrap(), Change::Unchanged);
            assert_eq!(fs::symlink_metadata(&companion).unwrap().ino(), inode);
            assert_eq!(fs::read(&foreign).unwrap(), b"foreign dashboard");
            if kind != "directory" {
                assert_eq!(fs::read(&companion).unwrap(), b"foreign dashboard");
            }
        }
    }
}

#[test]
fn changed_tracked_companion_blocks_update_and_uninstall_before_cli_or_receipt_changes() {
    for replacement in [false, true] {
        let fixture = Fixture::new();
        legacy_install(&fixture, 2, true);
        let cli = identity(&fixture.target());
        let receipt = fs::read(receipt_path(&fixture)).unwrap();
        if replacement {
            let foreign = fixture.config.home.join("replacement");
            fs::copy(dashboard(&fixture), &foreign).unwrap();
            fs::rename(foreign, dashboard(&fixture)).unwrap();
        } else {
            fs::write(dashboard(&fixture), b"externally edited dashboard").unwrap();
        }
        let foreign = identity(&dashboard(&fixture));
        fs::write(&fixture.config.source, b"combined executable").unwrap();
        for uninstall in [false, true] {
            assert!(matches!(
                run(&fixture.config, uninstall),
                Err(Error::ForeignFile(_))
            ));
            assert_eq!(identity(&fixture.target()), cli);
            assert_eq!(identity(&dashboard(&fixture)), foreign);
            assert_eq!(fs::read(receipt_path(&fixture)).unwrap(), receipt);
        }
    }
}

#[test]
fn invalid_combined_source_preserves_the_owned_pair_before_retirement() {
    for invalid in ["missing", "symlink", "hardlink", "nonexecutable"] {
        let fixture = Fixture::new();
        legacy_install(&fixture, 2, true);
        let cli = identity(&fixture.target());
        let companion = identity(&dashboard(&fixture));
        let receipt = fs::read(receipt_path(&fixture)).unwrap();
        match invalid {
            "missing" => fs::remove_file(&fixture.config.source).unwrap(),
            "symlink" => {
                fs::remove_file(&fixture.config.source).unwrap();
                std::os::unix::fs::symlink(fixture.target(), &fixture.config.source).unwrap();
            }
            "hardlink" => fs::hard_link(
                &fixture.config.source,
                fixture.config.home.join("linked-source"),
            )
            .unwrap(),
            _ => fs::set_permissions(&fixture.config.source, fs::Permissions::from_mode(0o600))
                .unwrap(),
        }
        assert!(run(&fixture.config, false).is_err(), "{invalid}");
        assert_eq!(identity(&fixture.target()), cli);
        assert_eq!(identity(&dashboard(&fixture)), companion);
        assert_eq!(fs::read(receipt_path(&fixture)).unwrap(), receipt);
    }
}

#[test]
fn interrupted_companion_retirement_keeps_ownership_until_an_unchanged_retry() {
    for update_cli in [false, true] {
        let mut fixture = Fixture::new();
        legacy_install(&fixture, 2, true);
        if update_cli {
            fs::write(&fixture.config.source, b"combined executable").unwrap();
        }
        fixture.config.interruption = Some(Checkpoint::AfterUnlink);
        assert!(matches!(
            run(&fixture.config, false),
            Err(Error::Interrupted(Checkpoint::AfterUnlink))
        ));
        assert!(!dashboard(&fixture).exists());
        assert!(read_receipt(&fixture)["dashboard"].is_object());
        let cli = identity(&fixture.target());
        fixture.config.interruption = None;
        run(&fixture.config, false).unwrap();
        assert_eq!(identity(&fixture.target()), cli);
        assert_single_binary_receipt(&fixture);
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
    }
}

#[test]
fn failed_retirement_recovery_sync_preserves_the_companion_receipt_until_retry() {
    let mut fixture = Fixture::new();
    legacy_install(&fixture, 2, true);
    // An earlier unlink may be visible before its directory sync completed.
    fs::remove_file(dashboard(&fixture)).unwrap();
    let receipt = fs::read(receipt_path(&fixture)).unwrap();
    let cli = identity(&fixture.target());
    fixture.config.interruption = Some(Checkpoint::RecoverySync);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Io {
            action: "sync installation directory",
            ..
        })
    ));
    assert_eq!(fs::read(receipt_path(&fixture)).unwrap(), receipt);
    assert_eq!(identity(&fixture.target()), cli);
    fixture.config.interruption = None;
    run(&fixture.config, false).unwrap();
    assert_single_binary_receipt(&fixture);
    assert_eq!(identity(&fixture.target()), cli);
}

#[test]
fn changed_legacy_dashboard_stage_is_preserved_before_any_retirement() {
    let fixture = Fixture::new();
    let mut value = legacy_install(&fixture, 2, true);
    let name = format!(".pisct-install-{:056x}", 1);
    let temporary = fixture.target().with_file_name(&name);
    fs::write(&temporary, b"staged legacy dashboard").unwrap();
    value["pending_dashboard"] = json!({"identity": identity(&temporary), "temporary": name});
    write_receipt(&fixture, &value);
    fs::write(&temporary, b"foreign staged bytes").unwrap();
    let cli = identity(&fixture.target());
    let companion = identity(&dashboard(&fixture));
    let receipt = fs::read(receipt_path(&fixture)).unwrap();
    for uninstall in [false, true] {
        assert!(matches!(
            run(&fixture.config, uninstall),
            Err(Error::ForeignFile(_))
        ));
        assert_eq!(fs::read(&temporary).unwrap(), b"foreign staged bytes");
        assert_eq!(identity(&fixture.target()), cli);
        assert_eq!(identity(&dashboard(&fixture)), companion);
        assert_eq!(fs::read(receipt_path(&fixture)).unwrap(), receipt);
    }
}

#[test]
fn interrupted_cli_publication_keeps_the_old_companion_owned_until_retry() {
    let mut fixture = Fixture::new();
    legacy_install(&fixture, 2, true);
    let companion = identity(&dashboard(&fixture));
    fs::write(&fixture.config.source, b"combined executable").unwrap();
    fixture.config.interruption = Some(Checkpoint::AfterRename);
    assert!(matches!(
        run(&fixture.config, false),
        Err(Error::Interrupted(Checkpoint::AfterRename))
    ));
    assert_eq!(identity(&dashboard(&fixture)), companion);
    assert_eq!(read_receipt(&fixture)["dashboard"], companion);
    let cli = identity(&fixture.target());
    fixture.config.interruption = None;
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
    assert_eq!(identity(&fixture.target()), cli);
    assert_single_binary_receipt(&fixture);
}

#[test]
fn historical_partial_pair_publication_is_recovered_without_a_bundled_companion() {
    for published in [0, 1, 2] {
        for uninstall in [false, true] {
            let fixture = Fixture::new();
            let mut value = legacy_install(&fixture, 2, true);
            let mut stages = Vec::new();
            for (number, field, target, bytes) in [
                (
                    1,
                    "pending_dashboard",
                    dashboard(&fixture),
                    b"new legacy dashboard".as_slice(),
                ),
                (2, "pending", fixture.target(), b"new legacy cli".as_slice()),
            ] {
                let name = format!(".pisct-install-{number:056x}");
                let temporary = fixture.target().with_file_name(&name);
                fs::write(&temporary, bytes).unwrap();
                fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755)).unwrap();
                value[field] = json!({"identity": identity(&temporary), "temporary": name});
                if number <= published {
                    fs::rename(&temporary, target).unwrap();
                }
                stages.push(temporary);
            }
            write_receipt(&fixture, &value);
            fs::write(&fixture.config.source, b"combined executable").unwrap();
            run(&fixture.config, uninstall).unwrap();
            assert!(stages.iter().all(|path| !path.exists()));
            assert!(!dashboard(&fixture).exists());
            if uninstall {
                assert!(!fixture.target().exists());
                assert!(!receipt_path(&fixture).exists());
            } else {
                assert_eq!(fs::read(fixture.target()).unwrap(), b"combined executable");
                assert_single_binary_receipt(&fixture);
            }
        }
    }
}

#[test]
fn missing_owned_companion_is_not_recreated_when_installing_from_the_installed_cli() {
    let mut fixture = Fixture::new();
    legacy_install(&fixture, 2, true);
    fs::remove_file(dashboard(&fixture)).unwrap();
    fixture.config.source = fixture.target();
    let cli = identity(&fixture.target());
    run(&fixture.config, false).unwrap();
    assert_eq!(identity(&fixture.target()), cli);
    assert_single_binary_receipt(&fixture);
}

#[test]
fn a_shadowing_companion_does_not_make_a_healthy_cli_hook_noisy() {
    let mut fixture = Fixture::new();
    legacy_install(&fixture, 2, false);
    let shadow = fixture.config.home.join("shadow");
    fs::create_dir(&shadow).unwrap();
    fs::write(shadow.join("pisct-dashboard"), b"never execute this file").unwrap();
    fs::set_permissions(
        shadow.join("pisct-dashboard"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    fixture.config.path = Some(
        std::env::join_paths([shadow, fixture.target().parent().unwrap().to_owned()]).unwrap(),
    );
    assert!(
        diagnostics::message(&fixture.config, Change::Unchanged, false, true)
            .unwrap()
            .is_none()
    );
}

#[test]
fn device_renumbering_preserves_legacy_receipts_and_companion_retirement() {
    for version in [1, 2] {
        let fixture = Fixture::new();
        legacy_install(&fixture, version, version == 2);
        renumber_receipt_devices(&fixture);
        fs::write(&fixture.config.source, b"combined executable").unwrap();
        assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
        assert_single_binary_receipt(&fixture);
    }
}
