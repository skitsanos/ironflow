use super::*;

#[test]
fn flow_config_budget_counts_shared_and_distinct_payloads_in_both_load_modes() {
    let registry = NodeRegistry::with_builtins();
    // Per step: root, _node_type, message, extra array, two elements and
    // _step_name. Include UTF-8 bytes for every key and string value.
    let per_step = 7 * size_of::<serde_json::Value>()
        + 4 * size_of::<String>()
        + "_node_typemessageextra_step_name".len()
        + "log".len()
        + 128
        + 1;
    let exact = 2 * per_step;
    for second in ["shared", "config('y')"] {
        let source = format!(
            r#"local flow = Flow.new("budget")
            local function config(ch)
                return nodes.log({{message = string.rep(ch, 128), extra = {{1, false}}}})
            end
            local shared = config("x")
            flow:step("a", shared)
            flow:step("b", {second})
            return flow"#
        );
        for validate in [false, true] {
            let load = |limit| {
                LuaRuntime::load_source(&source, "<inline>", &registry, None, validate, limit)
            };
            let loaded = load(exact).unwrap();
            assert_eq!(loaded.flow.steps[1].config["_step_name"], "b");
            for limit in [exact - 1, per_step + 127] {
                let error = load(limit).unwrap_err().to_string();
                assert!(error.contains(&format!("{limit}-byte")), "{error}");
                assert!(error.contains(r#"steps["b"].config"#), "{error}");
            }
        }
    }
}
