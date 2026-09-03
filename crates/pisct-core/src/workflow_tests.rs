use super::completion::{
    CompletionContractError, CompletionContractId, CompletionContractReference, contract_for_test,
    validate_completion_contract,
};
use super::*;

#[test]
fn invocation_generates_identity_serde_and_complete_active_matrix() {
    assert_eq!(validate_declaration(ACTIONS), Ok(()));
    let declaration = declaration().collect::<Vec<_>>();
    assert_eq!(declaration.len(), ACTIONS.len());
    assert!(
        declaration
            .windows(2)
            .all(|pair| pair[0].precedence() < pair[1].precedence())
    );
    assert_eq!(
        serde_json::to_string(&ActionKind::CycleCleanup).expect("serialize"),
        "\"cycle_cleanup\""
    );
    assert_eq!(
        serde_json::from_str::<ActionKind>("\"cycle_cleanup\"").expect("deserialize"),
        ActionKind::CycleCleanup
    );
    assert_eq!(ActionKind::CycleCleanup.canonical_name(), "cycle_cleanup");
    assert_eq!(
        action_spec(ActionKind::PlanningReview)
            .expect("active")
            .assignment_basis(),
        AssignmentBasisMode::CandidatePackage
    );
}

#[test]
fn completion_contract_revisions_and_identities_fail_closed() {
    assert_eq!(
        CompletionContractRevision::new(0)
            .expect_err("zero cannot identify a contract revision")
            .kind(),
        crate::ErrorKind::InvalidInput
    );
    assert_eq!(
        CompletionContractRevision::new(1).expect("initial revision"),
        CompletionContractRevision::INITIAL
    );

    let current = CompletionContractReference::current(CompletionContractId::PlanningReview);
    assert!(current.resolve().is_some());
    let future = serde_json::from_value::<CompletionContractReference>(serde_json::json!({
        "id": "planning_review",
        "revision": 2
    }))
    .expect("a positive historical revision has a canonical wire form");
    assert!(future.resolve().is_none());
    assert!(
        serde_json::from_value::<CompletionContractReference>(serde_json::json!({
            "id": "unknown_provider",
            "revision": 1
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CompletionContractReference>(serde_json::json!({
            "id": "planning_review",
            "revision": 1,
            "extra": true
        }))
        .is_err()
    );
}

#[test]
fn duplicate_identity_precedence_and_dangling_links_are_rejected() {
    let mut duplicate_identity = ACTIONS.to_vec();
    duplicate_identity[1].action = duplicate_identity[0].action;
    assert_eq!(
        validate_declaration(&duplicate_identity),
        Err(DeclarationError::DuplicateAction)
    );

    let mut duplicate_precedence = ACTIONS.to_vec();
    duplicate_precedence[1].precedence = duplicate_precedence[0].precedence;
    assert_eq!(
        validate_declaration(&duplicate_precedence),
        Err(DeclarationError::DuplicatePrecedence)
    );

    let mut dangling = ACTIONS.to_vec();
    dangling[0].active = false;
    assert_eq!(
        validate_declaration(&dangling),
        Err(DeclarationError::DanglingPrerequisite)
    );
}

#[test]
fn policy_contradictions_are_rejected() {
    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::Worker,
            OutcomePolicy::Review,
            VerificationProfile::Task,
            ProfileId::Worker,
            BasisTransitionPolicy::ImplementationSource,
            AssignmentBasisMode::Lifecycle,
        )),
        Err(CompletionContractError::Executor)
    );

    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::Worker,
            OutcomePolicy::Implementation,
            VerificationProfile::Task,
            ProfileId::PlanningReviewer,
            BasisTransitionPolicy::ImplementationSource,
            AssignmentBasisMode::Lifecycle,
        )),
        Err(CompletionContractError::Profile)
    );

    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::ExternalEffect,
            OutcomePolicy::Verification,
            VerificationProfile::None,
            ProfileId::None,
            BasisTransitionPolicy::ReadOnly,
            AssignmentBasisMode::Lifecycle,
        )),
        Err(CompletionContractError::Verification)
    );

    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::Worker,
            OutcomePolicy::Implementation,
            VerificationProfile::Task,
            ProfileId::Worker,
            BasisTransitionPolicy::ReadOnly,
            AssignmentBasisMode::Lifecycle,
        )),
        Err(CompletionContractError::BasisTransition)
    );

    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::Reviewer,
            OutcomePolicy::Review,
            VerificationProfile::None,
            ProfileId::PlanningReviewer,
            BasisTransitionPolicy::ReadOnly,
            AssignmentBasisMode::SourceReview,
        )),
        Err(CompletionContractError::AssignmentBasis)
    );

    let mut assignment = ACTIONS.to_vec();
    assignment[1].completion = completion::CompletionContractId::PlanningReview;
    assert_eq!(
        validate_declaration(&assignment),
        Err(DeclarationError::InvalidAssignmentBasis)
    );

    let mut terminal = ACTIONS.to_vec();
    terminal[13].optional = true;
    assert_eq!(
        validate_declaration(&terminal),
        Err(DeclarationError::InvalidTerminalPolicy)
    );
}

#[test]
fn cycles_and_unreachable_actions_are_rejected() {
    const CYCLE: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::ProjectPublication,
        PrerequisiteScope::SameTarget,
    )];
    let mut cyclic = ACTIONS.to_vec();
    cyclic[0].prerequisites = CYCLE;
    assert_eq!(
        validate_declaration(&cyclic),
        Err(DeclarationError::PrecedenceCycle)
    );

    let mut unreachable = ACTIONS.to_vec();
    unreachable[1].prerequisites = &[];
    assert_eq!(
        validate_declaration(&unreachable),
        Err(DeclarationError::UnreachableCompletion)
    );
}

#[test]
fn deactivation_preserves_known_identity_but_removes_live_authority() {
    let mut changed = ACTIONS.to_vec();
    let adjudication = changed
        .iter_mut()
        .find(|spec| spec.action == ActionKind::Adjudication)
        .expect("known optional action");
    adjudication.active = false;

    assert_eq!(validate_declaration(&changed), Ok(()));
    assert!(action_spec_in(&changed, ActionKind::Adjudication).is_none());
    assert!(known_action_spec_in(&changed, ActionKind::Adjudication).is_some());
    assert_eq!(
        serde_json::from_str::<ActionKind>("\"adjudication\"").expect("historical identity"),
        ActionKind::Adjudication
    );
}

#[test]
fn an_optional_registry_extension_needs_no_consumer_index() {
    let extension = *ACTIONS.last().expect("optional extension");
    let mut changed = ACTIONS[..ACTIONS.len() - 1].to_vec();
    assert_eq!(validate_declaration(&changed), Ok(()));

    changed.push(extension);
    assert_eq!(validate_declaration(&changed), Ok(()));
    assert_eq!(
        known_action_spec_in(&changed, extension.action()),
        Some(&extension)
    );
}

#[test]
fn declaration_order_drives_precedence_without_consumer_indexes() {
    let mut changed = ACTIONS.to_vec();
    changed.swap(0, 1);
    changed[0].precedence = 10;
    changed[1].precedence = 20;

    assert_eq!(validate_declaration(&changed), Ok(()));
    assert_eq!(changed[0].action(), ActionKind::TaskImplementation);
    assert_eq!(changed[1].action(), ActionKind::PlanningReview);
    assert_eq!(
        known_action_spec_in(&changed, ActionKind::PlanningReview)
            .expect("known")
            .precedence(),
        20
    );
}

#[test]
fn declaration_owns_same_version_rework_routing() {
    assert_eq!(
        known_action_spec(ActionKind::TaskReview)
            .expect("declared task review")
            .rework_action_for(crate::EntityKind::Task),
        Some(ActionKind::TaskImplementation)
    );
    assert_eq!(
        known_action_spec(ActionKind::CycleReview)
            .expect("declared cycle review")
            .rework_action_for(crate::EntityKind::Task),
        Some(ActionKind::TaskImplementation)
    );
    assert_eq!(
        known_action_spec(ActionKind::CycleReview)
            .expect("declared cycle review")
            .rework_action_for(crate::EntityKind::Cycle),
        Some(ActionKind::CycleVerification)
    );

    const SELF_REVIEW: &[ReworkRoute] = &[rework(crate::EntityKind::Task, ActionKind::TaskReview)];
    let mut changed = ACTIONS.to_vec();
    let task_review = changed
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskReview)
        .expect("declared task review");
    task_review.rework_routes = SELF_REVIEW;
    assert_eq!(validate_declaration(&changed), Ok(()));
    assert_eq!(
        known_action_spec_in(&changed, ActionKind::TaskReview)
            .expect("changed task review")
            .rework_action_for(crate::EntityKind::Task),
        Some(ActionKind::TaskReview)
    );

    const WRONG_TARGET: &[ReworkRoute] = &[rework(
        crate::EntityKind::Task,
        ActionKind::CycleVerification,
    )];
    let mut wrong_target = ACTIONS.to_vec();
    wrong_target
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskReview)
        .expect("declared task review")
        .rework_routes = WRONG_TARGET;
    assert_eq!(
        validate_declaration(&wrong_target),
        Err(DeclarationError::InvalidResolutionPolicy)
    );

    const LATER_ACTION: &[ReworkRoute] =
        &[rework(crate::EntityKind::Cycle, ActionKind::CycleCleanup)];
    let mut later_action = ACTIONS.to_vec();
    later_action
        .iter_mut()
        .find(|spec| spec.action == ActionKind::CycleReview)
        .expect("declared cycle review")
        .rework_routes = LATER_ACTION;
    assert_eq!(
        validate_declaration(&later_action),
        Err(DeclarationError::InvalidResolutionPolicy)
    );

    let mut missing = ACTIONS.to_vec();
    missing
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskReview)
        .expect("declared task review")
        .rework_routes = &[];
    assert_eq!(
        validate_declaration(&missing),
        Err(DeclarationError::InvalidResolutionPolicy)
    );

    const MEANINGLESS: &[ReworkRoute] = &[rework(
        crate::EntityKind::Task,
        ActionKind::TaskImplementation,
    )];
    let mut meaningless = ACTIONS.to_vec();
    meaningless
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskImplementation)
        .expect("declared implementation")
        .rework_routes = MEANINGLESS;
    assert_eq!(
        validate_declaration(&meaningless),
        Err(DeclarationError::InvalidResolutionPolicy)
    );
}

#[test]
fn persisted_action_order_is_independent_of_live_precedence() {
    assert!(
        known_action_spec(ActionKind::TaskReview)
            .expect("task review")
            .precedence()
            < known_action_spec(ActionKind::CycleVerification)
                .expect("cycle verification")
                .precedence()
    );
    let mut persisted = vec![ActionKind::TaskReview, ActionKind::CycleVerification];
    persisted.sort_unstable();
    assert_eq!(
        persisted,
        vec![ActionKind::CycleVerification, ActionKind::TaskReview]
    );
    let wire = serde_json::to_string(&persisted).expect("persisted action list");

    let mut reordered = ACTIONS.to_vec();
    reordered.swap(2, 3);
    reordered[2].precedence = 30;
    reordered[3].precedence = 40;
    assert_eq!(validate_declaration(&reordered), Ok(()));
    assert_eq!(
        serde_json::from_str::<Vec<ActionKind>>(&wire).expect("historical action list"),
        persisted
    );
}
