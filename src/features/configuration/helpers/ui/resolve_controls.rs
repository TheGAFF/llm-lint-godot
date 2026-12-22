use super::{
    BADGE_STYLE, CONTROL_CONTAINMENT, FONT_SCALE, INPUT_STYLE, PANEL_STYLE, PROGRESS_STYLE,
    SCROLLBAR_STYLE, SEPARATOR_STYLE, SLIDER_STYLE, TOGGLE_REUSABLE, merged_rule_options,
    validate_globs, validate_min_max,
};
use crate::{
    features::configuration::{
        models::Settings,
        ui_models::{
            UiBadgesSettings, UiContainmentSettings, UiInputsSettings, UiPaddingSpec,
            UiPanelsSettings, UiProgressBarsSettings, UiScrollbarsSettings, UiSeparatorsSettings,
            UiSettings, UiSlidersSettings, UiTogglesSettings, UiTypographySettings,
        },
    },
    shared::models::Outcome,
};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ResolvedPanels {
    pub uniform_border: bool,
    pub allowed_border_widths: Vec<f64>,
    pub max_corner_radius: f64,
    pub pill_radius_threshold: f64,
    pub allowed_corner_details: Option<Vec<f64>>,
    pub allowed_paddings: Vec<UiPaddingSpec>,
    pub allowed_shadow_sizes: Option<Vec<f64>>,
    pub forbid_inline_stylebox_override: bool,
    pub allowed_helpers: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedContainment {
    pub forbid_unsized_button_children: bool,
    pub require_minimum_size_sync: bool,
    pub forbid_pre_mount_size_snapshot: bool,
    pub forbid_layout_mutation_in_draw: bool,
    pub allowed_card_components: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedInputs {
    pub min_height: f64,
    pub max_height: f64,
    pub height_step: Option<f64>,
    pub uniform_border: bool,
    pub max_corner_radius: f64,
    pub require_focus_style: bool,
    pub forbid_empty_focus: bool,
    pub require_caret_color: bool,
    pub allowed_components: Vec<String>,
    pub required_child_helpers: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedSliders {
    pub min_height: f64,
    pub max_height: f64,
    pub height_step: Option<f64>,
    pub allowed_track_heights: Option<Vec<f64>>,
    pub max_corner_radius: f64,
    pub require_focus_style: bool,
    pub allowed_components: Vec<String>,
    pub required_child_helpers: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedSeparators {
    pub allowed_thicknesses: Vec<f64>,
    pub forbid_unstyled_separator: bool,
    pub forbid_color_rect_hairline: bool,
    pub hairline_max_thickness: f64,
    pub allowed_components: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedScrollbars {
    pub min_thickness: f64,
    pub max_thickness: f64,
    pub max_corner_radius: f64,
    pub forbid_inline_scrollbar_override: bool,
    pub require_follow_focus: bool,
    pub allowed_theme_files: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedProgressBars {
    pub allowed_heights: Vec<f64>,
    pub uniform_border: bool,
    pub max_corner_radius: f64,
    pub allowed_components: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedBadges {
    pub uniform_border: bool,
    pub max_corner_radius: f64,
    pub require_single_line: bool,
    pub allowed_components: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedToggles {
    pub forbid_raw_check_controls: bool,
    pub allowed_components: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedTypography {
    pub allowed_sizes: Vec<f64>,
    pub hero_min_size: f64,
}

pub fn resolve_panels(settings: &Settings, path: &str) -> ResolvedPanels {
    let base = &settings.ui.panels;
    let opt = parse_options::<UiPanelsSettings>(settings, PANEL_STYLE, path);
    ResolvedPanels {
        uniform_border: opt.uniform_border.or(base.uniform_border).unwrap_or(true),
        allowed_border_widths: opt
            .allowed_border_widths
            .or_else(|| base.allowed_border_widths.clone())
            .unwrap_or_else(|| vec![0.0, 2.0, 4.0]),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        pill_radius_threshold: opt
            .pill_radius_threshold
            .or(base.pill_radius_threshold)
            .unwrap_or(20.0),
        allowed_corner_details: opt
            .allowed_corner_details
            .or_else(|| base.allowed_corner_details.clone()),
        allowed_paddings: pick_vec(opt.allowed_paddings, &base.allowed_paddings),
        allowed_shadow_sizes: opt
            .allowed_shadow_sizes
            .or_else(|| base.allowed_shadow_sizes.clone()),
        forbid_inline_stylebox_override: opt
            .forbid_inline_stylebox_override
            .or(base.forbid_inline_stylebox_override)
            .unwrap_or(false),
        allowed_helpers: pick_vec(opt.allowed_helpers, &base.allowed_helpers),
    }
}

pub fn resolve_containment(settings: &Settings, path: &str) -> ResolvedContainment {
    let base = &settings.ui.containment;
    let opt = parse_options::<UiContainmentSettings>(settings, CONTROL_CONTAINMENT, path);
    ResolvedContainment {
        forbid_unsized_button_children: opt
            .forbid_unsized_button_children
            .or(base.forbid_unsized_button_children)
            .unwrap_or(true),
        require_minimum_size_sync: opt
            .require_minimum_size_sync
            .or(base.require_minimum_size_sync)
            .unwrap_or(true),
        forbid_pre_mount_size_snapshot: opt
            .forbid_pre_mount_size_snapshot
            .or(base.forbid_pre_mount_size_snapshot)
            .unwrap_or(true),
        forbid_layout_mutation_in_draw: opt
            .forbid_layout_mutation_in_draw
            .or(base.forbid_layout_mutation_in_draw)
            .unwrap_or(true),
        allowed_card_components: pick_vec(
            opt.allowed_card_components,
            &base.allowed_card_components,
        ),
    }
}

pub fn resolve_inputs(settings: &Settings, path: &str) -> ResolvedInputs {
    let base = &settings.ui.inputs;
    let opt = parse_options::<UiInputsSettings>(settings, INPUT_STYLE, path);
    ResolvedInputs {
        min_height: opt.min_height.or(base.min_height).unwrap_or(48.0),
        max_height: opt.max_height.or(base.max_height).unwrap_or(88.0),
        height_step: opt.height_step.or(base.height_step).or(Some(4.0)),
        uniform_border: opt.uniform_border.or(base.uniform_border).unwrap_or(true),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        require_focus_style: opt
            .require_focus_style
            .or(base.require_focus_style)
            .unwrap_or(true),
        forbid_empty_focus: opt
            .forbid_empty_focus
            .or(base.forbid_empty_focus)
            .unwrap_or(true),
        require_caret_color: opt
            .require_caret_color
            .or(base.require_caret_color)
            .unwrap_or(false),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
        required_child_helpers: pick_vec(opt.required_child_helpers, &base.required_child_helpers),
    }
}

pub fn resolve_sliders(settings: &Settings, path: &str) -> ResolvedSliders {
    let base = &settings.ui.sliders;
    let opt = parse_options::<UiSlidersSettings>(settings, SLIDER_STYLE, path);
    ResolvedSliders {
        min_height: opt.min_height.or(base.min_height).unwrap_or(48.0),
        max_height: opt.max_height.or(base.max_height).unwrap_or(96.0),
        height_step: opt.height_step.or(base.height_step).or(Some(4.0)),
        allowed_track_heights: opt
            .allowed_track_heights
            .or_else(|| base.allowed_track_heights.clone()),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        require_focus_style: opt
            .require_focus_style
            .or(base.require_focus_style)
            .unwrap_or(true),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
        required_child_helpers: pick_vec(opt.required_child_helpers, &base.required_child_helpers),
    }
}

pub fn resolve_separators(settings: &Settings, path: &str) -> ResolvedSeparators {
    let base = &settings.ui.separators;
    let opt = parse_options::<UiSeparatorsSettings>(settings, SEPARATOR_STYLE, path);
    ResolvedSeparators {
        allowed_thicknesses: opt
            .allowed_thicknesses
            .or_else(|| base.allowed_thicknesses.clone())
            .unwrap_or_else(|| vec![1.0, 2.0]),
        forbid_unstyled_separator: opt
            .forbid_unstyled_separator
            .or(base.forbid_unstyled_separator)
            .unwrap_or(true),
        forbid_color_rect_hairline: opt
            .forbid_color_rect_hairline
            .or(base.forbid_color_rect_hairline)
            .unwrap_or(true),
        hairline_max_thickness: opt
            .hairline_max_thickness
            .or(base.hairline_max_thickness)
            .unwrap_or(4.0),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
    }
}

pub fn resolve_scrollbars(settings: &Settings, path: &str) -> ResolvedScrollbars {
    let base = &settings.ui.scrollbars;
    let opt = parse_options::<UiScrollbarsSettings>(settings, SCROLLBAR_STYLE, path);
    ResolvedScrollbars {
        min_thickness: opt.min_thickness.or(base.min_thickness).unwrap_or(8.0),
        max_thickness: opt.max_thickness.or(base.max_thickness).unwrap_or(24.0),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(8.0),
        forbid_inline_scrollbar_override: opt
            .forbid_inline_scrollbar_override
            .or(base.forbid_inline_scrollbar_override)
            .unwrap_or(true),
        require_follow_focus: opt
            .require_follow_focus
            .or(base.require_follow_focus)
            .unwrap_or(true),
        allowed_theme_files: pick_vec(opt.allowed_theme_files, &base.allowed_theme_files),
    }
}

pub fn resolve_progress_bars(settings: &Settings, path: &str) -> ResolvedProgressBars {
    let base = &settings.ui.progress_bars;
    let opt = parse_options::<UiProgressBarsSettings>(settings, PROGRESS_STYLE, path);
    ResolvedProgressBars {
        allowed_heights: pick_vec(opt.allowed_heights, &base.allowed_heights),
        uniform_border: opt.uniform_border.or(base.uniform_border).unwrap_or(true),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
    }
}

pub fn resolve_badges(settings: &Settings, path: &str) -> ResolvedBadges {
    let base = &settings.ui.badges;
    let opt = parse_options::<UiBadgesSettings>(settings, BADGE_STYLE, path);
    ResolvedBadges {
        uniform_border: opt.uniform_border.or(base.uniform_border).unwrap_or(true),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        require_single_line: opt
            .require_single_line
            .or(base.require_single_line)
            .unwrap_or(true),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
    }
}

pub fn resolve_toggles(settings: &Settings, path: &str) -> ResolvedToggles {
    let base = &settings.ui.toggles;
    let opt = parse_options::<UiTogglesSettings>(settings, TOGGLE_REUSABLE, path);
    ResolvedToggles {
        forbid_raw_check_controls: opt
            .forbid_raw_check_controls
            .or(base.forbid_raw_check_controls)
            .unwrap_or(true),
        allowed_components: pick_vec(opt.allowed_components, &base.allowed_components),
    }
}

pub fn resolve_typography(settings: &Settings, path: &str) -> ResolvedTypography {
    let base = &settings.ui.typography;
    let opt = parse_options::<UiTypographySettings>(settings, FONT_SCALE, path);
    ResolvedTypography {
        allowed_sizes: opt
            .allowed_sizes
            .or_else(|| base.allowed_sizes.clone())
            .unwrap_or_else(|| vec![24.0, 28.0, 32.0, 36.0, 40.0, 44.0, 48.0]),
        hero_min_size: opt.hero_min_size.or(base.hero_min_size).unwrap_or(56.0),
    }
}

pub(super) fn validate_control_settings(ui: &UiSettings) -> Outcome<()> {
    validate_panels(&ui.panels)?;
    validate_containment(&ui.containment)?;
    validate_inputs(&ui.inputs)?;
    validate_sliders(&ui.sliders)?;
    validate_separators(&ui.separators)?;
    validate_scrollbars(&ui.scrollbars)?;
    validate_progress_bars(&ui.progress_bars)?;
    validate_badges(&ui.badges)?;
    validate_toggles(&ui.toggles)?;
    validate_typography(&ui.typography)
}

pub(super) fn validate_control_rule_option(id: &str, json: Value) -> Outcome<bool> {
    match id {
        PANEL_STYLE => validate_panels(&serde_json::from_value(json)?)?,
        CONTROL_CONTAINMENT => validate_containment(&serde_json::from_value(json)?)?,
        INPUT_STYLE => validate_inputs(&serde_json::from_value(json)?)?,
        SLIDER_STYLE => validate_sliders(&serde_json::from_value(json)?)?,
        SEPARATOR_STYLE => validate_separators(&serde_json::from_value(json)?)?,
        SCROLLBAR_STYLE => validate_scrollbars(&serde_json::from_value(json)?)?,
        PROGRESS_STYLE => validate_progress_bars(&serde_json::from_value(json)?)?,
        BADGE_STYLE => validate_badges(&serde_json::from_value(json)?)?,
        TOGGLE_REUSABLE => validate_toggles(&serde_json::from_value(json)?)?,
        FONT_SCALE => validate_typography(&serde_json::from_value(json)?)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn validate_panels(panels: &UiPanelsSettings) -> Outcome<()> {
    validate_non_negative_list(
        panels.allowed_border_widths.as_deref(),
        "ui.panels.allowed_border_widths",
    )?;
    validate_non_negative_opt(panels.max_corner_radius, "ui.panels.max_corner_radius")?;
    validate_positive_opt(
        panels.pill_radius_threshold,
        "ui.panels.pill_radius_threshold",
    )?;
    validate_positive_list(
        panels.allowed_corner_details.as_deref(),
        "ui.panels.allowed_corner_details",
    )?;
    validate_non_negative_list(
        panels.allowed_shadow_sizes.as_deref(),
        "ui.panels.allowed_shadow_sizes",
    )?;
    for spec in &panels.allowed_paddings {
        let (l, r, t, b) = spec.as_sides();
        if [l, r, t, b].iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("ui.panels.allowed_paddings values must be non-negative".into());
        }
    }
    validate_non_empty_strings(&panels.allowed_helpers, "ui.panels.allowed_helpers")
}

fn validate_containment(containment: &UiContainmentSettings) -> Outcome<()> {
    validate_non_empty_strings(
        &containment.allowed_card_components,
        "ui.containment.allowed_card_components",
    )
}

fn validate_inputs(inputs: &UiInputsSettings) -> Outcome<()> {
    validate_min_max(inputs.min_height, inputs.max_height, "ui.inputs height")?;
    validate_positive_opt(inputs.height_step, "ui.inputs.height_step")?;
    validate_non_negative_opt(inputs.max_corner_radius, "ui.inputs.max_corner_radius")?;
    validate_non_empty_strings(&inputs.allowed_components, "ui.inputs.allowed_components")?;
    validate_non_empty_strings(
        &inputs.required_child_helpers,
        "ui.inputs.required_child_helpers",
    )
}

fn validate_sliders(sliders: &UiSlidersSettings) -> Outcome<()> {
    validate_min_max(sliders.min_height, sliders.max_height, "ui.sliders height")?;
    validate_positive_opt(sliders.height_step, "ui.sliders.height_step")?;
    validate_positive_list(
        sliders.allowed_track_heights.as_deref(),
        "ui.sliders.allowed_track_heights",
    )?;
    validate_non_negative_opt(sliders.max_corner_radius, "ui.sliders.max_corner_radius")?;
    validate_non_empty_strings(&sliders.allowed_components, "ui.sliders.allowed_components")?;
    validate_non_empty_strings(
        &sliders.required_child_helpers,
        "ui.sliders.required_child_helpers",
    )
}

fn validate_separators(sep: &UiSeparatorsSettings) -> Outcome<()> {
    validate_positive_list(
        sep.allowed_thicknesses.as_deref(),
        "ui.separators.allowed_thicknesses",
    )?;
    validate_positive_opt(
        sep.hairline_max_thickness,
        "ui.separators.hairline_max_thickness",
    )?;
    validate_non_empty_strings(&sep.allowed_components, "ui.separators.allowed_components")
}

fn validate_scrollbars(sb: &UiScrollbarsSettings) -> Outcome<()> {
    validate_min_max(
        sb.min_thickness,
        sb.max_thickness,
        "ui.scrollbars thickness",
    )?;
    validate_non_negative_opt(sb.max_corner_radius, "ui.scrollbars.max_corner_radius")?;
    validate_globs(&sb.allowed_theme_files, "ui.scrollbars.allowed_theme_files")
}

fn validate_progress_bars(prog: &UiProgressBarsSettings) -> Outcome<()> {
    validate_positive_list(
        Some(&prog.allowed_heights),
        "ui.progress_bars.allowed_heights",
    )?;
    validate_non_negative_opt(prog.max_corner_radius, "ui.progress_bars.max_corner_radius")?;
    validate_non_empty_strings(
        &prog.allowed_components,
        "ui.progress_bars.allowed_components",
    )
}

fn validate_badges(badges: &UiBadgesSettings) -> Outcome<()> {
    validate_non_negative_opt(badges.max_corner_radius, "ui.badges.max_corner_radius")?;
    validate_non_empty_strings(&badges.allowed_components, "ui.badges.allowed_components")
}

fn validate_toggles(toggles: &UiTogglesSettings) -> Outcome<()> {
    validate_non_empty_strings(&toggles.allowed_components, "ui.toggles.allowed_components")
}

fn validate_typography(typo: &UiTypographySettings) -> Outcome<()> {
    if let Some(sizes) = &typo.allowed_sizes
        && (sizes.is_empty() || sizes.iter().any(|v| !v.is_finite() || *v <= 0.0))
    {
        return Err(
            "ui.typography.allowed_sizes must be a non-empty list of positive numbers".into(),
        );
    }
    validate_positive_opt(typo.hero_min_size, "ui.typography.hero_min_size")
}

fn validate_non_negative_opt(value: Option<f64>, label: &str) -> Outcome<()> {
    if let Some(v) = value
        && (!v.is_finite() || v < 0.0)
    {
        return Err(format!("{label} must be a non-negative finite number").into());
    }
    Ok(())
}

fn validate_positive_opt(value: Option<f64>, label: &str) -> Outcome<()> {
    if let Some(v) = value
        && (!v.is_finite() || v <= 0.0)
    {
        return Err(format!("{label} must be a positive finite number").into());
    }
    Ok(())
}

fn validate_non_negative_list(values: Option<&[f64]>, label: &str) -> Outcome<()> {
    if let Some(list) = values
        && list.iter().any(|v| !v.is_finite() || *v < 0.0)
    {
        return Err(format!("{label} must contain non-negative finite numbers").into());
    }
    Ok(())
}

fn validate_positive_list(values: Option<&[f64]>, label: &str) -> Outcome<()> {
    if let Some(list) = values
        && list.iter().any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err(format!("{label} must contain positive finite numbers").into());
    }
    Ok(())
}

fn validate_non_empty_strings(items: &[String], label: &str) -> Outcome<()> {
    if items.iter().any(|entry| entry.trim().is_empty()) {
        return Err(format!("{label} entries must be non-empty").into());
    }
    Ok(())
}

fn pick_vec<T: Clone>(override_vec: Vec<T>, base: &[T]) -> Vec<T> {
    if override_vec.is_empty() {
        base.to_vec()
    } else {
        override_vec
    }
}

fn parse_options<T: Default + serde::de::DeserializeOwned>(
    settings: &Settings,
    rule: &str,
    path: &str,
) -> T {
    let merged = merged_rule_options(&settings.rules, &settings.overrides, rule, path);
    if merged.is_empty() {
        return T::default();
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or_default()
}
