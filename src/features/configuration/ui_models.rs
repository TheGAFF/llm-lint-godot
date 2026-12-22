#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiSettings {
    #[serde(skip_serializing_if = "UiColorsSettings::inactive")]
    pub colors: UiColorsSettings,
    #[serde(skip_serializing_if = "UiButtonsSettings::inactive")]
    pub buttons: UiButtonsSettings,
    #[serde(skip_serializing_if = "UiPanelsSettings::inactive")]
    pub panels: UiPanelsSettings,
    #[serde(skip_serializing_if = "UiContainmentSettings::inactive")]
    pub containment: UiContainmentSettings,
    #[serde(skip_serializing_if = "UiInputsSettings::inactive")]
    pub inputs: UiInputsSettings,
    #[serde(skip_serializing_if = "UiSlidersSettings::inactive")]
    pub sliders: UiSlidersSettings,
    #[serde(skip_serializing_if = "UiSeparatorsSettings::inactive")]
    pub separators: UiSeparatorsSettings,
    #[serde(skip_serializing_if = "UiScrollbarsSettings::inactive")]
    pub scrollbars: UiScrollbarsSettings,
    #[serde(skip_serializing_if = "UiProgressBarsSettings::inactive")]
    pub progress_bars: UiProgressBarsSettings,
    #[serde(skip_serializing_if = "UiBadgesSettings::inactive")]
    pub badges: UiBadgesSettings,
    #[serde(skip_serializing_if = "UiTogglesSettings::inactive")]
    pub toggles: UiTogglesSettings,
    #[serde(skip_serializing_if = "UiTypographySettings::inactive")]
    pub typography: UiTypographySettings,
}

impl UiSettings {
    pub fn inactive(&self) -> bool {
        self.colors.inactive()
            && self.buttons.inactive()
            && self.panels.inactive()
            && self.containment.inactive()
            && self.inputs.inactive()
            && self.sliders.inactive()
            && self.separators.inactive()
            && self.scrollbars.inactive()
            && self.progress_bars.inactive()
            && self.badges.inactive()
            && self.toggles.inactive()
            && self.typography.inactive()
    }
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct UiColorElement {
    pub name: String,
    pub hex: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChromaRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct GamutFraction {
    pub target: f64,
    pub tolerance: f64,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonOklchSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_lightness: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightness_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chroma: Option<ChromaRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gamut_fraction: Option<GamutFraction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shade_lightness_deltas: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hue_group_tolerance_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neutral_max_chroma: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_base_colors: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_shades_per_color: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_colors: Option<Vec<String>>,
}

impl UiButtonOklchSettings {
    pub fn inactive(&self) -> bool {
        self.base_lightness.is_none()
            && self.lightness_tolerance.is_none()
            && self.chroma.is_none()
            && self.gamut_fraction.is_none()
            && self.shade_lightness_deltas.is_none()
            && self.hue_group_tolerance_deg.is_none()
            && self.neutral_max_chroma.is_none()
            && self.max_base_colors.is_none()
            && self.max_shades_per_color.is_none()
            && self.base_colors.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiColorsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<Vec<UiColorElement>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_paths: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignore_paths: Vec<String>,
    #[serde(skip_serializing_if = "UiButtonOklchSettings::inactive")]
    pub button_oklch: UiButtonOklchSettings,
}

impl UiColorsSettings {
    pub fn inactive(&self) -> bool {
        self.elements.is_none()
            && self.ui_paths.is_none()
            && self.ignore_paths.is_empty()
            && self.button_oklch.inactive()
    }
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct UiCustomButtonType {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stylebox_classes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub button_classes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonSizeSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_widths: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_heights: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

impl UiButtonSizeSettings {
    pub fn inactive(&self) -> bool {
        self.min_width.is_none()
            && self.max_width.is_none()
            && self.allowed_widths.is_empty()
            && self.min_height.is_none()
            && self.max_height.is_none()
            && self.allowed_heights.is_empty()
            && self.step.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum UiPaddingSpec {
    Symmetric {
        x: f64,
        y: f64,
    },
    Sides {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
    },
    Tuple([f64; 4]),
}

impl UiPaddingSpec {
    pub fn as_sides(self) -> (f64, f64, f64, f64) {
        match self {
            Self::Symmetric { x, y } => (x, x, y, y),
            Self::Sides {
                left,
                right,
                top,
                bottom,
            } => (left, right, top, bottom),
            Self::Tuple([left, right, top, bottom]) => (left, right, top, bottom),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonPaddingSettings {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<UiPaddingSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_zero: Option<bool>,
}

impl UiButtonPaddingSettings {
    pub fn inactive(&self) -> bool {
        self.allowed.is_empty()
            && self.min_x.is_none()
            && self.max_x.is_none()
            && self.min_y.is_none()
            && self.max_y.is_none()
            && self.allow_zero.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonMarginSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_expand_margins: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_icon_separations: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_container_separations: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_container_margins: Option<Vec<f64>>,
}

impl UiButtonMarginSettings {
    pub fn inactive(&self) -> bool {
        self.allowed_expand_margins.is_none()
            && self.allowed_icon_separations.is_none()
            && self.allowed_container_separations.is_none()
            && self.allowed_container_margins.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonReusableSettings {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub component_paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub theme_owner_paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_button_subclass_files: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_button_root_scenes: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_factories: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_inline_stylebox_override: Option<bool>,
}

impl UiButtonReusableSettings {
    pub fn inactive(&self) -> bool {
        self.component_paths.is_empty()
            && self.theme_owner_paths.is_empty()
            && self.allow_button_subclass_files.is_none()
            && self.allow_button_root_scenes.is_none()
            && self.allowed_factories.is_empty()
            && self.forbid_inline_stylebox_override.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiButtonsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniform_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_border_widths: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pill_radius_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_types: Vec<UiCustomButtonType>,
    #[serde(skip_serializing_if = "UiButtonSizeSettings::inactive")]
    pub size: UiButtonSizeSettings,
    #[serde(skip_serializing_if = "UiButtonPaddingSettings::inactive")]
    pub padding: UiButtonPaddingSettings,
    #[serde(skip_serializing_if = "UiButtonMarginSettings::inactive")]
    pub margin: UiButtonMarginSettings,
    #[serde(skip_serializing_if = "UiButtonReusableSettings::inactive")]
    pub reusable: UiButtonReusableSettings,
}

impl UiButtonsSettings {
    pub fn inactive(&self) -> bool {
        self.allowed_types.is_none()
            && self.uniform_border.is_none()
            && self.allowed_border_widths.is_none()
            && self.max_corner_radius.is_none()
            && self.pill_radius_threshold.is_none()
            && self.custom_types.is_empty()
            && self.size.inactive()
            && self.padding.inactive()
            && self.margin.inactive()
            && self.reusable.inactive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiPanelsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniform_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_border_widths: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pill_radius_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_corner_details: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_paddings: Vec<UiPaddingSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_shadow_sizes: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_inline_stylebox_override: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_helpers: Vec<String>,
}

impl UiPanelsSettings {
    pub fn inactive(&self) -> bool {
        self.uniform_border.is_none()
            && self.allowed_border_widths.is_none()
            && self.max_corner_radius.is_none()
            && self.pill_radius_threshold.is_none()
            && self.allowed_corner_details.is_none()
            && self.allowed_paddings.is_empty()
            && self.allowed_shadow_sizes.is_none()
            && self.forbid_inline_stylebox_override.is_none()
            && self.allowed_helpers.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiContainmentSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_unsized_button_children: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_minimum_size_sync: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_pre_mount_size_snapshot: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_layout_mutation_in_draw: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_card_components: Vec<String>,
}

impl UiContainmentSettings {
    pub fn inactive(&self) -> bool {
        self.forbid_unsized_button_children.is_none()
            && self.require_minimum_size_sync.is_none()
            && self.forbid_pre_mount_size_snapshot.is_none()
            && self.forbid_layout_mutation_in_draw.is_none()
            && self.allowed_card_components.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiInputsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniform_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_focus_style: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_empty_focus: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_caret_color: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub required_child_helpers: Vec<String>,
}

impl UiInputsSettings {
    pub fn inactive(&self) -> bool {
        self.min_height.is_none()
            && self.max_height.is_none()
            && self.height_step.is_none()
            && self.uniform_border.is_none()
            && self.max_corner_radius.is_none()
            && self.require_focus_style.is_none()
            && self.forbid_empty_focus.is_none()
            && self.require_caret_color.is_none()
            && self.allowed_components.is_empty()
            && self.required_child_helpers.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiSlidersSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_track_heights: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_focus_style: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub required_child_helpers: Vec<String>,
}

impl UiSlidersSettings {
    pub fn inactive(&self) -> bool {
        self.min_height.is_none()
            && self.max_height.is_none()
            && self.height_step.is_none()
            && self.allowed_track_heights.is_none()
            && self.max_corner_radius.is_none()
            && self.require_focus_style.is_none()
            && self.allowed_components.is_empty()
            && self.required_child_helpers.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiSeparatorsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_thicknesses: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_unstyled_separator: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_color_rect_hairline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hairline_max_thickness: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
}

impl UiSeparatorsSettings {
    pub fn inactive(&self) -> bool {
        self.allowed_thicknesses.is_none()
            && self.forbid_unstyled_separator.is_none()
            && self.forbid_color_rect_hairline.is_none()
            && self.hairline_max_thickness.is_none()
            && self.allowed_components.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiScrollbarsSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_thickness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_thickness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_inline_scrollbar_override: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_follow_focus: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_theme_files: Vec<String>,
}

impl UiScrollbarsSettings {
    pub fn inactive(&self) -> bool {
        self.min_thickness.is_none()
            && self.max_thickness.is_none()
            && self.max_corner_radius.is_none()
            && self.forbid_inline_scrollbar_override.is_none()
            && self.require_follow_focus.is_none()
            && self.allowed_theme_files.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiProgressBarsSettings {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_heights: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniform_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
}

impl UiProgressBarsSettings {
    pub fn inactive(&self) -> bool {
        self.allowed_heights.is_empty()
            && self.uniform_border.is_none()
            && self.max_corner_radius.is_none()
            && self.allowed_components.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiBadgesSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uniform_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_single_line: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
}

impl UiBadgesSettings {
    pub fn inactive(&self) -> bool {
        self.uniform_border.is_none()
            && self.max_corner_radius.is_none()
            && self.require_single_line.is_none()
            && self.allowed_components.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiTogglesSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbid_raw_check_controls: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_components: Vec<String>,
}

impl UiTogglesSettings {
    pub fn inactive(&self) -> bool {
        self.forbid_raw_check_controls.is_none() && self.allowed_components.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiTypographySettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_sizes: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hero_min_size: Option<f64>,
}

impl UiTypographySettings {
    pub fn inactive(&self) -> bool {
        self.allowed_sizes.is_none() && self.hero_min_size.is_none()
    }
}
