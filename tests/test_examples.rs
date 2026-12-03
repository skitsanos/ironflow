use std::fs;
use std::path::Path;

use ironflow::engine::Context;
use ironflow::lua::LuaRuntime;
use ironflow::nodes::NodeRegistry;
use serde_json::json;

#[test]
fn examples_readme_includes_foreach_example_entry() {
    let examples_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let transforms_dir = examples_dir.join("02-data-transforms");
    let readme_path = examples_dir.join("README.md");

    let foreach_file = fs::read_dir(&transforms_dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .find(|name| name.contains("foreach"))
        .expect("foreach example missing in examples/02-data-transforms");

    let readme = fs::read_to_string(readme_path).unwrap();
    assert!(
        readme.contains(&foreach_file),
        "examples/README.md should reference {}",
        foreach_file
    );
}

#[tokio::test]
async fn responses_example_reads_message_text_after_reasoning_items() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/05-http/openai_responses.lua");
    let registry = NodeRegistry::with_builtins();
    let flow = LuaRuntime::load_flow(path.to_str().unwrap(), &registry).unwrap();
    let step = flow
        .steps
        .iter()
        .find(|step| step.name == "extract_response")
        .unwrap();
    let context = Context::from([(
        "response_data".to_string(),
        json!({
            "output": [
                {"type": "reasoning", "summary": []},
                {
                    "type": "message",
                    "content": [{"type": "output_text", "text": "Paris."}]
                }
            ]
        }),
    )]);
    let output = registry
        .get(&step.node_type)
        .unwrap()
        .execute(&step.config, &context)
        .await
        .unwrap();
    assert_eq!(output.get("response_data"), Some(&json!("Paris.")));
}
