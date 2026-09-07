//! Explicit development-only seed of isolated registry/workspace databases.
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
    let application = pisct_host::Application::from_environment(Some(&registry))?;
    let outputs = [
        registry.clone(),
        application
            .registry()
            .default_workspace_path(&pisct_core::WorkspaceName::new(support::WORKSPACE)?),
        application
            .registry()
            .default_workspace_path(&pisct_core::WorkspaceName::new(support::OTHER_WORKSPACE)?),
    ];
    if outputs
        .iter()
        .any(|output| match std::fs::symlink_metadata(output) {
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
            Ok(_) => true,
        })
    {
        return Err("fixture requires fresh registry and workspace database paths".into());
    }
    let fixture = support::Fixture::start(&registry).await;
    fixture.seed().await;
    println!(
        "READY {} workspace={}",
        registry.display(),
        support::WORKSPACE
    );
    Ok(())
}
