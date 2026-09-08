use std::path::Path;

use pisct_host::Application;
use pisct_ledger as ledger;
use serde_json::json;

pub const WORKSPACE: &str = "dashboard-ledger";

pub struct Fixture {
    pub application: Application,
    pub workspace: ledger::WorkspaceName,
}

pub struct LedgerSeed {
    pub ledger: ledger::LedgerRevisionPath,
    pub guard: ledger::WorkspaceGuard,
}

impl Fixture {
    pub async fn start(registry: &Path) -> Self {
        let application = Application::from_environment(Some(registry)).unwrap();
        let workspace = ledger::WorkspaceName::new(WORKSPACE).unwrap();
        let directory = application.list_workspaces().await.unwrap();
        if directory.workspace(&workspace).is_err() {
            application
                .create_workspace(workspace.clone(), None, directory.revision())
                .await
                .unwrap();
        }
        Self {
            application,
            workspace,
        }
    }

    pub async fn seed_ledger(&self) -> LedgerSeed {
        let reader = self
            .application
            .read_workspace(&self.workspace)
            .await
            .unwrap();
        let query = ledger::LedgerDirectoryQuery::new(
            self.workspace.clone(),
            None,
            ledger::NavigationPageSize::default(),
        )
        .unwrap();
        let ledger::NavigationResult::Directory(directory) = reader
            .navigate_ledger(ledger::NavigationQuery::Directory(query))
            .unwrap()
        else {
            panic!("ledger directory")
        };
        reader.shutdown().await.unwrap();
        let ledger::CommandResult::LedgerCreated { ledger, guard } = self
            .application
            .command_ledger(
                &self.workspace,
                ledger::Command::CreateLedger(ledger::CreateLedger::new(
                    directory.guard().clone(),
                    definition(),
                )),
            )
            .await
            .unwrap()
        else {
            panic!("created ledger")
        };
        let rows = (1..=40)
            .map(|index| ledger::DefectMutation::Create { row: row(index) })
            .collect();
        let batch = ledger::ApplyLedgerBatch::new(guard, ledger, None, rows).unwrap();
        let ledger::CommandResult::BatchApplied { ledger, guard, .. } = self
            .application
            .command_ledger(&self.workspace, ledger::Command::ApplyLedgerBatch(batch))
            .await
            .unwrap()
        else {
            panic!("applied ledger rows")
        };
        LedgerSeed { ledger, guard }
    }

    #[cfg(test)]
    pub async fn append_row(&self, seed: LedgerSeed, index: usize) -> LedgerSeed {
        let batch = ledger::ApplyLedgerBatch::new(
            seed.guard,
            seed.ledger,
            None,
            vec![ledger::DefectMutation::Create { row: row(index) }],
        )
        .unwrap();
        let ledger::CommandResult::BatchApplied { ledger, guard, .. } = self
            .application
            .command_ledger(&self.workspace, ledger::Command::ApplyLedgerBatch(batch))
            .await
            .unwrap()
        else {
            panic!("appended ledger row")
        };
        LedgerSeed { ledger, guard }
    }
}

fn definition() -> ledger::LedgerDefinition {
    serde_json::from_value(json!({"title":"Ledger dashboard fixture","schema":[
        {"key":"summary","label":"Summary","column_type":{"kind":"text"},"required":true},
        {"key":"detail","label":"Detail","column_type":{"kind":"text"},"required":true},
        {"key":"state","label":"State","column_type":{"kind":"choice","options":["open","closed"]},"required":true}
    ]}))
    .unwrap()
}

fn row(index: usize) -> ledger::DefectRow {
    serde_json::from_value(json!([
        {"key":"detail","value":{"kind":"text","value":format!("first line {index}\nsecond line {index}")}},
        {"key":"state","value":{"kind":"choice","value":if index.is_multiple_of(2) { "open" } else { "closed" }}},
        {"key":"summary","value":{"kind":"text","value":format!("Row {index:02}")}}
    ]))
    .unwrap()
}
