//! Literal success outputs shared by node descriptions and template validation.
mod examples;

use crate::util::node_config::config_bool;
use serde_json::{Value, json};

type Fields = &'static [&'static str];
const KEY: &str = "{output_key}";
pub(super) const FILE_PREFIX: &str = "file";
const COUNT: &str = "{output_key}_count";
const FILE_TEXT: Fields = &[
    "{output_key}_path",
    "{output_key}_success",
    "{output_key}_content",
];
const FILE_ARTIFACT: Fields = &[
    "{output_key}_path",
    "{output_key}_success",
    "{output_key}_artifact",
];

pub(super) fn file_fields(config: &Value) -> Option<Fields> {
    match config.get("encoding").and_then(Value::as_str) {
        Some("artifact") => Some(FILE_ARTIFACT),
        None | Some("base64" | "text") => Some(FILE_TEXT),
        _ => None,
    }
}
const CHILD: Fields = &[
    "subworkflow_name",
    "subworkflow_success",
    "subworkflow_error",
];
const NAMESPACED: Fields = &[
    "subworkflow_name",
    "subworkflow_success",
    "subworkflow_error",
    KEY,
    "{output_key}_success",
    "{output_key}_error",
];
const DETACHED: Fields = &["subworkflow_name", "subworkflow_async"];

pub(super) enum Contract {
    Fixed(Fields),
    Keyed(Option<&'static str>, Fields),
    ReadFile,
    Child,
}

pub(super) fn lookup(node: &str) -> Option<Contract> {
    use Contract::*;
    Some(match node {
        "read_file" => ReadFile,
        "write_file" => Fixed(&["write_file_path", "write_file_success"]),
        "copy_file" => Fixed(&[
            "copy_file_source",
            "copy_file_destination",
            "copy_file_success",
        ]),
        "move_file" => Fixed(&[
            "move_file_source",
            "move_file_destination",
            "move_file_success",
        ]),
        "delete_file" => Fixed(&["delete_file_path", "delete_file_success"]),
        "list_directory" => Keyed(Some("files"), &[KEY]),
        "zip_create" => Fixed(&[
            "zip_create_path",
            "zip_create_source",
            "zip_create_files",
            "zip_create_success",
        ]),
        "zip_list" => Keyed(
            Some("zip_entries"),
            &[KEY, COUNT, "zip_list_path", "zip_list_success"],
        ),
        "zip_extract" => Keyed(
            Some("extracted_files"),
            &[
                KEY,
                COUNT,
                "zip_extract_path",
                "zip_extract_destination",
                "zip_extract_success",
            ],
        ),
        "json_parse" | "json_stringify" | "json_extract_path" | "csv_parse" | "csv_stringify"
        | "select_fields" | "rename_fields" | "data_transform" | "template_render" => {
            Keyed(None, &[KEY])
        }
        "batch" | "data_filter" => Keyed(None, &[KEY, COUNT]),
        "deduplicate" => Keyed(None, &[KEY, "{output_key}_removed"]),
        "xml_parse" => Keyed(Some("xml_data"), &[KEY]),
        "xml_stringify" => Keyed(Some("xml"), &[KEY]),
        "yaml_parse" => Keyed(Some("yaml_data"), &[KEY]),
        "yaml_stringify" => Keyed(Some("yaml"), &[KEY]),
        "subworkflow" => Child,
        "parallel_subworkflows" => Keyed(
            Some("parallel_results"),
            &[
                KEY,
                COUNT,
                "{output_key}_errors",
                "{output_key}_all_succeeded",
            ],
        ),
        "repeat_subworkflow" => Keyed(
            Some("repeat_result"),
            &[
                KEY,
                "{output_key}_state",
                "{output_key}_iterations",
                "{output_key}_completed",
                "{output_key}_flow",
            ],
        ),
        _ => return None,
    })
}

impl Contract {
    fn default_key(&self) -> Option<&'static str> {
        match self {
            Self::Keyed(key, _) => *key,
            Self::ReadFile => Some(FILE_PREFIX),
            _ => None,
        }
    }

    pub(super) fn writes(&self, config: &Value) -> Vec<String> {
        let key = config
            .get("output_key")
            .and_then(Value::as_str)
            .or(self.default_key());
        let fields = match self {
            Self::Fixed(fields) | Self::Keyed(_, fields) => *fields,
            Self::ReadFile => file_fields(config).unwrap_or_default(),
            Self::Child => {
                // A context-dependent wait flag does not tell us which result shape to expect.
                if config
                    .get("wait")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("${"))
                {
                    return vec![];
                }
                if !config_bool(config, "wait", &Default::default()).unwrap_or(true) {
                    DETACHED
                } else if key.is_some() {
                    NAMESPACED
                } else {
                    CHILD
                }
            }
        };
        fields
            .iter()
            .filter_map(|field| {
                if field.contains(KEY) {
                    Some(field.replace(KEY, key?))
                } else {
                    Some((*field).to_owned())
                }
            })
            .collect()
    }

    pub(super) fn describe(&self, node: &str, description: &str) -> Value {
        let mut defaults = json!({});
        if let Some(key) = self.default_key() {
            defaults["output_key"] = json!(key);
        }
        let mut value = json!({
            "schema_version": 1, "ironflow_version": env!("CARGO_PKG_VERSION"),
            "node":node, "description":description,
        });
        value["outputs_on_success"] = match self {
            Self::Fixed(fields) | Self::Keyed(_, fields) => json!({"default":fields}),
            Self::ReadFile => {
                defaults["encoding"] = json!("text");
                value["mode_parameter"] = json!("encoding");
                json!({"text":FILE_TEXT,"base64":FILE_TEXT,"artifact":FILE_ARTIFACT})
            }
            Self::Child => {
                defaults["wait"] = json!(true);
                value["mode_conditions"] = json!({
                    "merged":{"wait":true,"output_key_present":false},
                    "namespaced":{"wait":true,"output_key_present":true},
                    "detached":{"wait":false}
                });
                value["dynamic_outputs"] = json!({"merged":"Additional public child context keys, excluding reserved subworkflow metadata"});
                json!({"merged":CHILD,"namespaced":NAMESPACED,"detached":DETACHED})
            }
        };
        value["defaults"] = defaults;
        if matches!(self, Self::Keyed(None, _)) {
            value["required_output_parameters"] = json!(["output_key"]);
        }
        examples::attach(&mut value, node);
        value
    }
}
