use std::sync::Arc;

use async_trait::async_trait;

use super::{Metrics, StorageOperation, StoreKind};
use crate::engine::events::RunEvent;
use crate::storage::StorageResult;
use crate::storage::event_store::EventStore;

pub(crate) fn observe_event_store(
    inner: Arc<dyn EventStore>,
    metrics: Arc<Metrics>,
) -> Arc<dyn EventStore> {
    Arc::new(ObservedEventStore { inner, metrics })
}

struct ObservedEventStore {
    inner: Arc<dyn EventStore>,
    metrics: Arc<Metrics>,
}

impl ObservedEventStore {
    fn observe<T>(
        &self,
        operation: StorageOperation,
        result: StorageResult<T>,
    ) -> StorageResult<T> {
        if let Err(error) = &result {
            self.metrics
                .storage_failure(StoreKind::Event, operation, error.kind());
        }
        result
    }
}

#[async_trait]
impl EventStore for ObservedEventStore {
    async fn healthcheck(&self) -> StorageResult<()> {
        let result = self.inner.healthcheck().await;
        self.observe(StorageOperation::Healthcheck, result)
    }

    async fn close(&self) {
        self.inner.close().await;
    }

    async fn publish(&self, event: RunEvent) -> StorageResult<()> {
        let result = self.inner.publish(event).await;
        self.observe(StorageOperation::PublishEvent, result)
    }

    async fn publish_as(&self, event: RunEvent, incarnation: &str) -> StorageResult<()> {
        let result = self.inner.publish_as(event, incarnation).await;
        self.observe(StorageOperation::PublishEvent, result)
    }

    async fn begin_incarnation(&self, run_id: &str, incarnation: &str) -> StorageResult<()> {
        let result = self.inner.begin_incarnation(run_id, incarnation).await;
        // Admission past a deletion fence is part of publication.
        self.observe(StorageOperation::PublishEvent, result)
    }

    async fn admitted_incarnation(&self, run_id: &str) -> StorageResult<Option<String>> {
        let result = self.inner.admitted_incarnation(run_id).await;
        // Read only by the delete coordinator, before it removes state.
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn delete_run(&self, run_id: &str) -> StorageResult<usize> {
        let result = self.inner.delete_run(run_id).await;
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn delete_unadmitted_run(&self, run_id: &str) -> StorageResult<usize> {
        let result = self.inner.delete_unadmitted_run(run_id).await;
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn delete_incarnation(&self, run_id: &str, incarnation: &str) -> StorageResult<usize> {
        let result = self.inner.delete_incarnation(run_id, incarnation).await;
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn delete_orphaned_incarnation(
        &self,
        run_id: &str,
        seen: Option<&str>,
    ) -> StorageResult<usize> {
        let result = self.inner.delete_orphaned_incarnation(run_id, seen).await;
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn delete_orphaned_run(&self, run_id: &str) -> StorageResult<usize> {
        let result = self.inner.delete_orphaned_run(run_id).await;
        self.observe(StorageOperation::DeleteRun, result)
    }

    async fn list_since(
        &self,
        run_id: &str,
        after: Option<&str>,
        limit: usize,
    ) -> StorageResult<Vec<RunEvent>> {
        let result = self.inner.list_since(run_id, after, limit).await;
        self.observe(StorageOperation::ListEvents, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingEventStore;

    #[async_trait::async_trait]
    impl EventStore for FailingEventStore {
        async fn publish(&self, _: RunEvent) -> StorageResult<()> {
            unreachable!()
        }

        async fn delete_run(&self, _: &str) -> StorageResult<usize> {
            unreachable!()
        }

        async fn list_since(
            &self,
            _: &str,
            _: Option<&str>,
            _: usize,
        ) -> StorageResult<Vec<RunEvent>> {
            Err(crate::storage::StorageError::backend(
                "list events",
                "if100-secret-diagnostic",
            ))
        }
    }

    #[tokio::test]
    async fn event_store_failures_use_only_bounded_labels() {
        let metrics = Arc::new(Metrics::new());
        let store = observe_event_store(Arc::new(FailingEventStore), metrics.clone());

        store
            .list_since("if100-secret-run", Some("if100-secret-cursor"), 1)
            .await
            .unwrap_err();
        let encoded = metrics.encode().unwrap();

        assert!(encoded.contains(
            "ironflow_storage_failures_total{store=\"event\",operation=\"list_events\",error_kind=\"backend\"} 1"
        ));
        assert!(!encoded.contains("if100-secret"));
    }

    #[tokio::test]
    async fn observed_deletion_fences_empty_streams_but_preserves_new_owners() {
        use crate::engine::events::RunEventType;
        use crate::engine::types::RunStatus;
        use crate::storage::event_store::MemoryEventStore;

        let store =
            observe_event_store(Arc::new(MemoryEventStore::new()), Arc::new(Metrics::new()));
        let event = || RunEvent::run("run", "flow", RunEventType::RunStarted, RunStatus::Running);
        assert_eq!(store.delete_unadmitted_run("run").await.unwrap(), 0);
        assert!(store.publish(event()).await.is_err());
        store.begin_incarnation("run", "new").await.unwrap();
        store.publish_as(event(), "new").await.unwrap();
        assert_eq!(store.delete_unadmitted_run("run").await.unwrap(), 0);
        assert_eq!(store.list_since("run", None, 1).await.unwrap().len(), 1);
        store.publish_as(event(), "new").await.unwrap();
    }

    /// The engine reaches the configured store through this wrapper, so it
    /// must forward the incarnation instead of falling back to the trait
    /// defaults, which would publish unscoped and stay fenced (IF-184).
    #[tokio::test]
    async fn observed_store_forwards_the_run_incarnation() {
        use crate::engine::events::RunEventType;
        use crate::engine::types::RunStatus;
        use crate::storage::StorageErrorKind;
        use crate::storage::event_store::MemoryEventStore;

        let metrics = Arc::new(Metrics::new());
        let store = observe_event_store(Arc::new(MemoryEventStore::new()), metrics.clone());
        let event = || RunEvent::run("run", "flow", RunEventType::RunStarted, RunStatus::Running);

        assert_eq!(store.delete_orphaned_run("run").await.unwrap(), 0);
        store.publish(event()).await.unwrap();
        assert_eq!(store.delete_run("run").await.unwrap(), 1);
        store.begin_incarnation("run", "second").await.unwrap();
        store.publish_as(event(), "second").await.unwrap();
        assert_eq!(
            store.publish_as(event(), "first").await.unwrap_err().kind(),
            StorageErrorKind::Conflict
        );
        assert!(metrics.encode().unwrap().contains(
            "ironflow_storage_failures_total{store=\"event\",operation=\"publish_event\",error_kind=\"conflict\"} 1"
        ));
    }
}
