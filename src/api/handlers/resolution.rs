use std::path::PathBuf;

use tokio::sync::OwnedSemaphorePermit;

use super::helpers::resolve_flow_path_in;
use crate::api::errors::AppError;

pub(crate) async fn resolve_admitted_flow_path(
    file: String,
    flows_dir: Option<PathBuf>,
    permit: OwnedSemaphorePermit,
) -> Result<(String, OwnedSemaphorePermit), AppError> {
    resolve_with(permit, move || {
        resolve_flow_path_in(&file, flows_dir.as_deref())
    })
    .await
}

async fn resolve_with(
    permit: OwnedSemaphorePermit,
    resolve: impl FnOnce() -> Result<String, AppError> + Send + 'static,
) -> Result<(String, OwnedSemaphorePermit), AppError> {
    // The blocking worker owns the slot even if the request disappears mid-stat.
    // Hand the same slot to the Lua supervisor only after resolution succeeds.
    tokio::task::spawn_blocking(move || resolve().map(|path| (path, permit)))
        .await
        .map_err(|error| AppError::Internal(error.into()))?
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use tokio::sync::{Semaphore, oneshot};

    #[tokio::test(flavor = "current_thread")]
    async fn slow_resolution_yields_and_retains_admission_after_cancellation() {
        let slots = Arc::new(Semaphore::new(1));
        let permit = slots.clone().try_acquire_owned().unwrap();
        let (entered, started) = oneshot::channel();
        let (release, wait) = mpsc::channel();
        let request = tokio::spawn(super::resolve_with(permit, move || {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            Ok("resolved.lua".into())
        }));

        started.await.unwrap();
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert!(!request.is_finished());
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        assert_eq!(slots.available_permits(), 0);
        release.send(()).unwrap();
        let _restored = tokio::time::timeout(Duration::from_secs(5), slots.acquire())
            .await
            .unwrap()
            .unwrap();
    }
}
