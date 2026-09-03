use super::completion::{
    CompletionContractError, CompletionContractId, CompletionContractReference, contract_for_test,
    contract_with_claim_metadata_for_test, contract_with_effect_metadata_for_test,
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
fn completion_registry_owns_the_complete_claim_capability_matrix() {
    use ArtifactClassification as Artifact;
    use CompletionContractId as Contract;
    use FindingCapability as Findings;

    let expected = [
        (
            Contract::RetiredPlanningReview,
            Findings::Review,
            true,
            Artifact::None,
            false,
        ),
        (
            Contract::PlanningReview,
            Findings::Review,
            true,
            Artifact::None,
            false,
        ),
        (
            Contract::TaskImplementation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::TaskReview,
            Findings::Review,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedCycleVerification,
            Findings::None,
            false,
            Artifact::Verification,
            false,
        ),
        (
            Contract::CycleVerificationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::CycleReview,
            Findings::Review,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedCyclePublication,
            Findings::None,
            false,
            Artifact::Publication,
            false,
        ),
        (
            Contract::CyclePublicationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedCycleCleanup,
            Findings::None,
            false,
            Artifact::Cleanup,
            false,
        ),
        (
            Contract::CycleCleanupAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedInitiativeVerification,
            Findings::None,
            false,
            Artifact::Verification,
            false,
        ),
        (
            Contract::InitiativeVerificationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::InitiativeReview,
            Findings::Review,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ArchitecturalReview,
            Findings::ArchitecturalReview,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedProjectFinalization,
            Findings::None,
            false,
            Artifact::Finalization,
            true,
        ),
        (
            Contract::ProjectFinalizationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ProjectReview,
            Findings::Review,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedPlanGeneration,
            Findings::None,
            false,
            Artifact::Generation,
            false,
        ),
        (
            Contract::PlanGenerationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::ManagedProjectPublication,
            Findings::None,
            false,
            Artifact::Publication,
            false,
        ),
        (
            Contract::ProjectPublicationAttestation,
            Findings::None,
            false,
            Artifact::None,
            false,
        ),
        (
            Contract::Adjudication,
            Findings::Adjudication,
            false,
            Artifact::None,
            false,
        ),
    ];

    for (id, findings, candidate_review, artifact, classifies_version) in expected {
        let contract = CompletionContractReference::current(id)
            .resolve()
            .expect("current registered contract");
        assert_eq!(contract.finding_capability(), findings);
        assert_eq!(contract.candidate_review(), candidate_review);
        assert_eq!(contract.artifact(), artifact);
        assert_eq!(contract.classifies_version(), classifies_version);
    }
}

#[test]
fn active_attestation_contracts_freeze_exact_guidance_questions_and_observation() {
    use crate::{AttestationContractRevision, AttestationObservationPolicy, GuidanceId};

    let expected = [
        (
            ActionKind::CycleVerification,
            CompletionContractId::CycleVerificationAttestation,
            CompletionContractId::ManagedCycleVerification,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
            "Have the affected unit tests and necessary focused integration tests completed successfully?",
        ),
        (
            ActionKind::CyclePublication,
            CompletionContractId::CyclePublicationAttestation,
            CompletionContractId::ManagedCyclePublication,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
            "Has the cycle been published and its remote state read back successfully?",
        ),
        (
            ActionKind::CycleCleanup,
            CompletionContractId::CycleCleanupAttestation,
            CompletionContractId::ManagedCycleCleanup,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
            "Have role-owned processes been closed and applicable cargo clean completed successfully?",
        ),
        (
            ActionKind::InitiativeVerification,
            CompletionContractId::InitiativeVerificationAttestation,
            CompletionContractId::ManagedInitiativeVerification,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
            "Has the complete repository gate completed successfully for this initiative?",
        ),
        (
            ActionKind::ProjectFinalization,
            CompletionContractId::ProjectFinalizationAttestation,
            CompletionContractId::ManagedProjectFinalization,
            GuidanceId::Versioning,
            AttestationObservationPolicy::ReconcileDeclaredScopes,
            "Have project finalization and the source-backed SemVer decision been completed?",
        ),
        (
            ActionKind::PlanGeneration,
            CompletionContractId::PlanGenerationAttestation,
            CompletionContractId::ManagedPlanGeneration,
            GuidanceId::Workflow,
            AttestationObservationPolicy::ReconcileDeclaredScopes,
            "Has the accepted project plan been generated and checked successfully?",
        ),
        (
            ActionKind::ProjectPublication,
            CompletionContractId::ProjectPublicationAttestation,
            CompletionContractId::ManagedProjectPublication,
            GuidanceId::Workflow,
            AttestationObservationPolicy::RequireUnchanged,
            "Has the project been published and its remote state read back successfully?",
        ),
    ];

    for (action, attestation, _, guidance, observation, question) in expected {
        let spec = action_spec(action).expect("active action");
        assert_eq!(spec.completion_contract().id(), attestation);
        let definition = spec
            .completion_contract()
            .resolve()
            .and_then(|contract| contract.attestation())
            .expect("active attestation provider");
        let target = match spec.target() {
            TargetKind::Cycle => crate::ActionTarget::Revision(crate::RevisionPath::new(
                crate::PlanningPath::parse("P01/I01/S01/C01").expect("cycle path"),
                crate::PathVersion::INITIAL,
            )),
            TargetKind::Initiative => crate::ActionTarget::Revision(crate::RevisionPath::new(
                crate::PlanningPath::parse("P01/I01").expect("initiative path"),
                crate::PathVersion::INITIAL,
            )),
            TargetKind::Project => crate::ActionTarget::Revision(crate::RevisionPath::new(
                crate::PlanningPath::parse("P01").expect("project path"),
                crate::PathVersion::INITIAL,
            )),
            _ => panic!("unexpected attestation target"),
        };
        let prompt = definition.prompt(action, target).expect("canonical prompt");
        assert_eq!(prompt.guidance(), guidance);
        assert_eq!(prompt.question(), question);
        assert_eq!(
            prompt.contract_revision(),
            AttestationContractRevision::INITIAL
        );
        assert_eq!(prompt.observation_policy(), observation);
        assert_eq!(prompt.action(), action);
        assert_eq!(prompt.target(), target);
        assert_eq!(spec.executor(), ExecutorKind::Coordinator);
        assert_eq!(
            spec.completion_contract()
                .resolve()
                .and_then(|contract| contract.host_capability()),
            Some(crate::HostCapabilityId::Attestation)
        );
    }

    let mut managed = ACTIONS.to_vec();
    for (action, attestation, managed_effect, _, _, _) in expected {
        let index = managed
            .iter()
            .position(|spec| spec.action() == action)
            .expect("active attestation action");
        let original = managed[index];
        assert_eq!(original.completion_contract().id(), attestation);

        managed[index].completion = managed_effect;
        let substituted = managed[index];
        assert_eq!(substituted.action(), original.action());
        assert_eq!(substituted.target(), original.target());
        assert_eq!(substituted.prerequisites(), original.prerequisites());
        assert_eq!(substituted.executor(), ExecutorKind::ExternalEffect);
        let contract = substituted
            .completion_contract()
            .resolve()
            .expect("dormant managed-effect contract");
        assert!(contract.attestation().is_none());
        assert_eq!(contract.host_capability(), None);
    }
    assert_eq!(validate_declaration(&managed), Ok(()));

    for (action, attestation, _, _, _, _) in expected {
        managed
            .iter_mut()
            .find(|spec| spec.action() == action)
            .expect("substituted action")
            .completion = attestation;
    }
    assert_eq!(managed, ACTIONS);
    assert_eq!(validate_declaration(&managed), Ok(()));
}

#[test]
fn declaration_accepts_resolution_guard_relocation_and_sequence_targets() {
    assert!(TargetKind::Sequence.matches(crate::EntityKind::Sequence));
    assert!(!TargetKind::Sequence.matches(crate::EntityKind::Cycle));

    let mut changed = ACTIONS.to_vec();
    let finalization = changed
        .iter()
        .position(|spec| spec.action() == ActionKind::ProjectFinalization)
        .expect("project finalization");
    let review = changed
        .iter()
        .position(|spec| spec.action() == ActionKind::ProjectReview)
        .expect("project review");
    let guards = changed[finalization].resolution_guards;
    changed[finalization].resolution_guards = &[];
    changed[review].resolution_guards = guards;

    assert_eq!(validate_declaration(&changed), Ok(()));
    assert!(changed[finalization].resolution_guards().is_empty());
    assert_eq!(changed[review].resolution_guards(), guards);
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
        Ok(())
    );

    assert_eq!(
        validate_completion_contract(contract_for_test(
            ExecutorKind::Worker,
            OutcomePolicy::Implementation,
            VerificationProfile::Task,
            ProfileId::Worker,
            BasisTransitionPolicy::ExternalSource,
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

    let candidate = contract_for_test(
        ExecutorKind::Reviewer,
        OutcomePolicy::Review,
        VerificationProfile::None,
        ProfileId::PlanningReviewer,
        BasisTransitionPolicy::ReadOnly,
        AssignmentBasisMode::CandidatePackage,
    );
    assert_eq!(
        validate_completion_contract(contract_with_claim_metadata_for_test(
            candidate,
            FindingCapability::Review,
            false,
            ArtifactClassification::None,
            false,
        )),
        Err(CompletionContractError::CandidateReview)
    );

    let finalization = contract_for_test(
        ExecutorKind::ExternalEffect,
        OutcomePolicy::Finalization,
        VerificationProfile::Project,
        ProfileId::None,
        BasisTransitionPolicy::ExternalSource,
        AssignmentBasisMode::Lifecycle,
    );
    assert_eq!(
        validate_completion_contract(contract_with_claim_metadata_for_test(
            finalization,
            FindingCapability::None,
            false,
            ArtifactClassification::Publication,
            true,
        )),
        Err(CompletionContractError::SourcePayload)
    );

    let mut assignment = ACTIONS.to_vec();
    assignment[1].completion = completion::CompletionContractId::PlanningReview;
    assert_eq!(
        validate_declaration(&assignment),
        Err(DeclarationError::InvalidAssignmentBasis)
    );

    let mut finding_assignment = ACTIONS.to_vec();
    finding_assignment
        .iter_mut()
        .find(|spec| spec.action == ActionKind::Adjudication)
        .expect("adjudication")
        .completion = completion::CompletionContractId::TaskImplementation;
    assert_eq!(
        validate_declaration(&finding_assignment),
        Err(DeclarationError::InvalidAssignmentBasis)
    );

    let mut wrong_review_target = ACTIONS.to_vec();
    wrong_review_target
        .iter_mut()
        .find(|spec| spec.action == ActionKind::CycleReview)
        .expect("cycle review")
        .completion = CompletionContractId::ArchitecturalReview;
    assert_eq!(
        validate_declaration(&wrong_review_target),
        Err(DeclarationError::InvalidAssignmentBasis)
    );

    let mut wrong_artifact_chain = ACTIONS.to_vec();
    wrong_artifact_chain
        .iter_mut()
        .find(|spec| spec.action == ActionKind::CyclePublication)
        .expect("cycle publication")
        .completion = CompletionContractId::ManagedCycleCleanup;
    assert_eq!(
        validate_declaration(&wrong_artifact_chain),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );

    let verification_provider = contract_for_test(
        ExecutorKind::ExternalEffect,
        OutcomePolicy::Verification,
        VerificationProfile::Cycle,
        ProfileId::None,
        BasisTransitionPolicy::ReadOnly,
        AssignmentBasisMode::Lifecycle,
    );
    assert_eq!(
        validate_completion_contract(contract_with_effect_metadata_for_test(
            verification_provider,
            BasisTransitionPolicy::ExternalSource,
            SourcePayloadCapability::Publication,
            ArtifactClassification::Publication,
            ArtifactRequirement::None,
            false,
        )),
        Err(CompletionContractError::Artifact)
    );
    assert_eq!(
        validate_completion_contract(contract_with_effect_metadata_for_test(
            verification_provider,
            BasisTransitionPolicy::ExternalSource,
            SourcePayloadCapability::Verification,
            ArtifactClassification::Verification,
            ArtifactRequirement::None,
            false,
        )),
        Ok(())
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
        ActionKind::TaskReview,
        PrerequisiteScope::SameTarget,
    )];
    let mut cyclic = ACTIONS.to_vec();
    cyclic
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskImplementation)
        .expect("task implementation")
        .prerequisites = CYCLE;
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
fn prerequisite_scopes_must_match_both_declared_target_kinds() {
    const WRONG_SAME_TARGET: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::TaskReview,
        PrerequisiteScope::SameTarget,
    )];
    let mut wrong_same_target = ACTIONS.to_vec();
    wrong_same_target
        .iter_mut()
        .find(|spec| spec.action == ActionKind::CycleVerification)
        .expect("cycle verification")
        .prerequisites = WRONG_SAME_TARGET;
    assert_eq!(
        validate_declaration(&wrong_same_target),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );

    const WRONG_SELECTED_PLANNING: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::TaskReview,
        PrerequisiteScope::SelectedPlanning,
    )];
    let mut wrong_selected_planning = ACTIONS.to_vec();
    wrong_selected_planning
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskImplementation)
        .expect("task implementation")
        .prerequisites = WRONG_SELECTED_PLANNING;
    assert_eq!(
        validate_declaration(&wrong_selected_planning),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );

    const WRONG_DESCENDANT: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::CycleCleanup,
        PrerequisiteScope::Descendants(TargetKind::Task),
    )];
    let mut wrong_descendant = ACTIONS.to_vec();
    wrong_descendant
        .iter_mut()
        .find(|spec| spec.action == ActionKind::InitiativeVerification)
        .expect("initiative verification")
        .prerequisites = WRONG_DESCENDANT;
    assert_eq!(
        validate_declaration(&wrong_descendant),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );

    const WRONG_DEPENDENCY: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::TaskReview,
        PrerequisiteScope::Dependencies(TargetKind::Cycle),
    )];
    let mut wrong_dependency = ACTIONS.to_vec();
    wrong_dependency
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskImplementation)
        .expect("task implementation")
        .prerequisites = WRONG_DEPENDENCY;
    assert_eq!(
        validate_declaration(&wrong_dependency),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );

    const UNSUPPORTED_DEPENDENCY_KIND: &[PrerequisiteSpec] = &[prerequisite(
        ActionKind::ProjectReview,
        PrerequisiteScope::Dependencies(TargetKind::Project),
    )];
    let mut unsupported_dependency_kind = ACTIONS.to_vec();
    unsupported_dependency_kind
        .iter_mut()
        .find(|spec| spec.action == ActionKind::PlanGeneration)
        .expect("plan generation")
        .prerequisites = UNSUPPORTED_DEPENDENCY_KIND;
    assert_eq!(
        validate_declaration(&unsupported_dependency_kind),
        Err(DeclarationError::InvalidPrerequisitePolicy)
    );
}

#[test]
fn resolution_closure_routes_must_be_unique_and_hierarchically_possible() {
    const DUPLICATE_SEQUENCE_ROUTES: &[ResolutionClosureRoute] = &[
        ResolutionClosureRoute::new(
            TargetKind::Sequence,
            ResolutionClosure::Descendants(TargetKind::Cycle),
        ),
        ResolutionClosureRoute::new(
            TargetKind::Sequence,
            ResolutionClosure::Descendants(TargetKind::Cycle),
        ),
    ];
    const INVALID_DESCENDANT: &[ResolutionClosureRoute] = &[ResolutionClosureRoute::new(
        TargetKind::Sequence,
        ResolutionClosure::Descendants(TargetKind::Initiative),
    )];
    const INVALID_SPECIAL_TARGET: &[ResolutionClosureRoute] = &[ResolutionClosureRoute::new(
        TargetKind::Candidate,
        ResolutionClosure::Target,
    )];

    for closure in [
        ResolutionClosurePolicy::exact(DUPLICATE_SEQUENCE_ROUTES),
        ResolutionClosurePolicy::exact(INVALID_DESCENDANT),
        ResolutionClosurePolicy::exact(INVALID_SPECIAL_TARGET),
        ResolutionClosurePolicy::through(TargetKind::Finding),
    ] {
        let mut changed = ACTIONS.to_vec();
        changed
            .iter_mut()
            .find(|spec| spec.action == ActionKind::TaskReview)
            .expect("task review")
            .resolution = ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure,
        };
        assert_eq!(
            validate_declaration(&changed),
            Err(DeclarationError::InvalidResolutionPolicy)
        );
    }

    let mut unclosable_default = ACTIONS.to_vec();
    unclosable_default
        .iter_mut()
        .find(|spec| spec.action == ActionKind::TaskReview)
        .expect("task review")
        .resolution = ResolutionPolicy::Findings {
        disposition: FindingDisposition::Standard,
        allow_same_version: true,
        closure: ResolutionClosurePolicy::exact(&[]),
    };
    assert_eq!(
        validate_declaration(&unclosable_default),
        Err(DeclarationError::InvalidResolutionPolicy)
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
