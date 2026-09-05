//! Public owner-produced inputs and independently authored Markdown expectations.

use pisct_core::{
    ActionKind, ActionTarget, AttemptNumber, CheckoutRole, Command, CommandResult,
    ConfirmCandidate, ConfirmRepository, CoreConfig, CoreHandle, CoreLimits, CoreOwner,
    CreateProjectDraft, DocumentSection, DraftDependency, DraftEntity, DraftPlan, DraftReference,
    GenerationSnapshot, GenerationSnapshotLimit, GenerationSnapshotQuery, GitScope, GitSelector,
    Heading, HostExecutionContext, MarkdownBody, PlanningDocument, ProjectEpoch, ProjectKey,
    PublishDraft, Query, QueryResult, ReferenceName, RepositoryKey, RepositoryName,
    RepositoryPreviewQuery, RepositoryRevision, ReviewDecision, ReviewVerdict, RoleSubmission,
    SubmitRole, WorkspaceName,
};
use pisct_generation::{GenerationErrorKind, GenerationLimits, render};

struct Fixture {
    directory: tempfile::TempDir,
    handle: CoreHandle,
    serving: tokio::task::JoinHandle<pisct_core::Result<pisct_core::ServeExit>>,
    project: ProjectKey,
    epoch: ProjectEpoch,
    repository: RepositoryName,
    attachment: RepositoryRevision,
}

fn git(root: &std::path::Path, arguments: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .expect("owned Git fixture command");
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

fn plan() -> DraftPlan {
    plan_with_body("Find notes locally.")
}

fn plan_with_body(project_body: &str) -> DraftPlan {
    let rows = [
        ("P07", "Offline Notes Search", "Objectives", project_body),
        ("P07/I03", "Build the Index", "Outcome", "An offline index."),
        (
            "P07/I03/S02",
            "Indexing Sequence",
            "Order",
            "Dependencies define eligibility.",
        ),
        (
            "P07/I03/S02/C04",
            "Read Notes",
            "Boundary",
            "Discover and extract.",
        ),
        (
            "P07/I03/S02/C04/T02",
            "Discover Files",
            "Acceptance",
            "List Markdown files.",
        ),
        (
            "P07/I03/S02/C04/T10",
            "Extract Content",
            "Acceptance",
            "Preserve searchable text.",
        ),
        (
            "P07/I03/S02/C09",
            "Search Notes",
            "Boundary",
            "Query the completed index.",
        ),
        (
            "P07/I03/S02/C09/T01",
            "Query Index",
            "Acceptance",
            "Return matching notes.",
        ),
    ];
    let entities = rows
        .into_iter()
        .map(|(path, title, heading, body)| {
            let document = PlanningDocument::new(
                Heading::new(title).unwrap(),
                vec![DocumentSection::new(
                    Heading::new(heading).unwrap(),
                    MarkdownBody::new(body).unwrap(),
                    vec![],
                )],
                &CoreLimits::default(),
            )
            .unwrap();
            if path == "P07/I03/S02/C04/T02" {
                DraftEntity::scoped(
                    path.parse().unwrap(),
                    document,
                    vec![GitScope::new(
                        RepositoryName::new("source").unwrap(),
                        GitSelector::Exact(pisct_git::RepoPath::parse("tracked.md").unwrap()),
                    )],
                )
                .unwrap()
            } else {
                DraftEntity::new(path.parse().unwrap(), document)
            }
        })
        .collect();
    DraftPlan::new(
        "P07".parse().unwrap(),
        entities,
        vec![
            DraftDependency::new(
                "P07/I03/S02/C04".parse().unwrap(),
                "P07/I03/S02/C09".parse().unwrap(),
            )
            .unwrap(),
            DraftDependency::new(
                "P07/I03/S02/C04/T02".parse().unwrap(),
                "P07/I03/S02/C04/T10".parse().unwrap(),
            )
            .unwrap(),
        ],
        vec![
            DraftReference::new(
                ReferenceName::new("goal").unwrap(),
                "P07".parse().unwrap(),
                "1".parse().unwrap(),
            ),
            DraftReference::new(
                ReferenceName::new("objective").unwrap(),
                "P07".parse().unwrap(),
                "1".parse().unwrap(),
            ),
        ],
        vec![],
        &CoreLimits::default(),
    )
    .unwrap()
}

impl Fixture {
    async fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let repository_root = directory.path().join("repository");
        std::fs::create_dir(&repository_root).unwrap();
        git(&repository_root, &["init", "-q"]);
        std::fs::write(repository_root.join("tracked.md"), "# Notes\n").unwrap();
        git(&repository_root, &["add", "tracked.md"]);
        git(
            &repository_root,
            &[
                "-c",
                "user.name=Generation Fixture",
                "-c",
                "user.email=generation@example.invalid",
                "commit",
                "-qm",
                "fixture",
            ],
        );
        let database = pisct_db::Database::open(directory.path().join("state.db"))
            .await
            .unwrap();
        let owner = CoreOwner::open(
            database,
            pisct_git::GitRuntime::new(pisct_git::GitLimits::default()).unwrap(),
            CoreConfig::default(),
        )
        .await
        .unwrap();
        let handle = owner.handle();
        let serving = tokio::spawn(owner.run());
        let project = ProjectKey::new(WorkspaceName::new("notes").unwrap(), "P07".parse().unwrap());
        let repository = RepositoryName::new("source").unwrap();
        let root = std::fs::canonicalize(&repository_root).unwrap();
        let QueryResult::RepositoryPreview(preview) = handle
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
            panic!("repository preview");
        };
        let CommandResult::RepositoryConfirmed(attached) = command(
            &handle,
            Command::ConfirmRepository(ConfirmRepository::new(preview, root).unwrap()),
        )
        .await
        else {
            panic!("attachment");
        };
        let CommandResult::DraftCurrent(draft) = command(
            &handle,
            Command::CreateProjectDraft(CreateProjectDraft::new(project.clone(), plan()).unwrap()),
        )
        .await
        else {
            panic!("draft");
        };
        let accepted = accept_draft(&handle, &project, draft, None).await;
        Self {
            directory,
            handle,
            serving,
            project,
            epoch: accepted.epoch(),
            repository,
            attachment: attached.attachment().current_revision(),
        }
    }

    async fn snapshot(&self) -> GenerationSnapshot {
        self.handle
            .generation_snapshot(GenerationSnapshotQuery::new(
                self.project.clone(),
                self.epoch,
                self.repository.clone(),
                self.attachment,
                GenerationSnapshotLimit::default(),
            ))
            .await
            .unwrap()
    }

    async fn close(self) -> tempfile::TempDir {
        self.handle.shutdown().cancel();
        self.serving.await.unwrap().unwrap();
        self.directory
    }
}

async fn accept_draft(
    handle: &CoreHandle,
    project: &ProjectKey,
    draft: pisct_core::DraftCurrent,
    accepted: Option<pisct_core::ProjectRevision>,
) -> pisct_core::CandidateConfirmed {
    let CommandResult::CandidatePublished(candidate) = command(
        handle,
        Command::PublishDraft(
            PublishDraft::new(
                project.clone(),
                draft.epoch(),
                draft.draft(),
                accepted,
                None,
            )
            .unwrap(),
        ),
    )
    .await
    else {
        panic!("publication");
    };
    let CommandResult::RoleCheckedOut(role) = command(
        handle,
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
        panic!("review");
    };
    assert_eq!(
        role.assignment().attempt().revision().path(),
        project.project().into()
    );
    assert_eq!(
        role.assignment().attempt().revision().version().get(),
        candidate.candidate().revision().get(),
        "replanning reviews belong to the newly published project version",
    );
    assert_eq!(
        role.assignment().attempt().attempt(),
        AttemptNumber::INITIAL
    );
    let decision = ReviewDecision::new(
        role.assignment().attempt(),
        ReviewVerdict::Accepted,
        vec![],
        &CoreLimits::default(),
    )
    .unwrap();
    let CommandResult::RoleSubmitted(review) = handle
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
        panic!("review submission");
    };
    let CommandResult::CandidateConfirmed(accepted) = command(
        handle,
        Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), review.epoch(), candidate.candidate()).unwrap(),
        ),
    )
    .await
    else {
        panic!("confirmation");
    };
    accepted
}

#[tokio::test]
async fn accepted_tree_matches_independent_fixture_and_remains_byte_identical_after_restart() {
    let fixture = Fixture::new().await;
    let snapshot = fixture.snapshot().await;
    let rendered = render(snapshot.planning(), &GenerationLimits::default()).unwrap();
    assert_eq!(rendered.as_str(), include_str!("fixtures/project.md"));
    assert_eq!(rendered.document_count(), 8);
    assert_eq!(rendered.byte_count(), rendered.as_str().len());
    assert_eq!(
        render(snapshot.planning(), &GenerationLimits::default()).unwrap(),
        rendered
    );
    let snapshot_again = fixture.snapshot().await;
    assert_eq!(
        snapshot, snapshot_again,
        "rendering has no authority mutation"
    );
    let directory = fixture.close().await;
    let database = pisct_db::Database::open(directory.path().join("state.db"))
        .await
        .unwrap();
    let owner = CoreOwner::open(
        database,
        pisct_git::GitRuntime::new(pisct_git::GitLimits::default()).unwrap(),
        CoreConfig::default(),
    )
    .await
    .unwrap();
    let handle = owner.handle();
    let serving = tokio::spawn(owner.run());
    let restarted = handle
        .generation_snapshot(GenerationSnapshotQuery::new(
            snapshot.planning().project().clone(),
            snapshot.planning().epoch(),
            snapshot.repository().repository().repository().clone(),
            snapshot.repository().revision(),
            GenerationSnapshotLimit::default(),
        ))
        .await
        .unwrap();
    let reopened = render(restarted.planning(), &GenerationLimits::default()).unwrap();
    handle.shutdown().cancel();
    serving.await.unwrap().unwrap();
    assert_eq!(reopened, rendered);
}

#[tokio::test]
async fn complete_output_accepts_exact_byte_limit_and_rejects_one_less() {
    let fixture = Fixture::new().await;
    let snapshot = fixture.snapshot().await;
    let rendered = render(snapshot.planning(), &GenerationLimits::default()).unwrap();
    let exact = render(
        snapshot.planning(),
        &GenerationLimits::new(rendered.byte_count()).unwrap(),
    )
    .unwrap();
    let error = render(
        snapshot.planning(),
        &GenerationLimits::new(rendered.byte_count() - 1).unwrap(),
    )
    .unwrap_err();
    fixture.close().await;
    assert_eq!(exact, rendered);
    assert_eq!(error.kind(), GenerationErrorKind::OutputLimit);
}

#[tokio::test]
async fn replacing_project_preserves_child_versions_and_excludes_unaccepted_draft_content() {
    let mut fixture = Fixture::new().await;
    let initial = fixture.snapshot().await;
    let expected = render(initial.planning(), &GenerationLimits::default()).unwrap();
    let CommandResult::DraftCurrent(draft) = command(
        &fixture.handle,
        Command::StartDraft(pisct_core::StartDraft::new(
            fixture.project.clone(),
            fixture.epoch,
            Some(initial.planning().accepted()),
        )),
    )
    .await
    else {
        panic!("draft");
    };
    let CommandResult::DraftCurrent(changed) = command(
        &fixture.handle,
        Command::ReplaceDraft(
            pisct_core::ReplaceDraft::new(
                fixture.project.clone(),
                draft.epoch(),
                draft.draft(),
                plan_with_body("Revised objective."),
            )
            .unwrap(),
        ),
    )
    .await
    else {
        panic!("replacement");
    };
    fixture.epoch = changed.epoch();
    let while_drafting = fixture.snapshot().await;
    let drafting_output = render(while_drafting.planning(), &GenerationLimits::default()).unwrap();
    let accepted = accept_draft(
        &fixture.handle,
        &fixture.project,
        changed,
        Some(while_drafting.planning().accepted()),
    )
    .await;
    fixture.epoch = accepted.epoch();
    let latest = fixture.snapshot().await;
    let latest_output = render(latest.planning(), &GenerationLimits::default()).unwrap();
    fixture.close().await;
    assert_eq!(drafting_output, expected);
    let subtitles = latest_output
        .as_str()
        .lines()
        .filter(|line| line.starts_with("*`"))
        .collect::<Vec<_>>();
    assert_eq!(
        subtitles,
        [
            "*`P07/V02`*",
            "*`P07/I03/V01`*",
            "*`P07/I03/S02/V01`*",
            "*`P07/I03/S02/C04/V01`*",
            "*`P07/I03/S02/C04/T02/V01`*",
            "*`P07/I03/S02/C04/T10/V01`*",
            "*`P07/I03/S02/C09/V01`*",
            "*`P07/I03/S02/C09/T01/V01`*",
        ]
    );
    assert!(latest_output.as_str().contains("\nRevised objective.\n"));
    assert!(!latest_output.as_str().contains("\nFind notes locally.\n"));
}
