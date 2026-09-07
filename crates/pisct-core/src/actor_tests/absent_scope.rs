use super::*;
use crate::navigation::{NavigationQuery, RoleContextQuery, StatusQuery};

async fn assert_existing_project_is_readable(handle: &CoreHandle, project: &ProjectKey) {
    assert!(matches!(
        handle
            .query(Query::Project(crate::ProjectQuery::new(project.clone())))
            .await
            .expect("absent scope does not terminate the owner"),
        QueryResult::Project(_)
    ));
}

#[tokio::test]
async fn absent_project_commands_navigation_and_role_queries_do_not_poison_the_owner() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let (existing, create) = project_draft_command("workspace", "P02", "Existing project.");
    handle
        .command(create)
        .await
        .expect("create unrelated project");
    let (missing, _) = draft_command();
    let epoch = ProjectEpoch::new(1).expect("epoch");
    let plan = draft_plan(&missing, "Absent project patch.");
    let document = plan.entities().next().expect("root document").1.clone();

    for command in [
        Command::StartDraft(crate::StartDraft::new(missing.clone(), epoch, None)),
        Command::PatchDraft(
            crate::PatchDraft::new(
                missing.clone(),
                epoch,
                crate::DraftRevision::new(1).expect("draft revision"),
                vec![crate::DraftEdit::ReplaceDocument(
                    crate::DraftDocumentReplacement::new(missing.project().into(), document),
                )],
            )
            .expect("patch"),
        ),
    ] {
        assert_eq!(
            handle
                .command(command)
                .await
                .expect_err("absent project")
                .kind(),
            ErrorKind::NotFound
        );
        assert_existing_project_is_readable(&handle, &existing).await;
    }

    let attempt = "P01/V01/R01".parse().expect("attempt");
    for query in [
        NavigationQuery::Status(StatusQuery::new(missing.clone(), None).expect("status query")),
        NavigationQuery::Role(RoleContextQuery::new(missing.workspace().clone(), attempt)),
    ] {
        assert_eq!(
            handle
                .navigate(query)
                .await
                .expect_err("absent project")
                .kind(),
            ErrorKind::NotFound
        );
        assert_existing_project_is_readable(&handle, &existing).await;
    }
    assert_eq!(
        handle
            .query(Query::RoleAttempt(
                crate::RoleAttemptQuery::new(missing, attempt).expect("role query"),
            ))
            .await
            .expect_err("absent project")
            .kind(),
        ErrorKind::NotFound
    );
    assert_existing_project_is_readable(&handle, &existing).await;
    shutdown.cancel();
    assert_eq!(
        serving.await.expect("join owner").expect("clean shutdown"),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn present_project_missing_internal_authority_remains_corrupt() {
    let (_directory, mut owner) = owner().await;
    let (project, _) = draft_command();
    assert_eq!(
        owner
            .reader
            .current_epoch(&project)
            .expect_err("absent project")
            .kind(),
        ErrorKind::NotFound
    );
    assert_eq!(
        owner
            .reader
            .lifecycle(&project)
            .expect_err("absent project")
            .kind(),
        ErrorKind::NotFound
    );
    owner.reader.projects.insert(
        project.clone(),
        ProjectPlanning::new(
            project.project(),
            draft_plan(&project, "Incomplete internal authority fixture."),
            crate::CoreLimits::default(),
        )
        .expect("planning state"),
    );
    assert_eq!(
        owner
            .reader
            .current_epoch(&project)
            .expect_err("missing epoch")
            .kind(),
        ErrorKind::CorruptState
    );
    assert_eq!(
        owner
            .reader
            .lifecycle(&project)
            .expect_err("missing lifecycle")
            .kind(),
        ErrorKind::CorruptState
    );
    owner.reader.projects.remove(&project);
    owner.shutdown().cancel();
    owner.run().await.expect("close fixture ownership");
}
