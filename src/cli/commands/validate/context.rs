use std::collections::{HashMap, HashSet};

use crate::engine::{recovery::ExecutionPlan, types::FlowDefinition};
use crate::lua::interpolate::context_reads;
use crate::nodes::http::output::{self, ResponseMode};

use super::super::contracts;
use super::report::Diagnostic;

#[derive(Clone, Copy)]
struct Producer<'a> {
    step: &'a str,
    phase: usize,
    body: Option<Body>,
}

#[derive(Clone, Copy)]
enum Body {
    Http(ResponseMode),
    File(&'static str),
}

pub(super) fn warnings(
    flow: &FlowDefinition,
    plan: &ExecutionPlan,
    context_keys: &[String],
) -> Vec<Diagnostic> {
    let phases: HashMap<_, _> = plan
        .phases
        .iter()
        .enumerate()
        .flat_map(|(phase, names)| names.iter().map(move |name| (name.as_str(), phase)))
        .collect();
    let inputs: HashSet<&str> = context_keys.iter().map(String::as_str).collect();
    let mut prefixes = HashMap::new();
    let mut writes = HashMap::<String, Producer<'_>>::new();

    for step in &flow.steps {
        let phase = phases[step.name.as_str()];
        let config = &step.config;
        let (keys, body) = if let Some(contract) = contracts::lookup(&step.node_type) {
            let keys = contract.writes(config);
            let body = if matches!(contract, contracts::Contract::ReadFile) {
                let key = config["output_key"]
                    .as_str()
                    .unwrap_or(contracts::FILE_PREFIX);
                contracts::file_fields(config)
                    .and_then(|fields| fields.last())
                    .map(|pattern| (key, Body::File(pattern)))
            } else {
                None
            };
            (keys, body)
        } else if output::supports(&step.node_type) {
            let Ok(mode) = ResponseMode::parse(config) else {
                continue;
            };
            let prefix = output::prefix(config);
            let keys = mode.fields().map(|field| field.key(prefix)).into();
            (keys, Some((prefix, Body::Http(mode))))
        } else {
            continue;
        };
        let producer = Producer {
            step: &step.name,
            phase,
            body: body.map(|(_, kind)| kind),
        };
        if let Some((prefix, _)) = body {
            prefixes
                .entry(prefix)
                .and_modify(|value| *value = None)
                .or_insert(Some(producer));
        }
        for key in keys {
            let earliest = writes.entry(key).or_insert(producer);
            if phase < earliest.phase {
                *earliest = producer;
            }
        }
    }

    let mut warnings = Vec::new();
    for step in &flow.steps {
        if step.node_type != "template_render" {
            continue;
        }
        let Some(template) = step
            .config
            .get("template")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let phase = phases[step.name.as_str()];
        let mut seen = HashSet::new();
        // Malformed paths are rejected by the loader before reaching here.
        let _ = context_reads(template, |expression, key, field| {
            if inputs.contains(key) {
                return;
            }
            let finding = if let Some(producer) = writes.get(key) {
                (producer.phase >= phase).then(|| {
                    let code = if matches!(producer.body, Some(Body::Http(_))) {
                        "context_read_before_http_output"
                    } else {
                        "context_read_before_output"
                    };
                    (code, format!(
                        "${{{expression}}} cannot read the output of '{}' in this phase; depend on that step",
                        producer.step
                    ))
                })
            } else {
                mismatch(&prefixes, expression, key, field, phase)
            };
            if let Some((code, message)) = finding
                && seen.insert((code, message.clone()))
            {
                warnings.push(Diagnostic::warning(code, message, &step.name));
            }
        });
    }
    warnings
}

fn mismatch(
    prefixes: &HashMap<&str, Option<Producer<'_>>>,
    expression: &str,
    key: &str,
    field: Option<&str>,
    phase: usize,
) -> Option<(&'static str, String)> {
    let (prefix, suffix, dotted) = if let Some(field @ ("data" | "content" | "artifact")) = field
        && prefixes.contains_key(key)
    {
        (key, field, true)
    } else {
        let (prefix, suffix) = key.rsplit_once('_')?;
        (prefix, suffix, false)
    };
    let producer = prefixes.get(prefix)?.as_ref()?;
    let (code, expected, kind, purpose) = match producer.body? {
        Body::Http(mode) if matches!(suffix, "data" | "artifact") => (
            if dotted {
                "http_output_key_mismatch"
            } else {
                "http_output_mode_mismatch"
            },
            mode.body_field().key(prefix),
            "response body",
            "response",
        ),
        Body::File(body) if matches!(suffix, "content" | "artifact") => (
            if dotted {
                "file_output_key_mismatch"
            } else {
                "file_output_mode_mismatch"
            },
            body.replace("{output_key}", prefix),
            "file body",
            "file",
        ),
        _ => return None,
    };
    let timing = if producer.phase >= phase {
        "; also depend on that step to read its output"
    } else {
        ""
    };
    Some((
        code,
        format!(
            "${{{expression}}} is not the {kind} output of '{}'; use context key '{}' to read that {purpose}{timing}",
            producer.step, expected
        ),
    ))
}
