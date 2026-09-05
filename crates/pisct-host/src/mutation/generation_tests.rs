//! Exact admission and shutdown ownership, without timing-based filesystem races.

use std::{future::Future, path::Path, task::Poll};

use pisct_core::*;
use serde_json::json;

use super::{MutationFailure, MutationOwner, Request};
use crate::generation::{GenerationFailure, GenerationRequest};

struct Fixture {
    directory: tempfile::TempDir,
    core: CoreHandle,
    core_shutdown: CoreShutdown,
    ledger_shutdown: pisct_ledger::LedgerShutdown,
    core_task: tokio::task::JoinHandle<pisct_core::Result<ServeExit>>,
    ledger_task: tokio::task::JoinHandle<pisct_ledger::Result<pisct_ledger::ServeExit>>,
    mutations: MutationOwner,
    request: GenerationRequest,
}

fn git(root: &Path, arguments: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn command(handle: &CoreHandle, command: Command) -> CommandResult {
    handle
        .command_in(HostExecutionContext::Coordinator, command)
        .await
        .unwrap()
}

impl Fixture {
    async fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repository");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("source.txt"), "untouched\n").unwrap();
        git(&root, &["add", "source.txt"]);
        git(&root, &["commit", "-qm", "fixture"]);
        let root = root.canonicalize().unwrap();
        let db = pisct_db::Database::open(directory.path().join("state.db"))
            .await
            .unwrap();
        let ledger =
            pisct_ledger::LedgerOwner::open(db.clone(), pisct_ledger::LedgerConfig::default())
                .await
                .unwrap();
        let owner = CoreOwner::open(
            db,
            pisct_git::GitRuntime::new(pisct_git::GitLimits::default()).unwrap(),
            CoreConfig::default(),
        )
        .await
        .unwrap();
        let core = owner.handle();
        let core_shutdown = owner.shutdown();
        let ledger_shutdown = ledger.shutdown();
        let mutations = MutationOwner::new(core.clone(), ledger.handle(), 1);
        let core_task = tokio::spawn(owner.run());
        let ledger_task = tokio::spawn(ledger.run());
        let project = ProjectKey::new(
            WorkspaceName::new("draining").unwrap(),
            "P01".parse().unwrap(),
        );
        let repository = RepositoryName::new("source").unwrap();
        let QueryResult::RepositoryPreview(preview) = core
            .query(Query::RepositoryPreview(
                RepositoryPreviewQuery::new(
                    RepositoryKey::new(project.workspace().clone(), repository.clone()),
                    root.clone(),
                )
                .unwrap(),
            ))
            .await
            .unwrap()
        else {
            panic!("preview")
        };
        let CommandResult::RepositoryConfirmed(attachment) = command(
            &core,
            Command::ConfirmRepository(ConfirmRepository::new(preview, root).unwrap()),
        )
        .await
        else {
            panic!("attachment")
        };
        let plan: DraftPlan = serde_json::from_value(json!({
            "project":"P01","entities":[{"path":"P01","git_scopes":[],"document":{
                "title":"Drained output","sections":[{"heading":"Intent","body":"Complete admitted work.","children":[]}]
            }}],"dependencies":[],"references":[],"lineage":[]
        })).unwrap();
        let CommandResult::DraftCurrent(draft) = command(
            &core,
            Command::CreateProjectDraft(CreateProjectDraft::new(project.clone(), plan).unwrap()),
        )
        .await
        else {
            panic!("draft")
        };
        let CommandResult::CandidatePublished(candidate) = command(
            &core,
            Command::PublishDraft(
                PublishDraft::new(project.clone(), draft.epoch(), draft.draft(), None, None)
                    .unwrap(),
            ),
        )
        .await
        else {
            panic!("candidate")
        };
        let CommandResult::RoleCheckedOut(role) = command(
            &core,
            Command::CheckoutRole(
                CheckoutRole::new(
                    project.clone(),
                    candidate.epoch(),
                    ActionKind::PlanningReview,
                    ActionTarget::Candidate(candidate.candidate()),
                    AttemptNumber::INITIAL,
                )
                .unwrap(),
            ),
        )
        .await
        else {
            panic!("review")
        };
        let decision = ReviewDecision::new(
            role.assignment().attempt(),
            ReviewVerdict::Accepted,
            vec![],
            &CoreLimits::default(),
        )
        .unwrap();
        let CommandResult::RoleSubmitted(review) = core
            .command_in(
                HostExecutionContext::role(project.clone(), role.assignment().attempt()).unwrap(),
                Command::SubmitRole(
                    SubmitRole::new(
                        project.clone(),
                        role.epoch(),
                        RoleSubmission::Review(decision),
                    )
                    .unwrap(),
                ),
            )
            .await
            .unwrap()
        else {
            panic!("review outcome")
        };
        let CommandResult::CandidateConfirmed(accepted) = command(
            &core,
            Command::ConfirmCandidate(
                ConfirmCandidate::new(project.clone(), review.epoch(), candidate.candidate())
                    .unwrap(),
            ),
        )
        .await
        else {
            panic!("accepted")
        };
        let request = serde_json::from_value(json!({"project":project,"epoch":accepted.epoch(),"repository":repository,"repository_revision":attachment.attachment().current_revision()})).unwrap();
        Self {
            directory,
            core,
            core_shutdown,
            ledger_shutdown,
            core_task,
            ledger_task,
            mutations,
            request,
        }
    }

    fn destination(&self) -> std::path::PathBuf {
        self.directory
            .path()
            .join("repository/plans/draining/P01.md")
    }
}

#[tokio::test]
async fn admitted_generation_survives_lost_waiter_and_shutdown_but_unadmitted_work_does_not() {
    let fixture = Fixture::new().await;
    let path = fixture.destination();
    let before = fixture
        .core
        .query(Query::Project(ProjectQuery::new(
            fixture.request.project().clone(),
        )))
        .await
        .unwrap();
    let handle = fixture.mutations.handle();
    let shutdown = fixture.mutations.shutdown();
    let (response, receiver) = tokio::sync::oneshot::channel();
    // Exact successful admission, before the consumer is allowed to run.
    handle
        .admit(Request::Generate {
            request: fixture.request.clone(),
            response,
        })
        .await
        .unwrap();
    drop(receiver); // Lost response/cancelled MCP invocation after admission.
    let mut waiting = Box::pin(handle.generate(fixture.request.clone()));
    let polled = std::future::poll_fn(|context| Poll::Ready(waiting.as_mut().poll(context))).await;
    assert!(
        polled.is_pending(),
        "capacity one prevents second admission"
    );
    drop(waiting); // Cancellation while waiting for capacity admits nothing.
    shutdown.request();
    assert!(matches!(
        handle.generate(fixture.request.clone()).await,
        Err(MutationFailure::Shutdown)
    ));
    fixture.mutations.run().await;
    let bytes = std::fs::read_to_string(&path).unwrap();
    assert!(bytes.contains("# Drained output\n"));
    assert!(bytes.contains("Complete admitted work."));
    assert_eq!(
        std::fs::read_to_string(fixture.directory.path().join("repository/source.txt")).unwrap(),
        "untouched\n"
    );
    assert_eq!(
        fixture
            .core
            .query(Query::Project(ProjectQuery::new(
                fixture.request.project().clone()
            )))
            .await
            .unwrap(),
        before
    );
    fixture.core_shutdown.cancel();
    fixture.ledger_shutdown.request();
    fixture.core_task.await.unwrap().unwrap();
    fixture.ledger_task.await.unwrap().unwrap();
}

#[tokio::test]
async fn output_limit_fails_before_directories_or_replacement_and_leaves_retry_current() {
    let fixture = Fixture::new().await;
    let destination = fixture.destination();
    let mutations = fixture.mutations.with_generation_limits(
        GenerationSnapshotLimit::default(),
        pisct_generation::GenerationLimits::new(1).unwrap(),
    );
    let handle = mutations.handle();
    let shutdown = mutations.shutdown();
    let serving = tokio::spawn(mutations.run());
    let result = handle.generate(fixture.request.clone()).await;
    assert!(
        matches!(result, Err(MutationFailure::Generation(GenerationFailure::Render(error))) if error.kind() == pisct_generation::GenerationErrorKind::OutputLimit)
    );
    assert!(!destination.parent().unwrap().exists());
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, "preserve local output\n").unwrap();
    let result = handle.generate(fixture.request).await;
    assert!(matches!(
        result,
        Err(MutationFailure::Generation(GenerationFailure::Render(_)))
    ));
    assert_eq!(
        std::fs::read_to_string(destination).unwrap(),
        "preserve local output\n"
    );
    shutdown.request();
    serving.await.unwrap();
    fixture.core_shutdown.cancel();
    fixture.ledger_shutdown.request();
    fixture.core_task.await.unwrap().unwrap();
    fixture.ledger_task.await.unwrap().unwrap();
}
