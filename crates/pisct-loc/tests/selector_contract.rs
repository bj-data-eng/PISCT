use std::fs;

use pisct_loc::{CountOptions, count_workspace};

#[test]
fn unknown_crate_selector_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("Cargo.toml"),
        "[package]\nname = \"known\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::create_dir(temp.path().join("src")).unwrap();
    fs::write(temp.path().join("src/lib.rs"), "pub fn production() {}\n").unwrap();
    assert!(matches!(
        count_workspace(
            temp.path(),
            CountOptions::new().crates(vec!["unknown".into()])
        ), Err(pisct_loc::LocError::UnknownCrate(name)) if name == "unknown"
    ));
}
