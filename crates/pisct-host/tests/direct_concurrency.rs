//! Application/owner acceptance with real independent invocations. The explicit
//! owner preparation below makes the cross-domain race deterministic without a
//! production test hook or a hidden application-wide lock.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command as ProcessCommand, Stdio},
    time::{Duration, Instant},
};

use pisct_core::{
    ActionKind, ActionTarget, AttemptNumber, CheckoutRole, Command, CommandResult, CoreConfig,
    CoreLimits, CoreReader, CreateProjectDraft, DraftEntity, DraftPlan, Heading,
    HostExecutionContext, PlanningDocument, ProjectKey, PublishDraft, Query, QueryResult,
    WorkspaceName, WorkspaceQuiescenceQuery,
};
use pisct_db::{Database, ReadDatabase};
use pisct_git::{GitLimits, GitRuntime};
use pisct_host::{Application, ErrorKind, Registry};
use pisct_ledger::{LedgerConfig, LedgerOwner, LedgerReader};

const CHILD_DIRECTORY: &str = "PISCT_HOST_CONCURRENCY_DIRECTORY";
const CHILD_MODE: &str = "PISCT_HOST_CONCURRENCY_MODE";
const WAIT_LIMIT: Duration = Duration::from_secs(30);

fn name() -> WorkspaceName {
    WorkspaceName::new("alpha").unwrap()
}

fn application(directory: &Path) -> Application {
    Application::new(Registry::new(directory.join("registry.db")).unwrap())
}

struct OwnedChild(Option<Child>);

impl OwnedChild {
    fn spawn(directory: &Path, mode: &str) -> Self {
        Self(Some(
            ProcessCommand::new(std::env::current_exe().unwrap())
                .args(["--exact", "application_child", "--ignored", "--nocapture"])
                .env(CHILD_DIRECTORY, directory)
                .env(CHILD_MODE, mode)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ))
    }

    fn finish(mut self) {
        let deadline = Instant::now() + WAIT_LIMIT;
        while self.0.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "owned application child timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = self.0.take().unwrap().wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "application helper failed: {output:?}"
        );
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            child.wait().expect("reap only this fixture's process");
        }
    }
}

fn publish(path: &Path, bytes: impl AsRef<[u8]>) {
    let stage = path.with_extension("stage");
    fs::write(&stage, bytes).unwrap();
    fs::rename(stage, path).unwrap();
}

fn await_file(path: &Path) {
    let deadline = Instant::now() + WAIT_LIMIT;
    while !path.is_file() {
        assert!(
            Instant::now() < deadline,
            "test barrier timed out: {path:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

async fn publish_project(application: &Application) -> Command {
    let project = ProjectKey::new(name(), "P01".parse().unwrap());
    let path = "P01".parse().unwrap();
    let document = PlanningDocument::new(
        Heading::new("Concurrent authority").unwrap(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .unwrap();
    let draft = DraftPlan::new(
        project.project(),
        vec![DraftEntity::new(path, document)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &CoreLimits::default(),
    )
    .unwrap();
    let CommandResult::DraftCurrent(current) = application
        .command_core(
            &name(),
            HostExecutionContext::Coordinator,
            Command::CreateProjectDraft(CreateProjectDraft::new(project.clone(), draft).unwrap()),
        )
        .await
        .unwrap()
    else {
        panic!("draft creation result")
    };
    let CommandResult::CandidatePublished(published) = application
        .command_core(
            &name(),
            HostExecutionContext::Coordinator,
            Command::PublishDraft(
                PublishDraft::new(
                    project.clone(),
                    current.epoch(),
                    current.draft(),
                    None,
                    None,
                )
                .unwrap(),
            ),
        )
        .await
        .unwrap()
    else {
        panic!("candidate publication result")
    };
    Command::CheckoutRole(
        CheckoutRole::new(
            project,
            published.epoch(),
            ActionKind::PlanningReview,
            ActionTarget::Candidate(published.candidate()),
            AttemptNumber::INITIAL,
        )
        .unwrap(),
    )
}

async fn create_ledger(application: &Application) -> pisct_ledger::LedgerRevisionPath {
    let workspace = pisct_ledger::WorkspaceName::new("alpha").unwrap();
    let read = application.read_workspace(&name()).await.unwrap();
    let pisct_ledger::QueryResult::Workspace(view) = read
        .query_ledger(pisct_ledger::Query::Workspace(workspace))
        .unwrap()
    else {
        panic!("workspace result")
    };
    read.shutdown().await.unwrap();
    let definition = pisct_ledger::LedgerDefinition::new(
        pisct_ledger::LedgerTitle::new("Preserved ledger").unwrap(),
        pisct_ledger::LedgerSchema::new(vec![pisct_ledger::Column::new(
            pisct_ledger::ColumnKey::new("title").unwrap(),
            pisct_ledger::ColumnLabel::new("Title").unwrap(),
            pisct_ledger::ColumnType::Text,
            true,
        )])
        .unwrap(),
    );
    let pisct_ledger::CommandResult::LedgerCreated { ledger, .. } = application
        .command_ledger(
            &name(),
            pisct_ledger::Command::CreateLedger(pisct_ledger::CreateLedger::new(
                view.guard().clone(),
                definition,
            )),
        )
        .await
        .unwrap()
    else {
        panic!("ledger creation result")
    };
    ledger
}

#[tokio::test]
async fn role_checkout_invalidates_same_snapshot_ledger_purge_without_partial_retraction() {
    let directory = tempfile::tempdir().unwrap();
    let application = application(directory.path());
    let registered = application
        .create_workspace(name(), None, None)
        .await
        .unwrap();
    let database_path = registered.workspace(&name()).unwrap().database();
    let checkout = publish_project(&application).await;
    let ledger = create_ledger(&application).await;
    let database = Database::open_existing(database_path).await.unwrap();
    let preparation = database.prepare().await.unwrap();
    let before_revision = preparation.snapshot().revision();
    let git = GitRuntime::new(GitLimits::default()).unwrap();
    let mut core =
        CoreReader::from_snapshot(preparation.snapshot(), git, CoreConfig::default()).unwrap();
    let QueryResult::WorkspaceQuiescence(quiet) = core
        .query(Query::WorkspaceQuiescence(WorkspaceQuiescenceQuery::new(
            name(),
        )))
        .await
        .unwrap()
    else {
        panic!("quiescence result")
    };
    assert!(quiet.is_quiescent());
    let reader =
        LedgerReader::from_snapshot(preparation.snapshot(), LedgerConfig::default()).unwrap();
    let target = pisct_ledger::PurgeTarget::Ledger(ledger.path().clone());
    let pisct_ledger::QueryResult::PurgePreview(preview) = reader
        .query(pisct_ledger::Query::PurgePreview(target.clone()))
        .unwrap()
    else {
        panic!("purge preview")
    };
    let purge = pisct_ledger::Command::Purge(pisct_ledger::PurgeLedger::new(
        preview.guard().clone(),
        target,
    ));
    let owner =
        LedgerOwner::open_prepared(database.clone(), preparation, LedgerConfig::default()).unwrap();
    core.shutdown().await.unwrap();

    // A separate application process commits AFTER the exact quiescence check
    // and BEFORE the checked preparation reaches its short commit transaction.
    publish(
        &directory.path().join("checkout.json"),
        serde_json::to_vec(&checkout).unwrap(),
    );
    OwnedChild::spawn(directory.path(), "checkout").finish();
    let after_checkout = database.snapshot().await.unwrap();
    assert_eq!(after_checkout.revision().get(), before_revision.get() + 1);

    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let (closed, result) = tokio::join!(owner.run(), async {
        let result = handle.command(purge.clone()).await;
        shutdown.request();
        result
    });
    closed.unwrap();
    assert_eq!(result.unwrap_err().kind(), pisct_ledger::ErrorKind::Stale);
    let after_rejection = database.snapshot().await.unwrap();
    assert_eq!(after_rejection.revision(), after_checkout.revision());
    assert_eq!(after_rejection.input_facts(), after_checkout.input_facts());
    let fresh = LedgerReader::from_snapshot(&after_rejection, LedgerConfig::default()).unwrap();
    let after_view = fresh
        .query(pisct_ledger::Query::Ledger(pisct_ledger::LedgerQuery::new(
            ledger.path().clone(),
            None,
        )))
        .unwrap();
    let before_view = reader
        .query(pisct_ledger::Query::Ledger(pisct_ledger::LedgerQuery::new(
            ledger.path().clone(),
            None,
        )))
        .unwrap();
    assert_eq!(
        after_view, before_view,
        "ledger documents and current pointers are untouched"
    );

    // An unchanged fresh application invocation cannot reuse the old quiescence
    // decision even though its ledger-domain guard itself remains current.
    let rejected = application
        .command_ledger(&name(), purge)
        .await
        .unwrap_err();
    assert_eq!(rejected.kind(), ErrorKind::Conflict);
    let mut read = application.read_workspace(&name()).await.unwrap();
    let QueryResult::WorkspaceQuiescence(owners) = read
        .query_core(Query::WorkspaceQuiescence(WorkspaceQuiescenceQuery::new(
            name(),
        )))
        .await
        .unwrap()
    else {
        panic!("quiescence result")
    };
    assert!(
        !owners.is_quiescent(),
        "winning review checkout remains live"
    );
    read.shutdown().await.unwrap();
}

#[tokio::test]
async fn concurrent_registration_keeps_one_guarded_directory_and_recovers_the_loser() {
    let directory = tempfile::tempdir().unwrap();
    let first = OwnedChild::spawn(directory.path(), "create-alpha");
    let second = OwnedChild::spawn(directory.path(), "create-beta");
    await_file(&directory.path().join("create-alpha.ready"));
    await_file(&directory.path().join("create-beta.ready"));
    publish(
        &directory.path().join("registration.go"),
        b"begin explicit invocations",
    );
    first.finish();
    second.finish();
    let application = application(directory.path());
    let current = application.list_workspaces().await.unwrap();
    assert_eq!(
        current.workspaces().len(),
        1,
        "same expected revision cannot publish two changes"
    );
    assert_eq!(current.revision().unwrap().get(), 1);
    let missing = if current.workspaces()[0].name().as_str() == "alpha" {
        "beta"
    } else {
        "alpha"
    };
    let missing = WorkspaceName::new(missing).unwrap();
    let path = application.registry().default_workspace_path(&missing);
    let before = match ReadDatabase::open(&path).await {
        Ok(database) => Some(database.snapshot().await.unwrap().revision()),
        Err(_) => None,
    };
    let recovered = application
        .create_workspace(missing.clone(), None, current.revision())
        .await
        .unwrap();
    assert_eq!(recovered.workspaces().len(), 2);
    assert_eq!(recovered.revision().unwrap().get(), 2);
    if let Some(before) = before {
        let after = ReadDatabase::open(&path)
            .await
            .unwrap()
            .snapshot()
            .await
            .unwrap();
        assert_eq!(
            after.revision(),
            before,
            "fully initialized loser is not reset on retry"
        );
    }
    for workspace in recovered.workspaces() {
        application
            .read_workspace(workspace.name())
            .await
            .unwrap()
            .shutdown()
            .await
            .unwrap();
    }
    let preserved = recovered
        .workspace(&name())
        .unwrap()
        .database()
        .to_path_buf();
    let mismatch = application
        .register_workspace(
            WorkspaceName::new("gamma").unwrap(),
            preserved,
            recovered.revision(),
        )
        .await
        .unwrap_err();
    assert_eq!(mismatch.kind(), ErrorKind::InvalidInput);
    assert_eq!(application.list_workspaces().await.unwrap(), recovered);
}

#[test]
#[ignore = "invoked only by the exact owning concurrency test"]
fn application_child() {
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap());
    let mode = std::env::var(CHILD_MODE).unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let application = application(&directory);
        if mode == "checkout" {
            let command =
                serde_json::from_slice(&fs::read(directory.join("checkout.json")).unwrap())
                    .unwrap();
            let result = application
                .command_core(&name(), HostExecutionContext::Coordinator, command)
                .await
                .unwrap();
            assert!(matches!(result, CommandResult::RoleCheckedOut(_)));
        } else {
            let workspace = WorkspaceName::new(mode.strip_prefix("create-").unwrap()).unwrap();
            publish(&directory.join(format!("{mode}.ready")), b"ready");
            await_file(&directory.join("registration.go"));
            match application.create_workspace(workspace, None, None).await {
                Ok(_) => {}
                Err(error) => assert!(
                    matches!(error.kind(), ErrorKind::Stale | ErrorKind::Contention),
                    "unexpected concurrent creation failure: {error}"
                ),
            }
        }
    });
}
