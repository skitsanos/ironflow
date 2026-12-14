//! IF-280: once state exists, the coordinator must own event admission even
//! when the API request disconnects or a scheduled evaluation times out.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::routing::post;
use ironflow::api::{AppState, handlers};
use ironflow::engine::{RunEvent, RunEventType};
use ironflow::nodes::NodeRegistry;
use ironflow::scheduler::ScheduleRun;
use ironflow::scheduler::execution::FlowExecutor;
use ironflow::storage::StorageResult;
use ironflow::storage::event_store::EventStore;
use ironflow::storage::json_store::JsonStateStore;
use tokio::sync::Notify;
use tokio::time::timeout;
use tower::ServiceExt as _;

use super::scheduler_support::ControlledDelay;
use super::*;

#[derive(Default)]
struct AdmissionGate {
    entered: Notify,
    release: Notify,
    starts: AtomicUsize,
}

#[async_trait::async_trait]
impl EventStore for AdmissionGate {
    async fn begin_incarnation(&self, _: &str, _: &str) -> StorageResult<()> {
        self.entered.notify_one();
        self.release.notified().await;
        Ok(())
    }

    async fn publish(&self, event: RunEvent) -> StorageResult<()> {
        if event.event_type == RunEventType::TaskStarted {
            self.starts.fetch_add(1, Ordering::SeqCst);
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

struct Fixture {
    _flows: tempfile::TempDir,
    _state: tempfile::TempDir,
    store: Arc<JsonStateStore>,
    gate: Arc<AdmissionGate>,
    delay: Arc<ControlledDelay>,
    router: Router,
    executor: FlowExecutor,
}

impl Fixture {
    fn new() -> Self {
        let flows = slow_flows();
        let state = tempfile::tempdir().unwrap();
        let store = Arc::new(JsonStateStore::new(state.path()));
        let gate = Arc::new(AdmissionGate::default());
        let delay = Arc::new(ControlledDelay::default());
        let mut registry = NodeRegistry::with_builtins();
        registry.register(delay.clone());
        let registry = Arc::new(registry);
        let flows_dir = Some(flows.path().to_path_buf());
        let executor = FlowExecutor::new(
            registry.clone(),
            store.clone(),
            gate.clone(),
            flows_dir.clone(),
            None,
        );
        let router = Router::new()
            .route("/flows/run", post(handlers::run_flow))
            .with_state(Arc::new(AppState {
                registry,
                store: store.clone(),
                event_store: gate.clone(),
                flows_dir,
                max_concurrent_tasks: None,
                listing_policy: Default::default(),
                webhooks: Default::default(),
                allow_adhoc_flows: true,
                lifecycle: Default::default(),
                metrics: None,
            }));
        Self {
            _flows: flows,
            _state: state,
            store,
            gate,
            delay,
            router,
            executor,
        }
    }

    async fn request(&self) -> String {
        let request = Request::post("/flows/run")
            .header("content-type", "application/json")
            .header("idempotency-key", "startup-retry")
            .body(Body::from(r#"{"file":"slow.lua"}"#))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        assert!(response.status().is_success());
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        body["run_id"].as_str().unwrap().to_string()
    }

    async fn finish(&self) -> String {
        assert!(
            !self.executor.has_capacity(),
            "lost permit during admission"
        );
        self.gate.release.notify_one();
        timeout(Duration::from_secs(10), self.delay.started.notified())
            .await
            .expect("accepted run was abandoned");
        assert!(
            !self.executor.has_capacity(),
            "lost permit during execution"
        );
        self.delay.release.notify_one();
        wait_for_capacity(&self.executor).await;
        let runs = self.store.list_runs(None).await.unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, RunStatus::Success);
        assert_eq!(self.gate.starts.load(Ordering::SeqCst), 1);
        runs[0].id.clone()
    }
}

#[tokio::test]
async fn api_disconnect_during_event_admission_preserves_the_run() {
    let _serial = ONE_RUN_PERMIT.lock().await;
    cap_runs_at_one();
    let fixture = Fixture::new();
    wait_for_capacity(&fixture.executor).await;
    tokio::select! {
        _ = fixture.request() => panic!("request finished while admission was blocked"),
        result = timeout(Duration::from_secs(10), fixture.gate.entered.notified()) => result.unwrap(),
    }
    // The losing HTTP future was dropped. An idempotent retry reads the
    // accepted record even while the one run slot is still occupied.
    assert!(!fixture.executor.has_capacity());
    let replay = fixture.request().await;
    assert_eq!(fixture.finish().await, replay);
}

#[tokio::test]
async fn scheduler_timeout_during_event_admission_preserves_the_run() {
    let _serial = ONE_RUN_PERMIT.lock().await;
    cap_runs_at_one();
    let fixture = Fixture::new();
    wait_for_capacity(&fixture.executor).await;
    let schedule =
        ScheduleConfig::new("slow.lua", "0 2 * * *", Some("UTC"), None, Context::new()).unwrap();
    let start =
        || ScheduleExecutor::run(&fixture.executor, "slow", "UTC@2026-03-10T02:00", &schedule);
    // Drive a real scheduled start to the admission barrier before expiring
    // the outer evaluation, independent of how long the file load took.
    let mut evaluation = Box::pin(async {
        assert!(matches!(
            start().await.unwrap(),
            ScheduleRun::Started { .. }
        ));
        std::future::pending::<()>().await;
    });
    tokio::select! {
        _ = &mut evaluation => unreachable!(),
        result = timeout(Duration::from_secs(10), fixture.gate.entered.notified()) => result.unwrap(),
    }
    assert!(timeout(Duration::ZERO, evaluation).await.is_err());
    let id = fixture.finish().await;
    let ScheduleRun::Existing { run_id } = start().await.unwrap() else {
        panic!("same scheduled identity started twice");
    };
    assert_eq!(run_id, id);
    assert_eq!(fixture.gate.starts.load(Ordering::SeqCst), 1);
}
