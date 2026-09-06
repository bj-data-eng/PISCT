//! Received inspection projections are not authority-produced snapshots.
//!
//! One field declaration supplies both phases. Only the received phase supports
//! deserialization; it has no constructor or conversion into an owner-produced
//! view and is never accepted by a core command.
//!
//! ```compile_fail
//! let _: pisct_core::DocumentView = serde_json::from_str("{}").unwrap();
//! ```
//! ```compile_fail
//! fn promote(value: pisct_core::received::DocumentView) -> pisct_core::DocumentView {
//!     value
//! }
//! ```

pub(crate) struct Phase<const RECEIVED: bool>;
pub(crate) trait Receivable {}
impl Receivable for Phase<true> {}

/// Received, read-only `ReviewDocumentView`; never an owner-produced value.
pub type ReviewDocumentView = crate::ReviewDocumentView<true>;
/// Received, read-only `ReviewScopesView`; never an owner-produced value.
pub type ReviewScopesView = crate::ReviewScopesView<true>;
/// Received, read-only `CandidateDeltaView`; never an owner-produced value.
pub type CandidateDeltaView = crate::CandidateDeltaView<true>;
/// Received, read-only `ExpandedReferenceView`; never an owner-produced value.
pub type ExpandedReferenceView = crate::ExpandedReferenceView<true>;
/// Received, read-only `PlanningReviewPackageView`; never an owner-produced value.
pub type PlanningReviewPackageView = crate::PlanningReviewPackageView<true>;
/// Received, read-only `AssignmentEvidenceView`; never an owner-produced value.
pub type AssignmentEvidenceView = crate::AssignmentEvidenceView<true>;
/// Received, read-only `CandidateEvidenceView`; never an owner-produced value.
pub type CandidateEvidenceView = crate::CandidateEvidenceView<true>;
/// Received, read-only `SourceReviewEvidenceView`; never an owner-produced value.
pub type SourceReviewEvidenceView = crate::SourceReviewEvidenceView<true>;
/// Received, read-only `RoleAssignmentView`; never an owner-produced value.
pub type RoleAssignmentView = crate::RoleAssignmentView<true>;
/// Received, read-only `PlanningRelationship`; never an owner-produced value.
pub type PlanningRelationship = crate::PlanningRelationship<true>;
/// Received, read-only `ScopedPlanningGit`; never an owner-produced value.
pub type ScopedPlanningGit = crate::ScopedPlanningGit<true>;
/// Received, read-only `DocumentView`; never an owner-produced value.
pub type DocumentView = crate::DocumentView<true>;
/// Received, read-only `CandidatePackageView`; never an owner-produced value.
pub type CandidatePackageView = crate::CandidatePackageView<true>;
/// Received, read-only `FindingContextView`; never an owner-produced value.
pub type FindingContextView = crate::FindingContextView<true>;
/// Received, read-only `RoleContextView`; never an owner-produced value.
pub type RoleContextView = crate::RoleContextView<true>;
/// Received completion summary; never an authoritative submission.
pub type RoleSubmissionView = crate::RoleSubmissionView<true>;
/// Received implementation summary without physical Git evidence.
pub type ImplementationCompletionView = crate::ImplementationCompletionView<true>;
/// Received exact frozen role evidence; never an originating record.
pub type RoleEvidenceView = crate::RoleEvidenceView<true>;
/// Received, read-only `ExecutionContextView`; never an owner-produced value.
pub type ExecutionContextView = crate::ExecutionContextView<true>;
/// Received, read-only `ConfirmationContextView`; never an owner-produced value.
pub type ConfirmationContextView = crate::ConfirmationContextView<true>;
