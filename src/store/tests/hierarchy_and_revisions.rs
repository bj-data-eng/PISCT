use crate::model::{
    AdoptSpecRevisionRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
    EntityKind, PublishSpecRevisionRequest, RebaseCycleRequest, RevisionOwnerKind,
    SetEntityArchivedRequest, UpdateEntityRequest,
};

use super::super::{StoreError, TelemetryStore};

use super::support::{
    create_cycle, create_fixture, create_hierarchy_fixture, digest, set_archived,
};

#[tokio::test]
async fn entity_path_change_preserves_code_ordinal_invariants() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-reorder";
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-project-reorder".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project".into(),
                repository: workspace.into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("project");
    let first = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-i1".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                path: "P01/I01".into(),
                title: "First".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("first");
    let second = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-i2".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.workspace_sequence,
                path: "P01/I02".into(),
                title: "Second".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("second");
    store
        .execute(
            &UpdateEntityRequest {
                command_id: "cmd-reorder".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: second.workspace_sequence,
                path: "P01/I01".into(),
                new_path: Some("P01/I03".into()),
                title: None,
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("reorder");

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    assert_eq!(queue.projects[0].initiatives[0].code, "I02");
    assert_eq!(queue.projects[0].initiatives[0].path, "P01/I02");
    assert_eq!(queue.projects[0].initiatives[0].ordinal, 2);
    assert_eq!(queue.projects[0].initiatives[1].code, "I03");
    assert_eq!(queue.projects[0].initiatives[1].path, "P01/I03");
    assert_eq!(queue.projects[0].initiatives[1].ordinal, 3);
}

#[tokio::test]
async fn rebase_keeps_cycle_identity() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-rebase";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let before = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle_id = before.projects[0].initiatives[0].sequences[0].cycles[0]
        .entity_id
        .clone();
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-revision-2".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: before.as_of_sequence,
                revision_path: "P01/I01/V02".into(),
                artifact_uri: "plans/specs/I01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    store
        .execute(
            &RebaseCycleRequest {
                command_id: "cmd-rebase".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                cycle_path: "P01/I01/S01/C01".into(),
                spec_revision_path: "P01/I01/V02".into(),
                reason: "Requirements changed".into(),
            }
            .normalize()
            .expect("rebase command"),
        )
        .await
        .expect("rebase");

    let after = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle = &after.projects[0].initiatives[0].sequences[0].cycles[0];
    assert_eq!(cycle.entity_id, cycle_id);
    assert_eq!(cycle.spec_revision.revision, "V02");
}

#[tokio::test]
async fn sequence_can_be_created_with_a_same_project_project_revision() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-create-sequence-project-revision";
    create_fixture(&store, workspace).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-project-revision-for-sequence".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                revision_path: "P01/V01".into(),
                artifact_uri: "plans/specs/P01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("project revision");

    store
        .execute(
            &CreateSequenceRequest {
                command_id: "cmd-sequence-project-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                path: "P01/I01/S02".into(),
                spec_revision_path: "P01/V01".into(),
                title: "Project sequence".into(),
            }
            .normalize()
            .expect("sequence command"),
        )
        .await
        .expect("sequence using project revision");

    let after = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let adopted_revision = &after.projects[0].initiatives[0].sequences[1].adopted_spec_revision;
    assert_eq!(adopted_revision.owner_kind, RevisionOwnerKind::Project);
    assert_eq!(adopted_revision.owner_path, "P01");
}

#[tokio::test]
async fn sequence_can_adopt_a_same_project_project_revision() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-adopt-project-revision";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-project-revision-for-adoption".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                revision_path: "P01/V01".into(),
                artifact_uri: "plans/specs/P01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("project revision");

    store
        .execute(
            &AdoptSpecRevisionRequest {
                command_id: "cmd-adopt-project-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                sequence_path: sequence_id,
                spec_revision_path: "P01/V01".into(),
            }
            .normalize()
            .expect("adopt command"),
        )
        .await
        .expect("adopt project revision");

    let after = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let adopted_revision = &after.projects[0].initiatives[0].sequences[0].adopted_spec_revision;
    assert_eq!(adopted_revision.owner_kind, RevisionOwnerKind::Project);
    assert_eq!(adopted_revision.owner_path, "P01");
}

#[tokio::test]
async fn incomplete_cycle_can_rebase_to_a_same_project_project_revision() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-rebase-project-revision";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle_id = queue.projects[0].initiatives[0].sequences[0].cycles[0]
        .entity_id
        .clone();
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-project-revision-for-rebase".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                revision_path: "P01/V01".into(),
                artifact_uri: "plans/specs/P01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("project revision");

    store
        .execute(
            &RebaseCycleRequest {
                command_id: "cmd-rebase-project-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                cycle_path: "P01/I01/S01/C01".into(),
                spec_revision_path: "P01/V01".into(),
                reason: "Project requirements changed".into(),
            }
            .normalize()
            .expect("rebase command"),
        )
        .await
        .expect("rebase to project revision");

    let after = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle = &after.projects[0].initiatives[0].sequences[0].cycles[0];
    assert_eq!(cycle.entity_id, cycle_id);
    assert_eq!(cycle.spec_revision.owner_kind, RevisionOwnerKind::Project);
    assert_eq!(cycle.spec_revision.owner_path, "P01");
}

#[tokio::test]
async fn sequence_rejects_a_project_revision_owned_by_another_project() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-reject-other-project-revision";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let other_project = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-other-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                path: "P02".into(),
                title: "Other project".into(),
                repository: "/other-project".into(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("other project");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-other-project-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: other_project.workspace_sequence,
                revision_path: "P02/V01".into(),
                artifact_uri: "plans/specs/P02.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("other project revision");

    let error = store
        .execute(
            &AdoptSpecRevisionRequest {
                command_id: "cmd-adopt-other-project-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                sequence_path: sequence_id,
                spec_revision_path: "P02/V01".into(),
            }
            .normalize()
            .expect("adopt command"),
        )
        .await
        .expect_err("revision from another project");

    assert!(matches!(error, StoreError::SpecRevisionNotFound { .. }));
}

#[tokio::test]
async fn sequence_rejects_a_revision_owned_by_a_sibling_initiative() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-reject-sibling-initiative-revision";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let sibling = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-sibling-initiative".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                path: "P01/I02".into(),
                title: "Sibling initiative".into(),
            }
            .normalize()
            .expect("initiative command"),
        )
        .await
        .expect("sibling initiative");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-sibling-initiative-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: sibling.workspace_sequence,
                revision_path: "P01/I02/V01".into(),
                artifact_uri: "plans/specs/I02.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("sibling revision");

    let error = store
        .execute(
            &AdoptSpecRevisionRequest {
                command_id: "cmd-adopt-sibling-initiative-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                sequence_path: sequence_id,
                spec_revision_path: "P01/I02/V01".into(),
            }
            .normalize()
            .expect("adopt command"),
        )
        .await
        .expect_err("revision from sibling initiative");

    assert!(matches!(error, StoreError::SpecRevisionNotFound { .. }));
}

#[tokio::test]
async fn archived_sequence_cannot_adopt_a_spec_revision() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-adopt-archived-sequence";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-adopt-archived-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                revision_path: "P01/I01/V02".into(),
                artifact_uri: "plans/specs/I01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    let archived = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-sequence-before-adopt".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                path: sequence_id.clone(),
                archived: true,
                reason: "Sequence paused".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive sequence");

    let error = store
        .execute(
            &AdoptSpecRevisionRequest {
                command_id: "cmd-adopt-on-archived-sequence".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                sequence_path: sequence_id.clone(),
                spec_revision_path: "P01/I01/V02".into(),
            }
            .normalize()
            .expect("adopt command"),
        )
        .await
        .expect_err("archived sequence adoption");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Sequence,
            path,
        } if path == sequence_id
    ));
}

#[tokio::test]
async fn archived_cycle_cannot_rebase_to_a_spec_revision() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-rebase-archived-cycle";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-rebase-archived-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                revision_path: "P01/I01/V02".into(),
                artifact_uri: "plans/specs/I01.md".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    let archived = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-cycle-before-rebase".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                path: "P01/I01/S01/C01".into(),
                archived: true,
                reason: "Cycle paused".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive cycle");

    let error = store
        .execute(
            &RebaseCycleRequest {
                command_id: "cmd-rebase-on-archived-cycle".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                cycle_path: "P01/I01/S01/C01".into(),
                spec_revision_path: "P01/I01/V02".into(),
                reason: "Requirements changed".into(),
            }
            .normalize()
            .expect("rebase command"),
        )
        .await
        .expect_err("archived cycle rebase");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Cycle,
            path,
        } if path == "P01/I01/S01/C01"
    ));
}

#[tokio::test]
async fn archived_target_cannot_be_updated_and_diagnostic_names_its_kind_and_path() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-update-archived-target";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Task,
        &fixture.task_id,
        true,
        "cmd-archive-update-target",
    )
    .await
    .expect("archive task");

    let error = store
        .execute(
            &UpdateEntityRequest {
                command_id: "cmd-update-archived-target".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                path: fixture.task_id.clone(),
                new_path: None,
                title: Some("Updated title".into()),
            }
            .normalize()
            .expect("update command"),
        )
        .await
        .expect_err("update archived task");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Task,
            path,
        } if path == fixture.task_id
    ));
}

#[tokio::test]
async fn entity_under_archived_ancestor_cannot_be_updated_and_names_that_ancestor() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-update-archived-ancestor";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Sequence,
        &fixture.sequence_id,
        true,
        "cmd-archive-update-ancestor",
    )
    .await
    .expect("archive sequence");

    let error = store
        .execute(
            &UpdateEntityRequest {
                command_id: "cmd-update-under-archived-ancestor".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                path: fixture.task_id,
                new_path: None,
                title: Some("Updated title".into()),
            }
            .normalize()
            .expect("update command"),
        )
        .await
        .expect_err("update under archived sequence");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Sequence,
            path,
        } if path == fixture.sequence_id
    ));
}

#[tokio::test]
async fn archived_hierarchy_requires_parent_first_restoration() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-restore-order";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let cycle_archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Cycle,
        &fixture.cycle_id,
        true,
        "cmd-archive-cycle-for-restore",
    )
    .await
    .expect("archive cycle");
    let sequence_archived = set_archived(
        &store,
        workspace,
        cycle_archived.workspace_sequence,
        EntityKind::Sequence,
        &fixture.sequence_id,
        true,
        "cmd-archive-sequence-for-restore",
    )
    .await
    .expect("archive sequence");

    let error = set_archived(
        &store,
        workspace,
        sequence_archived.workspace_sequence,
        EntityKind::Cycle,
        &fixture.cycle_id,
        false,
        "cmd-restore-cycle-too-early",
    )
    .await
    .expect_err("restore child beneath archived ancestor");
    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Sequence,
            path,
        } if path == fixture.sequence_id
    ));

    let sequence_restored = set_archived(
        &store,
        workspace,
        sequence_archived.workspace_sequence,
        EntityKind::Sequence,
        &fixture.sequence_id,
        false,
        "cmd-restore-sequence-first",
    )
    .await
    .expect("restore sequence");
    set_archived(
        &store,
        workspace,
        sequence_restored.workspace_sequence,
        EntityKind::Cycle,
        &fixture.cycle_id,
        false,
        "cmd-restore-cycle-second",
    )
    .await
    .expect("restore cycle");
}
