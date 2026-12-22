use super::{
    rules::{RuleOverride, RuleSetting, matches},
    ui::valid_hex_color,
};
use crate::shared::models::Outcome;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const MIN_FONT_SIZE: &str = "accessibility/min-font-size";
pub const DEFAULT_MIN_FONT_SIZE: usize = 16;

pub const MIN_CONTRAST: &str = "accessibility/min-contrast";
pub const DEFAULT_MIN_CONTRAST_RATIO: f64 = 4.5;
pub const DEFAULT_LARGE_TEXT_MIN_RATIO: f64 = 3.0;
pub const DEFAULT_LARGE_TEXT_FONT_SIZE: usize = 24;
pub const DEFAULT_CHECK_DISABLED: bool = false;
pub const DEFAULT_DISABLED_MIN_RATIO: f64 = 3.0;

pub const FOCUS_INDICATOR: &str = "accessibility/focus-indicator";
pub const DEFAULT_FORBID_EMPTY_FOCUS: bool = true;
pub const DEFAULT_MIN_FOCUS_BORDER_WIDTH: f64 = 2.0;

pub const MIN_TOUCH_TARGET: &str = "accessibility/min-touch-target";
pub const DEFAULT_MIN_TOUCH_TARGET: f64 = 48.0;

#[derive(Clone, Copy, Debug)]
pub struct MinFontSizeOptions {
    pub min_size: usize,
}

impl Default for MinFontSizeOptions {
    fn default() -> Self {
        Self {
            min_size: DEFAULT_MIN_FONT_SIZE,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MinContrastOptions {
    pub min_ratio: f64,
    pub large_text_min_ratio: f64,
    pub large_text_font_size: usize,
    pub check_disabled: bool,
    pub disabled_min_ratio: f64,
    pub default_foreground: Option<String>,
    pub default_background: Option<String>,
}

impl Default for MinContrastOptions {
    fn default() -> Self {
        Self {
            min_ratio: DEFAULT_MIN_CONTRAST_RATIO,
            large_text_min_ratio: DEFAULT_LARGE_TEXT_MIN_RATIO,
            large_text_font_size: DEFAULT_LARGE_TEXT_FONT_SIZE,
            check_disabled: DEFAULT_CHECK_DISABLED,
            disabled_min_ratio: DEFAULT_DISABLED_MIN_RATIO,
            default_foreground: None,
            default_background: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FocusIndicatorOptions {
    pub forbid_empty_focus: bool,
    pub required_color: Option<String>,
    pub min_border_width: f64,
    pub allowed_border_widths: Vec<f64>,
}

impl Default for FocusIndicatorOptions {
    fn default() -> Self {
        Self {
            forbid_empty_focus: DEFAULT_FORBID_EMPTY_FOCUS,
            required_color: None,
            min_border_width: DEFAULT_MIN_FOCUS_BORDER_WIDTH,
            allowed_border_widths: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MinTouchTargetOptions {
    pub min_size: f64,
}

impl Default for MinTouchTargetOptions {
    fn default() -> Self {
        Self {
            min_size: DEFAULT_MIN_TOUCH_TARGET,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMinFontSize {
    min_size: Option<usize>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMinContrast {
    min_ratio: Option<f64>,
    large_text_min_ratio: Option<f64>,
    large_text_font_size: Option<usize>,
    check_disabled: Option<bool>,
    disabled_min_ratio: Option<f64>,
    default_foreground: Option<String>,
    default_background: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawFocusIndicator {
    forbid_empty_focus: Option<bool>,
    required_color: Option<String>,
    min_border_width: Option<f64>,
    allowed_border_widths: Option<Vec<f64>>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMinTouchTarget {
    min_size: Option<f64>,
}

pub fn validity(id: &str, values: &BTreeMap<String, Value>) -> Outcome<bool> {
    if id == MIN_FONT_SIZE {
        let raw: RawMinFontSize = serde_json::from_value(serde_json::to_value(values)?)?;
        if raw.min_size.is_some_and(|size| size == 0) {
            return Err(
                "minSize for accessibility/min-font-size must be a positive integer".into(),
            );
        }
        return Ok(true);
    }
    if id == MIN_CONTRAST {
        validate_min_contrast(values)?;
        return Ok(true);
    }
    if id == FOCUS_INDICATOR {
        validate_focus_indicator(values)?;
        return Ok(true);
    }
    if id == MIN_TOUCH_TARGET {
        validate_min_touch_target(values)?;
        return Ok(true);
    }
    Ok(false)
}

fn validate_focus_indicator(values: &BTreeMap<String, Value>) -> Outcome<()> {
    let raw: RawFocusIndicator = serde_json::from_value(serde_json::to_value(values)?)?;
    if let Some(hex) = raw.required_color.as_deref()
        && !valid_hex_color(hex)
    {
        return Err(
            "requiredColor for accessibility/focus-indicator must be a valid hex color (e.g. #0088ff)"
                .into(),
        );
    }
    if let Some(width) = raw.min_border_width
        && (!width.is_finite() || width < 0.0)
    {
        return Err(
            "minBorderWidth for accessibility/focus-indicator must be a non-negative number".into(),
        );
    }
    if let Some(widths) = &raw.allowed_border_widths
        && widths.iter().any(|w| !w.is_finite() || *w < 0.0)
    {
        return Err(
            "allowedBorderWidths for accessibility/focus-indicator must contain non-negative numbers"
                .into(),
        );
    }
    Ok(())
}

fn validate_min_touch_target(values: &BTreeMap<String, Value>) -> Outcome<()> {
    let raw: RawMinTouchTarget = serde_json::from_value(serde_json::to_value(values)?)?;
    if let Some(size) = raw.min_size
        && (!size.is_finite() || size <= 0.0)
    {
        return Err("minSize for accessibility/min-touch-target must be a positive number".into());
    }
    Ok(())
}

fn validate_min_contrast(values: &BTreeMap<String, Value>) -> Outcome<()> {
    let raw: RawMinContrast = serde_json::from_value(serde_json::to_value(values)?)?;
    validate_contrast_ratio(raw.min_ratio, "minRatio")?;
    validate_contrast_ratio(raw.large_text_min_ratio, "largeTextMinRatio")?;
    validate_contrast_ratio(raw.disabled_min_ratio, "disabledMinRatio")?;
    if raw.large_text_font_size.is_some_and(|size| size == 0) {
        return Err(
            "largeTextFontSize for accessibility/min-contrast must be a positive integer".into(),
        );
    }
    validate_optional_hex(raw.default_foreground.as_deref(), "defaultForeground")?;
    validate_optional_hex(raw.default_background.as_deref(), "defaultBackground")?;
    Ok(())
}

fn validate_contrast_ratio(value: Option<f64>, name: &str) -> Outcome<()> {
    if let Some(ratio) = value
        && !(ratio.is_finite() && (1.0..=21.0).contains(&ratio))
    {
        return Err(
            format!("{name} for accessibility/min-contrast must be between 1.0 and 21.0").into(),
        );
    }
    Ok(())
}

fn validate_optional_hex(value: Option<&str>, name: &str) -> Outcome<()> {
    if let Some(hex) = value
        && !valid_hex_color(hex)
    {
        return Err(format!(
            "{name} for accessibility/min-contrast must be a valid hex color (e.g. #162039)"
        )
        .into());
    }
    Ok(())
}

fn merged_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule_id: &str,
    path: &str,
) -> Map<String, Value> {
    let mut merged = Map::new();
    for setting in rules.get(rule_id).into_iter().chain(
        overrides
            .iter()
            .filter(|entry| entry.includes.iter().any(|pattern| matches(pattern, path)))
            .filter_map(|entry| entry.rules.get(rule_id)),
    ) {
        if let RuleSetting::Detailed(value) = setting {
            for (key, item) in &value.options {
                merged.insert(key.clone(), item.clone());
            }
        }
    }
    merged
}

pub fn min_font_size_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> MinFontSizeOptions {
    let merged = merged_options(rules, overrides, MIN_FONT_SIZE, path);
    let Ok(raw) = serde_json::from_value::<RawMinFontSize>(Value::Object(merged)) else {
        return MinFontSizeOptions::default();
    };
    MinFontSizeOptions {
        min_size: raw.min_size.unwrap_or(DEFAULT_MIN_FONT_SIZE).max(1),
    }
}

pub fn min_contrast_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> MinContrastOptions {
    let merged = merged_options(rules, overrides, MIN_CONTRAST, path);
    let Ok(raw) = serde_json::from_value::<RawMinContrast>(Value::Object(merged)) else {
        return MinContrastOptions::default();
    };
    MinContrastOptions {
        min_ratio: raw
            .min_ratio
            .unwrap_or(DEFAULT_MIN_CONTRAST_RATIO)
            .clamp(1.0, 21.0),
        large_text_min_ratio: raw
            .large_text_min_ratio
            .unwrap_or(DEFAULT_LARGE_TEXT_MIN_RATIO)
            .clamp(1.0, 21.0),
        large_text_font_size: raw
            .large_text_font_size
            .unwrap_or(DEFAULT_LARGE_TEXT_FONT_SIZE)
            .max(1),
        check_disabled: raw.check_disabled.unwrap_or(DEFAULT_CHECK_DISABLED),
        disabled_min_ratio: raw
            .disabled_min_ratio
            .unwrap_or(DEFAULT_DISABLED_MIN_RATIO)
            .clamp(1.0, 21.0),
        default_foreground: raw.default_foreground,
        default_background: raw.default_background,
    }
}

fn rule_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule_id: &str,
) -> bool {
    let global_on = rules
        .get(rule_id)
        .and_then(RuleSetting::level)
        .is_some_and(|level| level != "off");
    if global_on {
        return true;
    }
    overrides.iter().any(|entry| {
        entry
            .rules
            .get(rule_id)
            .and_then(RuleSetting::level)
            .is_some_and(|level| level != "off")
    })
}

pub fn is_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    rule_enabled_anywhere(rules, overrides, MIN_FONT_SIZE)
}

pub fn is_min_contrast_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    rule_enabled_anywhere(rules, overrides, MIN_CONTRAST)
}

pub fn is_focus_indicator_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    rule_enabled_anywhere(rules, overrides, FOCUS_INDICATOR)
}

pub fn is_min_touch_target_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    rule_enabled_anywhere(rules, overrides, MIN_TOUCH_TARGET)
}

pub fn focus_indicator_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> FocusIndicatorOptions {
    let merged = merged_options(rules, overrides, FOCUS_INDICATOR, path);
    let Ok(raw) = serde_json::from_value::<RawFocusIndicator>(Value::Object(merged)) else {
        return FocusIndicatorOptions::default();
    };
    FocusIndicatorOptions {
        forbid_empty_focus: raw.forbid_empty_focus.unwrap_or(DEFAULT_FORBID_EMPTY_FOCUS),
        required_color: raw.required_color,
        min_border_width: raw
            .min_border_width
            .unwrap_or(DEFAULT_MIN_FOCUS_BORDER_WIDTH)
            .max(0.0),
        allowed_border_widths: raw.allowed_border_widths.unwrap_or_default(),
    }
}

pub fn min_touch_target_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    path: &str,
) -> MinTouchTargetOptions {
    let merged = merged_options(rules, overrides, MIN_TOUCH_TARGET, path);
    let Ok(raw) = serde_json::from_value::<RawMinTouchTarget>(Value::Object(merged)) else {
        return MinTouchTargetOptions::default();
    };
    MinTouchTargetOptions {
        min_size: raw.min_size.unwrap_or(DEFAULT_MIN_TOUCH_TARGET).max(1.0),
    }
}
