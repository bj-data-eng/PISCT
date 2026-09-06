//! Real generic-I/O host with a typed read-only consumer and authored JSON input.

use std::time::Duration;

use pisct_host::{
    HostConfig, PisctFactory,
    inspection::{
        Client, Entries, NavigationEntry, Outcome, ReadResult, Request, Response, StatusResult,
    },
};
use pisct_mcp::{ClientConfig, ClientResult, Shutdown};
use pisct_runtime::{AuthorityPath, Runtime, RuntimeConfig};
use serde_json::{Value, json};

async fn connect_protocol(
    state: &std::path::Path,
) -> (
    pisct_mcp::Client,
    tokio::task::JoinHandle<Result<pisct_runtime::ServeExit, pisct_runtime::ServeError>>,
) {
    let config = HostConfig::new(state).unwrap();
    let runtime = Runtime::new(
        RuntimeConfig::new(AuthorityPath::new(state).unwrap()),
        PisctFactory::new(config),
    );
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(server);
    let task = tokio::spawn(runtime.serve_io(reader, writer));
    let (reader, writer) = tokio::io::split(client);
    let client = match pisct_mcp::Client::connect_io(
        ClientConfig::new("typed-inspection", "1").unwrap(),
        reader,
        writer,
        Shutdown::new(),
    )
    .await
    {
        Ok(client) => client,
        Err(error) => {
            let exit = tokio::time::timeout(Duration::from_secs(10), task).await;
            panic!("client discovery: {error}; runtime exit: {exit:?}");
        }
    };
    (client, task)
}

async fn inspect(client: &Client, request: Request) -> Response {
    match client.inspect(&request, &Shutdown::new()).await.unwrap() {
        Outcome::Success(value) => value,
        Outcome::Failure(error) => panic!("inspection failed: {}", error.message()),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn typed_inspection_follows_owner_links_with_identical_follower_views() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let (protocol, leader) = connect_protocol(&state).await;
        let create = json!({"op":"create_project_draft","request":{
            "project":{"workspace":"typed-ui","project":"P01"},"guard":"absent",
            "plan":{"project":"P01","entities":[
                {"path":"P01","git_scopes":[],"document":{"title":"Readable planning","sections":[{"heading":"Objective","body":"A **complete** typed document.","children":[]}]}},
                {"path":"P01/I03","git_scopes":[],"document":{"title":"Sparse initiative","sections":[{"heading":"Scope","body":"Preserve source order.","children":[]}]}}
            ],"dependencies":[],"references":[],"lineage":[]}
        }});
        let created = protocol.call_typed::<_, Value, Value>("plan", &create, &Shutdown::new()).await.unwrap();
        let ClientResult::Success(created) = created else { panic!("create failed") };
        let epoch = created["value"]["epoch"].as_u64().unwrap();
        let client = Client::new(protocol);
        let (follower_protocol, follower_task) = connect_protocol(&state).await;
        let follower = Client::new(follower_protocol);
        let workspaces = inspect(&client, Request::workspaces()).await;
        let follower_workspaces = inspect(&follower, Request::workspaces()).await;
        assert_eq!(serde_json::to_value(&workspaces).unwrap(), serde_json::to_value(&follower_workspaces).unwrap());
        let Response::Status(value) = workspaces else { panic!("status") };
        let StatusResult::Workspaces(page) = *value else { panic!("directory") };
        assert_eq!(page.workspaces()[0].name(), "typed-ui");
        let Response::Status(value) = inspect(&client, page.workspaces()[0].projects().unwrap().request()).await else { panic!("status") };
        let StatusResult::Projects(page) = *value else { panic!("projects") };
        let NavigationEntry::Item(project) = &page.projects()[0] else { panic!("small entry inline") };
        let Response::Status(value) = inspect(&client, project.status().request()).await else { panic!("status") };
        let StatusResult::Planning(status) = *value else { panic!("planning") };
        assert_eq!(serde_json::to_value(status.snapshot().epoch()).unwrap(), epoch);
        assert!(status.snapshot().accepted().is_none());
        assert!(matches!(status.source(), pisct_core::ResolvedPlanningSource::Draft(_)), "directory link explicitly selects the only available draft");
        let Response::Read(value) = inspect(&client, status.select().draft().unwrap().request()).await else { panic!("read") };
        let ReadResult::Document(document) = *value else { panic!("document") };
        let pisct_core::DocumentContent::Document(content) = document.content() else { panic!("whole document") };
        assert_eq!(content.title().as_str(), "Readable planning");
        assert_eq!(content.sections()[0].body().as_str(), "A **complete** typed document.");
        let Response::Status(value) = inspect(&client, status.select().draft_status().unwrap().request()).await else { panic!("status") };
        let StatusResult::Planning(children) = *value else { panic!("children") };
        let Entries::Children(entries) = children.entries() else { panic!("children entries") };
        let NavigationEntry::Item(initiative) = &entries[0] else { panic!("small entry inline") };
        assert_eq!(initiative.path().to_string(), "P01/I03");
        assert_eq!(serde_json::to_value(children.snapshot().epoch()).unwrap(), epoch, "reads do not advance authority");
        follower.shutdown().await.unwrap();
        follower_task.await.unwrap().unwrap();
        client.shutdown().await.unwrap();
        leader.await.unwrap().unwrap();
    }).await.expect("inspection and owned shutdown completed");
}
