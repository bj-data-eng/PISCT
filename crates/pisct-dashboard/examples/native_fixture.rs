//! Explicit development-only seed of an isolated registry and ledger workspace.
#[path = "../tests/support/mod.rs"]
mod support;

use std::path::PathBuf;

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [flag, path] = arguments.as_slice() else {
        return Err("usage: native_fixture --registry <fresh-absolute-path>".into());
    };
    if flag != "--registry" {
        return Err("only --registry is supported".into());
    }
    let registry = PathBuf::from(path);
    if !registry.is_absolute() {
        return Err("fixture registry path must be absolute".into());
    }
    if std::fs::symlink_metadata(&registry).is_ok() {
        return Err("fixture requires a fresh registry path".into());
    }
    let fixture = support::Fixture::start(&registry).await;
    let seed = fixture.seed_ledger().await;
    println!(
        "READY {} workspace={} ledger={} revision={}",
        registry.display(),
        support::WORKSPACE,
        seed.ledger.path(),
        seed.guard.revision().get(),
    );
    Ok(())
}
