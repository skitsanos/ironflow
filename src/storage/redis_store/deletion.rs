//! Deletion of one run from the Redis state store.

use super::RedisStateStore;
use super::atomic::DELETE_SCRIPT;
use crate::engine::types::RunSummary;
use crate::storage::redis_config::map_redis_error;
use crate::storage::{DeletedRun, StorageError, StorageResult};
use crate::util::timestamp::{parse_rfc3339, rfc3339_z};

enum DeleteResult {
    Deleted(DeletedRun),
    Skipped,
    DifferentStart(String),
}

impl RedisStateStore {
    /// Delete one run unless a live owner is still executing it. The script
    /// returns the incarnation recorded with the run it removed (IF-214).
    pub(super) async fn delete_run_atomic(&self, run_id: &str) -> StorageResult<DeletedRun> {
        match self.delete_matching(run_id, None).await? {
            DeleteResult::Deleted(run) => Ok(run),
            _ => Err(StorageError::not_found(format_args!(
                "Run '{run_id}' not found"
            ))),
        }
    }

    pub(super) async fn prune_candidate(&self, summary: RunSummary) -> StorageResult<bool> {
        let Some(started) = summary.started else {
            return Ok(false);
        };
        let mut result = self
            .delete_matching(&summary.id, Some(&rfc3339_z(started)))
            .await?;
        // Older records may use an offset or extra fractional digits. Retry
        // once with the exact spelling only if it denotes the same instant.
        if let DeleteResult::DifferentStart(actual) = &result
            && parse_rfc3339(actual).ok() == Some(started)
        {
            result = self.delete_matching(&summary.id, Some(actual)).await?;
        }
        Ok(matches!(result, DeleteResult::Deleted(_)))
    }

    async fn delete_matching(
        &self,
        run_id: &str,
        expected_started: Option<&str>,
    ) -> StorageResult<DeleteResult> {
        let run_key = self.resolve_run_key(run_id).await?;
        let mut conn = self.conn.clone();
        let status_keys = self.ordered_status_keys();
        let mut call = DELETE_SCRIPT.prepare_invoke();
        call.key(run_key)
            .key(self.index_key())
            .key(self.ordered_catalog_members_key())
            .key(self.ordered_catalog_key())
            .key(&status_keys[0])
            .key(&status_keys[1])
            .key(&status_keys[2])
            .key(&status_keys[3])
            .key(&status_keys[4])
            .key(&status_keys[5])
            .key(self.run_lease_expiry_key())
            .arg(run_id);
        if let Some(started) = expected_started {
            call.arg("prune").arg(started);
        }
        let (deleted, value): (i64, String) =
            call.invoke_async(&mut conn).await.map_err(|error| {
                map_redis_error(format_args!("Failed to delete Redis run '{run_id}'"), error)
            })?;
        match deleted {
            1 => Ok(DeleteResult::Deleted(DeletedRun {
                incarnation: Some(value).filter(|incarnation| !incarnation.is_empty()),
            })),
            2 => Err(StorageError::conflict(format_args!(
                "Run '{run_id}' is still executing"
            ))),
            0 => Ok(DeleteResult::Skipped),
            3 => Ok(DeleteResult::DifferentStart(value)),
            _ => Err(StorageError::corruption(
                format_args!("Invalid deletion result for Redis run '{run_id}'"),
                deleted,
            )),
        }
    }
}
