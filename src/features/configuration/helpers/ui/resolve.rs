use super::{
    BUTTON_COLOR, BUTTON_MARGIN, BUTTON_PADDING, BUTTON_REUSABLE, BUTTON_SIZE, BUTTON_TYPE,
    COLOR_PALETTE, UiButtonTypeOptions, UiPaletteOptions, merged_rule_options,
};
use crate::features::configuration::{
    models::Settings,
    ui_models::{
        ChromaRange, GamutFraction, UiButtonMarginSettings, UiButtonOklchSettings,
        UiButtonPaddingSettings, UiButtonReusableSettings, UiButtonSizeSettings, UiColorElement,
        UiCustomButtonType, UiPaddingSpec,
    },
};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ResolvedButtonSize {
    pub min_width: Option<f64>,
    pub max_width: Option<f64>,
    pub allowed_widths: Vec<f64>,
    pub min_height: Option<f64>,
    pub max_height: Option<f64>,
    pub allowed_heights: Vec<f64>,
    pub step: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ResolvedButtonPadding {
    pub allowed: Vec<UiPaddingSpec>,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
    pub allow_zero: bool,
}

#[derive(Clone, Debug)]
pub struct ResolvedButtonMargin {
    pub allowed_expand_margins: Vec<f64>,
    pub allowed_icon_separations: Vec<f64>,
    pub allowed_container_separations: Vec<f64>,
    pub allowed_container_margins: Option<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct ResolvedButtonType {
    pub allowed_types: Vec<String>,
    pub uniform_border: bool,
    pub allowed_border_widths: Vec<f64>,
    pub max_corner_radius: f64,
    pub pill_radius_threshold: f64,
    pub custom_types: Vec<UiCustomButtonType>,
}

#[derive(Clone, Debug)]
pub struct ResolvedButtonOklch {
    pub base_lightness: Vec<f64>,
    pub lightness_tolerance: f64,
    pub chroma: Option<ChromaRange>,
    pub gamut_fraction: Option<GamutFraction>,
    pub shade_lightness_deltas: Vec<f64>,
    pub hue_group_tolerance_deg: f64,
    pub neutral_max_chroma: f64,
    pub max_base_colors: usize,
    pub max_shades_per_color: usize,
    pub base_colors: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedColorPalette {
    pub elements: Vec<UiColorElement>,
    pub ui_paths: Vec<String>,
    pub ignore_paths: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedButtonReusable {
    pub component_paths: Vec<String>,
    pub theme_owner_paths: Vec<String>,
    pub allow_button_subclass_files: bool,
    pub allow_button_root_scenes: bool,
    pub allowed_factories: Vec<String>,
    pub forbid_inline_stylebox_override: bool,
}

pub fn default_color_elements() -> Vec<UiColorElement> {
    vec![
        element("ink", "#162039", &["text", "border"]),
        element("surface-light", "#fffdf2", &["surface", "panel"]),
        element("warm-panel", "#fff9dc", &["surface", "panel"]),
        element("surface-dark", "#2b3c63", &["surface", "panel"]),
        element("muted-text", "#526078", &["text", "disabled"]),
        element("border-subtle", "#c5b896", &["border"]),
        element("border-dark", "#465d91", &["border"]),
        element("disabled-fill", "#dad9dc", &["button", "disabled"]),
        element("focus-ring", "#0088ff", &["focus", "border"]),
        element("white", "#ffffff", &["text", "surface", "button"]),
        element("black", "#000000", &["text", "border"]),
    ]
}

fn element(name: &str, hex: &str, roles: &[&str]) -> UiColorElement {
    UiColorElement {
        name: name.to_owned(),
        hex: hex.to_owned(),
        roles: roles.iter().map(|role| (*role).to_owned()).collect(),
    }
}

pub fn resolve_button_size(settings: &Settings, path: &str) -> ResolvedButtonSize {
    let base = &settings.ui.buttons.size;
    let opt = parse_rule_options::<UiButtonSizeSettings>(settings, BUTTON_SIZE, path);
    ResolvedButtonSize {
        min_width: opt.min_width.or(base.min_width).or(Some(48.0)),
        max_width: opt.max_width.or(base.max_width).or(Some(640.0)),
        allowed_widths: if opt.allowed_widths.is_empty() {
            base.allowed_widths.clone()
        } else {
            opt.allowed_widths
        },
        min_height: opt.min_height.or(base.min_height).or(Some(48.0)),
        max_height: opt.max_height.or(base.max_height).or(Some(120.0)),
        allowed_heights: if opt.allowed_heights.is_empty() {
            base.allowed_heights.clone()
        } else {
            opt.allowed_heights
        },
        step: opt.step.or(base.step).or(Some(4.0)),
    }
}

pub fn resolve_button_padding(settings: &Settings, path: &str) -> ResolvedButtonPadding {
    let base = &settings.ui.buttons.padding;
    let opt = parse_rule_options::<UiButtonPaddingSettings>(settings, BUTTON_PADDING, path);
    ResolvedButtonPadding {
        allowed: if opt.allowed.is_empty() {
            base.allowed.clone()
        } else {
            opt.allowed
        },
        min_x: opt.min_x.or(base.min_x).unwrap_or(8.0),
        max_x: opt.max_x.or(base.max_x).unwrap_or(32.0),
        min_y: opt.min_y.or(base.min_y).unwrap_or(4.0),
        max_y: opt.max_y.or(base.max_y).unwrap_or(24.0),
        allow_zero: opt.allow_zero.or(base.allow_zero).unwrap_or(true),
    }
}

pub fn resolve_button_margin(settings: &Settings, path: &str) -> ResolvedButtonMargin {
    let base = &settings.ui.buttons.margin;
    let opt = parse_rule_options::<UiButtonMarginSettings>(settings, BUTTON_MARGIN, path);
    ResolvedButtonMargin {
        allowed_expand_margins: opt
            .allowed_expand_margins
            .or_else(|| base.allowed_expand_margins.clone())
            .unwrap_or_else(|| vec![0.0]),
        allowed_icon_separations: opt
            .allowed_icon_separations
            .or_else(|| base.allowed_icon_separations.clone())
            .unwrap_or_else(|| vec![8.0, 12.0]),
        allowed_container_separations: opt
            .allowed_container_separations
            .or_else(|| base.allowed_container_separations.clone())
            .unwrap_or_else(|| vec![4.0, 8.0, 12.0, 16.0, 20.0, 24.0]),
        allowed_container_margins: opt
            .allowed_container_margins
            .or_else(|| base.allowed_container_margins.clone())
            .or_else(|| Some(vec![0.0, 8.0, 12.0, 16.0, 20.0, 24.0])),
    }
}

pub fn resolve_button_type(settings: &Settings, path: &str) -> ResolvedButtonType {
    let base = &settings.ui.buttons;
    let opt = parse_rule_options::<UiButtonTypeOptions>(settings, BUTTON_TYPE, path);
    let mut custom_types = base.custom_types.clone();
    for item in opt.custom_types {
        if !custom_types
            .iter()
            .any(|existing| existing.name == item.name)
        {
            custom_types.push(item);
        }
    }
    ResolvedButtonType {
        allowed_types: opt
            .allowed_types
            .or_else(|| base.allowed_types.clone())
            .unwrap_or_else(|| {
                vec![
                    "square".to_owned(),
                    "rounded-rect".to_owned(),
                    "chamfered".to_owned(),
                ]
            }),
        uniform_border: opt.uniform_border.or(base.uniform_border).unwrap_or(true),
        allowed_border_widths: opt
            .allowed_border_widths
            .or_else(|| base.allowed_border_widths.clone())
            .unwrap_or_else(|| vec![0.0, 2.0, 3.0, 4.0]),
        max_corner_radius: opt
            .max_corner_radius
            .or(base.max_corner_radius)
            .unwrap_or(12.0),
        pill_radius_threshold: opt
            .pill_radius_threshold
            .or(base.pill_radius_threshold)
            .unwrap_or(20.0),
        custom_types,
    }
}

pub fn resolve_button_oklch(settings: &Settings, path: &str) -> ResolvedButtonOklch {
    let base = &settings.ui.colors.button_oklch;
    let opt = parse_rule_options::<UiButtonOklchSettings>(settings, BUTTON_COLOR, path);
    let gamut_fraction = opt.gamut_fraction.or(base.gamut_fraction);
    let chroma = opt.chroma.or(base.chroma).or_else(|| {
        if gamut_fraction.is_none() {
            Some(ChromaRange {
                min: 0.08,
                max: 0.16,
            })
        } else {
            None
        }
    });
    ResolvedButtonOklch {
        base_lightness: opt
            .base_lightness
            .or_else(|| base.base_lightness.clone())
            .unwrap_or_else(|| vec![0.80]),
        lightness_tolerance: opt
            .lightness_tolerance
            .or(base.lightness_tolerance)
            .unwrap_or(0.04),
        chroma,
        gamut_fraction,
        shade_lightness_deltas: opt
            .shade_lightness_deltas
            .or_else(|| base.shade_lightness_deltas.clone())
            .unwrap_or_else(|| vec![-0.09, 0.0, 0.06]),
        hue_group_tolerance_deg: opt
            .hue_group_tolerance_deg
            .or(base.hue_group_tolerance_deg)
            .unwrap_or(12.0),
        neutral_max_chroma: opt
            .neutral_max_chroma
            .or(base.neutral_max_chroma)
            .unwrap_or(0.035),
        max_base_colors: opt.max_base_colors.or(base.max_base_colors).unwrap_or(6),
        max_shades_per_color: opt
            .max_shades_per_color
            .or(base.max_shades_per_color)
            .unwrap_or(3),
        base_colors: opt
            .base_colors
            .or_else(|| base.base_colors.clone())
            .unwrap_or_default(),
    }
}

pub fn resolve_color_palette(settings: &Settings, path: &str) -> ResolvedColorPalette {
    let base = &settings.ui.colors;
    let opt = parse_rule_options::<UiPaletteOptions>(settings, COLOR_PALETTE, path);
    ResolvedColorPalette {
        elements: opt
            .elements
            .or_else(|| base.elements.clone())
            .unwrap_or_else(default_color_elements),
        ui_paths: opt
            .ui_paths
            .or_else(|| base.ui_paths.clone())
            .unwrap_or_default(),
        ignore_paths: if opt.ignore_paths.is_empty() {
            base.ignore_paths.clone()
        } else {
            opt.ignore_paths
        },
    }
}

pub fn resolve_button_reusable(settings: &Settings, path: &str) -> ResolvedButtonReusable {
    let base = &settings.ui.buttons.reusable;
    let opt = parse_rule_options::<UiButtonReusableSettings>(settings, BUTTON_REUSABLE, path);
    ResolvedButtonReusable {
        component_paths: if opt.component_paths.is_empty() {
            base.component_paths.clone()
        } else {
            opt.component_paths
        },
        theme_owner_paths: if opt.theme_owner_paths.is_empty() {
            base.theme_owner_paths.clone()
        } else {
            opt.theme_owner_paths
        },
        allow_button_subclass_files: opt
            .allow_button_subclass_files
            .or(base.allow_button_subclass_files)
            .unwrap_or(true),
        allow_button_root_scenes: opt
            .allow_button_root_scenes
            .or(base.allow_button_root_scenes)
            .unwrap_or(true),
        allowed_factories: if opt.allowed_factories.is_empty() {
            base.allowed_factories.clone()
        } else {
            opt.allowed_factories
        },
        forbid_inline_stylebox_override: opt
            .forbid_inline_stylebox_override
            .or(base.forbid_inline_stylebox_override)
            .unwrap_or(true),
    }
}

fn parse_rule_options<T: Default + serde::de::DeserializeOwned>(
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
