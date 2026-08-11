//! Development CLI for the local coordination runtime and compiled operation help.

use std::{error::Error, str::FromStr as _};

use surgeist_agent::{
    CoordinationRuntime, CoordinationRuntimeConfig, CoordinationService, ToolName,
    default_database_path,
};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("surgeist-agent: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    match arguments.as_slice() {
        [] => Err("missing command; use --help".into()),
        [command] if command == "serve" => serve_mcp().await,
        [command] if command == "print-path" => {
            println!("{}", default_database_path()?.display());
            Ok(())
        }
        [command] if matches!(command.as_str(), "help" | "--help" | "-h") => {
            print_root_help();
            Ok(())
        }
        [command, flag] if flag == "--help" || flag == "-h" => {
            print_command_help(command)?;
            Ok(())
        }
        [command] => match ToolName::from_str(command) {
            Ok(_) => Err(format!(
                "'{command}' is an MCP operation, not a CLI command; use '{command} --help'"
            )
            .into()),
            Err(_) => Err(format!("unknown command '{command}'; use --help").into()),
        },
        [command, ..] => Err(format!("unexpected arguments after '{command}'; use --help").into()),
    }
}

fn print_root_help() {
    println!(
        "surgeist-agent-mcp [serve|print-path]\n\n\
         Development commands:\n\
         serve       Run the stateless MCP 2026-07-28 stdio server and local dashboard\n\
         print-path  Print the local Turso database path\n\n\
         Protocol: RMCP 3.1.2, server/discover, and request-local metadata\n\n\
         MCP operation help:\n\
         surgeist-agent-mcp <operation> --help"
    );
    for tool in ToolName::ALL {
        println!("  {tool}");
    }
}

fn print_command_help(command: &str) -> Result<(), Box<dyn Error>> {
    match command {
        "serve" => {
            println!(
                "surgeist-agent-mcp serve\n\nRun the shared stateless MCP 2026-07-28 stdio server and local dashboard. Clients call server/discover and send fresh protocol metadata with every request."
            );
            Ok(())
        }
        "print-path" => {
            println!(
                "surgeist-agent-mcp print-path\n\nPrint the local Turso database path without starting the service."
            );
            Ok(())
        }
        _ => {
            let tool = ToolName::from_str(command)?;
            let view = CoordinationService::describe_tool(tool)?;
            print!("{}", view.compact());
            Ok(())
        }
    }
}

async fn serve_mcp() -> Result<(), Box<dyn Error>> {
    CoordinationRuntime::serve_stdio(CoordinationRuntimeConfig::from_environment()?).await?;
    Ok(())
}
