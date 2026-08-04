use super::{
    dependency_replanning_matrix::{CaseFamily, DependencyReplanningMatrix},
    dependency_replanning_program::DependencyReplanningPrograms,
    dependency_replanning_receipt::CleanupReport,
    dependency_topology_runner::{
        Res03ObservedCleanup, Res03PrivateControl, TopologyExecutionError,
        execute_invalid_topology_for_kernel, execute_replanning_for_kernel,
        execute_res03_for_kernel, execute_topology_for_kernel,
    },
};

const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyInterruptionCharacterization {
    pub(super) classification: String,
    pub(super) point: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyCharacterizationReceipt {
    pub(super) case_id: String,
    pub(super) family: String,
    pub(super) public_request: Vec<String>,
    pub(super) raw_result: String,
    pub(super) pre_readback: String,
    pub(super) post_readback: String,
    pub(super) required_readback: String,
    pub(super) interruption: Option<LegacyInterruptionCharacterization>,
    pub(super) cleanup_closed: bool,
}

pub(super) fn execute_fresh_legacy_characterization()
-> Result<Vec<LegacyCharacterizationReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let mut receipts = Vec::new();

    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() != CaseFamily::Coverage)
    {
        let case_id = case.id().as_str();
        let program = programs.program(&case_id).ok_or_else(|| {
            TopologyExecutionError::Program(format!(
                "fresh legacy characterization has no program for {case_id}"
            ))
        })?;
        let family = family_name(case.family()).to_owned();
        let receipt = match case.family() {
            CaseFamily::Topology => {
                let evidence = execute_topology_for_kernel(case, program)?;
                ordinary_receipt(
                    case_id,
                    family,
                    LegacyObservedFields {
                        public_request: evidence.operation_trace(),
                        raw_result: evidence.raw_result(),
                        pre_readback: evidence.public_pre_readback(),
                        post_readback: evidence.public_post_readback(),
                        required_readback: evidence.readback_request(),
                    },
                    evidence.cleanup(),
                )
            }
            CaseFamily::InvalidTopology => {
                let evidence = execute_invalid_topology_for_kernel(case, program)?;
                ordinary_receipt(
                    case_id,
                    family,
                    LegacyObservedFields {
                        public_request: evidence.operation_trace(),
                        raw_result: evidence.raw_result(),
                        pre_readback: evidence.public_pre_readback(),
                        post_readback: evidence.public_post_readback(),
                        required_readback: evidence.readback_request(),
                    },
                    evidence.cleanup(),
                )
            }
            CaseFamily::Replanning => {
                let evidence = execute_replanning_for_kernel(case, program)?;
                ordinary_receipt(
                    case_id,
                    family,
                    LegacyObservedFields {
                        public_request: evidence.operation_trace(),
                        raw_result: evidence.raw_result(),
                        pre_readback: evidence.public_pre_readback(),
                        post_readback: evidence.public_post_readback(),
                        required_readback: evidence.readback_request(),
                    },
                    evidence.cleanup(),
                )
            }
            CaseFamily::Resumption => {
                let control =
                    Res03PrivateControl::new(program.token(), program.required_readback());
                let evidence = execute_res03_for_kernel(&control)?;
                resumption_receipt(
                    case_id,
                    family,
                    LegacyObservedFields {
                        public_request: evidence.operation_trace(),
                        raw_result: evidence.raw_result(),
                        pre_readback: evidence.public_pre_readback(),
                        post_readback: evidence.public_post_readback(),
                        required_readback: evidence.readback_request(),
                    },
                    evidence.interruption_classification(),
                    evidence.interruption_point(),
                    evidence.cleanup(),
                )
            }
            CaseFamily::Coverage => unreachable!("coordination rows were filtered"),
        };
        receipts.push(receipt);
    }
    Ok(receipts)
}

struct LegacyObservedFields<'a> {
    public_request: &'a [String],
    raw_result: &'a str,
    pre_readback: &'a str,
    post_readback: &'a str,
    required_readback: &'a str,
}

fn ordinary_receipt(
    case_id: String,
    family: String,
    observed: LegacyObservedFields<'_>,
    cleanup: &CleanupReport,
) -> LegacyCharacterizationReceipt {
    LegacyCharacterizationReceipt {
        case_id,
        family,
        public_request: observed.public_request.to_vec(),
        raw_result: observed.raw_result.to_owned(),
        pre_readback: observed.pre_readback.to_owned(),
        post_readback: observed.post_readback.to_owned(),
        required_readback: observed.required_readback.to_owned(),
        interruption: None,
        cleanup_closed: cleanup.spawned_processes == 0 && cleanup.database_residue == 0,
    }
}

fn resumption_receipt(
    case_id: String,
    family: String,
    observed: LegacyObservedFields<'_>,
    classification: &str,
    point: &str,
    cleanup: &Res03ObservedCleanup,
) -> LegacyCharacterizationReceipt {
    LegacyCharacterizationReceipt {
        case_id,
        family,
        public_request: observed.public_request.to_vec(),
        raw_result: observed.raw_result.to_owned(),
        pre_readback: observed.pre_readback.to_owned(),
        post_readback: observed.post_readback.to_owned(),
        required_readback: observed.required_readback.to_owned(),
        interruption: Some(LegacyInterruptionCharacterization {
            classification: classification.to_owned(),
            point: point.to_owned(),
        }),
        cleanup_closed: cleanup.live_processes == 0
            && !cleanup.pending_reaper
            && !cleanup.retained_fixture,
    }
}

fn family_name(family: CaseFamily) -> &'static str {
    match family {
        CaseFamily::Topology => "topology",
        CaseFamily::InvalidTopology => "invalid-topology",
        CaseFamily::Replanning => "replanning",
        CaseFamily::Resumption => "resumption",
        CaseFamily::Coverage => panic!("coordination rows have no legacy characterization"),
    }
}
