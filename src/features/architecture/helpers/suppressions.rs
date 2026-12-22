use super::sources::ScriptTrees;
use crate::{
    features::configuration::{models::Project, rules},
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome},
    },
};

use std::collections::BTreeSet;

pub fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    for source in &corpus.sources {
        if source.lint_suppressions.is_empty() && !source.text.contains("llm-lint-ignore") {
            continue;
        }
        let items = comments(source, trees)?;
        let directive_lines: BTreeSet<usize> = items
            .iter()
            .filter(|(_, body)| body.starts_with("llm-lint-ignore"))
            .map(|(index, _)| *index)
            .collect();
        for (index, body) in &items {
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
            let mut target_idx = index + 1;
            while directive_lines.contains(&target_idx) {
                target_idx += 1;
            }
            let count = diagnostics.len();
            remove(diagnostics, &source.path, rule, target_idx + 1, enabled);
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
        && rules::is_custom_rule(rule)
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
    if !source.lint_suppressions.is_empty() || source.text.is_empty() {
        return Ok(source.lint_suppressions.clone());
    }
    if source.path.ends_with(".gd") {
        let Some(tree) = trees.get(&source.path) else {
            return Ok(source.lint_suppressions.clone());
        };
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
