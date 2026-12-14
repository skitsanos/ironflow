use anyhow::Result;

use crate::cli::{AuthoringFormat, NodesArgs, NodesCommand};
use crate::nodes::NodeRegistry;
use crate::nodes::http::output::{self, DEFAULT_PREFIX, ResponseMode};

pub(crate) fn cmd_nodes(args: NodesArgs) -> Result<()> {
    let registry = NodeRegistry::with_builtins();
    if let Some(command) = args.command {
        let NodesCommand::Describe { node, format } = command else {
            return super::luals::emit(&registry, std::io::stdout().lock());
        };
        let registered = registry
            .get(&node)
            .ok_or_else(|| anyhow::anyhow!("Unknown node '{node}'"))?;
        if output::supports(&node) {
            return describe_http(&node, registered.description(), format);
        }
        let contract = super::contracts::lookup(&node)
            .ok_or_else(|| anyhow::anyhow!("No output contract is available for '{node}'"))?;
        let value = contract.describe(&node, registered.description());
        match format {
            AuthoringFormat::Json => println!("{}", serde_json::to_string_pretty(&value)?),
            AuthoringFormat::Text => {
                println!("{node}: {}", registered.description());
                for field in [
                    "defaults",
                    "required_output_parameters",
                    "mode_parameter",
                    "mode_conditions",
                    "outputs_on_success",
                    "dynamic_outputs",
                ] {
                    if let Some(data) = value.get(field) {
                        println!("{field}: {data}");
                    }
                }
            }
        }
        return Ok(());
    }
    let nodes = registry.list();

    println!("{:<20} DESCRIPTION", "NODE TYPE");
    println!("{}", "-".repeat(60));

    for (name, desc) in &nodes {
        println!("{:<20} {}", name, desc);
    }

    println!("\nTotal: {} node(s)", nodes.len());
    Ok(())
}

fn describe_http(node: &str, description: &str, format: AuthoringFormat) -> Result<()> {
    let outputs = |mode: ResponseMode| mode.fields().map(|field| field.key("{output_key}"));
    let inline = outputs(ResponseMode::Inline);
    let artifact = outputs(ResponseMode::Artifact);
    match format {
        AuthoringFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "schema_version": 1,
                "ironflow_version": env!("CARGO_PKG_VERSION"),
                "node": node,
                "description": description,
                "defaults": {"output_key": DEFAULT_PREFIX, "response_mode": "inline"},
                "outputs_on_success": {"inline": inline, "artifact": artifact},
                "example": include_str!("../../nodes/http/http_get_context.lua").replace("http_get", node),
            }))?
        ),
        AuthoringFormat::Text => {
            println!("{node}: {description}");
            println!("Default output_key: {DEFAULT_PREFIX}; default response_mode: inline");
            println!("Outputs on success (inline): {}", inline.join(", "));
            println!("Outputs on success (artifact): {}", artifact.join(", "));
        }
    }
    Ok(())
}
