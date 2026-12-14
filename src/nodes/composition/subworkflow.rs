use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use tokio::sync::Semaphore;

use crate::engine::executor::{ChildLink, ExecutionOverlay, WorkflowEngine};
use crate::engine::types::{Context, NodeOutput, RunStatus};
use crate::lua::runtime::LuaRuntime;
use crate::nodes::{Node, NodeRegistry};
use crate::storage::null_store::NullStateStore;
use crate::util::node_config::config_bool;

use super::input_mapping::{input_object, map_parent_input};

/// Keys this node writes to describe its own child. A child that itself ran a
/// subworkflow carries the same keys about *its* child; without `output_key`
/// they must not merge into the parent as if they described this call.
const WAITED_METADATA_KEYS: [&str; 3] = [
    "subworkflow_name",
    "subworkflow_success",
    "subworkflow_error",
];

pub(crate) fn detached_subworkflow_capacity() -> usize {
    crate::util::limits::max_detached_subworkflows()
}

pub(crate) fn detached_subworkflow_semaphore() -> &'static Arc<Semaphore> {
    use std::sync::OnceLock;
    static SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEMAPHORE.get_or_init(|| Arc::new(Semaphore::new(detached_subworkflow_capacity())))
}

pub struct SubworkflowNode {
    /// Registry containing all non-subworkflow nodes.
    /// At execution time, we add ourselves to give children full capabilities.
    pub base_registry: Arc<NodeRegistry>,
}

impl SubworkflowNode {
    fn child_registry(&self) -> Arc<NodeRegistry> {
        super::registry::child_registry(&self.base_registry)
    }
}

#[async_trait]
impl Node for SubworkflowNode {
    fn node_type(&self) -> &str {
        "subworkflow"
    }

    fn description(&self) -> &str {
        "Load and execute another .lua flow as a reusable module"
    }

    #[allow(clippy::too_many_lines)] // One child-run lifecycle: admission, load, execution and result projection.
    async fn execute(&self, config: &serde_json::Value, ctx: &Context) -> Result<NodeOutput> {
        // Refused before the child is resolved or loaded, so a flow that
        // calls itself stops at the ceiling instead of descending (IF-188).
        let link = ChildLink::for_current_step("subworkflow")?;
        let flow_file = config
            .get("flow")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("subworkflow requires 'flow' parameter"))?;

        let wait = config_bool(config, "wait", ctx).unwrap_or(true);

        let output_key = config
            .get("output_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if wait
            && let Some(key) = output_key.as_deref()
            && WAITED_METADATA_KEYS.contains(&key)
        {
            anyhow::bail!("subworkflow: output_key '{key}' conflicts with result metadata");
        }

        // Error policy, matching `parallel_subworkflows`. When unset we keep the
        // historical behaviour, in which `output_key` implicitly decided it:
        // namespaced output tolerated a failed child, un-namespaced output
        // propagated the error. Those are orthogonal concerns and the coupling
        // is easy to miss, so `on_error` lets a flow state the policy directly.
        let fail_fast = match config.get("on_error").and_then(|v| v.as_str()) {
            Some("fail_fast") => true,
            Some("ignore") => false,
            None => output_key.is_none(),
            Some(other) => {
                return Err(anyhow::anyhow!(
                    "subworkflow: invalid on_error '{}'; expected 'fail_fast' or 'ignore'",
                    other
                ));
            }
        };

        // Resolve the flow path relative to _flow_dir
        let flow_path = if PathBuf::from(flow_file).is_absolute() {
            PathBuf::from(flow_file)
        } else {
            let flow_dir = ctx
                .get("_flow_dir")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "subworkflow: cannot resolve relative path '{}' — _flow_dir not set",
                        flow_file
                    )
                })?;
            PathBuf::from(flow_dir).join(flow_file)
        };

        let flow_path_str = tokio::fs::canonicalize(&flow_path)
            .await
            .map_err(|e| {
                anyhow::anyhow!("subworkflow: cannot find '{}': {}", flow_path.display(), e)
            })?
            .to_string_lossy()
            .to_string();

        // Build the child context from the input mapping, or inherit the
        // parent. A mapping whose source is absent fails here, before the
        // child is loaded or started (IF-221).
        let mut sub_ctx = match input_object("subworkflow", config)? {
            Some(input) => map_parent_input("subworkflow", input, ctx)?,
            None => ctx.clone(),
        };

        // Set _flow_dir for the subworkflow (enables nested subworkflows)
        if let Some(parent) = PathBuf::from(&flow_path_str).parent() {
            sub_ctx.insert(
                "_flow_dir".to_string(),
                serde_json::Value::String(parent.to_string_lossy().to_string()),
            );
        }

        let execution_overlay = ExecutionOverlay::current();
        execution_overlay.strip_from_context(&mut sub_ctx);

        // Build a full registry (with subworkflow support) for the child engine
        let child_registry = self.child_registry();

        // Load the subworkflow
        let flow = LuaRuntime::load_flow_async(&flow_path_str, &child_registry).await?;

        let store: Arc<dyn crate::storage::StateStore> = Arc::new(NullStateStore::new());

        if wait {
            let engine = WorkflowEngine::new(child_registry, store, None);
            let run_info = engine
                .execute_child(&flow, sub_ctx, execution_overlay, &link)
                .await?;

            let child_succeeded = matches!(run_info.status, RunStatus::Success);
            let child_error = (!child_succeeded)
                .then(|| format!("Subworkflow '{}' {}", flow.name, run_info.terminal_reason()));

            if fail_fast && let Some(error) = &child_error {
                return Err(anyhow::anyhow!(error.clone()));
            }

            // A tolerated failure is otherwise invisible in the parent's log —
            // only the child run records it — which makes a silently empty
            // result hard to trace back. Say so, and expose it on the context.
            if !child_succeeded {
                tracing::warn!(
                    flow = %flow.name,
                    status = %run_info.status,
                    output_key = output_key.as_deref().unwrap_or("<none>"),
                    "Subworkflow failed but on_error=ignore; continuing with its partial context"
                );
            }

            // Node outputs merge into the run context by key and cannot remove
            // keys, so the error slot is always written: a string on failure and
            // null on success. Otherwise a later successful call would leave an
            // earlier tolerated failure's text beside `subworkflow_success = true`.
            let error_value = child_error
                .clone()
                .map_or(serde_json::Value::Null, serde_json::Value::String);
            let mut output = NodeOutput::new();

            if let Some(ref key) = output_key {
                // `_`-prefixed keys stay private to the child here too, matching
                // the un-namespaced branch below and parallel_runner.
                let public: serde_json::Map<String, serde_json::Value> = run_info
                    .ctx
                    .into_iter()
                    .filter(|(k, _)| !k.starts_with('_'))
                    .collect();
                output.insert(key.clone(), serde_json::Value::Object(public));
                output.insert(
                    format!("{}_success", key),
                    serde_json::Value::Bool(child_succeeded),
                );
                output.insert(format!("{}_error", key), error_value.clone());
            } else {
                // Merge subworkflow output directly into parent context, minus
                // the child's own result metadata about any grandchild it ran.
                for (k, v) in run_info.ctx {
                    if !k.starts_with('_')
                        && k != "subworkflow_async"
                        && !WAITED_METADATA_KEYS.contains(&k.as_str())
                    {
                        output.insert(k, v);
                    }
                }
            }

            output.insert(
                "subworkflow_name".to_string(),
                serde_json::Value::String(flow.name),
            );
            // Always reported, so a flow can check the outcome even when it did
            // not namespace the child's output with `output_key`.
            output.insert(
                "subworkflow_success".to_string(),
                serde_json::Value::Bool(child_succeeded),
            );
            output.insert("subworkflow_error".to_string(), error_value);

            Ok(output)
        } else {
            // Fire-and-forget — spawn in background under a process-global
            // semaphore so a caller cannot fan out unbounded background work.
            let permit = detached_subworkflow_semaphore()
                .clone()
                .try_acquire_owned()
                .map_err(|_| {
                    anyhow::anyhow!(
                        "subworkflow: detached fan-out limit reached ({}); refusing to spawn. \
                         Raise IRONFLOW_MAX_DETACHED_SUBWORKFLOWS or wait for in-flight flows to complete.",
                        detached_subworkflow_capacity()
                    )
                })?;

            // Return success only after the engine has also reserved a live
            // child slot. Only completion is detached (IF-285).
            let engine = WorkflowEngine::new(child_registry, store, None);
            let handle = engine
                .start_detached_child(&flow, sub_ctx, execution_overlay, link)
                .await?;
            let flow_name = flow.name.clone();
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(e) = handle.wait().await {
                    tracing::error!(
                        flow = %flow_name,
                        error = %e,
                        "Background subworkflow failed"
                    );
                }
            });

            let mut output = NodeOutput::new();
            output.insert(
                "subworkflow_name".to_string(),
                serde_json::Value::String(flow.name),
            );
            output.insert(
                "subworkflow_async".to_string(),
                serde_json::Value::Bool(true),
            );
            Ok(output)
        }
    }
}
