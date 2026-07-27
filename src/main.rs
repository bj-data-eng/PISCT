use std::error::Error;

use rmcp::ServiceExt;
use surgeist_agent::{P02Runtime, P02RuntimeConfig, default_p02_database_path};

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
            println!("{}", default_p02_database_path()?.display());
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
    let runtime = P02Runtime::open(P02RuntimeConfig::from_environment()?).await?;
    runtime
        .service()
        .clone()
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}

async fn serve_dashboard() -> Result<(), Box<dyn Error>> {
    let runtime = P02Runtime::open(P02RuntimeConfig::from_environment()?).await?;
    println!("{}", runtime.dashboard_url());
    tokio::signal::ctrl_c().await?;
    Ok(())
}
