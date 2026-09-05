use schemars::{
    JsonSchema,
    generate::{Contract, SchemaSettings},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    ActionAuthority, ActionAuthorityQuery, ActionKind, ActionTarget, AssignmentEvidence,
    AttemptNumber, AttestationAnswer, AttestationContractRevision, AttestationSubmitted,
    CheckPolicyBasis, CheckoutRole, CompletionInspection, CompletionQuery, CompletionReference,
    ConfigurationBasis, EvidenceBasis, EvidencePackage, ExecutionInspection, ExecutionQuery,
    ExecutionReference, ImplementationStatus, ProjectEpoch, ProjectKey, ProjectRevision,
    RoleAssignment, RoleCheckedOut, RoleKind, RoleSubmission, RoleSubmitted, SourceBasis,
    SubmitAttestation, SubmitRole, ToolchainBasis, VerificationEvidence, WorkspaceName,
};

fn schema_document<T: JsonSchema>(contract: Contract) -> Value {
    let mut settings = SchemaSettings::draft2020_12();
    settings.contract = contract;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

fn assert_local_references_resolve(document: &Value, value: &Value) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                let pointer = reference
                    .strip_prefix('#')
                    .expect("only local JSON Schema references are emitted");
                assert!(
                    document.pointer(pointer).is_some(),
                    "unresolved schema reference {reference}"
                );
            }
            for child in object.values() {
                assert_local_references_resolve(document, child);
            }
        }
        Value::Array(values) => {
            for child in values {
                assert_local_references_resolve(document, child);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

fn definition<'a>(document: &'a Value, name: &str) -> &'a Value {
    document
        .get("$defs")
        .and_then(|definitions| definitions.get(name))
        .unwrap_or_else(|| panic!("missing schema definition {name}"))
}

fn project() -> ProjectKey {
    ProjectKey::new(
        WorkspaceName::new("workspace").expect("workspace"),
        "P01".parse().expect("project path"),
    )
}

fn task_revision() -> crate::RevisionPath {
    "P01/I01/S01/C01/T01/V01".parse().expect("task revision")
}

fn cycle_target() -> ActionTarget {
    ActionTarget::Revision("P01/I01/S01/C01/V01".parse().expect("cycle revision"))
}

fn assert_input<T: DeserializeOwned + JsonSchema>() {}
fn assert_output<T: Serialize + JsonSchema>() {}

#[test]
fn schema_planning_repository_and_purge_surface_has_typed_closure() {
    macro_rules! input {
        ($($type:ty),+ $(,)?) => {$({
            assert_input::<$type>();
            let schema = schema_document::<$type>(Contract::Deserialize);
            assert_local_references_resolve(&schema, &schema);
            assert_eq!(schema["type"], "object");
            assert_eq!(schema["additionalProperties"], false);
        })+};
    }
    input!(
        crate::CreateProjectDraft,
        crate::StartDraft,
        crate::PatchDraft,
        crate::RebaseDraft,
        crate::AbandonDraft,
        crate::PublishDraft,
        crate::EstablishLifecycleBasis,
        crate::ResolveFinding,
        crate::ConfirmCandidate,
        crate::AbandonCandidate,
        crate::SetProjectArchived,
        crate::RepositoryPreviewQuery,
        crate::ConfirmRepository,
        crate::RepositoryFileReferenceQuery,
        crate::RepositoryBlobQuery,
        crate::PlanningPurgePreviewQuery,
        crate::PurgePlanningPath,
        crate::ConfirmationPreviewQuery,
        crate::PlanningReviewPackageQuery,
        crate::PublishedClauseQuery,
        crate::DraftDocumentQuery,
        crate::DraftClauseQuery,
    );
    macro_rules! output {
        ($($type:ty),+ $(,)?) => {$({
            assert_output::<$type>();
            let schema = schema_document::<$type>(Contract::Serialize);
            assert_local_references_resolve(&schema, &schema);
        })+};
    }
    output!(
        crate::DraftCurrent,
        crate::DraftAbandoned,
        crate::CandidateConfirmed,
        crate::CandidateAbandoned,
        crate::ArchiveChanged,
        crate::LifecycleBasisEstablished,
        crate::FindingResolved,
        crate::RepositoryConfirmed,
        crate::RepositoryChangePreview,
        crate::RepositoryFileReference,
        crate::RepositoryBlobEvidence,
        crate::PlanningPurgePreview,
        crate::PlanningPathPurged,
        crate::ConfirmationPreview,
        crate::ProjectSnapshot,
        crate::DraftDocument,
        crate::DraftClause,
        crate::PublishedClause,
        crate::WorkspaceNamesPage,
        crate::WorkspaceProjectsPage,
        crate::PlanningReviewPackageView,
        crate::RoleAssignmentView,
        crate::AssignmentEvidenceView,
    );
}

#[test]
fn schema_readable_review_views_are_closed_objects_without_byte_packages() {
    let package = schema_document::<crate::PlanningReviewPackageView>(Contract::Serialize);
    assert_eq!(package["type"], "object");
    assert_eq!(package["additionalProperties"], false);
    assert_eq!(
        package["properties"]
            .as_object()
            .expect("package fields")
            .len(),
        16
    );
    let assignment = schema_document::<crate::RoleAssignmentView>(Contract::Serialize);
    assert_eq!(assignment["type"], "object");
    assert_eq!(assignment["additionalProperties"], false);
    assert_eq!(
        definition(&assignment, "PlanningReviewPackageView")["type"],
        "object"
    );
    assert!(assignment["properties"]["completion_contract"].is_object());
    assert!(assignment["properties"]["target_kind"].is_object());
    assert!(
        assignment
            .get("$defs")
            .and_then(|defs| defs.get("PlanningReviewPackage"))
            .is_none()
    );
    assert!(
        !assignment
            .to_string()
            .contains("assignment_repository_spans")
    );
    assert_local_references_resolve(&assignment, &assignment);
}

#[test]
fn schema_planning_documents_preserve_real_array_and_recursive_wire_shapes() {
    let wire = json!({
        "project": "P01",
        "entities": [{
            "path": "P01",
            "document": {
                "title": "Project",
                "sections": [{"heading": "Objective", "body": "Markdown **body**.", "children": [
                    {"heading": "Nested", "body": "", "children": []}
                ]}]
            },
            "git_scopes": []
        }],
        "dependencies": [], "references": [], "lineage": []
    });
    let plan: crate::DraftPlan = serde_json::from_value(wire.clone()).expect("literal draft plan");
    assert_eq!(serde_json::to_value(plan).expect("serialize plan"), wire);
    let schema = schema_document::<crate::DraftPlan>(Contract::Deserialize);
    assert_eq!(schema["properties"]["entities"]["type"], "array");
    assert_eq!(schema["properties"]["dependencies"]["type"], "array");
    assert_eq!(schema["properties"]["lineage"]["type"], "array");
    let section = definition(&schema, "DocumentSection");
    assert_eq!(section["additionalProperties"], false);
    assert_eq!(
        section["properties"]["children"]["items"]["$ref"],
        "#/$defs/DocumentSection"
    );
    assert_local_references_resolve(&schema, &schema);

    let references = schema_document::<crate::NamedReferenceSet>(Contract::Serialize);
    assert_eq!(references["type"], "object");
    assert_eq!(references["properties"]["references"]["type"], "array");
    let edit = crate::SectionEdit::remove("1.1".parse().expect("clause"));
    assert_eq!(
        serde_json::to_value(edit).expect("serialize edit"),
        json!({"operation":"remove", "clause":"1.1"})
    );
    let edit_schema = schema_document::<crate::SectionEdit>(Contract::Deserialize);
    assert_local_references_resolve(&edit_schema, &edit_schema);
    let edit_union =
        edit_schema
            .get("$ref")
            .and_then(Value::as_str)
            .map_or(&edit_schema, |reference| {
                edit_schema
                    .pointer(reference.strip_prefix('#').expect("local edit reference"))
                    .expect("resolved edit union")
            });
    assert!(
        edit_union["oneOf"]
            .as_array()
            .is_some_and(|variants| variants.len() == 4),
        "{edit_schema}"
    );
}

#[test]
fn schema_purge_default_limit_differs_between_input_and_output_without_wire_changes() {
    let base = json!({"project": {"workspace": "workspace", "project": "P01"}, "target": "P01"});
    let omitted: crate::PlanningPurgePreviewQuery =
        serde_json::from_value(base.clone()).expect("omitted limit");
    let mut null = base;
    null["limit"] = Value::Null;
    let explicit_null: crate::PlanningPurgePreviewQuery =
        serde_json::from_value(null).expect("null limit");
    assert_eq!(omitted, explicit_null);
    assert_eq!(omitted.limit().get(), 64);
    assert_eq!(
        serde_json::to_value(omitted).expect("encode query")["limit"],
        64
    );
    let input = schema_document::<crate::PlanningPurgePreviewQuery>(Contract::Deserialize);
    let output = schema_document::<crate::PlanningPurgePreviewQuery>(Contract::Serialize);
    assert!(
        !input["required"]
            .as_array()
            .expect("required inputs")
            .contains(&json!("limit"))
    );
    assert!(
        output["required"]
            .as_array()
            .expect("required outputs")
            .contains(&json!("limit"))
    );
    assert!(
        input["properties"]["limit"]["anyOf"]
            .as_array()
            .expect("nullable input alternatives")
            .iter()
            .any(|alternative| alternative["type"] == "null")
    );
    assert_eq!(
        output["properties"]["limit"]["$ref"],
        "#/$defs/InspectionPageSize"
    );
    assert!(output["properties"]["limit"].get("anyOf").is_none());
    assert_local_references_resolve(&input, &input);
    assert_local_references_resolve(&output, &output);
}

#[test]
fn schema_action_surface_has_exact_trait_closure_and_resolved_refs() {
    assert_input::<CheckoutRole>();
    assert_input::<SubmitRole>();
    assert_input::<SubmitAttestation>();
    assert_input::<ActionAuthorityQuery>();
    assert_input::<ExecutionQuery>();
    assert_input::<CompletionQuery>();

    assert_output::<RoleCheckedOut>();
    assert_output::<RoleSubmitted>();
    assert_output::<ActionAuthority>();
    assert_output::<AttestationSubmitted>();
    assert_output::<ExecutionInspection>();
    assert_output::<CompletionInspection>();

    macro_rules! check_schema {
        ($type:ty, $contract:expr) => {{
            let first = schema_document::<$type>($contract);
            let second = schema_document::<$type>($contract);
            assert_eq!(first, second);
            assert_eq!(
                first["$schema"],
                "https://json-schema.org/draft/2020-12/schema"
            );
            assert_local_references_resolve(&first, &first);
        }};
    }

    check_schema!(CheckoutRole, Contract::Deserialize);
    check_schema!(SubmitRole, Contract::Deserialize);
    check_schema!(SubmitAttestation, Contract::Deserialize);
    check_schema!(ActionAuthorityQuery, Contract::Deserialize);
    check_schema!(ExecutionQuery, Contract::Deserialize);
    check_schema!(CompletionQuery, Contract::Deserialize);
    check_schema!(RoleCheckedOut, Contract::Serialize);
    check_schema!(RoleSubmitted, Contract::Serialize);
    check_schema!(ActionAuthority, Contract::Serialize);
    check_schema!(AttestationSubmitted, Contract::Serialize);
    check_schema!(ExecutionInspection, Contract::Serialize);
    check_schema!(CompletionInspection, Contract::Serialize);
}

#[test]
fn schema_checkout_matches_closed_canonical_wire() {
    let request = CheckoutRole::new(
        project(),
        ProjectEpoch::INITIAL,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(task_revision()),
        AttemptNumber::INITIAL,
    )
    .expect("checkout request");
    let encoded = serde_json::to_value(&request).expect("encode checkout");
    assert_eq!(
        serde_json::from_value::<CheckoutRole>(encoded.clone()).expect("decode checkout"),
        request
    );

    let schema = schema_document::<CheckoutRole>(Contract::Deserialize);
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["required"],
        json!(["project", "epoch", "action", "target", "expected_attempt"])
    );
    assert!(
        definition(&schema, "ProjectPath")["pattern"]
            .as_str()
            .is_some_and(|pattern| pattern.starts_with("^P"))
    );

    let mut extra = encoded.clone();
    extra
        .as_object_mut()
        .expect("object")
        .insert("extra".to_owned(), Value::Bool(true));
    assert!(serde_json::from_value::<CheckoutRole>(extra).is_err());

    let mut missing = encoded.clone();
    missing
        .as_object_mut()
        .expect("object")
        .remove("expected_attempt");
    assert!(serde_json::from_value::<CheckoutRole>(missing).is_err());

    let mut unknown_action = encoded;
    unknown_action["action"] = Value::String("unknown_action".to_owned());
    assert!(serde_json::from_value::<CheckoutRole>(unknown_action).is_err());

    let mut noncanonical_path = serde_json::to_value(&request).expect("encode checkout");
    noncanonical_path["project"]["project"] = Value::String("P1".to_owned());
    assert!(serde_json::from_value::<CheckoutRole>(noncanonical_path).is_err());
}

#[test]
fn schema_attestation_matches_positive_yes_no_wire() {
    for answer in [AttestationAnswer::Yes, AttestationAnswer::No] {
        let request = SubmitAttestation::new(
            project(),
            ProjectEpoch::INITIAL,
            ActionKind::CycleVerification,
            cycle_target(),
            AttestationContractRevision::INITIAL,
            answer,
        )
        .expect("attestation request");
        let encoded = serde_json::to_value(&request).expect("encode attestation");
        assert_eq!(
            serde_json::from_value::<SubmitAttestation>(encoded).expect("decode attestation"),
            request
        );
    }

    let schema = schema_document::<SubmitAttestation>(Contract::Deserialize);
    assert_eq!(
        definition(&schema, "AttestationContractRevision")["minimum"],
        1
    );
    assert_eq!(
        definition(&schema, "AttestationAnswer")["enum"],
        json!(["yes", "no"])
    );

    let base = serde_json::to_value(
        SubmitAttestation::new(
            project(),
            ProjectEpoch::INITIAL,
            ActionKind::CycleVerification,
            cycle_target(),
            AttestationContractRevision::INITIAL,
            AttestationAnswer::Yes,
        )
        .expect("request"),
    )
    .expect("encode");
    let mut zero = base.clone();
    zero["contract_revision"] = json!(0);
    assert!(serde_json::from_value::<SubmitAttestation>(zero).is_err());
    let mut unknown = base;
    unknown["answer"] = json!("perhaps");
    assert!(serde_json::from_value::<SubmitAttestation>(unknown).is_err());
}

#[test]
fn schema_role_and_reference_wires_round_trip() {
    let revision = task_revision();
    let attempt = crate::RoleAttemptPath::new(revision, RoleKind::Worker, AttemptNumber::INITIAL);
    let basis = EvidenceBasis::new(
        vec![revision],
        ProjectRevision::INITIAL,
        CheckPolicyBasis::new("checks-v1").expect("check policy"),
        ToolchainBasis::new("toolchain-v1").expect("toolchain"),
        ConfigurationBasis::new("configuration-v1").expect("configuration"),
        SourceBasis::empty(),
        None,
    )
    .expect("evidence basis");
    let assignment = RoleAssignment::for_action(
        attempt,
        ActionKind::TaskImplementation,
        ActionTarget::Revision(revision),
        AssignmentEvidence::Lifecycle(
            EvidencePackage::new(basis, Vec::new()).expect("evidence package"),
        ),
    )
    .expect("assignment");
    let checkout = RoleCheckedOut::new(ProjectEpoch::INITIAL, assignment);
    let checkout_wire = serde_json::to_value(&checkout).expect("encode checkout result");
    assert_eq!(
        serde_json::from_value::<RoleCheckedOut>(checkout_wire).expect("decode checkout result"),
        checkout
    );

    let returned = RoleSubmitted::new(
        ProjectEpoch::new(2).expect("epoch"),
        RoleSubmission::returned(attempt, crate::ReturnReason::Returned),
        None,
    );
    let returned_wire = serde_json::to_value(&returned).expect("encode role return");
    assert_eq!(
        serde_json::from_value::<RoleSubmitted>(returned_wire).expect("decode role return"),
        returned
    );
    let role_schema = schema_document::<SubmitRole>(Contract::Deserialize);
    assert_eq!(role_schema["additionalProperties"], false);
    let role_variants = serde_json::to_string(definition(&role_schema, "RoleSubmission"))
        .expect("role schema JSON");
    for variant in [
        "implementation",
        "review",
        "architectural_review",
        "adjudication",
        "returned",
    ] {
        assert!(role_variants.contains(variant), "missing {variant} variant");
    }

    let checkout_schema = schema_document::<RoleCheckedOut>(Contract::Serialize);
    let source_review = definition(&checkout_schema, "SourceReviewAssignmentEvidence");
    assert!(
        source_review["required"]
            .as_array()
            .is_some_and(|required| !required.contains(&json!("architectural_change_kind"))),
        "a non-architectural source review omits its architectural category"
    );
    assert!(
        definition(&checkout_schema, "RepoPathSchema")
            .get("maxLength")
            .is_none(),
        "the schema must not impose a character cap below RepoPath's byte limit"
    );
    assert_eq!(
        definition(&checkout_schema, "CommitEvidenceSchema")["properties"]["subject"]["pattern"],
        r"^[^\r\n]*$"
    );

    let execution = ExecutionReference::new(project(), ProjectEpoch::INITIAL);
    let execution_query = ExecutionQuery::new(execution.clone());
    assert_eq!(
        serde_json::from_value::<ExecutionQuery>(
            serde_json::to_value(&execution_query).expect("encode execution query")
        )
        .expect("decode execution query"),
        execution_query
    );
    let completion_query = CompletionQuery::new(CompletionReference::new(execution));
    let mut completion_wire = serde_json::to_value(&completion_query).expect("encode completion");
    assert_eq!(
        serde_json::from_value::<CompletionQuery>(completion_wire.clone())
            .expect("decode completion query"),
        completion_query
    );
    completion_wire["reference"]["execution"]["extra"] = Value::Bool(true);
    assert!(serde_json::from_value::<CompletionQuery>(completion_wire).is_err());
}

#[test]
fn schema_attestation_results_round_trip() {
    let action = ActionKind::CycleVerification;
    let target = cycle_target();
    let attestation = crate::workflow::action_spec(action)
        .expect("action")
        .completion_contract()
        .resolve()
        .expect("contract")
        .attestation()
        .expect("attestation");
    let prompt = attestation.prompt(action, target).expect("prompt");
    let pending = AttestationSubmitted::Pending(prompt);
    assert_eq!(
        serde_json::from_value::<AttestationSubmitted>(
            serde_json::to_value(&pending).expect("encode pending")
        )
        .expect("decode pending"),
        pending
    );

    let accepted = AttestationSubmitted::Accepted(crate::AttestationReceipt::new(
        ProjectEpoch::new(2).expect("epoch"),
        action,
        target,
        AttestationContractRevision::INITIAL,
    ));
    assert_eq!(
        serde_json::from_value::<AttestationSubmitted>(
            serde_json::to_value(&accepted).expect("encode accepted")
        )
        .expect("decode accepted"),
        accepted
    );

    let schema = schema_document::<RoleCheckedOut>(Contract::Serialize);
    assert_eq!(
        definition(&schema, "PlanningReviewPackage")["type"],
        "array"
    );
}

#[test]
fn schema_type_only_values_do_not_bypass_constructor_validation() {
    let blocked = crate::ImplementationOutcome::new(
        crate::RoleAttemptPath::new(task_revision(), RoleKind::Worker, AttemptNumber::INITIAL),
        ImplementationStatus::Blocked,
        None,
    )
    .expect("blocked outcome");
    assert_eq!(blocked.status(), ImplementationStatus::Blocked);

    let invalid_verification = VerificationEvidence::new(
        crate::VerificationProfile::None,
        EvidenceBasis::new(
            vec![task_revision()],
            ProjectRevision::INITIAL,
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            SourceBasis::empty(),
            None,
        )
        .expect("basis"),
        crate::EvidenceIdentity::new("evidence").expect("identity"),
    );
    assert!(invalid_verification.is_err());
}
