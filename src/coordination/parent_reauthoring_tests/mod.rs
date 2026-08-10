pub(super) mod authority;
pub(super) mod candidate;
pub(super) mod closure;
pub(super) mod completion;
pub(super) mod creation;
pub(super) mod opening;
pub(super) mod reconciliation;
pub(super) mod replay;
pub(super) mod returning;
pub(super) mod review;
pub(super) mod status;

use crate::coordination::{
    domain::{
        AuthoredCreateIntent, CanonicalRepositoryRoot, ContextDigest,
        CoordinatorCreateAuthorization, CreateRequestKey, Title, WorkspaceAllocationCursor,
        WorkspaceDisplayLabel, WorkspaceId, WorkspaceProvenanceKey,
    },
    lifecycle::{ActionRecord, CoordinatorCreateResolutionRequest, LifecycleError},
    path::HierarchyPath,
    role::CoordinatorCreateResult,
    role_tests::{PolicyRepository, checkout_lifecycle_action_with_git},
    store::CoordinationStore,
};

pub(super) async fn checkout_reauthoring_author(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    scope: &HierarchyPath,
    repository: &PolicyRepository,
) -> (ActionRecord, ContextDigest) {
    let action = store
        .next_action(workspace, scope)
        .await
        .expect("reauthoring author action");
    let context = checkout_lifecycle_action_with_git(store, repository, action.clone(), 100).await;
    (action, context)
}

pub(super) async fn resolve_reauthoring_create_authorization(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &PolicyRepository,
    action: &ActionRecord,
    context: &ContextDigest,
    parent: &HierarchyPath,
) -> Result<CoordinatorCreateAuthorization, LifecycleError> {
    let repository_root = CanonicalRepositoryRoot::normalize(
        repository
            .path()
            .join(".git")
            .canonicalize()
            .expect("canonical repository identity")
            .to_string_lossy(),
    )
    .expect("canonical repository root");
    let worktree_root = CanonicalRepositoryRoot::normalize(
        repository
            .path()
            .canonicalize()
            .expect("canonical worktree")
            .to_string_lossy(),
    )
    .expect("canonical worktree root");
    let actor_provenance = WorkspaceProvenanceKey::for_repository(&repository_root);
    let cursor = WorkspaceAllocationCursor::new(store.workspace_cursor(workspace).await.unwrap())
        .expect("workspace cursor");
    store
        .resolve_coordinator_create_authorization(CoordinatorCreateResolutionRequest {
            actor_provenance: &actor_provenance,
            actor_repository: &repository_root,
            actor_worktree: &worktree_root,
            target_workspace_id: workspace,
            reference_path: &action.target_path,
            reference_generation: action.generation,
            reference_context: context,
            parent,
            expected_cursor: cursor,
        })
        .await
}

pub(super) async fn create_with_authorization(
    store: &CoordinationStore,
    _repository: &PolicyRepository,
    parent: HierarchyPath,
    title: &str,
    authorization: CoordinatorCreateAuthorization,
) -> Result<CoordinatorCreateResult, crate::coordination::store::CoordinationStoreError> {
    let canonical_repository = authorization.frozen.actor.canonical_repository.clone();
    let actor_provenance = authorization.frozen.actor.provenance_key.clone();
    let title = Title::normalize(title).expect("creation title");
    let expected_cursor = authorization.expected_cursor;
    let request_key = CreateRequestKey::derive(
        &canonical_repository,
        Some(&parent),
        &title,
        expected_cursor,
        Some((
            &authorization.frozen.assignment_path,
            authorization.frozen.generation,
            &authorization.context_digest,
        )),
    )
    .expect("create request key");
    let workspace_title = Title::normalize("Reauthoring workspace").expect("workspace title");
    let display_label =
        WorkspaceDisplayLabel::for_repository(workspace_title.as_str(), &canonical_repository)
            .expect("workspace display label");
    store
        .create(AuthoredCreateIntent {
            request_key,
            parent: Some(parent),
            title,
            expected_cursor,
            actor_provenance,
            actor_repository: canonical_repository,
            workspace_title,
            display_label,
            authorization: Some(authorization),
        })
        .await
}
