//! Pause a single operation between its reads and writes, without affecting
//! any other tests or the replacement operation running beside it.
use std::cell::RefCell;
use std::time::Duration;

use tokio::sync::oneshot;

use super::json_store::JsonStateStore;
use super::{
    EventStore, MemoryEventStore, SqlEventStore, SqliteJournalMode, StateStore, lifecycle,
};
use crate::engine::events::{RunEvent, RunEventType};
use crate::engine::types::{Context, RunStatus};

type Pause = (oneshot::Sender<()>, oneshot::Receiver<()>);

tokio::task_local! {
    static PAUSE: RefCell<Option<Pause>>;
}

pub(super) async fn pause() {
    if let Ok(Some((reached, resume))) = PAUSE.try_with(RefCell::take) {
        reached.send(()).unwrap();
        resume.await.unwrap();
    }
}

async fn interleave<F: Future>(operation: F, replacement: impl Future<Output = ()>) -> F::Output {
    let (reached, ready) = oneshot::channel();
    let (resume, wait) = oneshot::channel();
    let operation = PAUSE.scope(RefCell::new(Some((reached, wait))), operation);
    tokio::time::timeout(Duration::from_secs(15), async {
        let (result, ()) = tokio::join!(operation, async {
            ready.await.expect("operation never reached its barrier");
            replacement.await;
            resume.send(()).unwrap();
        });
        result
    })
    .await
    .expect("replacement did not complete beside the paused operation")
}

async fn seed(store: &dyn StateStore, id: &str, name: &str) {
    store.init_run(id, name, &Context::new()).await.unwrap();
    store.set_run_status(id, RunStatus::Success).await.unwrap();
}

pub(super) async fn prune_after_replacement(store: &dyn StateStore) {
    for id in ["reuse", "reopen", "expired", "gone"] {
        seed(store, id, "old").await;
    }
    let cutoff = jiff::Timestamp::now();
    let count = interleave(store.prune_before(cutoff), async {
        store.delete_run("reuse").await.unwrap();
        seed(store, "reuse", "replacement").await;
        store
            .set_run_status("reopen", RunStatus::Running)
            .await
            .unwrap();
        store.delete_run("gone").await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert!(
        store
            .get_run_info("expired")
            .await
            .unwrap_err()
            .is_not_found()
    );
    let kept = store.get_run_info("reuse").await.unwrap();
    assert_eq!(kept.flow_name, "replacement");
    assert!(kept.started.unwrap() >= cutoff);
    assert_eq!(
        store.get_run_info("reopen").await.unwrap().status,
        RunStatus::Running
    );
    store.delete_run("reuse").await.unwrap();
    store.delete_run("reopen").await.unwrap();
}

#[tokio::test]
async fn json_prune_rechecks_eligibility() {
    let dir = tempfile::tempdir().unwrap();
    prune_after_replacement(&JsonStateStore::new(dir.path())).await;
}

fn event(id: &str) -> RunEvent {
    RunEvent::run(id, "flow", RunEventType::RunStarted, RunStatus::Running)
}

#[tokio::test]
async fn json_delete_without_admission_preserves_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let state = JsonStateStore::new(dir.path());
    let events = MemoryEventStore::new();
    let id = "restart";
    seed(&state, id, "old").await;
    let first = event(id);
    interleave(lifecycle::delete_run(&state, &events, id), async {
        seed(&state, id, "new").await;
        events.begin_incarnation(id, "new").await.unwrap();
        events.publish_as(first.clone(), "new").await.unwrap();
    })
    .await
    .unwrap();
    let next = event(id);
    events.publish_as(next.clone(), "new").await.unwrap();
    assert_eq!(events.list_since(id, None, 2).await.unwrap(), [first, next]);
}

#[tokio::test]
async fn json_delete_without_admission_fences_ownerless_stream_and_retries() {
    let dir = tempfile::tempdir().unwrap();
    let state = JsonStateStore::new(dir.path());
    let events = MemoryEventStore::new();
    for id in ["ownerless", "empty"] {
        seed(&state, id, "old").await;
        if id == "ownerless" {
            events.publish(event(id)).await.unwrap();
        }
        lifecycle::delete_run(&state, &events, id).await.unwrap();
        assert!(events.list_since(id, None, 1).await.unwrap().is_empty());
        assert_eq!(
            events.publish(event(id)).await.unwrap_err().kind(),
            super::StorageErrorKind::Conflict
        );
        assert_eq!(events.delete_unadmitted_run(id).await.unwrap(), 0);
        assert!(
            lifecycle::delete_run(&state, &events, id)
                .await
                .unwrap_err()
                .is_not_found()
        );
        assert_eq!(
            events.publish(event(id)).await.unwrap_err().kind(),
            super::StorageErrorKind::Conflict
        );
    }
}

async fn replace_between_cursor_and_page(store: &SqlEventStore) {
    let id = uuid::Uuid::new_v4().to_string();
    let cursor = event(&id);
    let old = event(&id);
    store.begin_incarnation(&id, "old").await.unwrap();
    for item in [cursor.clone(), old.clone(), event(&id)] {
        store.publish_as(item, "old").await.unwrap();
    }
    let first = event(&id);
    let second = event(&id);
    let page = interleave(store.list_since(&id, Some(&cursor.id), 1), async {
        store.delete_run(&id).await.unwrap();
        store.begin_incarnation(&id, "new").await.unwrap();
        store.publish_as(first.clone(), "new").await.unwrap();
        store.publish_as(second.clone(), "new").await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(page, [old]);
    assert!(
        store
            .list_since(&id, Some(&cursor.id), 0)
            .await
            .unwrap_err()
            .is_not_found()
    );
    assert_eq!(
        store.list_since(&id, None, 2).await.unwrap(),
        [first, second]
    );
    store.delete_run(&id).await.unwrap();
}

#[tokio::test]
async fn sqlite_cursor_snapshot_survives_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}/events.db?mode=rwc", dir.path().display());
    let store = SqlEventStore::new_with_journal_mode(&url, None, SqliteJournalMode::Wal)
        .await
        .unwrap();
    replace_between_cursor_and_page(&store).await;
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn postgres_cursor_snapshot_survives_replacement() {
    if std::env::var("IRONFLOW_POSTGRES_TEST_REQUIRED").as_deref() != Ok("1") {
        return;
    }
    let url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|s| s.starts_with("postgres://") || s.starts_with("postgresql://"))
        .expect("expected a disposable PostgreSQL DATABASE_URL");
    let store = SqlEventStore::new(&url).await.unwrap();
    replace_between_cursor_and_page(&store).await;
}
