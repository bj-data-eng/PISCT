use super::*;

#[tokio::test]
async fn shutdown_closes_admission_and_drains_an_admitted_query() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let query = tokio::spawn(async move { handle.query(missing_query()).await });
    tokio::task::yield_now().await;
    shutdown.cancel();

    assert_eq!(
        owner.run().await.expect("drained shutdown"),
        ServeExit::ShutdownRequested
    );
    assert_eq!(
        query
            .await
            .expect("query task")
            .expect_err("missing project")
            .kind(),
        ErrorKind::NotFound
    );
}

#[tokio::test]
async fn dropping_every_handle_ends_the_owner_after_drain() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    drop(handle);
    assert_eq!(
        owner.run().await.expect("owner exit"),
        ServeExit::HandlesDropped
    );
}

#[tokio::test]
async fn post_shutdown_admission_is_rejected() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    owner.shutdown().cancel();
    assert_eq!(
        handle
            .query(missing_query())
            .await
            .expect_err("shutdown")
            .kind(),
        ErrorKind::Shutdown
    );
    owner.run().await.expect("shutdown");
}

#[tokio::test]
async fn cancelling_the_run_task_drops_owned_authority_and_closes_admission() {
    let (_directory, owner) = owner().await;
    let handle = owner.handle();
    let serving = tokio::spawn(owner.run());
    tokio::task::yield_now().await;
    serving.abort();
    assert!(
        serving
            .await
            .expect_err("run task is cancelled")
            .is_cancelled()
    );
    handle.sender.closed().await;
    assert_eq!(
        handle
            .query(missing_query())
            .await
            .expect_err("cancelled owner closes admission")
            .kind(),
        ErrorKind::Shutdown
    );
}

#[tokio::test]
async fn saturated_mailbox_does_not_queue_past_the_configured_bound() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(directory.path().join("core.db"))
        .await
        .expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let limits = crate::CoreLimits::new(
        4_096,
        128,
        512,
        8,
        1024 * 1024,
        1024 * 1024,
        128,
        1_024,
        64,
        64,
        1,
    )
    .expect("one-slot limits");
    let owner = CoreOwner::open(
        database,
        git,
        CoreConfig::new(limits).expect("configuration"),
    )
    .await
    .expect("core owner");
    let handle = owner.handle();
    let (first_response, first_waiter) = oneshot::channel();
    handle
        .admit(Request::Query {
            query: missing_query(),
            response: first_response,
        })
        .await
        .expect("first admission");

    let blocked_handle = handle.clone();
    let blocked = tokio::spawn(async move { blocked_handle.query(missing_query()).await });
    tokio::task::yield_now().await;
    assert!(!blocked.is_finished());

    owner.shutdown().cancel();
    assert_eq!(
        blocked
            .await
            .expect("blocked caller")
            .expect_err("closed admission")
            .kind(),
        ErrorKind::Shutdown
    );
    assert_eq!(
        owner.run().await.expect("drained shutdown"),
        ServeExit::ShutdownRequested
    );
    assert_eq!(
        first_waiter
            .await
            .expect("first response")
            .expect_err("missing project")
            .kind(),
        ErrorKind::NotFound
    );
}

#[tokio::test]
async fn caller_cancellation_before_mailbox_admission_has_no_authoritative_effect() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database_path = directory.path().join("core.db");
    let database = Database::open(&database_path).await.expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let limits = crate::CoreLimits::new(
        4_096,
        128,
        512,
        8,
        1024 * 1024,
        1024 * 1024,
        128,
        1_024,
        64,
        64,
        1,
    )
    .expect("one-slot limits");
    let config = CoreConfig::new(limits).expect("configuration");
    let owner = CoreOwner::open(database, git, config.clone())
        .await
        .expect("core owner");
    let handle = owner.handle();

    let (first_response, first_waiter) = oneshot::channel();
    handle
        .admit(Request::Query {
            query: missing_query(),
            response: first_response,
        })
        .await
        .expect("first admission fills the mailbox");

    let (cancelled_project, cancelled_command) =
        project_draft_command("workspace", "P01", "must never be admitted");
    let mut waiting = Box::pin(handle.command(cancelled_command));
    std::future::poll_fn(|context| {
        assert!(
            waiting.as_mut().poll(context).is_pending(),
            "a command cannot be admitted while the sole slot is occupied"
        );
        std::task::Poll::Ready(())
    })
    .await;
    drop(waiting);

    let serving = tokio::spawn(owner.run());
    assert_eq!(
        first_waiter
            .await
            .expect("first response")
            .expect_err("missing project")
            .kind(),
        ErrorKind::NotFound
    );

    let (recovery_project, recovery_command) =
        project_draft_command("workspace", "P02", "capacity recovered");
    assert!(matches!(
        handle
            .command(recovery_command)
            .await
            .expect("next command is admitted in FIFO order"),
        CommandResult::DraftCurrent(_)
    ));
    assert_eq!(
        handle
            .query(Query::Project(crate::ProjectQuery::new(
                cancelled_project.clone(),
            )))
            .await
            .expect_err("cancelled command did not create its project")
            .kind(),
        ErrorKind::NotFound
    );
    assert!(matches!(
        handle
            .query(Query::Project(crate::ProjectQuery::new(
                recovery_project.clone(),
            )))
            .await
            .expect("recovery project persisted"),
        QueryResult::Project(_)
    ));

    handle.shutdown().cancel();
    serving.await.expect("owner task").expect("clean shutdown");

    let database = Database::open(database_path)
        .await
        .expect("database reopens");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let reloaded = CoreOwner::open(database, git, config)
        .await
        .expect("core reload");
    assert!(reloaded.reader.project(&cancelled_project).is_err());
    assert!(reloaded.reader.project(&recovery_project).is_ok());
    reloaded.reader.git.shutdown().await.expect("Git shutdown");
}

#[tokio::test]
async fn admitted_command_survives_a_dropped_caller_and_restart() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("core.db");
    let database = Database::open(&path).await.expect("database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("core owner");
    let handle = owner.handle();
    let (project, command) = draft_command();
    let retry = command.clone();
    let (response, caller) = oneshot::channel();
    handle
        .admit(Request::Command {
            context: crate::HostExecutionContext::Coordinator,
            command: Box::new(command),
            response,
        })
        .await
        .expect("admitted command");
    drop(caller);
    drop(handle);
    assert_eq!(
        owner.run().await.expect("owner drain"),
        ServeExit::HandlesDropped
    );

    let database = Database::open(&path).await.expect("reopened database");
    let git = GitRuntime::new(GitLimits::default()).expect("git runtime");
    let owner = CoreOwner::open(database, git, CoreConfig::default())
        .await
        .expect("reopened core");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let serving = tokio::spawn(owner.run());
    let recovered = handle
        .command(retry)
        .await
        .expect("equal natural retry recovers prior result");
    let CommandResult::DraftCurrent(recovered) = recovered else {
        panic!("unexpected retry result");
    };
    assert_eq!(recovered.epoch(), ProjectEpoch::INITIAL);
    assert_eq!(recovered.draft(), crate::DraftRevision::INITIAL);

    let (_, conflicting) = draft_command_with_body("Different scope.");
    assert_eq!(
        handle
            .command(conflicting)
            .await
            .expect_err("different meaning conflicts")
            .kind(),
        ErrorKind::Conflict
    );
    let snapshot = match handle
        .query(Query::Project(crate::ProjectQuery::new(project)))
        .await
        .expect("project query")
    {
        QueryResult::Project(snapshot) => snapshot,
        _ => panic!("unexpected query result"),
    };
    assert_eq!(snapshot.epoch(), ProjectEpoch::INITIAL);
    assert_eq!(snapshot.draft(), Some(crate::DraftRevision::INITIAL));
    shutdown.cancel();
    assert_eq!(
        serving.await.expect("owner task").expect("shutdown"),
        ServeExit::ShutdownRequested
    );
}

#[tokio::test]
async fn losing_project_cas_reloads_the_winning_authority_before_serving_again() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("core.db");
    let first_database = Database::open(&path).await.expect("first database");
    // `pisct-db` deliberately has one file owner per process. Two core
    // owners can still model a stale CAS by consuming clones of that one
    // authority handle; independently reopening the file would test an
    // unsupported database topology and can retain a stale Turso view.
    let second_database = first_database.clone();
    let first = CoreOwner::open(
        first_database,
        GitRuntime::new(GitLimits::default()).expect("first git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("first owner");
    let second = CoreOwner::open(
        second_database,
        GitRuntime::new(GitLimits::default()).expect("second git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("second owner");
    let first_handle = first.handle();
    let second_handle = second.handle();
    let first_shutdown = first.shutdown();
    let second_shutdown = second.shutdown();
    let first_serving = tokio::spawn(first.run());
    let second_serving = tokio::spawn(second.run());

    let (project, winning_create) = draft_command_with_body("Winning scope.");
    first_handle
        .command(winning_create)
        .await
        .expect("winning creation");
    let (_, losing_create) = draft_command_with_body("Losing scope.");
    assert!(matches!(
        second_handle
            .command(losing_create)
            .await
            .expect_err("competing creation loses its CAS")
            .kind(),
        ErrorKind::Conflict | ErrorKind::Stale
    ));

    let first_draft = first_handle
        .query(Query::Draft(crate::ProjectQuery::new(project.clone())))
        .await
        .expect("winning draft query");
    let second_draft = second_handle
        .query(Query::Draft(crate::ProjectQuery::new(project)))
        .await
        .expect("loser reloads winner before its next query");
    assert_eq!(second_draft, first_draft);

    first_shutdown.cancel();
    second_shutdown.cancel();
    first_serving
        .await
        .expect("first owner task")
        .expect("first shutdown");
    second_serving
        .await
        .expect("second owner task")
        .expect("second shutdown");
}

async fn distinct_project_race(
    first_workspace: &str,
    first_code: &str,
    second_workspace: &str,
    second_code: &str,
) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(directory.path().join("core.db"))
        .await
        .expect("database");
    let first = CoreOwner::open(
        database.clone(),
        GitRuntime::new(GitLimits::default()).expect("first git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("first owner");
    let second = CoreOwner::open(
        database,
        GitRuntime::new(GitLimits::default()).expect("second git runtime"),
        CoreConfig::default(),
    )
    .await
    .expect("second owner");
    let first_handle = first.handle();
    let second_handle = second.handle();
    let first_shutdown = first.shutdown();
    let second_shutdown = second.shutdown();
    let first_serving = tokio::spawn(first.run());
    let second_serving = tokio::spawn(second.run());
    let (first_project, first_command) =
        project_draft_command(first_workspace, first_code, "First scope.");
    let (second_project, second_command) =
        project_draft_command(second_workspace, second_code, "Second scope.");

    first_handle
        .command(first_command)
        .await
        .expect("first creation");
    let stale = second_handle
        .command(second_command.clone())
        .await
        .expect_err("snapshot conflict never silently reexecutes the command");
    assert_eq!(stale.kind(), ErrorKind::Stale);
    second_handle
        .command(second_command)
        .await
        .expect("an explicit unchanged invocation uses the reloaded snapshot");
    for project in [first_project, second_project] {
        second_handle
            .query(Query::Project(crate::ProjectQuery::new(project)))
            .await
            .expect("reloaded authority contains both projects");
    }

    first_shutdown.cancel();
    second_shutdown.cancel();
    first_serving
        .await
        .expect("first owner task")
        .expect("first shutdown");
    second_serving
        .await
        .expect("second owner task")
        .expect("second shutdown");
}

#[tokio::test]
async fn first_projects_in_one_workspace_serialize_through_the_workspace_guard() {
    distinct_project_race("workspace", "P01", "workspace", "P02").await;
}

#[tokio::test]
async fn first_projects_in_distinct_workspaces_serialize_through_the_global_guard() {
    distinct_project_race("first", "P01", "second", "P01").await;
}
