use super::{cli, stdout, validate};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;

#[tokio::test]
async fn file_modes_and_unknown_child_outputs_are_not_confused() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("child.lua"),
        "local f=Flow.new('child'); f:step('a',nodes.log({message='ok'})); return f",
    )
    .unwrap();
    for (producer, key, code) in [
        (
            "read_file({path='a'})",
            "file.artifact",
            Some("file_output_key_mismatch"),
        ),
        (
            "read_file({path='a',encoding='artifact',output_key='doc'})",
            "doc_content",
            Some("file_output_mode_mismatch"),
        ),
        (
            "read_file({path='a',encoding='base64'})",
            "file_artifact",
            Some("file_output_mode_mismatch"),
        ),
        ("subworkflow({flow='child.lua'})", "unknown_child_key", None),
        (
            "subworkflow({flow='child.lua',wait='${ctx.wait}'})",
            "subworkflow_success",
            None,
        ),
        (
            "subworkflow({flow='child.lua',wait=false,output_key='ignore'})",
            "ignore_success",
            None,
        ),
    ] {
        let source = format!(
            r#"local f=Flow.new("test")
f:step("make",nodes.{producer})
f:step("consume",nodes.template_render({{template="${{ctx.{key}}}",output_key="seen"}}))
return f"#
        );
        fs::write(root.path().join("flow.lua"), source).unwrap();
        validate(root.path(), code.is_none(), code, &[]).await;
    }
}

const NODES: &[&str] = &[
    "read_file",
    "write_file",
    "copy_file",
    "move_file",
    "delete_file",
    "list_directory",
    "zip_create",
    "zip_list",
    "zip_extract",
    "template_render",
    "json_parse",
    "json_stringify",
    "json_extract_path",
    "csv_parse",
    "csv_stringify",
    "yaml_parse",
    "yaml_stringify",
    "xml_parse",
    "xml_stringify",
    "batch",
    "deduplicate",
    "select_fields",
    "rename_fields",
    "data_filter",
    "data_transform",
    "subworkflow",
    "repeat_subworkflow",
    "parallel_subworkflows",
];

#[tokio::test]
async fn declared_examples_publish_the_advertised_keys() {
    let root = tempfile::tempdir().unwrap();
    for &node in NODES {
        let out = cli(
            root.path(),
            &["nodes", "describe", node, "--format", "json"],
        )
        .await;
        assert!(out.status.success(), "{node}: {out:?}");
        let contract: Value = serde_json::from_str(stdout(&out)).unwrap();
        assert_eq!(contract["node"], node);
        assert_eq!(contract["schema_version"], 1);
        let text = cli(root.path(), &["nodes", "describe", node]).await;
        assert!(stdout(&text).starts_with(&format!("{node}:")));
        let example = contract["example"].as_str().unwrap();
        assert!(example.contains(&format!("nodes.{node}(")));
        let key = contract["defaults"]["output_key"]
            .as_str()
            .unwrap_or("result");
        for (mode, fields) in contract["outputs_on_success"].as_object().unwrap() {
            let source = match mode.as_str() {
                "artifact" | "base64" => example.replace("\"text\"", &format!("\"{mode}\"")),
                "merged" => example.replace(", output_key = \"result\"", ""),
                "detached" => example.replace("wait = true", "wait = false"),
                _ => example.to_owned(),
            };
            let mut keys: BTreeSet<_> = fields
                .as_array()
                .unwrap()
                .iter()
                .map(|field| field.as_str().unwrap().replace("{output_key}", key))
                .collect();
            if mode == "merged" {
                assert!(contract["dynamic_outputs"]["merged"].is_string());
                keys.insert("repeat_done".to_owned());
            }
            run_example(&contract, &source, keys).await;
        }
    }
}

async fn run_example(contract: &Value, source: &str, expected: BTreeSet<String>) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for (name, contents) in contract["example_files"].as_object().unwrap() {
        fs::write(dir.join(name), contents.as_str().unwrap()).unwrap();
    }
    fs::write(dir.join("flow.lua"), source).unwrap();
    validate(dir, true, None, &[]).await;
    let input = &contract["example_context"];
    let run = cli(dir, &["run", "flow.lua", "--context", &input.to_string()]).await;
    assert!(run.status.success(), "{source}: {run:?}");
    let (_, value) = stdout(&run).split_once("Context:\n").unwrap();
    let context: Value = serde_json::from_str(value).unwrap();
    let keys: BTreeSet<_> = context
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| !k.starts_with('_') && input.get(*k).is_none())
        .filter(|k| {
            !source.contains("nodes.zip_create(")
                || contract["node"] == "zip_create"
                || !k.starts_with("zip_create_")
        })
        .cloned()
        .collect();
    assert_eq!(keys, expected, "{source}");
}

#[tokio::test]
async fn templates_check_literal_producer_phases_without_guessing_dynamic_outputs() {
    let root = tempfile::tempdir().unwrap();
    for (producer, key) in [
        ("read_file({path='a'})", "file_content"),
        ("write_file({path='a',content='a'})", "write_file_success"),
        (
            "batch({source_key='rows',size=2,output_key='chunks'})",
            "chunks_count",
        ),
        (
            "subworkflow({flow='child.lua',output_key='child'})",
            "child_success",
        ),
        (
            "subworkflow({flow='child.lua',wait=false})",
            "subworkflow_async",
        ),
        (
            "parallel_subworkflows({flows={{flow='child.lua'}}})",
            "parallel_results_count",
        ),
    ] {
        let flow = format!(
            r#"local f=Flow.new("test")
f:step("make",nodes.{producer})
f:step("consume",nodes.template_render({{template="${{ctx.{key}}}",output_key="seen"}}))
return f"#
        );
        fs::write(
            root.path().join("child.lua"),
            "local f=Flow.new('child'); f:step('a',nodes.log({message='ok'})); return f",
        )
        .unwrap();
        fs::write(root.path().join("flow.lua"), &flow).unwrap();
        validate(root.path(), false, Some("context_read_before_output"), &[]).await;
        validate(root.path(), true, None, &["--context-key", key]).await;
        fs::write(
            root.path().join("flow.lua"),
            flow.replace("))\nreturn", ")):depends_on('make')\nreturn"),
        )
        .unwrap();
        validate(root.path(), true, None, &[]).await;
    }
}
