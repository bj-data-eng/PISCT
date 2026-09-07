use super::*;

fn dashboard(fixture: &Fixture) -> PathBuf {
    fixture.target().with_file_name("pisct-dashboard")
}

fn source_dashboard(fixture: &Fixture) -> PathBuf {
    fixture.config.source.with_file_name("pisct-dashboard")
}

fn legacy_receipt(fixture: &Fixture) {
    let path = receipt_path(fixture);
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["version"] = 1.into();
    value.as_object_mut().unwrap().remove("dashboard");
    value.as_object_mut().unwrap().remove("pending_dashboard");
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}

#[test]
fn legacy_cli_receipt_upgrades_without_replacing_unchanged_cli() {
    let fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
    legacy_receipt(&fixture);
    fs::remove_file(dashboard(&fixture)).unwrap();
    let inode = fs::metadata(fixture.target()).unwrap().ino();
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
    assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
    assert_eq!(
        fs::read(dashboard(&fixture)).unwrap(),
        b"dashboard executable"
    );
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path(&fixture)).unwrap()).unwrap();
    assert_eq!(value["version"], 2);
    assert!(value["dashboard"].is_object());
    assert!(value["pending"].is_null());
    assert!(value["pending_dashboard"].is_null());
}

#[test]
fn legacy_uninstall_preserves_an_unowned_dashboard() {
    let fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
    legacy_receipt(&fixture);
    let inode = fs::metadata(dashboard(&fixture)).unwrap().ino();
    assert_eq!(run(&fixture.config, true).unwrap(), Change::Uninstalled);
    assert!(!fixture.target().exists());
    assert_eq!(fs::metadata(dashboard(&fixture)).unwrap().ino(), inode);
    assert!(!receipt_path(&fixture).exists());
    assert_eq!(run(&fixture.config, true).unwrap(), Change::Unchanged);
    assert_eq!(fs::metadata(dashboard(&fixture)).unwrap().ino(), inode);
}

#[test]
fn both_sources_are_validated_before_either_installed_file_changes() {
    for invalid in ["missing", "symlink", "hardlink", "nonexecutable"] {
        let fixture = Fixture::new();
        run(&fixture.config, false).unwrap();
        let cli_inode = fs::metadata(fixture.target()).unwrap().ino();
        let dashboard_inode = fs::metadata(dashboard(&fixture)).unwrap().ino();
        fs::write(&fixture.config.source, b"updated cli").unwrap();
        let companion = source_dashboard(&fixture);
        match invalid {
            "missing" => fs::remove_file(&companion).unwrap(),
            "symlink" => {
                fs::remove_file(&companion).unwrap();
                std::os::unix::fs::symlink(&fixture.config.source, &companion).unwrap();
            }
            "hardlink" => {
                fs::hard_link(&companion, fixture.config.home.join("linked-companion")).unwrap()
            }
            "nonexecutable" => {
                fs::set_permissions(&companion, fs::Permissions::from_mode(0o600)).unwrap()
            }
            _ => unreachable!(),
        }
        assert!(run(&fixture.config, false).is_err(), "{invalid}");
        assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), cli_inode);
        assert_eq!(
            fs::metadata(dashboard(&fixture)).unwrap().ino(),
            dashboard_inode
        );
        assert_eq!(fs::read(fixture.target()).unwrap(), b"first executable");
    }
}

#[test]
fn foreign_companion_blocks_update_and_uninstall_before_the_cli_is_touched() {
    for replacement in [false, true] {
        let fixture = Fixture::new();
        run(&fixture.config, false).unwrap();
        let cli_inode = fs::metadata(fixture.target()).unwrap().ino();
        if replacement {
            let foreign = fixture.config.home.join("foreign-dashboard");
            fs::copy(source_dashboard(&fixture), &foreign).unwrap();
            fs::rename(foreign, dashboard(&fixture)).unwrap();
        } else {
            fs::write(dashboard(&fixture), b"externally edited dashboard").unwrap();
        }
        let foreign_inode = fs::metadata(dashboard(&fixture)).unwrap().ino();
        let foreign_bytes = fs::read(dashboard(&fixture)).unwrap();
        for uninstall in [false, true] {
            assert!(matches!(
                run(&fixture.config, uninstall),
                Err(Error::ForeignFile(_))
            ));
            assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), cli_inode);
            assert_eq!(
                fs::metadata(dashboard(&fixture)).unwrap().ino(),
                foreign_inode
            );
            assert_eq!(fs::read(dashboard(&fixture)).unwrap(), foreign_bytes);
        }
    }
}

#[test]
fn partial_pair_publication_is_recovered_without_claiming_pair_atomicity() {
    for uninstall in [false, true] {
        let mut fixture = Fixture::new();
        run(&fixture.config, false).unwrap();
        let old_cli_inode = fs::metadata(fixture.target()).unwrap().ino();
        fs::write(&fixture.config.source, b"updated cli").unwrap();
        fs::write(source_dashboard(&fixture), b"updated dashboard").unwrap();
        fixture.config.interruption = Some(Checkpoint::AfterDashboardRename);
        assert!(matches!(
            run(&fixture.config, false),
            Err(Error::Interrupted(Checkpoint::AfterDashboardRename))
        ));
        assert_eq!(fs::read(fixture.target()).unwrap(), b"first executable");
        assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), old_cli_inode);
        assert_eq!(fs::read(dashboard(&fixture)).unwrap(), b"updated dashboard");
        let new_dashboard_inode = fs::metadata(dashboard(&fixture)).unwrap().ino();
        let cli_temporary = fixture.target().with_file_name(pending_name(&fixture));
        assert!(cli_temporary.exists());
        fixture.config.interruption = None;
        assert_eq!(
            run(&fixture.config, uninstall).unwrap(),
            if uninstall {
                Change::Uninstalled
            } else {
                Change::Updated
            }
        );
        assert!(!cli_temporary.exists());
        if uninstall {
            assert!(!fixture.target().exists());
            assert!(!dashboard(&fixture).exists());
            assert!(!receipt_path(&fixture).exists());
        } else {
            assert_eq!(fs::read(fixture.target()).unwrap(), b"updated cli");
            assert_eq!(
                fs::metadata(dashboard(&fixture)).unwrap().ino(),
                new_dashboard_inode
            );
            assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
        }
    }
}

#[test]
fn missing_installed_companion_requires_the_complete_bundle_to_repair() {
    let mut fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
    let bundle_source = fixture.config.source.clone();
    fixture.config.source = fixture.target();
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Unchanged);
    let inode = fs::metadata(fixture.target()).unwrap().ino();
    fs::remove_file(dashboard(&fixture)).unwrap();
    assert!(run(&fixture.config, false).is_err());
    assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
    assert!(!dashboard(&fixture).exists());
    fixture.config.source = bundle_source;
    assert_eq!(run(&fixture.config, false).unwrap(), Change::Updated);
    assert_eq!(fs::metadata(fixture.target()).unwrap().ino(), inode);
    assert_eq!(
        fs::read(dashboard(&fixture)).unwrap(),
        b"dashboard executable"
    );
}

#[test]
fn companion_path_shadowing_is_reported_without_executing_it() {
    let mut fixture = Fixture::new();
    run(&fixture.config, false).unwrap();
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
    let message = diagnostics::message(&fixture.config, Change::Unchanged, false, true)
        .unwrap()
        .unwrap();
    assert!(message.contains("pisct-dashboard"));
    assert!(message.contains("PATH resolves"));
}
