use super::scripts::first_non_comment_line;
use crate::{
    features::parsing::helpers::resource_paths::attribute,
    shared::models::{Reference, ReferenceOrigin, Source},
};

pub fn parse_text(path: &str, text: String) -> Source {
    let mut references = Vec::new();
    let mut ext_resources = Vec::new();
    let lint_suppressions = extract_serialized_suppressions(path, &text);
    let first_content_line = first_non_comment_line(&text);
    let mut section = String::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("[ext_resource ") {
            ext_resources.push((
                index + 1,
                attribute(trimmed, "uid").map(str::to_owned),
                attribute(trimmed, "path").map(str::to_owned),
            ));
        }
        if trimmed.starts_with('[') {
            section = trimmed.to_owned();
        }
        if trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        let mut offset = 0;
        while let Some(start) = line[offset..].find('"') {
            let start = offset + start + 1;
            let Some(end) = quoted_end(line, start) else {
                break;
            };
            let value = &line[start..end];
            let item = if section == "[autoload]" {
                format!(
                    "autoload:{}",
                    trimmed.split('=').next().unwrap_or("").trim()
                )
            } else {
                section.clone()
            };
            if value.starts_with("res://") || value.starts_with("uid://") {
                references.push(Reference {
                    origin: ReferenceOrigin::Serialized,
                    target: value.trim_start_matches('*').into(),
                    item: item.clone(),
                    line: index + 1,
                    column: line[..start].chars().count() + 1,
                    dynamic: false,
                    directory: value.ends_with('/'),
                    required: true,
                });
            } else if value.starts_with("*res://") || value.starts_with("*uid://") {
                references.push(Reference {
                    origin: ReferenceOrigin::Serialized,
                    target: value.trim_start_matches('*').into(),
                    item: item.clone(),
                    line: index + 1,
                    column: start + 1,
                    dynamic: false,
                    directory: false,
                    required: true,
                });
            } else if path.ends_with("plugin.cfg") && trimmed.starts_with("script=") {
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                references.push(Reference {
                    origin: ReferenceOrigin::Serialized,
                    target: format!("res://{parent}/{value}"),
                    item: "plugin".into(),
                    line: index + 1,
                    column: start + 1,
                    dynamic: false,
                    directory: false,
                    required: true,
                });
            }
            offset = end + 1;
        }
    }
    Source {
        path: path.into(),
        text,
        owner: String::new(),
        layer: String::new(),
        testing: path.split('/').any(|part| part == "testing"),
        class_name: None,
        base: None,
        functions: vec![],
        references,
        class_uses: vec![],
        diagnostics: vec![],
        code_lines: 0,
        instance_state: false,
        native_suppressions: vec![],
        first_content_line,
        lint_suppressions,
        io_references: vec![],
        ext_resources,
    }
}

fn extract_serialized_suppressions(path: &str, text: &str) -> Vec<(usize, String)> {
    if !path.ends_with(".tres") && !path.ends_with(".tscn") {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for (index, line) in text.lines().enumerate() {
        if !quoted
            && let Some(body) = line.trim().strip_prefix(';')
            && body.trim().starts_with("llm-lint-ignore")
        {
            result.push((index, body.trim().into()));
            continue;
        }
        for ch in line.chars() {
            if ch == ';' && !quoted {
                break;
            }
            if ch == '"' && !escaped {
                quoted = !quoted;
            }
            escaped = ch == '\\' && !escaped;
        }
        escaped = false;
    }
    result
}

fn quoted_end(line: &str, start: usize) -> Option<usize> {
    let mut escaped = false;
    for (offset, ch) in line[start..].char_indices() {
        if ch == '"' && !escaped {
            return Some(start + offset);
        }
        escaped = ch == '\\' && !escaped;
    }
    None
}
