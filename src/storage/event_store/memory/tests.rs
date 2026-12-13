use super::*;
use crate::engine::events::RunEventType;
use crate::engine::types::RunStatus;
use crate::storage::StorageErrorKind;

fn event(id: &str) -> RunEvent {
    RunEvent::run(id, "flow", RunEventType::RunStarted, RunStatus::Running)
}

async fn delayed_delete_after_eviction(store: MemoryEventStore) {
    let id = "replacement";
    store.begin_incarnation(id, "old").await.unwrap();
    store.begin_incarnation(id, "new").await.unwrap();
    let first = event(id);
    let second = event(id);
    for item in [&first, &second] {
        store.publish_as(item.clone(), "new").await.unwrap();
    }

    // Both events fit but the separate admission record no longer does.
    let state = store.state.read().await;
    assert_eq!(state.entries.len(), 2);
    assert!(state.retained_bytes <= store.byte_capacity);
    assert_eq!(
        state.retained_bytes,
        2 * (retained_event_bytes(&first) + "new".len())
    );
    drop(state);
    assert_eq!(
        store.admitted_incarnation(id).await.unwrap().as_deref(),
        Some("new")
    );
    assert_eq!(store.delete_incarnation(id, "old").await.unwrap(), 0);
    assert_eq!(store.delete_unadmitted_run(id).await.unwrap(), 0);
    assert_eq!(
        store.list_since(id, None, 2).await.unwrap(),
        [first, second.clone()]
    );
    assert_eq!(
        store.publish_as(event(id), "old").await.unwrap_err().kind(),
        StorageErrorKind::Conflict
    );
    let third = event(id);
    store.publish_as(third.clone(), "new").await.unwrap();
    assert_eq!(
        store.list_since(id, None, 2).await.unwrap(),
        [second, third]
    );

    // No side table should keep inactive admissions alive forever.
    for _ in 0..3 {
        store.publish(event("unrelated-run")).await.unwrap();
    }
    assert!(store.list_since(id, None, 1).await.unwrap().is_empty());
    assert_eq!(store.admitted_incarnation(id).await.unwrap(), None);
}

#[tokio::test]
async fn count_eviction_preserves_retained_event_ownership() {
    delayed_delete_after_eviction(MemoryEventStore::with_capacity(2).unwrap()).await;
}

#[tokio::test]
async fn byte_eviction_preserves_retained_event_ownership() {
    let bytes = 2 * (retained_event_bytes(&event("replacement")) + "new".len());
    delayed_delete_after_eviction(MemoryEventStore::with_limits(10, bytes).unwrap()).await;
}
