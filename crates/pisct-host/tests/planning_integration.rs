mod support;

use pisct_core::{
    ActionKind, ActionTarget, AttemptNumber, Command, CommandResult, ConfirmCandidate,
    CreateProjectDraft, DocumentSection, DraftDocumentReplacement, DraftEdit, DraftEntity,
    DraftPlan, Heading, InspectionPageSize, MarkdownBody, PatchDraft, PlanningDocument,
    PlanningOutlineQuery, PlanningOutlineSource, PlanningPath, PlanningPurgePreviewQuery,
    ProjectKey, ProjectPath, PublishDraft, PurgePlanningPath, Query, QueryResult, ReturnReason,
    ReviewDecision, ReviewVerdict, RoleSubmission, StartDraft, SubmitRole, WorkspaceName,
};
use serde_json::json;

use support::{HostProcess, command_request, domain_value, query_request, structured_error};

fn project() -> ProjectKey {
    ProjectKey::new(
        WorkspaceName::new("planning-host").expect("workspace"),
        "P01".parse::<ProjectPath>().expect("project path"),
    )
}

fn paths() -> [PlanningPath; 5] {
    [
        "P01".parse().expect("project"),
        "P01/I01".parse().expect("initiative"),
        "P01/I01/S01".parse().expect("sequence"),
        "P01/I01/S01/C01".parse().expect("cycle"),
        "P01/I01/S01/C01/T01".parse().expect("task"),
    ]
}

fn document(path: PlanningPath, detail: &str) -> PlanningDocument {
    PlanningDocument::new(
        Heading::new(format!("{path} plan")).expect("title"),
        vec![DocumentSection::new(
            Heading::new("Intent").expect("heading"),
            MarkdownBody::new(detail).expect("body"),
            Vec::new(),
        )],
        &pisct_core::CoreLimits::default(),
    )
    .expect("planning document")
}

fn plan(project: &ProjectKey) -> DraftPlan {
    DraftPlan::new(
        project.project(),
        paths()
            .into_iter()
            .map(|path| DraftEntity::new(path, document(path, &format!("Exercise `{path}`."))))
            .collect(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("complete planning hierarchy")
}

fn call_plan(host: &mut HostProcess, action: &str, command: &Command) -> CommandResult {
    let response = host.call(
        "plan",
        json!({"action": action, "request": command_request(command)}),
    );
    serde_json::from_value(domain_value(&response)).expect("core command result")
}

fn call_action(
    host: &mut HostProcess,
    action: &str,
    command: &Command,
    authority: Option<String>,
) -> CommandResult {
    let mut request = command_request(command);
    if let Some(authority) = authority {
        request
            .as_object_mut()
            .expect("role request")
            .insert("authority".to_owned(), authority.into());
    }
    let arguments = json!({"action": action, "request": request});
    let response = host.call("action", arguments);
    let value = domain_value(&response);
    match action {
        "checkout_role" => CommandResult::RoleCheckedOut(
            serde_json::from_value(value).expect("role checkout result"),
        ),
        "submit_role" | "return_role" => CommandResult::RoleSubmitted(
            serde_json::from_value(value).expect("role completion result"),
        ),
        _ => panic!("unexpected action operation"),
    }
}

fn inspect(host: &mut HostProcess, action: &str, query: &Query) -> QueryResult {
    let response = host.call(
        "inspect",
        json!({"action": action, "request": query_request(query)}),
    );
    serde_json::from_value(domain_value(&response)).expect("core query result")
}

fn publish_accept(
    host: &mut HostProcess,
    project: &ProjectKey,
    current: pisct_core::DraftCurrent,
    accepted: Option<pisct_core::ProjectRevision>,
) -> pisct_core::CandidateConfirmed {
    let publish = Command::PublishDraft(
        PublishDraft::new(
            project.clone(),
            current.epoch(),
            current.draft(),
            accepted,
            None,
        )
        .expect("publish request"),
    );
    let CommandResult::CandidatePublished(published) = call_plan(host, "publish_draft", &publish)
    else {
        panic!("unexpected publication result");
    };
    let checkout = Command::CheckoutRole(
        pisct_core::CheckoutRole::new(
            project.clone(),
            published.epoch(),
            ActionKind::PlanningReview,
            ActionTarget::Candidate(published.candidate()),
            AttemptNumber::INITIAL,
        )
        .expect("review checkout"),
    );
    let CommandResult::RoleCheckedOut(checked_out) =
        call_action(host, "checkout_role", &checkout, None)
    else {
        panic!("unexpected checkout result");
    };
    let attempt = checked_out.assignment().attempt();
    let review = ReviewDecision::new(
        attempt,
        ReviewVerdict::Accepted,
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("accepted review");
    let submission = Command::SubmitRole(
        SubmitRole::new(
            project.clone(),
            checked_out.epoch(),
            RoleSubmission::Review(review),
        )
        .expect("review submission"),
    );
    let CommandResult::RoleSubmitted(submitted) =
        call_action(host, "submit_role", &submission, Some(attempt.to_string()))
    else {
        panic!("unexpected submission result");
    };
    let confirm = Command::ConfirmCandidate(
        ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
            .expect("candidate confirmation"),
    );
    let CommandResult::CandidateConfirmed(confirmed) =
        call_plan(host, "confirm_candidate", &confirm)
    else {
        panic!("unexpected confirmation result");
    };
    confirmed
}

#[test]
fn planning_review_return_quiescence_purge_restart_and_v01_reuse() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let project = project();
    let task = paths()[4];
    let mut host = HostProcess::spawn(&state);

    let create = Command::CreateProjectDraft(
        CreateProjectDraft::new(project.clone(), plan(&project)).expect("create draft"),
    );
    let CommandResult::DraftCurrent(created) =
        call_plan(&mut host, "create_project_draft", &create)
    else {
        panic!("unexpected creation result");
    };
    let patch = Command::PatchDraft(
        PatchDraft::new(
            project.clone(),
            created.epoch(),
            created.draft(),
            vec![DraftEdit::ReplaceDocument(DraftDocumentReplacement::new(
                task,
                document(task, "Patched before first publication."),
            ))],
        )
        .expect("draft patch"),
    );
    let CommandResult::DraftCurrent(patched) = call_plan(&mut host, "patch_draft", &patch) else {
        panic!("unexpected patch result");
    };
    let confirmed = publish_accept(&mut host, &project, patched, None);

    let start = Command::StartDraft(StartDraft::new(
        project.clone(),
        confirmed.epoch(),
        Some(confirmed.accepted()),
    ));
    let CommandResult::DraftCurrent(started) = call_plan(&mut host, "start_draft", &start) else {
        panic!("unexpected start-draft result");
    };
    let root = paths()[0];
    let revise = Command::PatchDraft(
        PatchDraft::new(
            project.clone(),
            started.epoch(),
            started.draft(),
            vec![DraftEdit::ReplaceDocument(DraftDocumentReplacement::new(
                root,
                document(root, "Candidate held by a reviewer."),
            ))],
        )
        .expect("second patch"),
    );
    let CommandResult::DraftCurrent(revised) = call_plan(&mut host, "patch_draft", &revise) else {
        panic!("unexpected second patch result");
    };
    let publish = Command::PublishDraft(
        PublishDraft::new(
            project.clone(),
            revised.epoch(),
            revised.draft(),
            Some(confirmed.accepted()),
            None,
        )
        .expect("second publish"),
    );
    let CommandResult::CandidatePublished(published) =
        call_plan(&mut host, "publish_draft", &publish)
    else {
        panic!("unexpected second publication");
    };
    let checkout = Command::CheckoutRole(
        pisct_core::CheckoutRole::new(
            project.clone(),
            published.epoch(),
            ActionKind::PlanningReview,
            ActionTarget::Candidate(published.candidate()),
            AttemptNumber::INITIAL,
        )
        .expect("second review checkout"),
    );
    let CommandResult::RoleCheckedOut(checked_out) =
        call_action(&mut host, "checkout_role", &checkout, None)
    else {
        panic!("unexpected second checkout");
    };

    let preview_query = Query::PlanningPurgePreview(
        PlanningPurgePreviewQuery::new(project.clone(), task).expect("purge preview query"),
    );
    let QueryResult::PlanningPurgePreview(live_preview) =
        inspect(&mut host, "planning_purge_preview", &preview_query)
    else {
        panic!("unexpected purge preview");
    };
    let blocked_purge = Command::PurgePlanningPath(
        PurgePlanningPath::new(project.clone(), task, live_preview.guard())
            .expect("blocked purge request"),
    );
    let blocked = host.call(
        "purge",
        json!({"action": "planning", "request": command_request(&blocked_purge)}),
    );
    assert_eq!(structured_error(&blocked)["kind"], "conflict");

    let attempt = checked_out.assignment().attempt();
    let returned = Command::SubmitRole(
        SubmitRole::new(
            project.clone(),
            checked_out.epoch(),
            RoleSubmission::returned(attempt, ReturnReason::Interrupted),
        )
        .expect("role return"),
    );
    assert!(matches!(
        call_action(
            &mut host,
            "return_role",
            &returned,
            Some(attempt.to_string()),
        ),
        CommandResult::RoleSubmitted(_)
    ));

    let QueryResult::PlanningPurgePreview(preview) =
        inspect(&mut host, "planning_purge_preview", &preview_query)
    else {
        panic!("unexpected refreshed purge preview");
    };
    let purge = Command::PurgePlanningPath(
        PurgePlanningPath::new(project.clone(), task, preview.guard()).expect("purge request"),
    );
    let CommandResult::PlanningPathPurged(purged) = ({
        let response = host.call(
            "purge",
            json!({"action": "planning", "request": command_request(&purge)}),
        );
        serde_json::from_value(domain_value(&response)).expect("planning purge result")
    }) else {
        panic!("unexpected purge result");
    };
    host.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let retried: CommandResult = {
        let response = restarted.call(
            "purge",
            json!({"action": "planning", "request": command_request(&purge)}),
        );
        serde_json::from_value(domain_value(&response)).expect("recovered purge result")
    };
    assert_eq!(retried, CommandResult::PlanningPathPurged(purged.clone()));

    let restore_start = Command::StartDraft(StartDraft::new(
        project.clone(),
        purged
            .project_epoch()
            .expect("descendant purge keeps project"),
        Some(confirmed.accepted()),
    ));
    let CommandResult::DraftCurrent(restored_draft) =
        call_plan(&mut restarted, "start_draft", &restore_start)
    else {
        panic!("unexpected restore draft");
    };
    let restore = Command::PatchDraft(
        PatchDraft::new(
            project.clone(),
            restored_draft.epoch(),
            restored_draft.draft(),
            vec![DraftEdit::CreateEntity(DraftEntity::new(
                task,
                document(task, "Restored after semantic purge."),
            ))],
        )
        .expect("restore task patch"),
    );
    let CommandResult::DraftCurrent(restored) = call_plan(&mut restarted, "patch_draft", &restore)
    else {
        panic!("unexpected restore patch");
    };
    let reconfirmed = publish_accept(
        &mut restarted,
        &project,
        restored,
        Some(confirmed.accepted()),
    );
    let outline = Query::PlanningOutline(
        PlanningOutlineQuery::new(
            project.clone(),
            reconfirmed.epoch(),
            PlanningOutlineSource::Accepted(reconfirmed.accepted()),
            None,
            InspectionPageSize::new(16).expect("page size"),
        )
        .expect("outline query"),
    );
    let QueryResult::PlanningOutline(outline) =
        inspect(&mut restarted, "planning_outline", &outline)
    else {
        panic!("unexpected outline result");
    };
    let revision = outline
        .entries()
        .iter()
        .find(|entry| entry.path() == task)
        .and_then(|entry| entry.revision())
        .expect("restored task revision");
    assert_eq!(revision.version(), pisct_core::PathVersion::INITIAL);

    let stale = restarted.call(
        "purge",
        json!({"action": "planning", "request": command_request(&purge)}),
    );
    assert_eq!(structured_error(&stale)["kind"], "stale");
    restarted.close_input_and_wait();
}
