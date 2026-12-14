use serde_json::{Value, json};

const CHILD: &str = r#"local flow = Flow.new("child")
flow:step("finish", function() return { repeat_done = true } end)
return flow
"#;

pub(super) fn attach(contract: &mut Value, node: &str) {
    let mut files = json!({});
    let mut input = json!({});
    let mut setup = "";
    let mut dependency = "";
    let args = match node {
        "read_file" | "delete_file" | "copy_file" | "move_file" | "zip_create" | "zip_list"
        | "zip_extract" => {
            files["sample.txt"] = json!("Hello");
            match node {
                "read_file" => r#"path = "sample.txt", encoding = "text""#,
                "delete_file" => r#"path = "sample.txt""#,
                "copy_file" | "move_file" => r#"source = "sample.txt", destination = "result.txt""#,
                "zip_create" => r#"source = "sample.txt", zip_path = "sample.zip""#,
                _ => {
                    setup = "flow:step(\"pack\", nodes.zip_create({ source = \"sample.txt\", zip_path = \"sample.zip\" }))\n";
                    dependency = r#":depends_on("pack")"#;
                    if node == "zip_list" {
                        r#"path = "sample.zip""#
                    } else {
                        r#"path = "sample.zip", destination = "unpacked""#
                    }
                }
            }
        }
        "write_file" => r#"path = "result.txt", content = "Hello""#,
        "list_directory" => r#"path = ".""#,
        "template_render" => r#"template = "Hello", output_key = "result""#,
        "json_parse" | "csv_parse" | "csv_stringify" | "json_stringify" | "json_extract_path"
        | "select_fields" | "rename_fields" | "data_transform" | "batch" | "deduplicate"
        | "data_filter" | "xml_stringify" | "yaml_stringify" => {
            input["source"] = match node {
                "json_parse" => json!(r#"{"id":42}"#),
                "csv_parse" => json!("id\n42\n"),
                "csv_stringify" | "batch" | "deduplicate" | "data_filter" => json!([{"id":42}]),
                _ => json!({"id":42}),
            };
            match node {
                "select_fields" => {
                    r#"source_key = "source", fields = {"id"}, output_key = "result""#
                }
                "rename_fields" => {
                    r#"source_key = "source", mapping = {id = "number"}, output_key = "result""#
                }
                "data_transform" => {
                    r#"source_key = "source", mapping = {number = "id"}, output_key = "result""#
                }
                "batch" => r#"source_key = "source", size = 2, output_key = "result""#,
                "data_filter" => {
                    r#"source_key = "source", field = "id", op = "eq", value = 42, output_key = "result""#
                }
                "json_extract_path" => {
                    r#"source_key = "source", path = "id", output_key = "result""#
                }
                "xml_stringify" | "yaml_stringify" => r#"source_key = "source""#,
                _ => r#"source_key = "source", output_key = "result""#,
            }
        }
        "xml_parse" => r#"input = "<item>42</item>""#,
        "yaml_parse" => r#"input = "id: 42""#,
        "subworkflow" | "parallel_subworkflows" | "repeat_subworkflow" => {
            files["child.lua"] = json!(CHILD);
            match node {
                "subworkflow" => r#"flow = "child.lua", wait = true, output_key = "result""#,
                "repeat_subworkflow" => r#"flow = "child.lua", max_iterations = 2"#,
                _ => r#"flows = {{flow = "child.lua"}}"#,
            }
        }
        _ => unreachable!("output contract without an example"),
    };
    contract["example_files"] = files;
    contract["example_context"] = input;
    contract["example"] = json!(format!(
        "local flow = Flow.new(\"{node}_example\")\n{setup}flow:step(\"produce\", nodes.{node}({{ {args} }})){dependency}\nreturn flow\n"
    ));
}
