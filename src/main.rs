use std::{error::Error, net::SocketAddr};

use rmcp::ServiceExt;
use surgeist_agent::{DashboardServer, TelemetryService, TelemetryStore, default_database_path};

const DEFAULT_DASHBOARD_ADDRESS: &str = "127.0.0.1:0";

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("surgeist-agent: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let command = std::env::args().nth(1).unwrap_or_else(|| "serve".into());
    match command.as_str() {
        "serve" => serve_mcp().await,
        "dashboard" => serve_dashboard().await,
        "print-path" => {
            println!("{}", default_database_path()?.display());
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!(
                "surgeist-agent-mcp [serve|dashboard|print-path]\n\nserve       Run the stdio MCP server and local dashboard (default)\ndashboard   Run only the local dashboard until Ctrl-C\nprint-path  Print the local Turso database path"
            );
            Ok(())
        }
        other => Err(format!("unknown command '{other}'; use --help").into()),
    }
}

async fn serve_mcp() -> Result<(), Box<dyn Error>> {
    let store = TelemetryStore::open(default_database_path()?).await?;
    let dashboard = DashboardServer::bind(store.clone(), dashboard_address()?).await?;
    let service = TelemetryService::new(store, dashboard.info());
    service
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    drop(dashboard);
    Ok(())
}

async fn serve_dashboard() -> Result<(), Box<dyn Error>> {
    let store = TelemetryStore::open(default_database_path()?).await?;
    let dashboard = DashboardServer::bind(store, dashboard_address()?).await?;
    println!("{}", dashboard.url());
    tokio::signal::ctrl_c().await?;
    Ok(())
}

fn dashboard_address() -> Result<SocketAddr, Box<dyn Error>> {
    let configured = std::env::var("SURGEIST_DASHBOARD_ADDR")
        .unwrap_or_else(|_| DEFAULT_DASHBOARD_ADDRESS.into());
    configured
        .parse()
        .map_err(|error| format!("invalid SURGEIST_DASHBOARD_ADDR '{configured}': {error}").into())
}
