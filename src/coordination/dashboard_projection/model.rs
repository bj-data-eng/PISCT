use std::{io, ops::Deref};

use serde::Serialize;
use serde_json::Value as JsonValue;

use super::DashboardSnapshotError;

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
    pub entities: Vec<DashboardEntity>,
    pub assignments: Vec<DashboardAssignment>,
    pub findings: Vec<DashboardFinding>,
    pub issues: Vec<DashboardIssue>,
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
    pub reopen: Option<DashboardReopen>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardReopen {
    pub state: String,
    pub generation: u64,
    pub interrupted_stage: Option<String>,
    pub opened_sequence: Option<u64>,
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
    pub revision: u64,
    pub comment_count: u64,
    pub updated_sequence: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(in crate::coordination) struct DashboardGit {
    pub bases: Vec<JsonValue>,
    pub spans: Vec<JsonValue>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::coordination) struct DashboardGeneration {
    pub state: String,
    pub snapshot_digest: String,
    pub resulting_commit: Option<String>,
    pub project_folder: Option<String>,
    pub failure: Option<String>,
}
