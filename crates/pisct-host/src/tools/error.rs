use pisct_core::ErrorKind as CoreErrorKind;
use pisct_ledger::ErrorKind as LedgerErrorKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::mutation::MutationFailure;

#[derive(Clone, Copy, Debug, JsonSchema, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureDomain {
    Host,
    Core,
    Ledger,
}

#[derive(Clone, Copy, Debug, JsonSchema, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    InvalidInput,
    NotFound,
    Conflict,
    Stale,
    InvalidTransition,
    ResourceLimit,
    Unavailable,
    CorruptState,
    Persistence,
    CommitOutcomeUnknown,
    WriteOutcomeUnknown,
    FileSystem,
    CleanupFailed,
    Cancelled,
    Shutdown,
    Internal,
}

#[derive(Debug, JsonSchema, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolFailure {
    domain: FailureDomain,
    kind: FailureKind,
    message: String,
    retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<super::recovery::Recovery>,
}

impl ToolFailure {
    pub(super) fn with_recovery(mut self, context: super::recovery::RecoveryContext) -> Self {
        if self.recovery.is_none() {
            self.recovery = context.for_kind(self.kind);
        }
        self
    }

    pub(super) fn resource_limit(message: impl Into<String>) -> Self {
        Self {
            domain: FailureDomain::Host,
            kind: FailureKind::ResourceLimit,
            message: message.into(),
            retryable: false,
            recovery: None,
        }
    }

    pub(super) fn stale(message: impl Into<String>) -> Self {
        Self {
            domain: FailureDomain::Host,
            kind: FailureKind::Stale,
            message: message.into(),
            retryable: false,
            recovery: None,
        }
    }

    pub(super) fn invalid(message: impl Into<String>) -> Self {
        Self {
            recovery: None,
            domain: FailureDomain::Host,
            kind: FailureKind::InvalidInput,
            message: message.into(),
            retryable: false,
        }
    }

    pub(super) fn internal(message: impl Into<String>) -> Self {
        Self {
            recovery: None,
            domain: FailureDomain::Host,
            kind: FailureKind::Internal,
            message: message.into(),
            retryable: false,
        }
    }

    pub(super) fn core(error: pisct_core::CoreError) -> Self {
        let kind = match error.kind() {
            CoreErrorKind::InvalidConfiguration | CoreErrorKind::InvalidInput => {
                FailureKind::InvalidInput
            }
            CoreErrorKind::NotFound | CoreErrorKind::CandidateNotFound => FailureKind::NotFound,
            CoreErrorKind::Conflict => FailureKind::Conflict,
            CoreErrorKind::Stale => FailureKind::Stale,
            CoreErrorKind::InvalidTransition => FailureKind::InvalidTransition,
            CoreErrorKind::ResourceLimit => FailureKind::ResourceLimit,
            CoreErrorKind::Unavailable | CoreErrorKind::Repository => FailureKind::Unavailable,
            CoreErrorKind::CorruptState => FailureKind::CorruptState,
            CoreErrorKind::Persistence => FailureKind::Persistence,
            CoreErrorKind::CommitOutcomeUnknown => FailureKind::CommitOutcomeUnknown,
            CoreErrorKind::Cancelled => FailureKind::Cancelled,
            CoreErrorKind::Shutdown => FailureKind::Shutdown,
            CoreErrorKind::Unsupported | CoreErrorKind::Panic => FailureKind::Internal,
            _ => FailureKind::Internal,
        };
        Self {
            recovery: None,
            domain: FailureDomain::Core,
            kind,
            message: error.to_string(),
            retryable: matches!(
                kind,
                FailureKind::Unavailable | FailureKind::CommitOutcomeUnknown
            ),
        }
    }

    pub(super) fn candidate_read(
        error: pisct_core::CoreError,
        project: pisct_core::ProjectKey,
    ) -> Self {
        let missing = error.kind() == CoreErrorKind::CandidateNotFound;
        let mut failure = Self::core(error);
        if missing {
            failure.recovery = pisct_core::StatusQuery::new(project, None)
                .ok()
                .map(|query| {
                    super::recovery::Recovery::Inspect(Box::new(
                        super::recovery::InspectRequest::status(super::inspect::Status::Planning(
                            query,
                        )),
                    ))
                });
        }
        failure
    }

    pub(super) fn ledger(error: pisct_ledger::LedgerError) -> Self {
        let kind = match error.kind() {
            LedgerErrorKind::InvalidConfiguration | LedgerErrorKind::InvalidInput => {
                FailureKind::InvalidInput
            }
            LedgerErrorKind::NotFound => FailureKind::NotFound,
            LedgerErrorKind::Stale => FailureKind::Stale,
            LedgerErrorKind::Conflict => FailureKind::Conflict,
            LedgerErrorKind::ResourceLimit => FailureKind::ResourceLimit,
            LedgerErrorKind::InvalidTransition => FailureKind::InvalidTransition,
            LedgerErrorKind::CorruptState => FailureKind::CorruptState,
            LedgerErrorKind::Persistence => FailureKind::Persistence,
            LedgerErrorKind::CommitOutcomeUnknown => FailureKind::CommitOutcomeUnknown,
            LedgerErrorKind::Shutdown => FailureKind::Shutdown,
            LedgerErrorKind::Panic => FailureKind::Internal,
            _ => FailureKind::Internal,
        };
        Self {
            recovery: None,
            domain: FailureDomain::Ledger,
            kind,
            message: error.to_string(),
            retryable: matches!(kind, FailureKind::CommitOutcomeUnknown),
        }
    }

    pub(super) fn mutation(error: MutationFailure) -> Self {
        match error {
            MutationFailure::Generation(error) => Self::generation(error),
            MutationFailure::Core(error) => Self::core(error),
            MutationFailure::Ledger(error) => Self::ledger(error),
            MutationFailure::Invalid(message) => Self::invalid(message),
            MutationFailure::NotQuiescent => Self {
                recovery: None,
                domain: FailureDomain::Core,
                kind: FailureKind::InvalidTransition,
                message: "workspace has live lifecycle executions".to_owned(),
                retryable: false,
            },
            MutationFailure::MalformedQuiescence => Self {
                recovery: None,
                domain: FailureDomain::Core,
                kind: FailureKind::CorruptState,
                message: "core returned a malformed workspace-quiescence projection".to_owned(),
                retryable: false,
            },
            MutationFailure::Shutdown => Self {
                recovery: None,
                domain: FailureDomain::Host,
                kind: FailureKind::Shutdown,
                message: "host mutation admission is closed".to_owned(),
                retryable: false,
            },
            MutationFailure::Unavailable => Self {
                recovery: None,
                domain: FailureDomain::Host,
                kind: FailureKind::Unavailable,
                message: "host mutation owner is unavailable".to_owned(),
                retryable: true,
            },
        }
    }

    fn generation(error: crate::generation::GenerationFailure) -> Self {
        use super::recovery::{InspectRequest, Recovery};
        use crate::generation::GenerationFailure;
        use crate::generation_writer::WriteErrorKind;
        let (kind, message, recovery) = match error {
            GenerationFailure::Core(error) => return Self::core(error),
            GenerationFailure::Blocked(owners) => (
                FailureKind::InvalidTransition,
                "generated destination conflicts with live assignments; inspect these exact owners"
                    .to_owned(),
                Some(Recovery::InspectAll(
                    owners
                        .iter()
                        .map(|owner| {
                            InspectRequest::read(super::inspect::Read::Execution(
                                pisct_core::ExecutionContextQuery::new(owner.execution().clone()),
                            ))
                        })
                        .collect(),
                )),
            ),
            GenerationFailure::Render(error) => {
                let kind = match error.kind() {
                    pisct_generation::GenerationErrorKind::OutputLimit
                    | pisct_generation::GenerationErrorKind::AllocationFailed => {
                        FailureKind::ResourceLimit
                    }
                    pisct_generation::GenerationErrorKind::InvalidLimit => {
                        FailureKind::InvalidInput
                    }
                    _ => FailureKind::Internal,
                };
                (kind, error.to_string(), None)
            }
            GenerationFailure::Write(error) => {
                let kind = match error.kind() {
                    WriteErrorKind::UnsafePath => FailureKind::InvalidInput,
                    WriteErrorKind::Io => FailureKind::FileSystem,
                    WriteErrorKind::OutcomeUnknown => FailureKind::WriteOutcomeUnknown,
                    WriteErrorKind::CleanupUnknown => FailureKind::CleanupFailed,
                };
                (kind, error.to_string(), None)
            }
            GenerationFailure::Task(_error) => (
                FailureKind::WriteOutcomeUnknown,
                "generation job did not report its result; destination may have changed".to_owned(),
                None,
            ),
        };
        Self {
            domain: FailureDomain::Host,
            kind,
            message,
            retryable: matches!(kind, FailureKind::WriteOutcomeUnknown),
            recovery,
        }
    }
}

impl ToolFailure {
    #[must_use]
    pub fn domain(&self) -> FailureDomain {
        self.domain
    }
    #[must_use]
    pub fn kind(&self) -> FailureKind {
        self.kind
    }
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
    #[must_use]
    pub fn retryable(&self) -> bool {
        self.retryable
    }
    #[must_use]
    pub fn recovery(&self) -> Option<&super::recovery::Recovery> {
        self.recovery.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_is_optional_and_does_not_change_the_failure_contract() {
        let value =
            serde_json::to_value(ToolFailure::resource_limit("bounded navigation")).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "domain": "host", "kind": "resource_limit", "message": "bounded navigation",
                "retryable": false
            })
        );
        let failure = ToolFailure {
            domain: FailureDomain::Core,
            kind: FailureKind::CommitOutcomeUnknown,
            message: "acknowledgement lost".to_owned(),
            retryable: true,
            recovery: None,
        }
        .with_recovery(super::super::recovery::RecoveryContext::none());
        let value = serde_json::to_value(failure).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "domain": "core", "kind": "commit_outcome_unknown",
                "message": "acknowledgement lost", "retryable": true,
                "recovery": {"kind": "retry_original_unchanged"}
            })
        );
    }
}
