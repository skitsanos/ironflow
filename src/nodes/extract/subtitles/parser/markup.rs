use anyhow::Result;

use super::{Budget, parse_timestamp_ms};

/// Keep literal signs until a complete tag is recognized. A second '<'
/// restarts the candidate, so a comparison cannot swallow the next tag.
pub(super) fn remove_annotation_tags(
    value: &str,
    is_vtt: bool,
    budget: &Budget<'_>,
) -> Result<String> {
    let mut output = String::new();
    let mut start = None;
    for (index, character) in value.chars().enumerate() {
        if index % 4096 == 0 {
            budget.checkpoint()?;
        }
        if character == '<' {
            start = Some(output.len());
        } else if character == '>'
            && let Some(offset) = start.take()
            && is_tag(&output[offset + 1..], is_vtt)
        {
            output.truncate(offset);
            continue;
        }
        output.push(character);
    }
    Ok(output)
}

fn is_tag(body: &str, is_vtt: bool) -> bool {
    if is_vtt && body.starts_with(|c: char| c.is_ascii_digit()) {
        return parse_timestamp_ms(body).is_some();
    }
    let body = body.strip_prefix('/').unwrap_or(body).trim_end();
    let (name, annotation) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
    if !is_vtt {
        return name.eq_ignore_ascii_case("font")
            || (annotation.is_empty()
                && ["b", "i", "u", "s", "strike"]
                    .iter()
                    .any(|tag| name.eq_ignore_ascii_case(tag)));
    }
    let name = name.split('.').next().unwrap_or_default();
    matches!(name, "v" | "lang")
        || (annotation.is_empty() && matches!(name, "b" | "i" | "u" | "c" | "ruby" | "rt"))
}
