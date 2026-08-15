pub(super) mod assignments_dependencies;
pub(super) mod direct_reopen;
pub(super) mod findings_reviews;
pub(super) mod hierarchy_documents;
pub(super) mod issues;
pub(super) mod lifecycle_generation;
#[expect(
    dead_code,
    reason = "the v8 parent-session catalog is removed before T03 replaces its remaining live-call compile coupling"
)]
pub(super) mod parent_reauthoring;
pub(super) mod planning_review;
pub(super) mod verification_git_publication;

mod common;
