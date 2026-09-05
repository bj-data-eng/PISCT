mod support;

use pisct_core::{
    ActionKind, ActionTarget, AttemptNumber, Command, ConfirmCandidate, CreateProjectDraft,
    DocumentSection, DraftDocumentReplacement, DraftEdit, DraftEntity, DraftPlan, Heading,
    MarkdownBody, PatchDraft, PlanningDocument, PlanningPath, PlanningPurgeContextQuery,
    ProjectKey, ProjectPath, PublishDraft, PurgePlanningPath, ReturnReason, ReviewDecision,
    ReviewVerdict, RoleSubmission, StartDraft, SubmitRole, WorkspaceName,
};
use serde_json::json;

use support::{
    HostProcess, PublicationAck, checkout_call, command_request, inspect_call, inspect_value,
    plan_call, role_call, structured_error,
};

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
    let published: PublicationAck = plan_call(host, "publish_draft", &publish);
    let package_response = host.call("inspect", published.read.clone());
    let package = inspect_value(&package_response, "candidate");
    let task_document = package["package"]["documents"]
        .as_array()
        .expect("readable frozen documents")
        .iter()
        .find(|entry| {
            serde_json::from_value::<pisct_core::RevisionPath>(entry["revision"].clone())
                .expect("document revision")
                .path()
                == paths()[4]
        })
        .expect("task is present in the complete candidate evidence");
    assert!(matches!(
        task_document["document"]["sections"][0]["body"].as_str(),
        Some("Patched before first publication." | "Restored after semantic purge.")
    ));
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
    let checked_out = checkout_call(host, &checkout);
    let attempt = checked_out.role.attempt;
    let review = ReviewDecision::new(
        attempt,
        ReviewVerdict::Accepted,
        Vec::new(),
        &pisct_core::CoreLimits::default(),
    )
    .expect("accepted review");
    let submission = SubmitRole::new(
        project.clone(),
        checked_out.epoch(),
        RoleSubmission::Review(review),
    )
    .expect("review submission");
    let submitted = role_call(host, &submission);
    let confirm = Command::ConfirmCandidate(
        ConfirmCandidate::new(project.clone(), submitted.epoch(), published.candidate())
            .expect("candidate confirmation"),
    );
    plan_call(host, "confirm_candidate", &confirm)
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
    let created: pisct_core::DraftCurrent = plan_call(&mut host, "create_project_draft", &create);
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
    let patched = plan_call(&mut host, "patch_draft", &patch);
    let confirmed = publish_accept(&mut host, &project, patched, None);

    let start = Command::StartDraft(StartDraft::new(
        project.clone(),
        confirmed.epoch(),
        Some(confirmed.accepted()),
    ));
    let started: pisct_core::DraftCurrent = plan_call(&mut host, "start_draft", &start);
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
    let revised: pisct_core::DraftCurrent = plan_call(&mut host, "patch_draft", &revise);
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
    let published: PublicationAck = plan_call(&mut host, "publish_draft", &publish);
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
    let checked_out = checkout_call(&mut host, &checkout);

    let preview_query =
        json!(PlanningPurgeContextQuery::new(project.clone(), task).expect("purge preview query"));
    let live_context = inspect_call(
        &mut host,
        "preview",
        "planning_purge",
        preview_query.clone(),
    );
    let live_preview: pisct_core::PlanningPurgePreview =
        serde_json::from_value(live_context["impact"].clone()).expect("purge preview impact");
    let owners: pisct_core::WorkspaceQuiescence =
        serde_json::from_value(live_context["owners"].clone())
            .expect("workspace ownership preview");
    assert!(
        !owners.is_quiescent(),
        "exact active reviewer must be discoverable before purge"
    );
    assert_eq!(owners.live_owners().len(), 1);
    assert_eq!(owners.live_owners()[0].project(), project.project());
    assert_eq!(live_context["guard"]["purge"], json!(live_preview.guard()));
    let owner_context = inspect_call(
        &mut host,
        "read",
        "execution",
        json!({"reference":owners.live_owners()[0].execution()}),
    );
    assert_eq!(
        owner_context["role"]["assignment"]["attempt"],
        json!(checked_out.role.attempt)
    );
    assert_eq!(owner_context["role"]["disposition"], "submit_or_return");
    let blocked_purge = Command::PurgePlanningPath(
        PurgePlanningPath::new(project.clone(), task, live_preview.guard())
            .expect("blocked purge request"),
    );
    let blocked = host.call(
        "purge",
        json!({"op": "confirm", "request": {"kind":"planning","target":command_request(&blocked_purge)}}),
    );
    assert_eq!(structured_error(&blocked)["kind"], "conflict");

    let attempt = checked_out.role.attempt;
    let returned = SubmitRole::new(
        project.clone(),
        checked_out.epoch(),
        RoleSubmission::returned(attempt, ReturnReason::Interrupted),
    )
    .expect("role return");
    assert_eq!(role_call(&mut host, &returned).role.attempt, attempt);

    let context = inspect_call(&mut host, "preview", "planning_purge", preview_query);
    let preview: pisct_core::PlanningPurgePreview =
        serde_json::from_value(context["impact"].clone()).expect("refreshed preview");
    let owners: pisct_core::WorkspaceQuiescence =
        serde_json::from_value(context["owners"].clone()).expect("refreshed ownership preview");
    assert!(
        owners.is_quiescent(),
        "explicit role return makes the workspace quiescent"
    );
    let purge = Command::PurgePlanningPath(
        PurgePlanningPath::new(project.clone(), task, preview.guard()).expect("purge request"),
    );
    let purged: pisct_core::PlanningPathPurged = {
        let response = host.call(
            "purge",
            json!({"op": "confirm", "request": {"kind":"planning","target":command_request(&purge)}}),
        );
        serde_json::from_value(inspect_value(&response, "planning")).expect("planning purge result")
    };
    host.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let retried: pisct_core::PlanningPathPurged = {
        let response = restarted.call(
            "purge",
            json!({"op": "confirm", "request": {"kind":"planning","target":command_request(&purge)}}),
        );
        serde_json::from_value(inspect_value(&response, "planning"))
            .expect("recovered purge result")
    };
    assert_eq!(retried, purged);

    let restore_start = Command::StartDraft(StartDraft::new(
        project.clone(),
        purged
            .project_epoch()
            .expect("descendant purge keeps project"),
        Some(confirmed.accepted()),
    ));
    let restored_draft: pisct_core::DraftCurrent =
        plan_call(&mut restarted, "start_draft", &restore_start);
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
    let restored = plan_call(&mut restarted, "patch_draft", &restore);
    let reconfirmed = publish_accept(
        &mut restarted,
        &project,
        restored,
        Some(confirmed.accepted()),
    );
    let document = inspect_call(
        &mut restarted,
        "read",
        "document",
        json!({"project":project,"epoch":reconfirmed.epoch(),"selection":{"kind":"accepted","path":task}}),
    );
    let revision: pisct_core::RevisionPath =
        serde_json::from_value(document["revision"].clone()).expect("restored task revision");
    assert_eq!(revision.version(), pisct_core::PathVersion::INITIAL);

    let stale = restarted.call(
        "purge",
        json!({"op": "confirm", "request": {"kind":"planning","target":command_request(&purge)}}),
    );
    assert_eq!(structured_error(&stale)["kind"], "stale");
    restarted.close_input_and_wait();
}
