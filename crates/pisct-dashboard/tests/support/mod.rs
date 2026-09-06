//! Explicit test-owned mutations; never compiled into dashboard production.
#![allow(
    dead_code,
    reason = "native fixture and focused tests use different helper subsets"
)]

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use pisct_host::{HostConfig, PisctFactory, inspection};
use pisct_mcp::{Client, ClientConfig, ClientLimits, ClientResult, Shutdown};
use pisct_runtime::{AuthorityPath, Runtime, RuntimeConfig};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

pub const WORKSPACE: &str = "dashboard-smoke";
pub const OTHER_WORKSPACE: &str = "dashboard-other";

pub struct Fixture {
    state: PathBuf,
    protocol: Client,
    leader: JoinHandle<Result<pisct_runtime::ServeExit, pisct_runtime::ServeError>>,
}

pub struct Seed {
    pub project: Value,
    pub epoch: Value,
    pub candidate: Value,
    pub frozen_attempt: String,
    pub ledger: Value,
    pub ledger_guard: Value,
}

fn client_config() -> ClientConfig {
    ClientConfig::new("dashboard-fixture", "1")
        .unwrap()
        .with_limits(ClientLimits::new(16 * 1024 * 1024, 8).unwrap())
}

impl Fixture {
    /// Start or restart an isolated fixture authority; seeding is separate.
    pub async fn start(state: &Path) -> Self {
        let config = HostConfig::new(state).unwrap();
        let state = config.state().to_owned();
        let runtime = Runtime::new(
            RuntimeConfig::new(AuthorityPath::new(&state).unwrap()),
            PisctFactory::new(config),
        );
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(server);
        let leader = tokio::spawn(runtime.serve_io(reader, writer));
        let (reader, writer) = tokio::io::split(client);
        let protocol =
            match Client::connect_io(client_config(), reader, writer, Shutdown::new()).await {
                Ok(protocol) => protocol,
                Err(error) => {
                    let exit = tokio::time::timeout(Duration::from_secs(10), leader).await;
                    panic!("fixture connection: {error}; owner: {exit:?}");
                }
            };
        Self {
            state,
            protocol,
            leader,
        }
    }

    /// A normal attach-only reader, never a second factory or election.
    pub async fn inspection(&self) -> inspection::Client {
        let connection = pisct_runtime::connect_existing(
            RuntimeConfig::new(AuthorityPath::new(&self.state).unwrap()),
            std::future::pending(),
        )
        .await
        .unwrap();
        let (reader, writer) = tokio::io::split(connection);
        let protocol = Client::connect_io(client_config(), reader, writer, Shutdown::new())
            .await
            .unwrap();
        inspection::Client::new(protocol)
    }

    pub async fn success(&self, tool: &str, request: &Value) -> Value {
        match self
            .protocol
            .call_typed::<_, Value, Value>(tool, request, &Shutdown::new())
            .await
            .unwrap()
        {
            ClientResult::Success(value) => value["value"].clone(),
            ClientResult::Failure(error) => {
                panic!("test-owned {tool}.{} failed: {error}", request["op"])
            }
        }
    }

    pub async fn read(&self, op: &str, kind: &str, target: Value) -> Value {
        let response = self
            .success(
                "inspect",
                &json!({"op":op,"request":{"selector":{"kind":kind,"target":target}}}),
            )
            .await;
        assert_eq!(response["kind"], kind);
        response["value"].clone()
    }

    pub async fn status(&self, project: &Value) -> Value {
        self.read("status", "planning", json!({"project":project}))
            .await
    }

    async fn start_draft(&self, project: &Value) {
        let status = self.status(project).await;
        self.success("plan", &json!({"op":"start_draft","request":{
            "project":project,"epoch":status["snapshot"]["epoch"],"accepted":status["snapshot"]["accepted"]
        }})).await;
    }

    pub async fn patch(&self, project: &Value, path: &str, body: &str) -> Value {
        let status = self.status(project).await;
        self.success("plan", &json!({"op":"patch_draft","request":{
            "project":project,"epoch":status["snapshot"]["epoch"],"draft":status["snapshot"]["draft"],
            "edits":[{"edit":"edit_document","value":{"path":path,"edits":[{"operation":"replace_content","clause":"1","heading":"Purpose","body":body}]}}]
        }})).await
    }

    async fn publish(&self, project: &Value) -> Value {
        let status = self.status(project).await;
        self.success("plan", &json!({"op":"publish_draft","request":{
            "project":project,"epoch":status["snapshot"]["epoch"],"draft":status["snapshot"]["draft"],
            "accepted":status["snapshot"]["accepted"],"supersedes":null
        }})).await
    }

    async fn checkout_review(&self, project: &Value) -> Value {
        let status = self.status(project).await;
        let offered = status["entries"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["action"] == "planning_review")
            .and_then(|entry| entry.get("next"))
            .expect("planning review offered");
        self.success("action", offered).await
    }

    async fn accept(&self, project: &Value) {
        let published = self.publish(project).await;
        let checked = self.checkout_review(project).await;
        let role = self.read("read", "role", checked["role"].clone()).await;
        self.success("action", &json!({"op":"submit_role","request":{
            "role":checked["role"],"epoch":role["epoch"],"outcome":{"kind":"review","value":{"verdict":"accepted","findings":[]}}
        }})).await;
        let preview = self
            .read(
                "preview",
                "confirmation",
                json!({"project":project,"candidate":published["candidate"]}),
            )
            .await;
        assert_eq!(preview["ready"], true);
        self.success(
            "plan",
            &json!({"op":"confirm_candidate","request":{
                "project":project,"epoch":preview["epoch"],"candidate":preview["candidate"]
            }}),
        )
        .await;
    }

    pub async fn seed(&self) -> Seed {
        let project = json!({"workspace":WORKSPACE,"project":"P01"});
        self.success(
            "plan",
            &json!({"op":"create_project_draft","request":{
                "project":project,"guard":"absent","plan":planning("Native dashboard evidence")
            }}),
        )
        .await;
        self.accept(&project).await;
        self.start_draft(&project).await;
        self.patch(
            &project,
            "P01/I03/S02/C02/T03",
            "Accepted second-version task. **Exact received DTOs** preserve evidence.",
        )
        .await;
        self.accept(&project).await;
        self.start_draft(&project).await;
        self.patch(
            &project,
            "P01",
            "Frozen candidate proposal. The reviewer must retain this exact body.",
        )
        .await;
        let published = self.publish(&project).await;
        let checked = self.checkout_review(&project).await;
        self.patch(
            &project,
            "P01",
            "Newer mutable draft. This must never replace the frozen review or accepted document.",
        )
        .await;

        let other = json!({"workspace":OTHER_WORKSPACE,"project":"P01"});
        self.success(
            "plan",
            &json!({"op":"create_project_draft","request":{
                "project":other,"guard":"absent","plan":planning("Other workspace identity")
            }}),
        )
        .await;
        self.accept(&other).await;

        let directory = self.success("inspect", &json!({"op":"status","request":{"selector":{"kind":"workspace","target":{"workspace":WORKSPACE,"collection":"ledgers"}}}})).await;
        let ledger = self.success("ledger", &json!({"op":"create","request":{"guard":directory["value"]["guard"],"definition":definition()}})).await;
        let mutations = (0..388)
            .map(|index| json!({"operation":"create","row":row(index)}))
            .collect::<Vec<_>>();
        let applied = self.success("ledger", &json!({"op":"apply_batch","request":{
            "guard":ledger["guard"],"ledger":ledger["ledger"],"definition":null,"mutations":mutations
        }})).await;
        let status = self.status(&project).await;
        Seed {
            project,
            epoch: status["snapshot"]["epoch"].clone(),
            candidate: published["candidate"].clone(),
            frozen_attempt: checked["role"]["attempt"].as_str().unwrap().to_owned(),
            ledger: applied["ledger"].clone(),
            ledger_guard: applied["guard"].clone(),
        }
    }

    pub async fn shutdown(self) {
        self.protocol
            .shutdown()
            .await
            .expect("fixture direct MCP drain");
        tokio::time::timeout(Duration::from_secs(10), self.leader)
            .await
            .expect("fixture owner shutdown deadline")
            .expect("fixture owner joined")
            .expect("fixture owner cleanup");
    }
}

fn document(title: &str, body: &str) -> Value {
    json!({"title":title,"sections":[
        {"heading":"Purpose","body":body,"children":[]},
        {"heading":"Contract","body":"Keep ownership explicit and render clauses as one document.","children":[{"heading":"Decision","body":"This exact nested clause is addressable.","children":[]}]},
        {"heading":"Formatting examples","body":"A selectable paragraph with **emphasis**, `inline_code`, Unicode λ and [a local clause](#2.1).\n\n| State | Meaning |\n| --- | --- |\n| Ready | May inspect |\n| Blocked | Needs attention |\n\n```rust\nfn evidence() -> bool { true }\n```\n\n- First observation\n- Second observation","children":[]}
    ]})
}

fn planning(title: &str) -> Value {
    let entries = [
        ("P01", title),
        ("P01/I03", "Read-only native evidence"),
        ("P01/I03/S02", "Dependency sequence"),
        ("P01/I03/S02/C02", "Typed navigation"),
        ("P01/I03/S02/C02/T03", "Received document mapping"),
        ("P01/I03/S02/C02/T08", "Adversarial read fixtures"),
        ("P01/I03/S02/C07", "Desktop presentation"),
        ("P01/I03/S02/C07/T04", "Composed visual proof"),
        ("P01/I07", "An unrelated sibling objective"),
        ("P01/I07/S01", "Sibling sequence"),
        ("P01/I07/S01/C01", "Sibling cycle"),
        ("P01/I07/S01/C01/T01", "Sibling task"),
    ];
    json!({"project":"P01","entities":entries.into_iter().map(|(path,title)| {
        let mut content = document(title,&format!("Accepted fixture content for {path}."));
        if path == "P01/I03" {
            let body = content["sections"][2]["body"].as_str().unwrap();
            let mut long = body.to_owned();
            for paragraph in 1..=96 {
                long.push_str(&format!("\n\nLong-document observation {paragraph:02}: preserve this exact Unicode λ evidence while scrolling. **Read-only selection** and `typed navigation` must remain stable across refreshes; the accepted initiative owns this paragraph, not the dashboard."));
            }
            content["sections"][2]["body"] = long.into();
        }
        json!({"path":path,"git_scopes":[],"document":content})
    }).collect::<Vec<_>>(),
        "dependencies":[
            {"predecessor":"P01/I03/S02/C02","dependent":"P01/I03/S02/C07"},
            {"predecessor":"P01/I03/S02/C02/T03","dependent":"P01/I03/S02/C02/T08"}
        ],
        "references":[{"name":"objective","target":"P01","clause":"1"},{"name":"sequence-rationale","target":"P01/I03/S02","clause":"2"}],"lineage":[]
    })
}

pub fn definition() -> Value {
    json!({"title":"388-row dashboard parity inventory","schema":[
        {"key":"case","label":"Observed case","column_type":{"kind":"text"},"required":true},
        {"key":"detail","label":"Evidence detail","column_type":{"kind":"text"},"required":true},
        {"key":"expected","label":"Expected","column_type":{"kind":"boolean"},"required":true},
        {"key":"priority","label":"Priority","column_type":{"kind":"integer"},"required":true},
        {"key":"source","label":"Reference","column_type":{"kind":"reference"},"required":true},
        {"key":"status","label":"Status","column_type":{"kind":"choice","options":["open","investigating","closed"]},"required":true}
    ]})
}

pub fn row(index: usize) -> Value {
    json!([
        {"key":"case","value":{"kind":"text","value":format!("Case {index:03} — typed navigation")}},
        {"key":"detail","value":{"kind":"text","value":format!("Detail for {index}; exact \"quotes\", Unicode λ, and a \\ separator.")}},
        {"key":"expected","value":{"kind":"boolean","value":index.is_multiple_of(2)}},
        {"key":"priority","value":{"kind":"integer","value":(index % 5) as i64}},
        {"key":"source","value":{"kind":"reference","value":format!("parity/cases.rs#case-{index:03}")}},
        {"key":"status","value":{"kind":"choice","value":(["open","investigating","closed"][index % 3])}}
    ])
}
