//! Explicit test-owned mutations of isolated registry/workspace databases.
#![allow(
    dead_code,
    reason = "native fixture and focused tests use different helper subsets"
)]
use pisct_core as core;
use pisct_host::Application;
use pisct_ledger as ledger;
use serde_json::{Value, json};
use std::path::Path;

pub const WORKSPACE: &str = "dashboard-smoke";
pub const OTHER_WORKSPACE: &str = "dashboard-other";

pub struct Fixture {
    pub application: Application,
}
pub struct Seed {
    pub project: core::ProjectKey,
    pub epoch: core::ProjectEpoch,
    pub candidate: core::CandidateReference,
    pub frozen_attempt: core::RoleAttemptPath,
    pub ledger: ledger::LedgerRevisionPath,
    pub ledger_guard: ledger::WorkspaceGuard,
}
pub struct AcceptedPlanningSeed {
    pub project: core::ProjectKey,
    pub epoch: core::ProjectEpoch,
}
pub struct PlanningSeed {
    pub project: core::ProjectKey,
    pub epoch: core::ProjectEpoch,
    pub candidate: core::CandidateReference,
    pub frozen_attempt: core::RoleAttemptPath,
}
pub struct LedgerSeed {
    pub project: core::ProjectKey,
    pub epoch: core::ProjectEpoch,
    pub ledger: ledger::LedgerRevisionPath,
    pub ledger_guard: ledger::WorkspaceGuard,
}
impl Fixture {
    pub async fn start(registry: &Path) -> Self {
        Self::start_with(registry, &[WORKSPACE, OTHER_WORKSPACE]).await
    }
    pub async fn start_primary(registry: &Path) -> Self {
        Self::start_with(registry, &[WORKSPACE]).await
    }
    async fn start_with(registry: &Path, workspaces: &[&str]) -> Self {
        let application = Application::from_environment(Some(registry)).unwrap();
        for name in workspaces {
            let name = core::WorkspaceName::new(*name).unwrap();
            let directory = application.list_workspaces().await.unwrap();
            if directory.workspace(&name).is_err() {
                application
                    .create_workspace(name, None, directory.revision())
                    .await
                    .unwrap();
            }
        }
        Self { application }
    }
    pub async fn status(&self, project: &core::ProjectKey) -> core::ProjectSnapshot {
        let reader = self
            .application
            .read_workspace(project.workspace())
            .await
            .unwrap();
        let core::NavigationResult::Status(status) = reader
            .navigate_core(core::NavigationQuery::Status(
                core::StatusQuery::new(project.clone(), None).unwrap(),
            ))
            .unwrap()
        else {
            panic!("status result");
        };
        reader.shutdown().await.unwrap();
        status.snapshot().clone()
    }
    pub async fn core(
        &self,
        project: &core::ProjectKey,
        command: core::Command,
    ) -> core::CommandResult {
        let context = match &command {
            core::Command::SubmitRole(value) => {
                core::HostExecutionContext::role(project.clone(), value.submission().attempt())
                    .unwrap()
            }
            _ => core::HostExecutionContext::Coordinator,
        };
        self.application
            .command_core(project.workspace(), context, command)
            .await
            .unwrap()
    }
    async fn input(
        &self,
        project: &core::ProjectKey,
        operation: &str,
        request: Value,
    ) -> core::CommandResult {
        let command =
            serde_json::from_value(json!({"command":operation,"request":request})).unwrap();
        self.core(project, command).await
    }
    async fn start_draft(&self, project: &core::ProjectKey) {
        let status = self.status(project).await;
        self.core(
            project,
            core::Command::StartDraft(core::StartDraft::new(
                project.clone(),
                status.epoch(),
                status.accepted(),
            )),
        )
        .await;
    }
    pub async fn patch(&self, project: &core::ProjectKey, path: &str, body: &str) {
        let status = self.status(project).await;
        self.input(project, "patch_draft", json!({
            "project":project,"epoch":status.epoch(),"draft":status.draft(),
            "edits":[{"edit":"edit_document","value":{"path":path,"edits":[{"operation":"replace_content","clause":"1","heading":"Purpose","body":body}]}}]
        })).await;
    }
    async fn publish(&self, project: &core::ProjectKey) -> core::CandidateReference {
        let status = self.status(project).await;
        let input = core::PublishDraft::new(
            project.clone(),
            status.epoch(),
            status.draft().unwrap(),
            status.accepted(),
            None,
        )
        .unwrap();
        let core::CommandResult::CandidatePublished(value) =
            self.core(project, core::Command::PublishDraft(input)).await
        else {
            panic!("publication");
        };
        value.candidate()
    }
    async fn checkout_review(&self, project: &core::ProjectKey) -> core::RoleAttemptPath {
        let reader = self
            .application
            .read_workspace(project.workspace())
            .await
            .unwrap();
        let core::NavigationResult::Status(status) = reader
            .navigate_core(core::NavigationQuery::Status(
                core::StatusQuery::new(project.clone(), None).unwrap(),
            ))
            .unwrap()
        else {
            panic!("status");
        };
        let core::StatusEntries::Actions(actions) = status.entries() else {
            panic!("actions");
        };
        let checkout = actions
            .iter()
            .find_map(|action| match action.next() {
                Some(core::ReadyAction::Checkout(request))
                    if action.action().canonical_name() == "planning_review" =>
                {
                    Some(request.clone())
                }
                _ => None,
            })
            .unwrap();
        reader.shutdown().await.unwrap();
        let core::CommandResult::RoleCheckedOut(value) = self
            .core(project, core::Command::CheckoutRole(checkout))
            .await
        else {
            panic!("checkout");
        };
        value.assignment().attempt()
    }
    pub async fn submit_review(
        &self,
        project: &core::ProjectKey,
        attempt: core::RoleAttemptPath,
        verdict: core::ReviewVerdict,
        findings: Vec<core::Finding>,
    ) {
        let status = self.status(project).await;
        let outcome =
            core::ReviewDecision::new(attempt, verdict, findings, &core::CoreLimits::default())
                .unwrap();
        let command = core::SubmitRole::new(
            project.clone(),
            status.epoch(),
            core::RoleSubmission::Review(outcome),
        )
        .unwrap();
        self.core(project, core::Command::SubmitRole(command)).await;
    }
    async fn accept(&self, project: &core::ProjectKey) {
        let candidate = self.publish(project).await;
        let attempt = self.checkout_review(project).await;
        self.submit_review(project, attempt, core::ReviewVerdict::Accepted, vec![])
            .await;
        let epoch = self.status(project).await.epoch();
        self.core(
            project,
            core::Command::ConfirmCandidate(
                core::ConfirmCandidate::new(project.clone(), epoch, candidate).unwrap(),
            ),
        )
        .await;
    }
    async fn create_project(&self) -> core::ProjectKey {
        let project = core::ProjectKey::new(
            core::WorkspaceName::new(WORKSPACE).unwrap(),
            "P01".parse().unwrap(),
        );
        self.input(&project, "create_project_draft", json!({"project":project,"guard":"absent","plan":planning("Native dashboard evidence")})).await;
        project
    }
    pub async fn seed_accepted_planning(&self) -> AcceptedPlanningSeed {
        let project = self.create_project().await;
        self.accept(&project).await;
        self.start_draft(&project).await;
        self.patch(
            &project,
            "P01/I03/S02/C02/T03",
            "Accepted second-version task. **Exact owner views** preserve evidence.",
        )
        .await;
        self.accept(&project).await;
        let epoch = self.status(&project).await.epoch();
        AcceptedPlanningSeed { project, epoch }
    }
    pub async fn seed_planning(&self) -> PlanningSeed {
        let accepted = self.seed_accepted_planning().await;
        let project = accepted.project;
        self.start_draft(&project).await;
        self.patch(
            &project,
            "P01",
            "Frozen candidate proposal. The reviewer must retain this exact body.",
        )
        .await;
        let candidate = self.publish(&project).await;
        let frozen_attempt = self.checkout_review(&project).await;
        self.patch(
            &project,
            "P01",
            "Newer mutable draft. This must never replace the frozen review or accepted document.",
        )
        .await;
        let other = core::ProjectKey::new(
            core::WorkspaceName::new(OTHER_WORKSPACE).unwrap(),
            "P01".parse().unwrap(),
        );
        self.input(
            &other,
            "create_project_draft",
            json!({"project":other,"guard":"absent","plan":planning("Other workspace identity")}),
        )
        .await;
        self.accept(&other).await;

        let epoch = self.status(&project).await.epoch();
        PlanningSeed {
            project,
            epoch,
            candidate,
            frozen_attempt,
        }
    }

    async fn create_ledger(
        &self,
        project: &core::ProjectKey,
    ) -> (ledger::LedgerRevisionPath, ledger::WorkspaceGuard) {
        let reader = self
            .application
            .read_workspace(project.workspace())
            .await
            .unwrap();
        let query = ledger::LedgerDirectoryQuery::new(
            ledger::WorkspaceName::new(WORKSPACE).unwrap(),
            None,
            ledger::NavigationPageSize::default(),
        )
        .unwrap();
        let ledger::NavigationResult::Directory(directory) = reader
            .navigate_ledger(ledger::NavigationQuery::Directory(query))
            .unwrap()
        else {
            panic!("ledger directory");
        };
        reader.shutdown().await.unwrap();
        let definition = serde_json::from_value(definition()).unwrap();
        let ledger::CommandResult::LedgerCreated { ledger, guard } = self
            .application
            .command_ledger(
                project.workspace(),
                ledger::Command::CreateLedger(ledger::CreateLedger::new(
                    directory.guard().clone(),
                    definition,
                )),
            )
            .await
            .unwrap()
        else {
            panic!("ledger created");
        };
        let mutations = (0..388)
            .map(|index| ledger::DefectMutation::Create {
                row: serde_json::from_value(row(index)).unwrap(),
            })
            .collect();
        let batch = ledger::ApplyLedgerBatch::new(guard, ledger, None, mutations).unwrap();
        let ledger::CommandResult::BatchApplied { ledger, guard, .. } = self
            .application
            .command_ledger(
                project.workspace(),
                ledger::Command::ApplyLedgerBatch(batch),
            )
            .await
            .unwrap()
        else {
            panic!("ledger batch");
        };
        (ledger, guard)
    }
    pub async fn seed_ledger(&self) -> LedgerSeed {
        let project = self.create_project().await;
        let (ledger, ledger_guard) = self.create_ledger(&project).await;
        let epoch = self.status(&project).await.epoch();
        LedgerSeed {
            project,
            epoch,
            ledger,
            ledger_guard,
        }
    }
    pub async fn seed(&self) -> Seed {
        let planning = self.seed_planning().await;
        let (ledger, ledger_guard) = self.create_ledger(&planning.project).await;
        Seed {
            project: planning.project,
            epoch: planning.epoch,
            candidate: planning.candidate,
            frozen_attempt: planning.frozen_attempt,
            ledger,
            ledger_guard,
        }
    }
    pub async fn shutdown(self) {}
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
        ("P01/I03/S02/C02/T03", "Owner document mapping"),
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
