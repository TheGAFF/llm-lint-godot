use super::rules::{RuleOverride, RuleSetting, matches};
use crate::shared::models::Outcome;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MAGIC_STRING: &str = "architecture/magic-string";
pub const MAGIC_NUMBER: &str = "architecture/magic-number";
pub const DUPLICATE_CONSTANT: &str = "architecture/duplicate-constant";

pub const DEFAULT_ALLOWED_NUMBERS: &[&str] =
    &["-1", "0", "1", "2", "0.0", "1.0", "-1.0", "0.5", "2.0"];

#[derive(Clone, Default)]
pub struct MagicStringOptions {
    pub allowed_strings: BTreeSet<String>,
    pub allowed_calls: BTreeSet<String>,
    pub check_prose: bool,
}

#[derive(Clone)]
pub struct MagicNumberOptions {
    pub allowed_numbers: BTreeSet<String>,
}

impl Default for MagicNumberOptions {
    fn default() -> Self {
        Self {
            allowed_numbers: DEFAULT_ALLOWED_NUMBERS
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }
}

#[derive(Clone)]
pub struct DuplicateConstantOptions {
    pub min_files: usize,
    pub allowed_strings: BTreeSet<String>,
}

impl Default for DuplicateConstantOptions {
    fn default() -> Self {
        Self {
            min_files: 2,
            allowed_strings: BTreeSet::new(),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMagicString {
    #[serde(default)]
    allowed_strings: Vec<String>,
    #[serde(default)]
    allowed_calls: Vec<String>,
    #[serde(default)]
    check_prose: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMagicNumber {
    allowed_numbers: Option<Vec<Value>>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawDuplicateConstant {
    min_files: Option<usize>,
    #[serde(default)]
    allowed_strings: Vec<String>,
}

pub fn validity(id: &str, values: &BTreeMap<String, Value>) -> Outcome<bool> {
    match id {
        MAGIC_STRING => {
            let raw: RawMagicString = serde_json::from_value(serde_json::to_value(values)?)?;
            if raw.allowed_calls.iter().any(|name| name.trim().is_empty()) {
                return Err("allowedCalls entries must be nonempty names".into());
            }
            Ok(true)
        }
        MAGIC_NUMBER => {
            let raw: RawMagicNumber = serde_json::from_value(serde_json::to_value(values)?)?;
            let invalid = raw.allowed_numbers.as_ref().is_some_and(|entries| {
                entries
                    .iter()
                    .any(|entry| parse_allowed_number(entry).is_none())
            });
            if invalid {
                return Err(
                    "allowedNumbers entries must be numeric literals or numeric strings".into(),
                );
            }
            Ok(true)
        }
        DUPLICATE_CONSTANT => {
            let raw: RawDuplicateConstant = serde_json::from_value(serde_json::to_value(values)?)?;
            if raw.min_files.is_some_and(|count| count < 2) {
                return Err(
                    "minFiles for architecture/duplicate-constant must be at least 2".into(),
                );
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub fn magic_string_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> MagicStringOptions {
    let merged = merged_options(rules, overrides, MAGIC_STRING, path);
    let Ok(raw) = serde_json::from_value::<RawMagicString>(Value::Object(merged)) else {
        return MagicStringOptions::default();
    };
    MagicStringOptions {
        allowed_strings: raw.allowed_strings.into_iter().collect(),
        allowed_calls: raw.allowed_calls.into_iter().collect(),
        check_prose: raw.check_prose,
    }
}

pub fn magic_number_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> MagicNumberOptions {
    let merged = merged_options(rules, overrides, MAGIC_NUMBER, path);
    let Ok(raw) = serde_json::from_value::<RawMagicNumber>(Value::Object(merged)) else {
        return MagicNumberOptions::default();
    };
    let Some(entries) = raw.allowed_numbers else {
        return MagicNumberOptions::default();
    };
    MagicNumberOptions {
        allowed_numbers: entries.iter().filter_map(parse_allowed_number).collect(),
    }
}

pub fn duplicate_constant_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> DuplicateConstantOptions {
    let merged = merged_options(rules, overrides, DUPLICATE_CONSTANT, path);
    let Ok(raw) = serde_json::from_value::<RawDuplicateConstant>(Value::Object(merged)) else {
        return DuplicateConstantOptions::default();
    };
    DuplicateConstantOptions {
        min_files: raw.min_files.unwrap_or(2).max(2),
        allowed_strings: raw.allowed_strings.into_iter().collect(),
    }
}

pub fn normalize_number(raw: &str) -> String {
    let cleaned = raw.trim().replace('_', "");
    if let Some(rest) = cleaned.strip_prefix('+') {
        return rest.to_owned();
    }
    if cleaned == "-0" {
        return "0".to_owned();
    }
    if cleaned == "-0.0" {
        return "0.0".to_owned();
    }
    cleaned
}

fn parse_allowed_number(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(normalize_number(&number.to_string())),
        Value::String(text) => {
            let normalized = normalize_number(text);
            let valid = normalized.parse::<i64>().is_ok()
                || normalized.parse::<f64>().is_ok_and(f64::is_finite)
                || normalized
                    .strip_prefix("0x")
                    .or_else(|| normalized.strip_prefix("0X"))
                    .is_some_and(|hex| u64::from_str_radix(hex, 16).is_ok())
                || normalized
                    .strip_prefix("0b")
                    .or_else(|| normalized.strip_prefix("0B"))
                    .is_some_and(|bin| u64::from_str_radix(bin, 2).is_ok());
            valid.then_some(normalized)
        }
        _ => None,
    }
}

fn merged_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    id: &str,
    path: &str,
) -> Map<String, Value> {
    let mut merged = Map::new();
    for setting in rules.get(id).into_iter().chain(
        overrides
            .iter()
            .filter(|entry| entry.includes.iter().any(|pattern| matches(pattern, path)))
            .filter_map(|entry| entry.rules.get(id)),
    ) {
        let RuleSetting::Detailed(value) = setting else {
            continue;
        };
        for (key, item) in &value.options {
            merged.insert(key.clone(), item.clone());
        }
    }
    merged
}
