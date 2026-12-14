use super::{cli, stdout, validate};
use ironflow::nodes::NodeRegistry;

#[tokio::test]
async fn definitions_cover_the_installed_registry_in_stable_order() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path(), &["nodes", "luals"]).await;
    assert!(output.status.success(), "{output:?}");
    let source = stdout(&output);
    assert!(source.starts_with("---@meta\n"));
    assert!(source.contains(env!("CARGO_PKG_VERSION")));
    mlua::Lua::new().load(source).into_function().unwrap();
    let (_, factories) = source.split_once("---@class IronFlowNodes\n").unwrap();
    let names: Vec<_> = factories
        .lines()
        .filter_map(|line| line.strip_prefix("---@field "))
        .map(|field| field.split_once(" fun(config?: table): ").unwrap().0)
        .collect();
    let registry = NodeRegistry::with_builtins();
    assert_eq!(
        names,
        registry
            .list()
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
    );
    assert!(factories.contains("code fun(config?: table): IronFlowCodeNode "));
    assert_eq!(
        output.stdout,
        cli(dir.path(), &["nodes", "luals"]).await.stdout
    );
}

#[tokio::test]
async fn chain_methods_match_runtime_builders_and_preserve_their_type() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path(), &["nodes", "luals"]).await;
    let source = stdout(&output);
    let mut flow = String::from("local f = Flow.new('builders')\n");
    for (class, expression) in [
        ("IronFlowStep", "f:step('a', nodes.log({message='a'}))"),
        (
            "IronFlowGuardedStep",
            "f:step_if('ctx.enabled','b',nodes.log({message='b'}))",
        ),
        ("IronFlowCodeStep", "f:step('c',function() end)"),
        (
            "IronFlowGuardedCodeStep",
            "f:step_if('ctx.enabled','d',nodes.code({source='return {}'}))",
        ),
    ] {
        let (_, tail) = source.split_once(&format!("---@class {class}\n")).unwrap();
        let fields = tail.split_once("\n\n").unwrap().0;
        flow.push_str(&format!("local {class} = {expression}\n"));
        let mut methods = Vec::new();
        for field in fields.lines() {
            let method = field
                .strip_prefix("---@field ")
                .unwrap()
                .split_once(' ')
                .unwrap()
                .0;
            assert!(field.ends_with(&format!("): {class}")), "{field}");
            methods.push(method);
            // context_keys exists on every runtime builder but rejects non-code nodes.
            if method == "context_keys" {
                flow.push_str(&format!("{class}:context_keys({{}})\n"));
            } else {
                flow.push_str(&format!("assert(type({class}.{method}) == 'function')\n"));
            }
        }
        for common in ["depends_on", "retries", "timeout", "on_error"] {
            assert!(methods.contains(&common), "{class} missing {common}");
        }
        assert_eq!(methods.contains(&"context_keys"), class.contains("Code"));
        assert_eq!(methods.contains(&"route"), !class.contains("Guarded"));
    }
    flow.push_str("return f\n");
    std::fs::write(dir.path().join("flow.lua"), flow).unwrap();
    validate(dir.path(), true, None, &[]).await;
}
