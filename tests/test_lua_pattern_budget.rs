//! IF-213, IF-273: a Lua pattern that backtracks without bound fails its step
//! with the pattern-step budget error, and the step's recovery handler runs.
//!
//! The budget is configured low and the wall-clock Lua budget is disabled, so
//! only the step budget can stop the pattern, however slow the host. Without
//! it the reference matcher runs for minutes and the deadline below fails.

use std::sync::Arc;
use std::time::Duration;

use ironflow::engine::executor::WorkflowEngine;
use ironflow::engine::types::{Context, RunStatus, TaskStatus};
use ironflow::lua::runtime::LuaRuntime;
use ironflow::nodes::NodeRegistry;
use ironflow::storage::StateStore;
use ironflow::storage::null_store::NullStateStore;
use serde_json::json;

/// Never matches, and backtracks in time quartic in the subject length.
const PATHOLOGICAL: &str = r#"local found = string.find(string.rep("a", 1500), "^.-.-.-.-b")"#;
const STEPS: &str = "1000000";
const BUDGET_ERROR: &str =
    "Lua pattern matching exceeded step budget of 1000000 (IRONFLOW_LUA_MAX_PATTERN_STEPS)";
const FAIL_FAST: Duration = Duration::from_secs(60);
const VARIABLES: [(&str, &str); 2] = [
    ("IRONFLOW_LUA_MAX_PATTERN_STEPS", STEPS),
    ("IRONFLOW_LUA_MAX_SECONDS", "0"),
];

/// Sets the budgets for one test and restores the previous values on drop.
struct Budgets(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl Budgets {
    fn set() -> Self {
        let saved = VARIABLES
            .iter()
            .map(|(name, _)| (*name, std::env::var_os(name)))
            .collect();
        for (name, value) in VARIABLES {
            // The serial binary runs one environment-mutating test at a time.
            unsafe { std::env::set_var(name, value) };
        }
        Self(saved)
    }
}

impl Drop for Budgets {
    fn drop(&mut self) {
        for (name, value) in &self.0 {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            }
        }
    }
}

/// Every way a step runs user Lua, each with the pathological pattern.
fn pathological_calls() -> Vec<(&'static str, String)> {
    vec![
        (
            "function step",
            format!("function(ctx) {PATHOLOGICAL} return {{ found = found }} end"),
        ),
        (
            "foreach transform",
            format!(
                r#"nodes.foreach({{ source_key = "items",
                    transform = function(item) {PATHOLOGICAL} return item end }})"#
            ),
        ),
        (
            "function step in a child flow",
            r#"nodes.subworkflow({ flow = "function_child.lua" })"#.to_string(),
        ),
        (
            "top-level code of a child flow",
            r#"nodes.subworkflow({ flow = "loading_child.lua" })"#.to_string(),
        ),
    ]
}

fn write_children(dir: &std::path::Path) {
    let function_child = format!(
        r#"local flow = Flow.new("function-child")
        flow:step("spin", function(ctx) {PATHOLOGICAL} return {{ found = found }} end)
        return flow"#
    );
    let loading_child = format!(
        r#"{PATHOLOGICAL}
        local flow = Flow.new("loading-child")
        flow:step("noop", nodes.log({{ message = "loaded" }}))
        return flow"#
    );
    std::fs::write(dir.join("function_child.lua"), function_child).unwrap();
    std::fs::write(dir.join("loading_child.lua"), loading_child).unwrap();
}

#[tokio::test]
async fn a_pathological_pattern_fails_its_step_with_the_budget_error() {
    let _budgets = Budgets::set();
    let dir = tempfile::tempdir().unwrap();
    write_children(dir.path());
    let registry = Arc::new(NodeRegistry::with_builtins());
    let store = Arc::new(NullStateStore::new());
    let engine = WorkflowEngine::new(registry.clone(), store.clone(), None);

    for (case, call) in pathological_calls() {
        let source = format!(
            r#"local flow = Flow.new("if273-pattern-budget")
            flow:step("call", {call}):on_error("handler")
            flow:step("handler", nodes.log({{ message = "recovered" }}))
            return flow"#
        );
        let flow = LuaRuntime::load_flow_from_string(&source, &registry).unwrap();
        let context = Context::from([
            ("_flow_dir".to_string(), json!(dir.path().to_string_lossy())),
            ("items".to_string(), json!([1])),
        ]);
        let run_id = tokio::time::timeout(FAIL_FAST, engine.execute(&flow, context))
            .await
            .unwrap_or_else(|_| panic!("{case}: the pattern held its step"))
            .unwrap();

        let info = store.get_run_info(&run_id).await.unwrap();
        assert_eq!(info.status, RunStatus::Success, "{case}");
        assert_eq!(info.tasks["call"].status, TaskStatus::Failed, "{case}");
        let error = info.tasks["call"].error.as_deref().unwrap_or_default();
        assert!(error.contains(BUDGET_ERROR), "{case}: {error}");
        assert_eq!(info.tasks["handler"].status, TaskStatus::Success, "{case}");
    }
}
