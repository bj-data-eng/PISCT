use pisct_core::ErrorKind as CoreErrorKind;
use pisct_ledger::ErrorKind as LedgerErrorKind;
use schemars::JsonSchema;
use serde::Serialize;

use crate::mutation::MutationFailure;

#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FailureDomain {
    Host,
    Core,
    Ledger,
}

#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FailureKind {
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
    Cancelled,
    Shutdown,
    Internal,
}

#[derive(Debug, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ToolFailure {
    domain: FailureDomain,
    kind: FailureKind,
    message: String,
    retryable: bool,
}

impl ToolFailure {
    pub(super) fn invalid(message: impl Into<String>) -> Self {
        Self {
            domain: FailureDomain::Host,
            kind: FailureKind::InvalidInput,
            message: message.into(),
            retryable: false,
        }
    }

    pub(super) fn internal(message: impl Into<String>) -> Self {
        Self {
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
            CoreErrorKind::NotFound => FailureKind::NotFound,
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
            domain: FailureDomain::Core,
            kind,
            message: error.to_string(),
            retryable: matches!(
                kind,
                FailureKind::Unavailable | FailureKind::CommitOutcomeUnknown
            ),
        }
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
            domain: FailureDomain::Ledger,
            kind,
            message: error.to_string(),
            retryable: matches!(kind, FailureKind::CommitOutcomeUnknown),
        }
    }

    pub(super) fn mutation(error: MutationFailure) -> Self {
        match error {
            MutationFailure::Core(error) => Self::core(error),
            MutationFailure::Ledger(error) => Self::ledger(error),
            MutationFailure::Invalid(message) => Self::invalid(message),
            MutationFailure::NotQuiescent => Self {
                domain: FailureDomain::Core,
                kind: FailureKind::InvalidTransition,
                message: "workspace has live lifecycle executions".to_owned(),
                retryable: false,
            },
            MutationFailure::MalformedQuiescence => Self {
                domain: FailureDomain::Core,
                kind: FailureKind::CorruptState,
                message: "core returned a malformed workspace-quiescence projection".to_owned(),
                retryable: false,
            },
            MutationFailure::Shutdown => Self {
                domain: FailureDomain::Host,
                kind: FailureKind::Shutdown,
                message: "host mutation admission is closed".to_owned(),
                retryable: false,
            },
            MutationFailure::Unavailable => Self {
                domain: FailureDomain::Host,
                kind: FailureKind::Unavailable,
                message: "host mutation owner is unavailable".to_owned(),
                retryable: true,
            },
        }
    }
}
