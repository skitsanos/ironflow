use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use futures_util::FutureExt as _;
use tokio::sync::{RwLock, oneshot, watch};
use tracing::error;

use crate::engine::recovery::ExecutionPlan;
use crate::engine::types::{Context, FlowDefinition};
use crate::nodes::NodeRegistry;
use crate::storage::StateStore;
use crate::storage::event_store::EventStore;
use crate::util::execution::{CooperativeWorkerSet, with_run_worker_set};

use super::child_runs::LiveChildRun;
use super::handle::{ChildRunResult, RunHandle};
use super::nesting::{ChildLink, with_inherited_deadline, with_run_scope};
use super::output::FinalContext;
use super::overlay::ExecutionOverlay;
use super::panic_payload::panic_message;
use super::signal::{ExecutionOutcome, ExecutionSignal, request_cancellation, stop_requested};

const FINALIZATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

pub(super) struct RunCoordinator {
    pub(super) registry: Arc<NodeRegistry>,
    pub(super) store: Arc<dyn StateStore>,
    pub(super) events: Option<Arc<dyn EventStore>>,
    pub(super) max_concurrent_tasks: usize,
    pub(super) run_id: String,
    pub(super) flow: FlowDefinition,
    pub(super) execution_plan: ExecutionPlan,
    pub(super) ctx: Arc<RwLock<Arc<Context>>>,
    pub(super) execution_overlay: ExecutionOverlay,
    pub(super) lease_owner: String,
    pub(super) run_deadline: Option<std::time::Duration>,
    pub(super) metrics: Option<Arc<crate::metrics::Metrics>>,
    pub(super) run_observation: Option<Arc<crate::metrics::RunObservation>>,
    pub(super) final_context: FinalContext,
    child_link: Option<ChildLink>,
    /// The process-wide slot a child run holds until it has finished.
    live_child: Option<LiveChildRun>,
    finalization_timeout: std::time::Duration,
    heartbeat_timing: super::lease::HeartbeatTiming,
    /// Set once finalization starts writing the terminal status; read by the
    /// lease heartbeat.
    pub(super) finalizing: Arc<AtomicBool>,
}

impl RunCoordinator {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        registry: Arc<NodeRegistry>,
        store: Arc<dyn StateStore>,
        events: Option<Arc<dyn EventStore>>,
        max_concurrent_tasks: usize,
        run_id: String,
        flow: FlowDefinition,
        execution_plan: ExecutionPlan,
        initial_ctx: Context,
        execution_overlay: ExecutionOverlay,
        lease_owner: String,
        run_deadline: Option<std::time::Duration>,
        metrics: Option<Arc<crate::metrics::Metrics>>,
    ) -> Self {
        let run_observation = metrics.as_ref().map(|metrics| metrics.run_observation());
        Self {
            registry,
            store,
            events,
            max_concurrent_tasks,
            run_id,
            flow,
            execution_plan,
            ctx: Arc::new(RwLock::new(Arc::new(initial_ctx))),
            execution_overlay,
            lease_owner,
            run_deadline,
            metrics,
            run_observation,
            final_context: FinalContext::Snapshot,
            child_link: None,
            live_child: None,
            finalization_timeout: FINALIZATION_TIMEOUT,
            heartbeat_timing: super::lease::HeartbeatTiming::new(
                crate::storage::RUN_LEASE_REFRESH,
                crate::storage::RUN_LEASE_REFRESH,
            ),
            finalizing: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(super) fn with_final_context(mut self, mode: FinalContext) -> Self {
        self.final_context = mode;
        self
    }

    /// Internal child runs share task observations, not run or lease observations.
    pub(super) fn task_metrics(&self) -> Option<&Arc<crate::metrics::Metrics>> {
        self.child_link
            .as_ref()
            .and_then(|link| link.task_metrics.as_ref())
            .or(self.metrics.as_ref())
    }

    /// Mark this run as a child of the step that captured `link`.
    /// Make this a child run: `link` places it below its starting step and
    /// `live_child` is the slot it occupies among the process's child runs.
    pub(super) fn with_child_link(
        mut self,
        link: Option<ChildLink>,
        live_child: Option<LiveChildRun>,
    ) -> Self {
        self.child_link = link;
        self.live_child = live_child;
        self
    }

    #[cfg(test)]
    fn with_finalization_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.finalization_timeout = timeout;
        self
    }

    #[cfg(test)]
    fn with_heartbeat_timing(
        mut self,
        refresh: std::time::Duration,
        timeout: std::time::Duration,
    ) -> Self {
        self.heartbeat_timing = super::lease::HeartbeatTiming::new(refresh, timeout);
        self
    }

    pub(super) fn spawn(mut self) -> RunHandle {
        let run_id = self.run_id.clone();
        let (cancel, cancel_rx) = watch::channel(ExecutionSignal::Running);
        let cancel_owner = cancel.clone();
        let lease_cancel = cancel.clone();
        let (completion_tx, completion) = oneshot::channel();
        // Registered before the coordinator task exists, so the starting
        // step never observes an idle worker set while this child is alive.
        // The child drains its own workers and finalizes before the
        // registration is dropped (IF-188).
        let parent_hold = self.child_link.as_ref().map(ChildLink::hold_parent);
        // Held until the run has finalized and drained, like the parent hold.
        let live_child = self.live_child.take();

        // Optional run-level deadline. When a run outlives it, the same
        // cooperative cancel signal that `RunHandle::cancel` uses is fired, so a
        // hung node without its own `timeout_s` is reclaimed even after every
        // waiter has detached (IF-047). The timer is aborted once the run ends.
        let deadline_timer = self.run_deadline.map(|deadline| {
            let timer_cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(deadline).await;
                request_cancellation(&timer_cancel);
            })
        });

        tokio::spawn(async move {
            // Keep the watch channel open when every external waiter detaches.
            let _cancel_owner = cancel_owner;
            let (lease_stop, lease_stopped) = oneshot::channel();
            let mut heartbeat = tokio::spawn(super::lease::heartbeat_with_timing(
                self.store.clone(),
                self.run_id.clone(),
                self.lease_owner.clone(),
                lease_cancel,
                super::lease::HeartbeatStop {
                    stopped: lease_stopped,
                    finalizing: self.finalizing.clone(),
                },
                self.heartbeat_timing,
                self.metrics.clone(),
            ));
            let result = self.supervise(cancel_rx).await;
            if let Some(observation) = &self.run_observation {
                observation.finish_stalled();
            }
            let _ = lease_stop.send(());
            if tokio::time::timeout(super::lease::STATE_OPERATION_TIMEOUT, &mut heartbeat)
                .await
                .is_err()
            {
                error!(run_id = %self.run_id, "Workflow lease heartbeat did not stop promptly");
                heartbeat.abort();
                let _ = heartbeat.await;
            }
            if let Some(timer) = deadline_timer {
                timer.abort();
            }
            drop(parent_hold);
            drop(live_child);
            let _ = completion_tx.send(result);
        });

        RunHandle::new(run_id, cancel, completion)
    }

    async fn supervise(
        &mut self,
        mut cancel: watch::Receiver<ExecutionSignal>,
    ) -> Result<Option<ChildRunResult>> {
        // Run execution against a cloned receiver so this supervisor retains
        // an independent cancellation waiter. Dropping the complete `run`
        // future is essential: a storage/node future that ignores cooperative
        // cancellation must not strand the durable handle or admission permit.
        let mut execution_cancel = cancel.clone();
        let workers = CooperativeWorkerSet::new();
        let depth = self.child_link.as_ref().map_or(0, ChildLink::depth);
        let deadline = self.child_link.as_ref().and_then(ChildLink::deadline);
        // Never publish through the unscoped store, even if cancellation
        // wins before the first poll of admission.
        let events = self.events.take();
        let execution = with_run_worker_set(
            workers.clone(),
            with_run_scope(
                depth,
                self.task_metrics().cloned(),
                with_inherited_deadline(deadline, async {
                    if let Some(events) = events {
                        self.admit_events(events).await;
                    }
                    self.run(&mut execution_cancel).await
                }),
            ),
        );
        let mut execution = Box::pin(AssertUnwindSafe(execution).catch_unwind());
        let result = tokio::select! {
            biased;
            outcome = stop_requested(&mut cancel) => Ok(outcome),
            execution = &mut execution => execution,
        };
        drop(execution);
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(payload) => {
                let message = panic_message(payload.as_ref());
                drop(payload);
                let message = self
                    .execution_overlay
                    .redact_diagnostic_async(message)
                    .await;
                error!(run_id = %self.run_id, panic = %message, "Workflow coordinator caught a panic");
                ExecutionOutcome::Infrastructure(anyhow::anyhow!(
                    "workflow execution panicked: {message}"
                ))
            }
        };
        // Re-read the authoritative signal after execution settles: lease
        // loss outranks simultaneous cancellation.
        let outcome = cancel.borrow().outcome().unwrap_or(outcome);
        // Cancellation drops the async execution future immediately, but a
        // cooperative blocking worker may still be removing temporary output.
        // Do not complete the RunHandle (and release API admission) before it
        // has physically stopped.
        workers.wait_until_idle().await;

        match tokio::time::timeout(self.finalization_timeout, self.finalize(outcome)).await {
            Ok(result) => result,
            Err(_) => {
                error!(
                    run_id = %self.run_id,
                    timeout_ms = self.finalization_timeout.as_millis(),
                    "Workflow finalization timed out; releasing local ownership for lease reconciliation"
                );
                Err(anyhow::anyhow!(
                    "Run '{}' finalization timed out after {}ms",
                    self.run_id,
                    self.finalization_timeout.as_millis()
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests;
