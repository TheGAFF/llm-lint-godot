use crate::shared::models::Outcome;
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

pub use super::super::models::{RuleOverride, RuleSetting};

pub(crate) struct RuleMeta {
    pub default: String,
    pub configurable: bool,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuleExampleSnippet {
    pub path: String,
    pub code: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct RuleExample {
    pub passing: RuleExampleSnippet,
    pub failing: RuleExampleSnippet,
}

struct RulesCatalog {
    entries: Vec<serde_json::Value>,
    by_id: HashMap<String, RuleMeta>,
}

pub fn matches(pattern: &str, path: &str) -> bool {
    let mut pat = Some(pattern);
    let mut text = Some(path);
    let mut star_pat: Option<Option<&str>> = None;
    let mut star_text: Option<&str> = None;
    loop {
        let mut next_pat = pat;
        let pat_seg = next_segment(&mut next_pat);
        if pat_seg == Some("**") {
            pat = next_pat;
            star_pat = Some(pat);
            star_text = text;
            continue;
        }
        let mut next_text = text;
        let Some(text_seg) = next_segment(&mut next_text) else {
            return pat_seg.is_none();
        };
        if pat_seg.is_some_and(|seg| segment_matches(seg, text_seg)) {
            pat = next_pat;
            text = next_text;
            continue;
        }
        let Some(saved_pat) = star_pat else {
            return false;
        };
        if next_segment(&mut star_text).is_none() {
            return false;
        }
        pat = saved_pat;
        text = star_text;
    }
}

pub(crate) fn glob_prefix(pattern: &str) -> &str {
    let Some(index) = pattern.find(['*', '?']) else {
        return pattern;
    };
    let prefix = &pattern[..index];
    if pattern[index..].starts_with("**") {
        prefix.trim_end_matches('/')
    } else {
        prefix
    }
}

fn next_segment<'a>(rest: &mut Option<&'a str>) -> Option<&'a str> {
    let current = (*rest)?;
    match current.split_once('/') {
        Some((head, tail)) => {
            *rest = Some(tail);
            Some(head)
        }
        None => {
            *rest = None;
            Some(current)
        }
    }
}

fn segment_matches(pattern: &str, path: &str) -> bool {
    let mut pat = pattern;
    let mut text = path;
    let mut star_pat: Option<&str> = None;
    let mut star_text = "";
    loop {
        if let Some(rest) = pat.strip_prefix('*') {
            star_pat = Some(rest);
            star_text = text;
            pat = rest;
            continue;
        }
        let Some(t_ch) = text.chars().next() else {
            return pat.is_empty();
        };
        if let Some(p_ch) = pat.chars().next()
            && (p_ch == '?' || p_ch == t_ch)
        {
            pat = &pat[p_ch.len_utf8()..];
            text = &text[t_ch.len_utf8()..];
            continue;
        }
        let Some(saved_pat) = star_pat else {
            return false;
        };
        let Some(skip) = star_text.chars().next() else {
            return false;
        };
        star_text = &star_text[skip.len_utf8()..];
        pat = saved_pat;
        text = star_text;
    }
}

pub fn level<'a>(
    rules: &'a BTreeMap<String, RuleSetting>,
    overrides: &'a [RuleOverride],
    rule: &str,
    path: &str,
    default: &'a str,
) -> &'a str {
    let mut result = rules
        .get(rule)
        .and_then(RuleSetting::level)
        .unwrap_or(default);
    for entry in overrides {
        if !entry.includes.iter().any(|pattern| matches(pattern, path)) {
            continue;
        }
        if let Some(value) = entry.rules.get(rule).and_then(RuleSetting::level) {
            result = value;
        }
    }
    result
}

fn parse_rules_catalog() -> Result<RulesCatalog, String> {
    let entries: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../../policy/rules.json"))
            .map_err(|error| format!("Invalid rules catalog: {error}"))?;
    let mut by_id = HashMap::with_capacity(entries.len());
    for entry in &entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        let options = entry["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect();
        by_id.insert(
            id.to_owned(),
            RuleMeta {
                default: entry["default"].as_str().unwrap_or("error").to_owned(),
                configurable: entry["configurable"] != false,
                options,
            },
        );
    }
    Ok(RulesCatalog { entries, by_id })
}

fn rules_catalog() -> Outcome<&'static RulesCatalog> {
    static CATALOG: OnceLock<Result<RulesCatalog, String>> = OnceLock::new();
    CATALOG
        .get_or_init(parse_rules_catalog)
        .as_ref()
        .map_err(|error| error.clone().into())
}

pub fn catalog() -> Outcome<&'static [serde_json::Value]> {
    Ok(&rules_catalog()?.entries)
}

pub(crate) fn lookup(id: &str) -> Outcome<Option<&'static RuleMeta>> {
    Ok(rules_catalog()?.by_id.get(id))
}

pub(crate) fn examples() -> Outcome<&'static BTreeMap<String, RuleExample>> {
    static EXAMPLES: OnceLock<Result<BTreeMap<String, RuleExample>, String>> = OnceLock::new();
    EXAMPLES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../../../policy/rule-examples.json"))
                .map_err(|error| format!("Invalid rule examples catalog: {error}"))
        })
        .as_ref()
        .map_err(|error| error.clone().into())
}

pub(crate) fn matches_filter(rule_id: &str, pattern: &str) -> bool {
    let trimmed = pattern.trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    rule_id == trimmed
        || rule_id
            .strip_prefix(trimmed)
            .is_some_and(|rest| rest.starts_with('/'))
        || rule_id.rsplit('/').next() == Some(trimmed)
}

pub(crate) fn filters_validity(patterns: &[String]) -> Outcome<()> {
    let entries = catalog()?;
    for pattern in patterns {
        let matched = entries.iter().any(|entry| {
            entry["id"]
                .as_str()
                .is_some_and(|id| matches_filter(id, pattern))
        });
        if !matched {
            return Err(
                format!("Unknown --rule filter: {pattern}; run godot-llm-lint rules").into(),
            );
        }
    }
    Ok(())
}

pub(crate) fn is_custom_rule(id: &str) -> bool {
    id.starts_with("architecture/") || id.starts_with("accessibility/") || id.starts_with("ui/")
}

pub(crate) fn suppression_guidance(id: &str, configurable: bool) -> &'static str {
    if id == "formatting/check" {
        return "Configure per-path via [[overrides]] in llm-lint.godot.toml (\"formatting/check\" = \"warn\" | \"off\").";
    }
    if id.starts_with("duplicates/") {
        return "Record a reviewed [[duplicate_exceptions]] entry in llm-lint.godot.toml with id, rules, reason, and members.";
    }
    if id.starts_with("gdstyle/") {
        return "Place `# reason: <why>` above the line and `# gdstyle:ignore=<short-rule>` inline (never `# gdstyle:ignore-file`).";
    }
    if id == "architecture/bundle-placement" || id == "architecture/bundle-companion" {
        return "Next-line `# llm-lint-ignore <rule>: <reason>` (or `; llm-lint-ignore ...` in .tscn/.tres), or `[[bundles.exclusions]]` in llm-lint.godot.toml.";
    }
    if id == "architecture/bundle-size" {
        return "Directory-scoped `[[bundles.exclusions]]` in llm-lint.godot.toml with path, rule, and technical reason.";
    }
    if matches!(
        id,
        "architecture/dependency-cycle"
            | "architecture/dependency-stale"
            | "architecture/feature-fan-out"
    ) {
        return "Configure per-feature thresholds via `[[overrides]]` or record an exact `[[exceptions]]` entry in llm-lint.godot.toml.";
    }
    if is_custom_rule(id) && configurable {
        return "Next-line `# llm-lint-ignore <rule>: <reason>` (or `; llm-lint-ignore ...` in .tscn/.tres), or an exact `[[exceptions]]` entry in llm-lint.godot.toml.";
    }
    "Not suppressible (input-integrity rule; fix the underlying condition)."
}

pub fn rules_validity(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> Outcome<()> {
    validate_map(rules, false)?;
    for entry in overrides {
        if entry.includes.is_empty()
            || entry.includes.iter().any(|path| {
                path.is_empty()
                    || path.starts_with('/')
                    || path.contains(['\\', ':', '[', ']', '{', '}'])
                    || path
                        .split('/')
                        .any(|part| part == ".." || part == "." || part.is_empty())
            })
        {
            return Err(
                "Rule overrides require project-relative glob patterns using *, ** or ?".into(),
            );
        }
        validate_map(&entry.rules, true)?;
    }
    Ok(())
}

fn validate_map(rules: &BTreeMap<String, RuleSetting>, scoped: bool) -> Outcome<()> {
    for (id, setting) in rules {
        let definition =
            lookup(id)?.ok_or_else(|| format!("Unknown rule: {id}; run the rules command"))?;
        if let Some(level) = setting.level() {
            if !["off", "warn", "error"].contains(&level) {
                return Err(format!("Invalid level for {id}: expected off, warn or error").into());
            }
            if !definition.configurable && level != "error" {
                return Err(
                    format!("{id} is an input-integrity check and must remain error").into(),
                );
            }
        }
        validate_options(id, setting, definition, scoped)?;
    }
    Ok(())
}

pub fn threshold(
    rules: &BTreeMap<String, RuleSetting>,
    rule: &str,
    key: &str,
    default: usize,
) -> usize {
    match rules.get(rule) {
        Some(RuleSetting::Detailed(value)) => value
            .options
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|number| usize::try_from(number).ok())
            .unwrap_or(default),
        _ => default,
    }
}

fn validate_options(
    id: &str,
    setting: &RuleSetting,
    definition: &RuleMeta,
    scoped: bool,
) -> Outcome<()> {
    let RuleSetting::Detailed(value) = setting else {
        return Ok(());
    };
    if value.level.is_none() && value.options.is_empty() {
        return Err(format!("Empty rule setting: {id}").into());
    }
    if super::contracts::validity(id, &value.options)?
        || super::magic_literals::validity(id, &value.options)?
        || super::accessibility::validity(id, &value.options)?
        || super::feature_contracts::validity(id, &value.options)?
        || super::ui::validity(id, &value.options)?
    {
        return Ok(());
    }
    for (key, value) in &value.options {
        if (scoped && !is_custom_rule(id))
            || !definition.options.iter().any(|item| item == key)
            || !value.as_u64().is_some_and(|number| number > 0)
        {
            return Err(format!("Unsupported option {key} for {id}; native thresholds are project-wide positive integers").into());
        }
    }
    Ok(())
}

pub fn threshold_for_path(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule: &str,
    key: &str,
    path: &str,
    default: usize,
) -> usize {
    let mut result = threshold(rules, rule, key, default);
    for entry in overrides {
        if entry.includes.iter().any(|pattern| matches(pattern, path)) {
            result = threshold(&entry.rules, rule, key, result);
        }
    }
    result
}
