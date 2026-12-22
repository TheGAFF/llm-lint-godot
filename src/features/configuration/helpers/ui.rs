mod resolve;
mod resolve_controls;

use super::rules::{RuleOverride, RuleSetting, matches};
use crate::{
    features::configuration::ui_models::{
        ChromaRange, GamutFraction, UiButtonMarginSettings, UiButtonOklchSettings,
        UiButtonPaddingSettings, UiButtonReusableSettings, UiButtonSizeSettings, UiButtonsSettings,
        UiColorElement, UiColorsSettings, UiCustomButtonType, UiSettings,
    },
    shared::models::Outcome,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub use resolve::{
    ResolvedButtonMargin, ResolvedButtonOklch, ResolvedButtonPadding, ResolvedButtonReusable,
    ResolvedButtonSize, ResolvedButtonType, ResolvedColorPalette, default_color_elements,
    resolve_button_margin, resolve_button_oklch, resolve_button_padding, resolve_button_reusable,
    resolve_button_size, resolve_button_type, resolve_color_palette,
};
pub use resolve_controls::{
    ResolvedBadges, ResolvedContainment, ResolvedInputs, ResolvedPanels, ResolvedProgressBars,
    ResolvedScrollbars, ResolvedSeparators, ResolvedSliders, ResolvedToggles, ResolvedTypography,
    resolve_badges, resolve_containment, resolve_inputs, resolve_panels, resolve_progress_bars,
    resolve_scrollbars, resolve_separators, resolve_sliders, resolve_toggles, resolve_typography,
};

pub const BUTTON_SIZE: &str = "ui/button-size";
pub const BUTTON_PADDING: &str = "ui/button-padding";
pub const BUTTON_MARGIN: &str = "ui/button-margin";
pub const BUTTON_TYPE: &str = "ui/button-type";
pub const BUTTON_COLOR: &str = "ui/button-color";
pub const COLOR_PALETTE: &str = "ui/color-palette";
pub const BUTTON_REUSABLE: &str = "ui/button-reusable";
pub const PANEL_STYLE: &str = "ui/panel-style";
pub const CONTROL_CONTAINMENT: &str = "ui/control-containment";
pub const INPUT_STYLE: &str = "ui/input-style";
pub const SLIDER_STYLE: &str = "ui/slider-style";
pub const SEPARATOR_STYLE: &str = "ui/separator-style";
pub const SCROLLBAR_STYLE: &str = "ui/scrollbar-style";
pub const PROGRESS_STYLE: &str = "ui/progress-style";
pub const BADGE_STYLE: &str = "ui/badge-style";
pub const TOGGLE_REUSABLE: &str = "ui/toggle-reusable";
pub const FONT_SCALE: &str = "ui/font-scale";

pub const ALL_UI_RULES: [&str; 17] = [
    BUTTON_SIZE,
    BUTTON_PADDING,
    BUTTON_MARGIN,
    BUTTON_TYPE,
    BUTTON_COLOR,
    COLOR_PALETTE,
    BUTTON_REUSABLE,
    PANEL_STYLE,
    CONTROL_CONTAINMENT,
    INPUT_STYLE,
    SLIDER_STYLE,
    SEPARATOR_STYLE,
    SCROLLBAR_STYLE,
    PROGRESS_STYLE,
    BADGE_STYLE,
    TOGGLE_REUSABLE,
    FONT_SCALE,
];

pub const BUILTIN_BUTTON_TYPES: [&str; 6] = [
    "square",
    "rounded-rect",
    "chamfered",
    "pill",
    "textured",
    "empty",
];

pub fn is_ui_rule(id: &str) -> bool {
    id.starts_with("ui/")
}

pub fn is_any_ui_rule_enabled(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
) -> bool {
    ALL_UI_RULES
        .iter()
        .any(|rule| is_rule_enabled_anywhere(rules, overrides, rule))
}

pub fn is_rule_enabled_anywhere(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule: &str,
) -> bool {
    if rules
        .get(rule)
        .and_then(RuleSetting::level)
        .is_some_and(|level| level != "off")
    {
        return true;
    }
    overrides.iter().any(|entry| {
        entry
            .rules
            .get(rule)
            .and_then(RuleSetting::level)
            .is_some_and(|level| level != "off")
    })
}

pub fn is_rule_enabled_for_path(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule: &str,
    path: &str,
) -> bool {
    super::rules::level(rules, overrides, rule, path, "off") != "off"
}

pub(crate) fn merged_rule_options(
    rules: &BTreeMap<String, RuleSetting>,
    overrides: &[RuleOverride],
    rule: &str,
    path: &str,
) -> Map<String, Value> {
    let mut merged = Map::new();
    for setting in rules.get(rule).into_iter().chain(
        overrides
            .iter()
            .filter(|entry| entry.includes.iter().any(|pattern| matches(pattern, path)))
            .filter_map(|entry| entry.rules.get(rule)),
    ) {
        if let RuleSetting::Detailed(value) = setting {
            for (key, item) in &value.options {
                merged.insert(key.clone(), item.clone());
            }
        }
    }
    merged
}

pub fn validate_ui_settings(ui: &UiSettings) -> Outcome<()> {
    validate_colors(&ui.colors)?;
    validate_buttons(&ui.buttons)?;
    resolve_controls::validate_control_settings(ui)
}

pub fn validity(id: &str, values: &BTreeMap<String, Value>) -> Outcome<bool> {
    if !is_ui_rule(id) {
        return Ok(false);
    }
    let json = serde_json::to_value(values)?;
    match id {
        BUTTON_SIZE => {
            let parsed: UiButtonSizeSettings = serde_json::from_value(json)?;
            validate_button_size(&parsed)?;
        }
        BUTTON_PADDING => {
            let parsed: UiButtonPaddingSettings = serde_json::from_value(json)?;
            validate_button_padding(&parsed)?;
        }
        BUTTON_MARGIN => {
            let parsed: UiButtonMarginSettings = serde_json::from_value(json)?;
            validate_button_margin(&parsed)?;
        }
        BUTTON_TYPE => {
            let parsed: UiButtonTypeOptions = serde_json::from_value(json)?;
            validate_button_type_fields(
                parsed.allowed_types.as_deref(),
                parsed.allowed_border_widths.as_deref(),
                parsed.max_corner_radius,
                parsed.pill_radius_threshold,
                &parsed.custom_types,
                false,
            )?;
        }
        BUTTON_COLOR => {
            let parsed: UiButtonOklchSettings = serde_json::from_value(json)?;
            validate_button_oklch(&parsed)?;
        }
        COLOR_PALETTE => {
            let parsed: UiPaletteOptions = serde_json::from_value(json)?;
            validate_palette_fields(
                parsed.elements.as_deref(),
                parsed.ui_paths.as_deref(),
                &parsed.ignore_paths,
            )?;
        }
        BUTTON_REUSABLE => {
            let parsed: UiButtonReusableSettings = serde_json::from_value(json)?;
            validate_button_reusable(&parsed)?;
        }
        _ => return resolve_controls::validate_control_rule_option(id, json),
    }
    Ok(true)
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct UiButtonTypeOptions {
    pub allowed_types: Option<Vec<String>>,
    pub uniform_border: Option<bool>,
    pub allowed_border_widths: Option<Vec<f64>>,
    pub max_corner_radius: Option<f64>,
    pub pill_radius_threshold: Option<f64>,
    pub custom_types: Vec<UiCustomButtonType>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct UiPaletteOptions {
    pub elements: Option<Vec<UiColorElement>>,
    pub ui_paths: Option<Vec<String>>,
    pub ignore_paths: Vec<String>,
}

fn validate_colors(colors: &UiColorsSettings) -> Outcome<()> {
    validate_palette_fields(
        colors.elements.as_deref(),
        colors.ui_paths.as_deref(),
        &colors.ignore_paths,
    )?;
    validate_button_oklch(&colors.button_oklch)
}

fn validate_palette_fields(
    elements: Option<&[UiColorElement]>,
    ui_paths: Option<&[String]>,
    ignore_paths: &[String],
) -> Outcome<()> {
    if let Some(items) = elements {
        let mut names = BTreeSet::new();
        for element in items {
            if element.name.trim().is_empty() || !names.insert(element.name.as_str()) {
                return Err(
                    format!("Invalid or duplicate [ui.colors] element: {}", element.name).into(),
                );
            }
            if !valid_hex_color(&element.hex) {
                return Err(format!(
                    "Invalid hex color '{}' for [ui.colors] element '{}'",
                    element.hex, element.name
                )
                .into());
            }
        }
    }
    if let Some(paths) = ui_paths {
        validate_globs(paths, "ui.colors.ui_paths")?;
    }
    validate_globs(ignore_paths, "ui.colors.ignore_paths")
}

fn validate_button_oklch(oklch: &UiButtonOklchSettings) -> Outcome<()> {
    if let Some(levels) = &oklch.base_lightness
        && (levels.is_empty()
            || levels
                .iter()
                .any(|l| !l.is_finite() || !(0.0..=1.0).contains(l)))
    {
        return Err("ui.colors.button_oklch.base_lightness values must be in 0.0..=1.0".into());
    }
    if let Some(tol) = oklch.lightness_tolerance
        && (!tol.is_finite() || !(0.0..=1.0).contains(&tol))
    {
        return Err("ui.colors.button_oklch.lightness_tolerance must be in 0.0..=1.0".into());
    }
    if let Some(ChromaRange { min, max }) = oklch.chroma
        && (!min.is_finite() || !max.is_finite() || min < 0.0 || max < min)
    {
        return Err("ui.colors.button_oklch.chroma requires 0.0 <= min <= max".into());
    }
    if let Some(GamutFraction { target, tolerance }) = oklch.gamut_fraction
        && (!target.is_finite()
            || !tolerance.is_finite()
            || target <= 0.0
            || target > 1.0
            || tolerance < 0.0
            || tolerance > 1.0)
    {
        return Err(
            "ui.colors.button_oklch.gamut_fraction requires 0.0 < target <= 1.0 and 0.0 <= tolerance <= 1.0"
                .into(),
        );
    }
    validate_button_oklch_shades(oklch)
}

fn validate_button_oklch_shades(oklch: &UiButtonOklchSettings) -> Outcome<()> {
    if let Some(deltas) = &oklch.shade_lightness_deltas
        && deltas
            .iter()
            .any(|d| !d.is_finite() || !(-1.0..=1.0).contains(d))
    {
        return Err("ui.colors.button_oklch.shade_lightness_deltas must be in -1.0..=1.0".into());
    }
    if let Some(deg) = oklch.hue_group_tolerance_deg
        && (!deg.is_finite() || !(0.0..=180.0).contains(&deg))
    {
        return Err("ui.colors.button_oklch.hue_group_tolerance_deg must be in 0.0..=180.0".into());
    }
    if let Some(neutral) = oklch.neutral_max_chroma
        && (!neutral.is_finite() || !(0.0..=0.5).contains(&neutral))
    {
        return Err("ui.colors.button_oklch.neutral_max_chroma must be in 0.0..=0.5".into());
    }
    if oklch.max_base_colors == Some(0) || oklch.max_shades_per_color == Some(0) {
        return Err(
            "ui.colors.button_oklch max_base_colors and max_shades_per_color must be >= 1".into(),
        );
    }
    if let Some(colors) = &oklch.base_colors {
        for hex in colors {
            if !valid_hex_color(hex) {
                return Err(format!(
                    "Invalid hex color '{hex}' in ui.colors.button_oklch.base_colors"
                )
                .into());
            }
        }
    }
    Ok(())
}

fn validate_buttons(buttons: &UiButtonsSettings) -> Outcome<()> {
    validate_button_type_fields(
        buttons.allowed_types.as_deref(),
        buttons.allowed_border_widths.as_deref(),
        buttons.max_corner_radius,
        buttons.pill_radius_threshold,
        &buttons.custom_types,
        true,
    )?;
    validate_button_size(&buttons.size)?;
    validate_button_padding(&buttons.padding)?;
    validate_button_margin(&buttons.margin)?;
    validate_button_reusable(&buttons.reusable)
}

fn validate_button_type_fields(
    allowed_types: Option<&[String]>,
    allowed_border_widths: Option<&[f64]>,
    max_corner_radius: Option<f64>,
    pill_radius_threshold: Option<f64>,
    custom_types: &[UiCustomButtonType],
    require_known_types: bool,
) -> Outcome<()> {
    let mut known: BTreeSet<&str> = BUILTIN_BUTTON_TYPES.into_iter().collect();
    for custom in custom_types {
        if custom.name.trim().is_empty()
            || (custom.stylebox_classes.is_empty() && custom.button_classes.is_empty())
        {
            return Err(format!(
                "Custom button type '{}' requires a name and at least one stylebox_classes or button_classes entry",
                custom.name
            )
            .into());
        }
        known.insert(custom.name.as_str());
    }
    if let Some(types) = allowed_types {
        if types.is_empty() {
            return Err("ui.buttons.allowed_types must not be empty".into());
        }
        if require_known_types {
            check_known_button_types(types, &known)?;
        }
    }
    if let Some(widths) = allowed_border_widths
        && widths.iter().any(|w| !w.is_finite() || *w < 0.0)
    {
        return Err("ui.buttons.allowed_border_widths must be non-negative numbers".into());
    }
    if let Some(radius) = max_corner_radius
        && (!radius.is_finite() || radius < 0.0)
    {
        return Err("ui.buttons.max_corner_radius must be non-negative".into());
    }
    if let Some(pill) = pill_radius_threshold
        && (!pill.is_finite() || pill <= 0.0)
    {
        return Err("ui.buttons.pill_radius_threshold must be positive".into());
    }
    Ok(())
}

fn check_known_button_types(types: &[String], known: &BTreeSet<&str>) -> Outcome<()> {
    for ty in types {
        if !known.contains(ty.as_str()) {
            return Err(format!(
                "Unknown button type '{ty}' in ui.buttons.allowed_types; declare it in [[ui.buttons.custom_types]]"
            )
            .into());
        }
    }
    Ok(())
}

fn validate_button_size(size: &UiButtonSizeSettings) -> Outcome<()> {
    validate_min_max(size.min_width, size.max_width, "ui.buttons.size width")?;
    validate_min_max(size.min_height, size.max_height, "ui.buttons.size height")?;
    if size
        .allowed_widths
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err("ui.buttons.size.allowed_widths must contain positive numbers".into());
    }
    if size
        .allowed_heights
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err("ui.buttons.size.allowed_heights must contain positive numbers".into());
    }
    if let Some(step) = size.step
        && (!step.is_finite() || step <= 0.0)
    {
        return Err("ui.buttons.size.step must be positive".into());
    }
    Ok(())
}

fn validate_button_padding(padding: &UiButtonPaddingSettings) -> Outcome<()> {
    validate_min_max(padding.min_x, padding.max_x, "ui.buttons.padding x")?;
    validate_min_max(padding.min_y, padding.max_y, "ui.buttons.padding y")?;
    for spec in &padding.allowed {
        let (l, r, t, b) = spec.as_sides();
        if [l, r, t, b].iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("ui.buttons.padding.allowed values must be non-negative".into());
        }
    }
    Ok(())
}

fn validate_button_margin(margin: &UiButtonMarginSettings) -> Outcome<()> {
    for (label, list) in [
        (
            "allowed_expand_margins",
            margin.allowed_expand_margins.as_deref(),
        ),
        (
            "allowed_icon_separations",
            margin.allowed_icon_separations.as_deref(),
        ),
        (
            "allowed_container_separations",
            margin.allowed_container_separations.as_deref(),
        ),
        (
            "allowed_container_margins",
            margin.allowed_container_margins.as_deref(),
        ),
    ] {
        if let Some(values) = list
            && values.iter().any(|v| !v.is_finite())
        {
            return Err(format!("ui.buttons.margin.{label} must contain finite numbers").into());
        }
    }
    Ok(())
}

fn validate_button_reusable(reusable: &UiButtonReusableSettings) -> Outcome<()> {
    validate_globs(
        &reusable.component_paths,
        "ui.buttons.reusable.component_paths",
    )?;
    validate_globs(
        &reusable.theme_owner_paths,
        "ui.buttons.reusable.theme_owner_paths",
    )?;
    if reusable
        .allowed_factories
        .iter()
        .any(|factory| factory.trim().is_empty())
    {
        return Err("ui.buttons.reusable.allowed_factories entries must be non-empty".into());
    }
    Ok(())
}

pub(super) fn validate_min_max(min: Option<f64>, max: Option<f64>, label: &str) -> Outcome<()> {
    if let Some(lo) = min
        && (!lo.is_finite() || lo < 0.0)
    {
        return Err(format!("{label} min must be a non-negative finite number").into());
    }
    if let Some(hi) = max
        && (!hi.is_finite() || hi < 0.0)
    {
        return Err(format!("{label} max must be a non-negative finite number").into());
    }
    if let (Some(lo), Some(hi)) = (min, max)
        && hi < lo
    {
        return Err(format!("{label} requires min <= max").into());
    }
    Ok(())
}

pub(super) fn validate_globs(patterns: &[String], label: &str) -> Outcome<()> {
    for pattern in patterns {
        if !valid_glob_pattern(pattern) {
            return Err(
                format!("Invalid project-relative glob pattern '{pattern}' in {label}").into(),
            );
        }
    }
    Ok(())
}

pub fn valid_glob_pattern(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '[', ']', '{', '}'])
        && !path
            .split('/')
            .any(|part| part == ".." || part == "." || part.is_empty())
}

pub fn valid_hex_color(raw: &str) -> bool {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}
