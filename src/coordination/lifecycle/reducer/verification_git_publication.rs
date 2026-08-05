use turso::{Connection, Value};

use super::super::{
    AssignmentId, ContentDigest, ContextDigest, LifecycleError, WorkspaceId, to_i64,
};
use crate::coordination::transaction_boundary::StoreSql as _;

pub(in crate::coordination::lifecycle) struct VerificationRecordRef<'a> {
    pub(in crate::coordination::lifecycle) run_id: &'a str,
    pub(in crate::coordination::lifecycle) assignment_id: &'a AssignmentId,
    pub(in crate::coordination::lifecycle) context_digest: &'a ContextDigest,
    pub(in crate::coordination::lifecycle) policy_blob_id: &'a str,
    pub(in crate::coordination::lifecycle) policy_digest: &'a ContentDigest,
    pub(in crate::coordination::lifecycle) bundle_digest: &'a str,
    pub(in crate::coordination::lifecycle) bundle_json: &'a str,
    pub(in crate::coordination::lifecycle) git_observation_digest: &'a str,
    pub(in crate::coordination::lifecycle) git_observation_json: &'a str,
}

pub(in crate::coordination::lifecycle) async fn apply_verification_recorded(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    record: VerificationRecordRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_verification_runs (
                run_id, workspace_id, assignment_id, context_digest, policy_blob_id,
                policy_digest, bundle_digest, bundle_json, git_observation_digest,
                git_observation_json, recorded_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(record.run_id.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(record.assignment_id.to_string()),
                Value::Text(record.context_digest.as_str().to_owned()),
                Value::Text(record.policy_blob_id.to_owned()),
                Value::Text(record.policy_digest.as_str().to_owned()),
                Value::Text(record.bundle_digest.to_owned()),
                Value::Text(record.bundle_json.to_owned()),
                Value::Text(record.git_observation_digest.to_owned()),
                Value::Text(record.git_observation_json.to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}
