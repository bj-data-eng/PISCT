use super::*;

#[test]
fn exact_staged_installation_recovers_each_publication_interruption() {
    for checkpoint in [
        Checkpoint::Journal,
        Checkpoint::Retired,
        Checkpoint::Published,
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().join("source.exe");
        fs::write(&source, b"first build").unwrap();
        let mut config = Config {
            data: temporary.path().to_owned(),
            source,
            stop: None,
        };
        run(&config, false).unwrap();
        fs::write(&config.source, b"second build").unwrap();
        config.stop = Some(checkpoint);
        assert!(run(&config, false).unwrap_err().contains("interruption"));
        config.stop = None;
        run(&config, false).unwrap();
        assert_eq!(
            fs::read(config.data.join("pisct/bin/pisct.exe")).unwrap(),
            b"second build"
        );
        assert_eq!(
            fs::read_dir(config.data.join("pisct/bin")).unwrap().count(),
            1
        );
        run(&config, true).unwrap();
        assert!(!config.data.join("pisct/state/ownership.json").exists());
    }
}

#[test]
fn pending_uninstall_recovers_before_and_after_retirement() {
    for checkpoint in [Checkpoint::Journal, Checkpoint::Retired] {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().join("source.exe");
        fs::write(&source, b"bundled build").unwrap();
        let mut config = Config {
            data: temporary.path().to_owned(),
            source,
            stop: None,
        };
        run(&config, false).unwrap();
        config.stop = Some(checkpoint);
        assert!(run(&config, true).is_err());
        config.stop = None;
        run(&config, true).unwrap();
        assert_eq!(
            fs::read_dir(config.data.join("pisct/bin")).unwrap().count(),
            0
        );
        assert!(!config.data.join("pisct/state/ownership.json").exists());
    }
}

#[test]
fn externally_changed_owned_bytes_are_preserved() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.exe");
    fs::write(&source, b"bundled build").unwrap();
    let config = Config {
        data: temporary.path().to_owned(),
        source,
        stop: None,
    };
    run(&config, false).unwrap();
    let installed = config.data.join("pisct/bin/pisct.exe");
    fs::write(&installed, b"external bytes").unwrap();
    assert!(run(&config, false).is_err());
    assert!(run(&config, true).is_err());
    assert_eq!(fs::read(installed).unwrap(), b"external bytes");
}
