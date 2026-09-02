use pisct_host::{ErrorKind, HostConfig, PisctFactory};

#[test]
fn factory_construction_does_not_open_the_state_database() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("state.db");
    let config = HostConfig::new(&state).expect("valid absolute state path");

    let _factory = PisctFactory::new(config);

    assert!(!state.exists(), "database opens only after leader election");
}

#[test]
fn relative_state_path_is_rejected_before_election() {
    let error = HostConfig::new("relative/state.db").expect_err("relative path must fail");

    assert_eq!(error.kind(), ErrorKind::InvalidConfiguration);
}
