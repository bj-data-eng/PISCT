//! Explicit read-only measurement against an already running test authority.
//! This helper cannot start, seed, mutate, or stop the host.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use pisct_host::inspection::{self, NavigationEntry, Read, ReadResult, Request, Response};
use pisct_mcp::{ClientConfig, ClientLimits, Shutdown};

async fn read(
    client: &inspection::Client,
    request: &Request,
) -> Result<Response, Box<dyn std::error::Error>> {
    match tokio::time::timeout(
        Duration::from_secs(30),
        client.inspect(request, &Shutdown::new()),
    )
    .await??
    {
        inspection::Outcome::Success(value) => Ok(value),
        inspection::Outcome::Failure(value) => {
            Err(format!("host inspection failed: {}", value.message()).into())
        }
    }
}

async fn measure(
    client: &inspection::Client,
    label: &str,
    request: &Request,
) -> Result<(), Box<dyn std::error::Error>> {
    let request_bytes = serde_json::to_vec(request)?.len();
    let mut elapsed = Vec::new();
    let mut response_bytes = Vec::new();
    for sample in 1..=10 {
        let start = Instant::now();
        let response = read(client, request).await?;
        let milliseconds = start.elapsed().as_secs_f64() * 1000.0;
        let bytes = serde_json::to_vec(&response)?.len();
        println!(
            "{label} sample={sample} milliseconds={milliseconds:.3} request_bytes={request_bytes} response_bytes={bytes}"
        );
        elapsed.push(milliseconds);
        response_bytes.push(bytes);
    }
    let total = elapsed.iter().sum::<f64>();
    elapsed.sort_by(f64::total_cmp);
    println!(
        "SUMMARY {label} mean_ms={:.3} median_ms={:.3} min_ms={:.3} max_ms={:.3} response_bytes_min={} response_bytes_max={}",
        total / 10.0,
        (elapsed[4] + elapsed[5]) / 2.0,
        elapsed[0],
        elapsed[9],
        response_bytes.iter().min().unwrap(),
        response_bytes.iter().max().unwrap()
    );
    Ok(())
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [flag, path] = arguments.as_slice() else {
        return Err("usage: inspect_latency --state <existing-absolute-test-path>".into());
    };
    if flag != "--state" {
        return Err("only --state is supported".into());
    }
    let state = PathBuf::from(path);
    if !state.is_absolute() {
        return Err("state must be absolute".into());
    }
    let start = Instant::now();
    let connection = pisct_runtime::connect_existing(
        pisct_runtime::RuntimeConfig::new(pisct_runtime::AuthorityPath::new(&state)?),
        std::future::pending(),
    )
    .await?;
    let (reader, writer) = tokio::io::split(connection);
    let protocol = pisct_mcp::Client::connect_io(
        ClientConfig::new("read-only-inspection-timing", "1")?
            .with_limits(ClientLimits::new(64 * 1024 * 1024, 4)?),
        reader,
        writer,
        Shutdown::new(),
    )
    .await?;
    let client = inspection::Client::new(protocol);
    println!(
        "ATTACH_AND_DISCOVER milliseconds={:.3}",
        start.elapsed().as_secs_f64() * 1000.0
    );
    println!("BYTE_COUNTS typed inspect envelopes only; MCP JSON-RPC framing is excluded");
    let measurements = async {
        let ledger = pisct_ledger::LedgerPath::new(
            pisct_ledger::WorkspaceName::new("dashboard-smoke")?,
            pisct_ledger::LedgerCode::new(1).unwrap(),
        );
        let page = Request::read(Read::LedgerRows(pisct_ledger::LedgerTableQuery::new(
            ledger,
            None,
            pisct_ledger::NavigationPageSize::default(),
        )?));
        let Response::Read(value) = read(&client, &page).await? else {
            return Err("expected read response".into());
        };
        let ReadResult::LedgerRows(value) = *value else {
            return Err("expected ledger rows".into());
        };
        let Some(NavigationEntry::Item(first)) = value.rows().first() else {
            return Err("first fixture row must be inline".into());
        };
        let row = Request::read(Read::Defect(pisct_ledger::DefectQuery::new(
            first.revision().path().clone(),
            Some(first.revision().revision()),
        )));
        println!("EXACT_ROW {}", first.revision());
        measure(&client, "exact_row", &row).await?;
        measure(&client, "ledger_page32", &page).await?;
        measure(&client, "workspaces", &Request::workspaces()).await
    }
    .await;
    let cleanup = client.shutdown().await;
    measurements?;
    cleanup?;
    println!("CLIENT_CLOSED_HOST_UNCHANGED");
    Ok(())
}
