//! Bounded recovery directions captured from typed input before it is consumed.
//!
//! These are instructions for a caller, never automatic retries or transitions.
//! Error messages are diagnostic prose and never participate in selection.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    budget::NavigationRequest,
    error::FailureKind,
    inspect::{Preview, Read, Status},
};

/// A copyable request for the read-only `inspect` tool, not a mutation capability.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct InspectRequest(super::inspect::Input);

// Preserve schema identity while the operation declaration owns the only union.
impl JsonSchema for InspectRequest {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "InspectRequest".into()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::InspectRequest").into()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut schema = super::inspect::Input::json_schema(generator);
        schema.insert(
            "description".to_owned(),
            "A copyable request for the read-only `inspect` tool, not a mutation capability."
                .into(),
        );
        schema
    }
}

impl InspectRequest {
    #[must_use]
    pub fn request(&self) -> super::inspect::Input {
        self.0.clone()
    }
    #[must_use]
    pub fn into_request(self) -> super::inspect::Input {
        self.0
    }
    pub(super) fn status(value: Status) -> Self {
        Self(super::inspect::Input::Status(NavigationRequest::new(value)))
    }
    pub(super) fn read(value: Read) -> Self {
        Self(super::inspect::Input::Read(NavigationRequest::new(value)))
    }
    pub(super) fn preview(value: Preview) -> Self {
        Self(super::inspect::Input::Preview(NavigationRequest::new(
            value,
        )))
    }
}

impl From<super::inspect::Input> for InspectRequest {
    fn from(value: super::inspect::Input) -> Self {
        Self(value)
    }
}

/// Optional next step attached without changing the underlying domain failure.
#[derive(Debug, JsonSchema, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Recovery {
    /// Repeat the original request exactly; no epoch, payload, or target edits.
    RetryOriginalUnchanged,
    /// Copy the contained request into `inspect` to obtain current context.
    Inspect(Box<InspectRequest>),
    /// Follow each exact read to recover independent project and repository guards.
    InspectAll(Box<[InspectRequest]>),
}

/// Selectors derived solely from a decoded operation's exact original target.
///
/// Capture this before admission, retaining only narrow read selectors rather
/// than cloning documents, role evidence, or complete ledger mutation batches.
#[derive(Debug, Default)]
pub(super) struct RecoveryContext {
    refresh: Option<Recovery>,
    blocked: Option<InspectRequest>,
}

impl RecoveryContext {
    /// Explicitly declare no safe, exact inspection for this operation.
    pub(super) const fn none() -> Self {
        Self {
            refresh: None,
            blocked: None,
        }
    }

    /// Refresh stale/conflicting authority; also the default blocked inspection.
    pub(super) fn inspect(refresh: InspectRequest) -> Self {
        Self {
            refresh: Some(Recovery::Inspect(Box::new(refresh))),
            blocked: None,
        }
    }

    pub(super) fn inspect_all(requests: impl Into<Box<[InspectRequest]>>) -> Self {
        Self {
            refresh: Some(Recovery::InspectAll(requests.into())),
            blocked: None,
        }
    }

    /// Prefer a preview or live-owner view for lifecycle-transition blockers.
    pub(super) fn with_blocked(mut self, blocked: InspectRequest) -> Self {
        self.blocked = Some(blocked);
        self
    }

    /// Known error kinds only. Uncertain commits always outrank inspection.
    pub(super) fn for_kind(self, kind: FailureKind) -> Option<Recovery> {
        match kind {
            FailureKind::CommitOutcomeUnknown | FailureKind::WriteOutcomeUnknown => {
                Some(Recovery::RetryOriginalUnchanged)
            }
            FailureKind::Stale | FailureKind::Conflict => self.refresh,
            FailureKind::InvalidTransition => self
                .blocked
                .map(Box::new)
                .map(Recovery::Inspect)
                .or(self.refresh),
            FailureKind::InvalidInput
            | FailureKind::NotFound
            | FailureKind::ResourceLimit
            | FailureKind::Unavailable
            | FailureKind::CorruptState
            | FailureKind::Persistence
            | FailureKind::Cancelled
            | FailureKind::Shutdown
            | FailureKind::Internal => None,
            FailureKind::FileSystem | FailureKind::CleanupFailed => None,
        }
    }
}

/// Every registered operation must explicitly decide its recovery scope.
///
/// Role submission and return implementations retain the exact W/R address;
/// stale pagination implementations remove the stale cursor, never the scope.
/// There is deliberately no blanket implementation or message-based fallback.
pub(super) trait RecoveryInput {
    fn recovery_context(&self) -> RecoveryContext;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role_read() -> InspectRequest {
        InspectRequest::read(
            serde_json::from_value(serde_json::json!({
                "kind": "role",
                "target": {"workspace": "recovery", "attempt": "P01/I01/S01/C01/T01/V01/R01"}
            }))
            .unwrap(),
        )
    }

    fn ledger_status() -> InspectRequest {
        InspectRequest::status(Status::Ledger(
            serde_json::from_value(serde_json::json!({
                "workspace": "recovery", "path": "L01"
            }))
            .unwrap(),
        ))
    }

    #[test]
    fn uncertain_commit_always_requests_the_original_unchanged_request() {
        for kind in [
            FailureKind::CommitOutcomeUnknown,
            FailureKind::WriteOutcomeUnknown,
        ] {
            for context in [
                RecoveryContext::none(),
                RecoveryContext::inspect(role_read()).with_blocked(ledger_status()),
            ] {
                let value = serde_json::to_value(context.for_kind(kind)).unwrap();
                assert_eq!(
                    value,
                    serde_json::json!({"kind": "retry_original_unchanged"})
                );
            }
        }
    }

    #[test]
    fn stale_role_and_transition_blocker_select_only_exact_read_only_requests() {
        for kind in [FailureKind::Stale, FailureKind::Conflict] {
            let recovery = RecoveryContext::inspect(role_read())
                .with_blocked(ledger_status())
                .for_kind(kind)
                .unwrap();
            let value = serde_json::to_value(recovery).unwrap();
            assert_eq!(value["kind"], "inspect");
            assert_eq!(value["request"]["op"], "read");
            assert_eq!(
                value["request"]["request"]["selector"]["target"]["attempt"],
                "P01/I01/S01/C01/T01/V01/R01"
            );
            let _: super::super::inspect::Input =
                serde_json::from_value(value["request"].clone()).unwrap();
        }
        let recovery = RecoveryContext::inspect(role_read())
            .with_blocked(ledger_status())
            .for_kind(FailureKind::InvalidTransition)
            .unwrap();
        let value = serde_json::to_value(recovery).unwrap();
        assert_eq!(value["request"]["op"], "status");
        assert_eq!(value["request"]["request"]["selector"]["kind"], "ledger");
        let _: super::super::inspect::Input =
            serde_json::from_value(value["request"].clone()).unwrap();

        let recovery = RecoveryContext::inspect(role_read())
            .for_kind(FailureKind::InvalidTransition)
            .unwrap();
        let value = serde_json::to_value(recovery).unwrap();
        assert_eq!(value["request"]["request"]["selector"]["kind"], "role");
    }

    #[test]
    fn unrelated_failures_and_absent_context_do_not_invent_recovery_actions() {
        for kind in [
            FailureKind::InvalidInput,
            FailureKind::NotFound,
            FailureKind::ResourceLimit,
            FailureKind::Unavailable,
            FailureKind::CorruptState,
            FailureKind::Persistence,
            FailureKind::Cancelled,
            FailureKind::Shutdown,
            FailureKind::Internal,
            FailureKind::FileSystem,
            FailureKind::CleanupFailed,
        ] {
            assert!(
                RecoveryContext::inspect(role_read())
                    .with_blocked(ledger_status())
                    .for_kind(kind)
                    .is_none()
            );
        }
        for kind in [
            FailureKind::Stale,
            FailureKind::Conflict,
            FailureKind::InvalidTransition,
        ] {
            assert!(RecoveryContext::none().for_kind(kind).is_none());
        }
    }
}
