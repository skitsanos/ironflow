use std::collections::HashMap;
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use async_trait::async_trait;
use ironflow::engine::executor::WorkflowEngine;
use ironflow::engine::types::{
    Context, FlowDefinition, NodeOutput, RetryConfig, RunStatus, StepDefinition, TaskStatus,
};
use ironflow::engine::{RunEvent, RunEventType};
use ironflow::nodes::{Node, NodeRegistry};
use ironflow::storage::event_store::{EventStore, MemoryEventStore};
use ironflow::storage::null_store::NullStateStore;
use ironflow::storage::{StateStore, StorageResult};

fn step(timeout_s: f64, max_retries: u32, backoff_s: f64) -> StepDefinition {
    StepDefinition {
        name: "work".to_string(),
        node_type: "test_timeout".to_string(),
        config: serde_json::json!({}),
        dependencies: vec![],
        retry: RetryConfig {
            max_retries,
            backoff_s,
        },
        timeout_s: Some(timeout_s),
        route: None,
        on_error: None,
    }
}

fn engine(node: Arc<dyn Node>) -> (WorkflowEngine, Arc<NullStateStore>, Arc<MemoryEventStore>) {
    let mut registry = NodeRegistry::new();
    registry.register(node);
    let store = Arc::new(NullStateStore::new());
    let events = Arc::new(MemoryEventStore::new());
    let engine =
        WorkflowEngine::new_with_events(Arc::new(registry), store.clone(), events.clone(), None);
    (engine, store, events)
}

struct AlwaysFailNode {
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl Node for AlwaysFailNode {
    fn node_type(&self) -> &str {
        "test_timeout"
    }

    fn description(&self) -> &str {
        "Fail immediately for total-timeout tests"
    }

    async fn execute(&self, _config: &serde_json::Value, _ctx: &Context) -> Result<NodeOutput> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        bail!("injected attempt failure")
    }
}

struct SlowAttemptStart(u32);

#[async_trait]
impl EventStore for SlowAttemptStart {
    async fn publish(&self, event: RunEvent) -> StorageResult<()> {
        if event.event_type == RunEventType::TaskStarted && event.attempt == Some(self.0) {
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
        Ok(())
    }

    async fn delete_run(&self, _: &str) -> StorageResult<usize> {
        unreachable!()
    }

    async fn list_since(&self, _: &str, _: Option<&str>, _: usize) -> StorageResult<Vec<RunEvent>> {
        unreachable!()
    }
}

#[tokio::test(start_paused = true)]
async fn expired_attempt_never_polls_the_node_after_startup() {
    for expired in [1, 2] {
        let attempts = Arc::new(AtomicUsize::new(0));
        let mut registry = NodeRegistry::new();
        registry.register(Arc::new(AlwaysFailNode {
            attempts: attempts.clone(),
        }));
        let store = Arc::new(NullStateStore::new());
        let engine = WorkflowEngine::new_with_events(
            Arc::new(registry),
            store.clone(),
            Arc::new(SlowAttemptStart(expired)),
            None,
        );
        let flow = FlowDefinition {
            name: "expired_start".to_string(),
            steps: vec![step(0.05, 2, 0.0)],
        };
        let id = engine.execute(&flow, Context::new()).await.unwrap();
        let info = store.get_run_info(&id).await.unwrap();
        // Only earlier attempts may have performed their synchronous write.
        assert_eq!(attempts.load(Ordering::SeqCst), (expired - 1) as usize);
        assert_eq!(info.status, RunStatus::Failed);
        let task = &info.tasks["work"];
        assert_eq!(task.attempt, expired);
        assert_eq!(task.status, TaskStatus::Failed);
        assert_eq!(
            task.error.as_deref(),
            Some("Task 'work' timed out after 0.05s total")
        );
    }
}

/// Paused time: the deadline, the backoff and the elapsed check share tokio's
/// clock, so a loaded host cannot move the result (IF-275).
#[tokio::test(start_paused = true)]
async fn total_deadline_includes_retry_backoff() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let (engine, store, events) = engine(Arc::new(AlwaysFailNode {
        attempts: attempts.clone(),
    }));
    let flow = FlowDefinition {
        name: "backoff_deadline".to_string(),
        steps: vec![step(0.05, 3, 0.2)],
    };

    let started = tokio::time::Instant::now();
    let run_id = engine.execute(&flow, Context::new()).await.unwrap();
    let elapsed = started.elapsed();
    let info = store.get_run_info(&run_id).await.unwrap();

    // The 0.2 s backoff is cut off by the 0.05 s total deadline.
    assert_eq!(elapsed, Duration::from_millis(50), "elapsed: {elapsed:?}");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(info.status, RunStatus::Failed);
    assert_eq!(info.tasks["work"].attempt, 1);
    assert_eq!(
        info.tasks["work"].error.as_deref(),
        Some("Task 'work' timed out after 0.05s total")
    );

    let retry_events = events
        .list_since(&run_id, None, 100)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == RunEventType::TaskRetrying)
        .count();
    assert_eq!(retry_events, 0, "no retry was actually started");
}

#[tokio::test]
async fn explicit_cancellation_during_backoff_is_persisted_deterministically() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let (engine, store, _) = engine(Arc::new(AlwaysFailNode {
        attempts: attempts.clone(),
    }));
    let flow = FlowDefinition {
        name: "cancel_backoff".to_string(),
        steps: vec![step(5.0, 3, 5.0)],
    };

    let handle = engine.start(&flow, Context::new()).await.unwrap();
    let run_id = handle.id().to_string();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let info = store.get_run_info(&run_id).await.unwrap();
            if info
                .tasks
                .get("work")
                .is_some_and(|task| task.status == TaskStatus::Running && task.error.is_some())
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("step did not enter retry backoff");

    handle.cancel().await.unwrap();
    let info = store.get_run_info(&run_id).await.unwrap();

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(info.status, RunStatus::Cancelled);
    assert_eq!(info.tasks["work"].status, TaskStatus::Cancelled);
    assert_eq!(
        info.tasks["work"].error.as_deref(),
        Some("workflow execution was cancelled")
    );
}

struct SlowFailureNode {
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl Node for SlowFailureNode {
    fn node_type(&self) -> &str {
        "test_timeout"
    }

    fn description(&self) -> &str {
        "Consume part of a shared timeout on every attempt"
    }

    async fn execute(&self, _config: &serde_json::Value, _ctx: &Context) -> Result<NodeOutput> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(80)).await;
        bail!("injected slow failure")
    }
}

/// Paused time: the deadline and the node's sleeps share tokio's clock, so
/// the attempt count does not depend on how fast the host runs (IF-274).
#[tokio::test(start_paused = true)]
async fn retries_receive_only_the_remaining_timeout_budget() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let (engine, store, _) = engine(Arc::new(SlowFailureNode {
        attempts: attempts.clone(),
    }));
    let flow = FlowDefinition {
        name: "attempt_deadline".to_string(),
        steps: vec![step(0.2, 4, 0.0)],
    };

    let started = tokio::time::Instant::now();
    let run_id = engine.execute(&flow, Context::new()).await.unwrap();
    let elapsed = started.elapsed();
    let info = store.get_run_info(&run_id).await.unwrap();

    // Attempts start at 0, 80 and 160 ms; the third is cut off at 200 ms.
    assert_eq!(elapsed, Duration::from_millis(200), "elapsed: {elapsed:?}");
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(info.tasks["work"].attempt, 3);
    assert_eq!(info.tasks["work"].status, TaskStatus::Failed);
    assert_eq!(
        info.tasks["work"].error.as_deref(),
        Some("Task 'work' timed out after 0.2s total")
    );
}

struct FailOnceNode {
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl Node for FailOnceNode {
    fn node_type(&self) -> &str {
        "test_timeout"
    }

    fn description(&self) -> &str {
        "Succeed on the second attempt"
    }

    async fn execute(&self, _config: &serde_json::Value, _ctx: &Context) -> Result<NodeOutput> {
        if self.attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            bail!("injected first-attempt failure");
        }
        Ok(HashMap::from([(
            "recovered".to_string(),
            serde_json::json!(true),
        )]))
    }
}

/// Paused time: a stalled host cannot spend the 0.5 s budget between the
/// two attempts (IF-275).
#[tokio::test(start_paused = true)]
async fn retry_can_succeed_within_the_total_budget() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let (engine, store, events) = engine(Arc::new(FailOnceNode {
        attempts: attempts.clone(),
    }));
    let flow = FlowDefinition {
        name: "retry_success".to_string(),
        steps: vec![step(0.5, 2, 0.01)],
    };

    let started = tokio::time::Instant::now();
    let run_id = engine.execute(&flow, Context::new()).await.unwrap();
    let info = store.get_run_info(&run_id).await.unwrap();

    // Only the 10 ms backoff passes on the test clock.
    assert_eq!(started.elapsed(), Duration::from_millis(10));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(info.status, RunStatus::Success);
    assert_eq!(info.tasks["work"].attempt, 2);
    assert_eq!(info.tasks["work"].status, TaskStatus::Success);
    assert_eq!(info.ctx["recovered"], serde_json::json!(true));

    let retry_events = events
        .list_since(&run_id, None, 100)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == RunEventType::TaskRetrying)
        .count();
    assert_eq!(retry_events, 1);
}

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

struct PendingNode {
    dropped: Arc<AtomicBool>,
}

#[async_trait]
impl Node for PendingNode {
    fn node_type(&self) -> &str {
        "test_timeout"
    }

    fn description(&self) -> &str {
        "Stay pending until the executor drops the attempt"
    }

    async fn execute(&self, _config: &serde_json::Value, _ctx: &Context) -> Result<NodeOutput> {
        let _drop_flag = DropFlag(self.dropped.clone());
        pending().await
    }
}

#[tokio::test]
async fn timeout_drops_async_node_work_and_records_stable_error() {
    let dropped = Arc::new(AtomicBool::new(false));
    let (engine, store, _) = engine(Arc::new(PendingNode {
        dropped: dropped.clone(),
    }));
    let flow = FlowDefinition {
        name: "pending_deadline".to_string(),
        steps: vec![step(0.05, 2, 0.0)],
    };

    let run_id = engine.execute(&flow, HashMap::new()).await.unwrap();
    let info = store.get_run_info(&run_id).await.unwrap();

    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(info.tasks["work"].attempt, 1);
    assert_eq!(
        info.tasks["work"].error.as_deref(),
        Some("Task 'work' timed out after 0.05s total")
    );
}
