//! Read-only measurement of captured snapshots in an explicit test registry.
use std::{path::PathBuf, time::Instant};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [flag, path] = arguments.as_slice() else {
        return Err("usage: inspect_latency --registry <existing-absolute-test-path>".into());
    };
    if flag != "--registry" {
        return Err("only --registry is supported".into());
    }
    let registry = PathBuf::from(path);
    let application = pisct_host::Application::from_environment(Some(&registry))?;
    let workspace = pisct_core::WorkspaceName::new("dashboard-smoke")?;
    let ledger = pisct_ledger::LedgerPath::new(
        pisct_ledger::WorkspaceName::new(workspace.as_str())?,
        pisct_ledger::LedgerCode::new(1).unwrap(),
    );
    for sample in 1..=10 {
        let start = Instant::now();
        let reader = application.read_workspace(&workspace).await?;
        let captured = start.elapsed();
        let read = reader.navigate_ledger(pisct_ledger::NavigationQuery::Table(
            pisct_ledger::LedgerTableQuery::new(
                ledger.clone(),
                None,
                pisct_ledger::NavigationPageSize::default(),
            )?,
        ));
        let cleanup = reader.shutdown().await;
        let response = read?;
        cleanup?;
        println!(
            "snapshot sample={sample} capture_ms={:.3} total_ms={:.3} response_bytes={}",
            captured.as_secs_f64() * 1000.0,
            start.elapsed().as_secs_f64() * 1000.0,
            serde_json::to_vec(&response)?.len()
        );
    }
    Ok(())
}
