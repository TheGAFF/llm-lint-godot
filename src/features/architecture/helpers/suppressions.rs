use super::sources::ScriptTrees;
use crate::{
    features::configuration::{models::Project, rules},
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome},
    },
};

pub fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    for source in &corpus.sources {
        if !source.text.contains("llm-lint-ignore") {
            continue;
        }
        for (index, body) in comments(source, trees)? {
            let body = body.as_str();
            if !body.starts_with("llm-lint-ignore") {
                continue;
            }
            let Some((rule, definition)) = parse_directive(body)? else {
                diagnostics.push(issue(
                    &source.path,
                    index + 1,
                    1,
                    "architecture/comment-suppression",
                    "<comment>",
                    body,
                    "llm-lint-ignore <one exact suppressible architecture rule>: <nonempty reason>",
                ));
                continue;
            };
            let enabled = rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                rule,
                &source.path,
                &definition.default,
            ) != "off";
            let count = diagnostics.len();
            remove(diagnostics, &source.path, rule, index + 2, enabled);
            if count == diagnostics.len() {
                diagnostics.push(issue(
                    &source.path,
                    index + 1,
                    1,
                    "architecture/comment-suppression",
                    "<comment>",
                    body,
                    "Remove unused next-line suppression",
                ));
            }
        }
    }
    Ok(())
}

fn parse_directive(body: &str) -> Outcome<Option<(&str, &'static rules::RuleMeta)>> {
    let Some((rule, reason)) = body
        .strip_prefix("llm-lint-ignore ")
        .and_then(|tail| tail.split_once(':'))
    else {
        return Ok(None);
    };
    let Some(definition) = rules::lookup(rule)? else {
        return Ok(None);
    };
    let valid = !reason.trim().is_empty()
        && !rule.contains([' ', ',', '*'])
        && rule.starts_with("architecture/")
        && (definition.configurable
            || [super::bundles::PLACEMENT, super::bundles::COMPANION].contains(&rule));
    Ok(valid.then_some((rule, definition)))
}

fn remove(diagnostics: &mut Vec<Diagnostic>, path: &str, rule: &str, line: usize, enabled: bool) {
    if enabled {
        diagnostics.retain(|d| !(d.path == path && d.rule == rule && d.line == line));
    }
}

fn comments(
    source: &crate::shared::models::Source,
    trees: &ScriptTrees,
) -> Outcome<Vec<(usize, String)>> {
    if source.path.ends_with(".gd") {
        let tree = trees
            .get(&source.path)
            .ok_or("Missing GDScript syntax tree")?;
        return Ok(super::identifiers::comments(source, tree));
    }
    if !source.path.ends_with(".tres") && !source.path.ends_with(".tscn") {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for (index, line) in source.text.lines().enumerate() {
        if !quoted && let Some(body) = line.trim().strip_prefix(';') {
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
    Ok(result)
}
