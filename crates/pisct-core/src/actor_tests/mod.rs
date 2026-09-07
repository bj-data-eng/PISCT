use super::*;
use std::process::Command as ProcessCommand;

use pisct_git::{BlobRequirement, GitLimits, RepoPath, SymlinkPolicy};

use crate::{
    AbandonCandidate, AcceptedPlanningQuery, AttemptNumber, ClauseNumber, ConfirmCandidate,
    CreateProjectDraft, DeleteDraftProject, DocumentSection, DraftEntity, DraftPlan, Heading,
    MarkdownBody, PlanningDocument, ProjectPath, PublishDraft, PublishedClauseQuery, ReplaceDraft,
    RepositoryName, WorkspaceName,
    api::{
        ConfirmRepository, RepositoryBlobQuery, RepositoryFileReferenceQuery,
        RepositoryPreviewQuery,
    },
};

async fn owner() -> (tempfile::TempDir, CoreOwner) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(directory.path().join("core.db"))
        .await
        .expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("core owner");
    (directory, owner)
}

fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary repository");
    git(directory.path(), &["init", "-q"]);
    std::fs::write(directory.path().join("tracked.txt"), b"tracked\n")
        .expect("write tracked fixture");
    std::fs::write(directory.path().join("other.txt"), b"other\n").expect("write disjoint fixture");
    git(directory.path(), &["add", "tracked.txt", "other.txt"]);
    git(
        directory.path(),
        &[
            "-c",
            "user.name=PISCT Test",
            "-c",
            "user.email=pisct@example.invalid",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    );
    directory
}

fn repository_key() -> RepositoryKey {
    RepositoryKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        RepositoryName::new("source").expect("repository"),
    )
}

fn repository_path(directory: &tempfile::TempDir) -> std::path::PathBuf {
    std::fs::canonicalize(directory.path()).expect("canonical repository path")
}

fn commit_all(repository: &std::path::Path, message: &str) {
    git(repository, &["add", "-A"]);
    git(
        repository,
        &[
            "-c",
            "user.name=PISCT Test",
            "-c",
            "user.email=pisct@example.invalid",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

fn git(repository: &std::path::Path, arguments: &[&str]) {
    let output = ProcessCommand::new("git")
        .current_dir(repository)
        .args(arguments)
        .output()
        .expect("run Git fixture command");
    assert!(
        output.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn missing_query() -> Query {
    Query::Project(crate::ProjectQuery::new(ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project"),
    )))
}

fn draft_command() -> (ProjectKey, Command) {
    draft_command_with_body("Exact scope.")
}

fn draft_command_with_body(body: &str) -> (ProjectKey, Command) {
    project_draft_command("workspace", "P01", body)
}

fn project_draft_command(workspace: &str, project_code: &str, body: &str) -> (ProjectKey, Command) {
    let project = ProjectKey::new(
        WorkspaceName::new(workspace).expect("workspace"),
        project_code.parse::<ProjectPath>().expect("project"),
    );
    let plan = draft_plan(&project, body);
    let command = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), plan).expect("valid create request"),
    );
    (project, command)
}

fn draft_plan(project: &ProjectKey, body: &str) -> DraftPlan {
    let document = PlanningDocument::new(
        Heading::new("Project").expect("title"),
        vec![DocumentSection::new(
            Heading::new("Scope").expect("heading"),
            MarkdownBody::new(body).expect("body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("document");
    DraftPlan::new(
        project.project(),
        vec![DraftEntity::new(project.project().into(), document)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("draft plan")
}

fn scoped_draft_plan(project: &ProjectKey, body: &str, scopes: Vec<crate::GitScope>) -> DraftPlan {
    let document = PlanningDocument::new(
        Heading::new("Project").expect("title"),
        vec![DocumentSection::new(
            Heading::new("Scope").expect("heading"),
            MarkdownBody::new(body).expect("body"),
            Vec::new(),
        )],
        &crate::CoreLimits::default(),
    )
    .expect("document");
    DraftPlan::new(
        project.project(),
        vec![
            DraftEntity::scoped(project.project().into(), document, scopes)
                .expect("scoped project"),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("scoped draft plan")
}

fn single_task_scoped_draft_plan(
    project: &ProjectKey,
    scope: crate::GitScope,
) -> (DraftPlan, crate::PlanningPath) {
    let paths = [
        project.project().into(),
        "P01/I01".parse().expect("initiative path"),
        "P01/I01/S01".parse().expect("sequence path"),
        "P01/I01/S01/C01".parse().expect("cycle path"),
        "P01/I01/S01/C01/T01".parse().expect("task path"),
    ];
    let document = |path: crate::PlanningPath| {
        PlanningDocument::new(
            Heading::new(format!("{path} plan")).expect("title"),
            vec![DocumentSection::new(
                Heading::new("Intent").expect("heading"),
                MarkdownBody::new(format!("Exercise `{path}`.")).expect("body"),
                Vec::new(),
            )],
            &crate::CoreLimits::default(),
        )
        .expect("planning document")
    };
    let mut entities = paths
        .iter()
        .copied()
        .map(|path| DraftEntity::new(path, document(path)))
        .collect::<Vec<_>>();
    let task = *paths.last().expect("task path");
    *entities.last_mut().expect("task entity") =
        DraftEntity::scoped(task, document(task), vec![scope]).expect("task scope");
    (
        DraftPlan::new(
            project.project(),
            entities,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &crate::CoreLimits::default(),
        )
        .expect("single-task plan"),
        task,
    )
}

async fn accept_draft_through_handle(
    handle: &CoreHandle,
    project: &ProjectKey,
    epoch: ProjectEpoch,
    draft: crate::DraftRevision,
) -> crate::CandidateConfirmed {
    let CommandResult::CandidatePublished(published) = handle
        .command(Command::PublishDraft(
            PublishDraft::new(project.clone(), epoch, draft, None, None)
                .expect("publication request"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = handle
        .command(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("planning-review checkout"),
        ))
        .await
        .expect("checkout planning review")
    else {
        panic!("unexpected checkout result");
    };
    let decision = crate::ReviewDecision::new(
        checked_out.assignment().attempt(),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let CommandResult::RoleSubmitted(submitted) = handle
        .command(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Review(decision),
            )
            .expect("planning-review return"),
        ))
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected review result");
    };
    let CommandResult::CandidateConfirmed(confirmed) = handle
        .command(Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("candidate confirmation"),
        ))
        .await
        .expect("confirm candidate")
    else {
        panic!("unexpected confirmation result");
    };
    confirmed
}

async fn seed_foreign_current_attachment(
    database_path: &std::path::Path,
    repository: &RepositoryKey,
    limits: crate::CoreLimits,
) -> RepositoryRevision {
    let database = Database::open(database_path)
        .await
        .expect("database reopens");
    let (persistence, state) =
        Persistence::open(database, limits, crate::StorageRecordLimit::default())
            .await
            .expect("persistence reopens");
    let repositories =
        crate::projection::rebuild_repositories(&state).expect("repository projection rebuilds");
    let current = repositories
        .get(repository)
        .expect("attached repository")
        .current_basis();
    let next_revision = current
        .revision()
        .checked_next()
        .expect("next repository revision");
    let next_epoch = WorkspaceEpoch::new(
        state
            .workspace_epoch(repository.workspace())
            .expect("workspace epoch")
            .epoch()
            .checked_add(1)
            .expect("next workspace epoch"),
    )
    .expect("valid workspace epoch");

    let mut wire = serde_json::to_value(current).expect("serialize current Git basis");
    wire["revision"] = serde_json::json!(next_revision.get());
    wire["predecessor"] = serde_json::json!(current.revision().get());
    wire["established_workspace_epoch"] = serde_json::json!(next_epoch.get());
    wire["kind"] = serde_json::json!("reattach");
    wire["impact"] = serde_json::json!("none");
    let (platform, root) = if cfg!(windows) {
        ("unix", "/foreign/pisct-source")
    } else {
        ("windows", "C:/foreign/pisct-source")
    };
    for (field, suffix) in [
        ("repository_directory", "/.git"),
        ("worktree_root", ""),
        ("git_directory", "/.git"),
    ] {
        wire["whole_repository_basis"]["observation"]["identity"][field] = serde_json::json!({
            "platform": platform,
            "path": format!("{root}{suffix}"),
        });
    }
    let foreign = serde_json::from_value::<RepositoryBasis>(wire)
        .expect("foreign current attachment is portable");
    let (mutation, _) =
        crate::projection::prepare_repository_update(&persistence, &state, &foreign)
            .expect("prepare foreign attachment seed")
            .into_parts();
    let committed = persistence
        .commit(&state, mutation)
        .await
        .expect("commit foreign attachment seed");
    assert_eq!(committed.disposition(), CommitDisposition::Applied);
    assert_eq!(
        crate::projection::rebuild_repositories(committed.state())
            .expect("foreign projection rebuilds")
            .get(repository)
            .expect("foreign attachment")
            .current_basis()
            .revision(),
        next_revision
    );
    next_revision
}

async fn review_and_confirm_current_draft(
    owner: &mut CoreOwner,
    project: &ProjectKey,
    epoch: ProjectEpoch,
    draft: crate::DraftRevision,
    accepted: Option<crate::ProjectRevision>,
) -> crate::CandidateConfirmed {
    let CommandResult::CandidatePublished(published) = owner
        .execute(Command::PublishDraft(
            PublishDraft::new(project.clone(), epoch, draft, accepted, None)
                .expect("publication request"),
        ))
        .await
        .expect("publish candidate")
    else {
        panic!("unexpected publication result");
    };
    let CommandResult::RoleCheckedOut(checked_out) = owner
        .execute(Command::CheckoutRole(
            crate::CheckoutRole::new(
                project.clone(),
                published.epoch(),
                crate::workflow::candidate_package_action(),
                crate::ActionTarget::Candidate(published.candidate()),
                AttemptNumber::INITIAL,
            )
            .expect("planning-review checkout"),
        ))
        .await
        .expect("checkout planning review")
    else {
        panic!("unexpected checkout result");
    };
    let decision = crate::ReviewDecision::new(
        checked_out.assignment().attempt(),
        crate::ReviewVerdict::Accepted,
        Vec::new(),
        &crate::CoreLimits::default(),
    )
    .expect("accepted planning review");
    let CommandResult::RoleSubmitted(submitted) = owner
        .execute(Command::SubmitRole(
            crate::SubmitRole::new(
                project.clone(),
                checked_out.epoch(),
                crate::RoleSubmission::Review(decision),
            )
            .expect("planning-review return"),
        ))
        .await
        .expect("submit planning review")
    else {
        panic!("unexpected review result");
    };
    let CommandResult::CandidateConfirmed(confirmed) = owner
        .execute(Command::ConfirmCandidate(
            ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
                .expect("candidate confirmation"),
        ))
        .await
        .expect("confirm candidate")
    else {
        panic!("unexpected confirmation result");
    };
    confirmed
}

fn project_git_scope_union(planning: &ProjectPlanning) -> Vec<crate::GitScope> {
    // A candidate may retain accepted scopes unchanged. Planning exposes
    // both sets for impact discovery, so canonicalize their union before
    // constructing the exact source basis.
    planning
        .git_scopes()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

mod absent_scope;
mod generated;
mod generation;
mod lifecycle;
mod machine;
mod navigation;
mod planning;
mod purge;
mod reader;
mod rebuild_harness;
mod repository;
mod retained_authority;
mod runtime;
