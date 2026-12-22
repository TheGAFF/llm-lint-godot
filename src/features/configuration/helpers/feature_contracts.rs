use super::rules::{RuleOverride, RuleSetting, level, matches};
use crate::shared::models::Outcome;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const FEATURE_CONTRACT: &str = "architecture/feature-contract";
pub const FEATURE_DEPENDENCY: &str = "architecture/feature-dependency";
pub const FEATURE_PRIVATE_ACCESS: &str = "architecture/feature-private-access";
pub const DEPENDENCY_CYCLE: &str = "architecture/dependency-cycle";
pub const DEPENDENCY_STALE: &str = "architecture/dependency-stale";
pub const FEATURE_FAN_OUT: &str = "architecture/feature-fan-out";

pub const DEFAULT_MAX_FAN_OUT: usize = 4;

const CONTRACT_GATED_RULES: &[&str] =
    &[FEATURE_DEPENDENCY, FEATURE_PRIVATE_ACCESS, DEPENDENCY_STALE];

const ALL_FEATURE_RULES: &[&str] = &[
    FEATURE_DEPENDENCY,
    FEATURE_PRIVATE_ACCESS,
    DEPENDENCY_CYCLE,
    DEPENDENCY_STALE,
    FEATURE_FAN_OUT,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanOutOptions {
    pub max: usize,
    pub max_external_files: Option<usize>,
    pub max_transitive: Option<usize>,
}

impl Default for FanOutOptions {
    fn default() -> Self {
        Self {
            max: DEFAULT_MAX_FAN_OUT,
            max_external_files: None,
            max_transitive: None,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFanOutOptions {
    max: Option<usize>,
    max_external_files: Option<usize>,
    max_transitive: Option<usize>,
}

pub fn validity(id: &str, values: &BTreeMap<String, Value>) -> Outcome<bool> {
    if id != FEATURE_FAN_OUT {
        return Ok(false);
    }
    let _: RawFanOutOptions = serde_json::from_value(serde_json::to_value(values)?)
        .map_err(|_| {
            "Options for architecture/feature-fan-out must be non-negative integers: max, max_external_files, max_transitive"
        })?;
    Ok(true)
}

pub fn fan_out_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> FanOutOptions {
    let mut merged = Map::new();
    for setting in rules.get(FEATURE_FAN_OUT).into_iter().chain(
        overrides
            .iter()
            .filter(|entry| entry.includes.iter().any(|pattern| matches(pattern, path)))
            .filter_map(|entry| entry.rules.get(FEATURE_FAN_OUT)),
    ) {
        if let RuleSetting::Detailed(value) = setting {
            for (key, item) in &value.options {
                merged.insert(key.clone(), item.clone());
            }
        }
    }
    let Ok(raw) = serde_json::from_value::<RawFanOutOptions>(Value::Object(merged)) else {
        return FanOutOptions::default();
    };
    FanOutOptions {
        max: raw.max.unwrap_or(DEFAULT_MAX_FAN_OUT),
        max_external_files: raw.max_external_files,
        max_transitive: raw.max_transitive,
    }
}

pub fn is_rule_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    id: &str,
) -> bool {
    let global_on = rules
        .get(id)
        .and_then(RuleSetting::level)
        .is_some_and(|lvl| lvl != "off");
    if global_on {
        return true;
    }
    overrides.iter().any(|entry| {
        entry
            .rules
            .get(id)
            .and_then(RuleSetting::level)
            .is_some_and(|lvl| lvl != "off")
    })
}

pub fn any_feature_rule_enabled(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    ALL_FEATURE_RULES
        .iter()
        .any(|id| is_rule_enabled_anywhere(rules, overrides, id))
}

pub fn requires_manifest(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    manifest_path: &str,
) -> bool {
    CONTRACT_GATED_RULES
        .iter()
        .any(|id| level(rules, overrides, id, manifest_path, "off") != "off")
}

pub fn is_feature_rule(id: &str) -> bool {
    id == FEATURE_CONTRACT || ALL_FEATURE_RULES.contains(&id)
}
