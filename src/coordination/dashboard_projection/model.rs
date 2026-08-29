use std::{io, ops::Deref};

use serde::{Serialize, Serializer};
use serde_json::Value as JsonValue;

use super::DashboardSnapshotError;
use crate::coordination::issues::{IssueCurrent, IssueSequence};
use crate::coordination::role::FrozenSpecificationSectionTarget;

pub(in crate::coordination) const SNAPSHOT_OUTPUT_BYTE_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardSnapshot {
    pub schema: &'static str,
    pub workspaces: Vec<DashboardWorkspace>,
}

#[derive(Debug)]
pub(in crate::coordination) struct SerializedDashboardSnapshot {
    snapshot: DashboardSnapshot,
    json: Vec<u8>,
}

impl SerializedDashboardSnapshot {
    pub(in crate::coordination) fn new(snapshot: DashboardSnapshot, json: Vec<u8>) -> Self {
        Self { snapshot, json }
    }

    pub(in crate::coordination) fn into_json(self) -> Vec<u8> {
        self.json
    }
}

impl Deref for SerializedDashboardSnapshot {
    type Target = DashboardSnapshot;

    fn deref(&self) -> &Self::Target {
        &self.snapshot
    }
}

pub(in crate::coordination) struct CappedSnapshotWriter {
    bytes: Vec<u8>,
    limit: usize,
    output_limit_exceeded: bool,
}

impl CappedSnapshotWriter {
    pub(in crate::coordination) fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            output_limit_exceeded: false,
        }
    }

    pub(in crate::coordination) fn serialize<T: Serialize + ?Sized>(
        &mut self,
        value: &T,
    ) -> Result<(), DashboardSnapshotError> {
        match serde_json::to_writer(&mut *self, value) {
            Ok(()) => Ok(()),
            Err(_) if self.output_limit_exceeded => {
                Err(DashboardSnapshotError::SnapshotOutputLimitExceeded)
            }
            Err(error) => Err(DashboardSnapshotError::SnapshotSerializationFailed(
                error.to_string(),
            )),
        }
    }

    #[cfg(test)]
    pub(in crate::coordination) fn retained_len(&self) -> usize {
        self.bytes.len()
    }

    fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl io::Write for CappedSnapshotWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let remaining = self.limit - self.bytes.len();
        if remaining == 0 {
            self.output_limit_exceeded = true;
            return Err(io::Error::other("dashboard snapshot output limit exceeded"));
        }
        let accepted = remaining.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..accepted]);
        Ok(accepted)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(in crate::coordination) fn serialize_json_with_output_cap<T: Serialize + ?Sized>(
    value: &T,
) -> Result<Vec<u8>, DashboardSnapshotError> {
    let mut sink = CappedSnapshotWriter::new(SNAPSHOT_OUTPUT_BYTE_LIMIT);
    sink.serialize(value)?;
    Ok(sink.into_bytes())
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardWorkspace {
    pub workspace_id: String,
    pub workspace_key: String,
    pub title: String,
    pub cursor: u64,
    pub projects: Vec<DashboardProject>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardProject {
    pub path: String,
    pub title: String,
    pub repository_root: String,
    pub lifecycle_stage: Option<String>,
    pub planning: JsonValue,
    pub closure: JsonValue,
    pub reconciliation: Option<DashboardReconciliation>,
    pub cycle_declarations: Vec<DashboardCycleDeclaration>,
    pub entities: Vec<DashboardEntity>,
    pub assignments: Vec<DashboardAssignment>,
    pub findings: Vec<DashboardFinding>,
    pub issues: Vec<DashboardIssue>,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub issue_total: u64,
    pub issues_truncated: bool,
    pub verification: Vec<JsonValue>,
    pub git: DashboardGit,
    pub generation: Vec<DashboardGeneration>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardEntity {
    pub path: String,
    pub parent_path: Option<String>,
    pub kind: String,
    pub title: String,
    pub archived: bool,
    pub generation: u64,
    pub revisions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardReconciliation {
    pub selected_path: String,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub selected_generation: u64,
    pub opened_reconciliation: Vec<DashboardOpenedReconciliation>,
    pub affected_pending_actions: Vec<DashboardReconciliationAction>,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub retained_sibling_receipt_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardOpenedReconciliation {
    pub path: String,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub document_generation: u64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardReconciliationAction {
    pub path: String,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub action_generation: u64,
    pub action_id: String,
    pub state: String,
    pub waits_for: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardAssignment {
    pub path: String,
    pub generation: u64,
    pub role: String,
    pub action: String,
    pub stage: String,
    pub state: String,
    pub dependencies: Vec<String>,
    pub eligible: bool,
    pub review_level: Option<String>,
    #[serde(skip)]
    pub precedence: u32,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardCycleDeclaration {
    pub path: String,
    pub sequence_path: String,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub sequence_generation: u64,
    pub specification_sections: Vec<FrozenSpecificationSectionTarget>,
    pub materialized: bool,
    #[serde(serialize_with = "serialize_optional_u64_decimal")]
    pub cycle_generation: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardFinding {
    pub finding_id: String,
    pub kind: String,
    pub section_id: Option<String>,
    pub severity: String,
    pub summary: String,
    pub detail: String,
    pub disposition: String,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardIssue {
    pub issue_id: String,
    pub title: String,
    pub state: String,
    pub priority: String,
    pub attachment: String,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub revision: u64,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub comment_count: u64,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub updated_sequence: u64,
}

impl DashboardIssue {
    pub(super) fn from_current(current: &IssueCurrent, updated_sequence: IssueSequence) -> Self {
        Self {
            issue_id: current.issue_id().as_str().to_owned(),
            title: current.content().title().as_str().to_owned(),
            state: current.state().as_str().to_owned(),
            priority: current.content().priority().as_str().to_owned(),
            attachment: current.path().to_string(),
            revision: current.revision().get(),
            comment_count: current.comment_count().get(),
            updated_sequence: updated_sequence.get(),
        }
    }
}

fn serialize_u64_decimal<S>(value: &u64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(&value.to_string())
}

fn serialize_optional_u64_decimal<S>(value: &Option<u64>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(value) => serializer.serialize_some(&value.to_string()),
        None => serializer.serialize_none(),
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub(in crate::coordination) struct DashboardGit {
    pub bases: Vec<DashboardGitBasis>,
    pub spans: Vec<DashboardGitSpan>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardGitBasis {
    pub branch: String,
    pub base_commit: String,
    pub base_tree: String,
    pub status_digest: String,
    pub worktree_root: String,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardGitSpan {
    pub target_path: String,
    pub head_commit: String,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardGeneration {
    pub state: String,
    pub snapshot_digest: String,
    pub resulting_commit: Option<String>,
    pub project_folder: Option<String>,
    pub failure: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_and_reconciliation_u64_values_serialize_as_exact_decimal_strings() {
        const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
        let project = DashboardProject {
            path: "P01".to_owned(),
            title: "Project".to_owned(),
            repository_root: "/workspace/project".to_owned(),
            lifecycle_stage: Some("implementation".to_owned()),
            planning: serde_json::json!({
                "accepted": null,
                "candidate": null,
                "interrupted_stage": null,
                "session": null,
            }),
            closure: serde_json::json!({
                "sprawl": [],
                "resolutions": [],
                "cleanup": [],
                "finalization": null,
            }),
            reconciliation: Some(DashboardReconciliation {
                selected_path: "P01/I01/S01/C01/T01".to_owned(),
                selected_generation: MAX_SAFE_INTEGER + 3,
                opened_reconciliation: Vec::new(),
                affected_pending_actions: Vec::new(),
                retained_sibling_receipt_count: MAX_SAFE_INTEGER + 4,
            }),
            cycle_declarations: Vec::new(),
            entities: vec![DashboardEntity {
                path: "P01".to_owned(),
                parent_path: None,
                kind: "project".to_owned(),
                title: "Project".to_owned(),
                archived: false,
                generation: 0,
                revisions: Vec::new(),
            }],
            assignments: Vec::new(),
            findings: Vec::new(),
            issues: vec![DashboardIssue {
                issue_id: "018f0000-0000-7000-8000-000000000001".to_owned(),
                title: "Exact counters".to_owned(),
                state: "open".to_owned(),
                priority: "normal".to_owned(),
                attachment: "P01".to_owned(),
                revision: MAX_SAFE_INTEGER,
                comment_count: MAX_SAFE_INTEGER + 1,
                updated_sequence: MAX_SAFE_INTEGER + 2,
            }],
            issue_total: MAX_SAFE_INTEGER + 5,
            issues_truncated: true,
            verification: Vec::new(),
            git: DashboardGit::default(),
            generation: Vec::new(),
        };

        let json = serde_json::to_value(project).expect("dashboard wire JSON");

        assert_eq!(json["issue_total"], "9007199254740996");
        assert_eq!(json["issues"][0]["revision"], "9007199254740991");
        assert_eq!(json["issues"][0]["comment_count"], "9007199254740992");
        assert_eq!(json["issues"][0]["updated_sequence"], "9007199254740993");
        assert_eq!(
            json["reconciliation"]["selected_generation"],
            "9007199254740994"
        );
        assert_eq!(
            json["reconciliation"]["retained_sibling_receipt_count"],
            "9007199254740995"
        );
    }
}
