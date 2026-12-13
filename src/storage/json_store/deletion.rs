use jiff::Timestamp;

use super::JsonStateStore;
use super::fs::FileState;
use super::leases::lease_name;
use crate::storage::{StorageError, StorageResult};

impl JsonStateStore {
    pub(super) async fn delete_run_with_lease_lock(
        &self,
        run_id: String,
        cutoff: Option<Timestamp>,
    ) -> StorageResult<bool> {
        super::codec::validate_input_id(&run_id)?;
        self.with_lease_lock(move |store| async move {
            let _lock = store.lock.write().await;
            let mut catalog = super::catalog::CatalogTransaction::begin(&store).await?;
            let run_name = Self::run_name(&run_id);
            let summary_name = Self::summary_name(&run_id);
            store.directory.inspect_regular(&summary_name).await?;
            if store.directory.inspect_regular(&run_name).await? == FileState::Missing {
                catalog.mark_dirty().await?;
                store.directory.remove_regular(&summary_name).await?;
                store
                    .remove_from_catalog_best_effort(&run_id, catalog)
                    .await;
                store
                    .run_leases
                    .remove_regular(&lease_name(&run_id))
                    .await?;
                return Err(StorageError::not_found(format_args!(
                    "Run '{run_id}' not found"
                )));
            }
            // A record the decoder rejects cannot prove it is terminal, so
            // only a live lease keeps it from being deleted (IF-181).
            let current = store.read_run_or_decode_error(&run_id).await?;
            let terminal = match (cutoff, current) {
                (Some(cutoff), info) => {
                    let info = info?;
                    if !info.status.is_terminal()
                        || !crate::storage::run_listing::started_before(info.started, cutoff)
                    {
                        return Ok(false);
                    }
                    true
                }
                (None, Ok(info)) => info.status.is_terminal(),
                (None, Err(error)) => {
                    tracing::debug!(run_id, %error, "deleting a run record that cannot be decoded");
                    false
                }
            };
            if !terminal && store.lease_blocks_deletion(&run_id).await? {
                return Err(StorageError::conflict(format_args!(
                    "Run '{run_id}' is still executing"
                )));
            }
            catalog.mark_dirty().await?;
            store.directory.remove_regular(&summary_name).await?;
            if !store.directory.remove_regular(&run_name).await? {
                return Err(StorageError::not_found(format_args!(
                    "Run '{run_id}' not found"
                )));
            }
            store
                .remove_from_catalog_best_effort(&run_id, catalog)
                .await;
            store
                .run_leases
                .remove_regular(&lease_name(&run_id))
                .await?;
            Ok(true)
        })
        .await
    }
}
