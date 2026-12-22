use super::oklch::{
    Oklch, RecordedButtonFill, Rgba, colors_match, gamut_fraction, matches_base_or_shade,
    parse_hex_color,
};
use crate::{
    features::configuration::{
        helpers::{
            rules,
            ui::{
                BADGE_STYLE, BUTTON_COLOR, BUTTON_MARGIN, BUTTON_PADDING, BUTTON_REUSABLE,
                BUTTON_SIZE, BUTTON_TYPE, COLOR_PALETTE, CONTROL_CONTAINMENT, FONT_SCALE,
                INPUT_STYLE, PANEL_STYLE, PROGRESS_STYLE, ResolvedBadges, ResolvedButtonMargin,
                ResolvedButtonOklch, ResolvedButtonPadding, ResolvedButtonReusable,
                ResolvedButtonSize, ResolvedButtonType, ResolvedColorPalette, ResolvedContainment,
                ResolvedInputs, ResolvedPanels, ResolvedProgressBars, ResolvedScrollbars,
                ResolvedSeparators, ResolvedSliders, ResolvedToggles, ResolvedTypography,
                SCROLLBAR_STYLE, SEPARATOR_STYLE, SLIDER_STYLE, TOGGLE_REUSABLE,
                is_rule_enabled_for_path, resolve_badges, resolve_button_margin,
                resolve_button_oklch, resolve_button_padding, resolve_button_reusable,
                resolve_button_size, resolve_button_type, resolve_color_palette,
                resolve_containment, resolve_inputs, resolve_panels, resolve_progress_bars,
                resolve_scrollbars, resolve_separators, resolve_sliders, resolve_toggles,
                resolve_typography,
            },
        },
        models::Settings,
    },
    shared::{helpers::issue, models::Diagnostic},
};

pub(super) const EPS: f64 = 1e-3;

#[derive(Clone, Copy, Debug)]
pub(super) struct Loc<'a> {
    pub path: &'a str,
    pub line: usize,
    pub column: usize,
    pub item: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ButtonColorRole {
    Fill,
    Border,
    Font,
}

#[derive(Clone, Debug, Default)]
pub(in crate::features::architecture::helpers) struct ObservedStyleBox {
    pub class_name: String,
    pub line: usize,
    pub column: usize,
    pub draw_center: Option<bool>,
    pub bg_color: Option<(Rgba, usize, usize)>,
    pub border_color: Option<(Rgba, usize, usize)>,
    pub border_widths: [Option<f64>; 4],
    pub corner_radii: [Option<f64>; 4],
    pub corner_detail: Option<f64>,
    pub content_margins: [Option<f64>; 4],
    pub expand_margins: [Option<f64>; 4],
    pub shadow_size: Option<f64>,
    pub shadow_offset: Option<(f64, f64)>,
    pub thickness: Option<f64>,
    pub vertical: Option<bool>,
    pub is_empty: bool,
}

pub(super) struct FileUiPolicy {
    pub check_size: bool,
    pub check_padding: bool,
    pub check_margin: bool,
    pub check_type: bool,
    pub check_color: bool,
    pub check_palette: bool,
    pub check_reusable: bool,
    pub check_panel: bool,
    pub check_containment: bool,
    pub check_input: bool,
    pub check_slider: bool,
    pub check_separator: bool,
    pub check_scrollbar: bool,
    pub check_progress: bool,
    pub check_badge: bool,
    pub check_toggle: bool,
    pub check_font_scale: bool,
    pub size: ResolvedButtonSize,
    pub padding: ResolvedButtonPadding,
    pub margin: ResolvedButtonMargin,
    pub button_type: ResolvedButtonType,
    pub oklch: ResolvedButtonOklch,
    pub palette: ResolvedColorPalette,
    pub reusable: ResolvedButtonReusable,
    pub panels: ResolvedPanels,
    pub containment: ResolvedContainment,
    pub inputs: ResolvedInputs,
    pub sliders: ResolvedSliders,
    pub separators: ResolvedSeparators,
    pub scrollbars: ResolvedScrollbars,
    pub progress_bars: ResolvedProgressBars,
    pub badges: ResolvedBadges,
    pub toggles: ResolvedToggles,
    pub typography: ResolvedTypography,
}

impl FileUiPolicy {
    pub(super) fn for_path(settings: &Settings, path: &str) -> Self {
        let r = &settings.rules;
        let o = &settings.overrides;
        let palette = resolve_color_palette(settings, path);
        let palette_in_scope = is_rule_enabled_for_path(r, o, COLOR_PALETTE, path)
            && path_in_palette_scope(path, &palette);
        Self {
            check_size: is_rule_enabled_for_path(r, o, BUTTON_SIZE, path),
            check_padding: is_rule_enabled_for_path(r, o, BUTTON_PADDING, path),
            check_margin: is_rule_enabled_for_path(r, o, BUTTON_MARGIN, path),
            check_type: is_rule_enabled_for_path(r, o, BUTTON_TYPE, path),
            check_color: is_rule_enabled_for_path(r, o, BUTTON_COLOR, path),
            check_palette: palette_in_scope,
            check_reusable: is_rule_enabled_for_path(r, o, BUTTON_REUSABLE, path),
            check_panel: is_rule_enabled_for_path(r, o, PANEL_STYLE, path),
            check_containment: is_rule_enabled_for_path(r, o, CONTROL_CONTAINMENT, path),
            check_input: is_rule_enabled_for_path(r, o, INPUT_STYLE, path),
            check_slider: is_rule_enabled_for_path(r, o, SLIDER_STYLE, path),
            check_separator: is_rule_enabled_for_path(r, o, SEPARATOR_STYLE, path),
            check_scrollbar: is_rule_enabled_for_path(r, o, SCROLLBAR_STYLE, path),
            check_progress: is_rule_enabled_for_path(r, o, PROGRESS_STYLE, path),
            check_badge: is_rule_enabled_for_path(r, o, BADGE_STYLE, path),
            check_toggle: is_rule_enabled_for_path(r, o, TOGGLE_REUSABLE, path),
            check_font_scale: is_rule_enabled_for_path(r, o, FONT_SCALE, path),
            size: resolve_button_size(settings, path),
            padding: resolve_button_padding(settings, path),
            margin: resolve_button_margin(settings, path),
            button_type: resolve_button_type(settings, path),
            oklch: resolve_button_oklch(settings, path),
            palette,
            reusable: resolve_button_reusable(settings, path),
            panels: resolve_panels(settings, path),
            containment: resolve_containment(settings, path),
            inputs: resolve_inputs(settings, path),
            sliders: resolve_sliders(settings, path),
            separators: resolve_separators(settings, path),
            scrollbars: resolve_scrollbars(settings, path),
            progress_bars: resolve_progress_bars(settings, path),
            badges: resolve_badges(settings, path),
            toggles: resolve_toggles(settings, path),
            typography: resolve_typography(settings, path),
        }
    }

    pub(super) fn any_active(&self) -> bool {
        self.any_button_or_palette_active()
            || self.any_control_rule_active()
            || self.check_containment
            || self.check_font_scale
    }

    pub(super) fn any_button_or_palette_active(&self) -> bool {
        self.check_size
            || self.check_padding
            || self.check_margin
            || self.check_type
            || self.check_color
            || self.check_palette
            || self.check_reusable
    }

    pub(super) fn any_control_rule_active(&self) -> bool {
        self.check_panel
            || self.check_input
            || self.check_slider
            || self.check_separator
            || self.check_scrollbar
            || self.check_progress
            || self.check_badge
            || self.check_toggle
    }
}

fn path_in_palette_scope(path: &str, palette: &ResolvedColorPalette) -> bool {
    if palette
        .ignore_paths
        .iter()
        .any(|pattern| rules::matches(pattern, path))
    {
        return false;
    }
    palette.ui_paths.is_empty()
        || palette
            .ui_paths
            .iter()
            .any(|pattern| rules::matches(pattern, path))
}

pub(super) fn check_size(
    policy: &FileUiPolicy,
    width: Option<f64>,
    height: Option<f64>,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_size {
        return;
    }
    if let Some(w) = width
        && w > EPS
    {
        check_dimension(
            w,
            "width",
            policy.size.min_width,
            policy.size.max_width,
            &policy.size.allowed_widths,
            policy.size.step,
            loc,
            diagnostics,
        );
    }
    if let Some(h) = height
        && h > EPS
    {
        check_dimension(
            h,
            "height",
            policy.size.min_height,
            policy.size.max_height,
            &policy.size.allowed_heights,
            policy.size.step,
            loc,
            diagnostics,
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Dimension validator receives axis bounds, discrete scale, step, location, and output sink"
)]
fn check_dimension(
    value: f64,
    axis: &str,
    min_val: Option<f64>,
    max_val: Option<f64>,
    allowed: &[f64],
    step: Option<f64>,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !allowed.is_empty() {
        if !contains_num(allowed, value) {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_SIZE,
                loc.item,
                &format!("button {axis} {}px", fmt_num(value)),
                &format!("one of {}px", fmt_list(allowed)),
            ));
        }
        return;
    }
    if let Some(lo) = min_val
        && value < lo - EPS
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_SIZE,
            loc.item,
            &format!("button {axis} {}px", fmt_num(value)),
            &format!("at least {}px", fmt_num(lo)),
        ));
        return;
    }
    if let Some(hi) = max_val
        && value > hi + EPS
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_SIZE,
            loc.item,
            &format!("button {axis} {}px", fmt_num(value)),
            &format!("at most {}px", fmt_num(hi)),
        ));
        return;
    }
    if let Some(grid) = step
        && grid > EPS
    {
        let rem = (value / grid - (value / grid).round()).abs() * grid;
        if rem > EPS {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_SIZE,
                loc.item,
                &format!("button {axis} {}px", fmt_num(value)),
                &format!("a multiple of {}px", fmt_num(grid)),
            ));
        }
    }
}

pub(super) fn check_padding(
    policy: &FileUiPolicy,
    margins: [Option<f64>; 4],
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_padding {
        return;
    }
    let margins = margins.map(|side| side.filter(|v| (*v + 1.0).abs() > EPS));
    if margins.iter().all(Option::is_none) {
        return;
    }
    let [left, right, top, bottom] = margins;
    if !policy.padding.allowed.is_empty() {
        let matched = policy.padding.allowed.iter().any(|spec| {
            let (al, ar, at, ab) = spec.as_sides();
            side_matches(left, al)
                && side_matches(right, ar)
                && side_matches(top, at)
                && side_matches(bottom, ab)
        });
        if !matched {
            let actual = format!(
                "padding L={} R={} T={} B={}",
                fmt_opt(left),
                fmt_opt(right),
                fmt_opt(top),
                fmt_opt(bottom)
            );
            let expected = policy
                .padding
                .allowed
                .iter()
                .map(|spec| fmt_padding_spec(*spec))
                .collect::<Vec<_>>()
                .join(", ");
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_PADDING,
                loc.item,
                &actual,
                &format!("configured button padding ({expected})"),
            ));
        }
        return;
    }
    let has_x = left.is_some() || right.is_some();
    let has_y = top.is_some() || bottom.is_some();
    if policy.padding.allow_zero
        && has_x
        && has_y
        && margins.iter().flatten().all(|&v| v.abs() <= EPS)
    {
        return;
    }
    check_padding_bounds(policy, left, right, top, bottom, loc, diagnostics);
}

fn check_padding_bounds(
    policy: &FileUiPolicy,
    left: Option<f64>,
    right: Option<f64>,
    top: Option<f64>,
    bottom: Option<f64>,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (side, val) in [("left", left), ("right", right)] {
        if let Some(v) = val
            && (v < policy.padding.min_x - EPS || v > policy.padding.max_x + EPS)
        {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_PADDING,
                loc.item,
                &format!("horizontal padding ({side}) {}px", fmt_num(v)),
                &format!(
                    "between {}px and {}px",
                    fmt_num(policy.padding.min_x),
                    fmt_num(policy.padding.max_x)
                ),
            ));
        }
    }
    for (side, val) in [("top", top), ("bottom", bottom)] {
        if let Some(v) = val
            && (v < policy.padding.min_y - EPS || v > policy.padding.max_y + EPS)
        {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_PADDING,
                loc.item,
                &format!("vertical padding ({side}) {}px", fmt_num(v)),
                &format!(
                    "between {}px and {}px",
                    fmt_num(policy.padding.min_y),
                    fmt_num(policy.padding.max_y)
                ),
            ));
        }
    }
}

pub(super) fn check_expand_margin(
    policy: &FileUiPolicy,
    value: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_margin || contains_num(&policy.margin.allowed_expand_margins, value) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        BUTTON_MARGIN,
        loc.item,
        &format!("expand margin {}px", fmt_num(value)),
        &format!(
            "one of {}px",
            fmt_list(&policy.margin.allowed_expand_margins)
        ),
    ));
}

pub(super) fn check_icon_separation(
    policy: &FileUiPolicy,
    value: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_margin || contains_num(&policy.margin.allowed_icon_separations, value) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        BUTTON_MARGIN,
        loc.item,
        &format!("button icon separation {}px", fmt_num(value)),
        &format!(
            "one of {}px",
            fmt_list(&policy.margin.allowed_icon_separations)
        ),
    ));
}

pub(super) fn check_container_separation(
    policy: &FileUiPolicy,
    value: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_margin || contains_num(&policy.margin.allowed_container_separations, value) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        BUTTON_MARGIN,
        loc.item,
        &format!("container separation {}px", fmt_num(value)),
        &format!(
            "one of {}px",
            fmt_list(&policy.margin.allowed_container_separations)
        ),
    ));
}

pub(super) fn check_container_margin(
    policy: &FileUiPolicy,
    value: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_margin {
        return;
    }
    let Some(allowed) = policy.margin.allowed_container_margins.as_deref() else {
        return;
    };
    if allowed.is_empty() || contains_num(allowed, value) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        BUTTON_MARGIN,
        loc.item,
        &format!("container margin {}px", fmt_num(value)),
        &format!("one of {}px", fmt_list(allowed)),
    ));
}

pub(super) fn check_observed_stylebox(
    policy: &FileUiPolicy,
    path: &str,
    style: &ObservedStyleBox,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let loc = Loc {
        path,
        line: style.line,
        column: style.column,
        item: &style.class_name,
    };
    check_stylebox_type(policy, style, loc, diagnostics);
    check_padding(policy, style.content_margins, loc, diagnostics);
    for (label, val) in [
        ("expand_margin_left", style.expand_margins[0]),
        ("expand_margin_right", style.expand_margins[1]),
        ("expand_margin_top", style.expand_margins[2]),
        ("expand_margin_bottom", style.expand_margins[3]),
    ] {
        if let Some(v) = val {
            check_expand_margin(policy, v, Loc { item: label, ..loc }, diagnostics);
        }
    }
    if style.draw_center != Some(false)
        && let Some((bg, line, col)) = style.bg_color
    {
        check_button_color(
            policy,
            ButtonColorRole::Fill,
            bg,
            Loc {
                path,
                line,
                column: col,
                item: "bg_color",
            },
            recorded_fills,
            diagnostics,
        );
    }
    if let Some((border, line, col)) = style.border_color {
        check_button_color(
            policy,
            ButtonColorRole::Border,
            border,
            Loc {
                path,
                line,
                column: col,
                item: "border_color",
            },
            recorded_fills,
            diagnostics,
        );
    }
}

pub(super) fn check_stylebox_type(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_type {
        return;
    }
    let shape = classify_stylebox(style, &policy.button_type);
    if !policy
        .button_type
        .allowed_types
        .iter()
        .any(|allowed| allowed == &shape)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_TYPE,
            loc.item,
            &format!("button shape '{shape}'"),
            &format!("one of [{}]", policy.button_type.allowed_types.join(", ")),
        ));
    }
    if style.class_name == "StyleBoxFlat" {
        check_flat_borders_and_corners(policy, style, &shape, loc, diagnostics);
    }
}

fn classify_stylebox(style: &ObservedStyleBox, policy: &ResolvedButtonType) -> String {
    for custom in &policy.custom_types {
        if custom
            .stylebox_classes
            .iter()
            .any(|cls| cls == &style.class_name)
        {
            return custom.name.clone();
        }
    }
    match style.class_name.as_str() {
        "StyleBoxTexture" => "textured".to_owned(),
        "StyleBoxEmpty" => "empty".to_owned(),
        _ => {
            let max_r = style
                .corner_radii
                .iter()
                .flatten()
                .copied()
                .fold(0.0_f64, f64::max);
            if style.corner_detail.is_some_and(|d| (d - 1.0).abs() < EPS) && max_r > EPS {
                "chamfered".to_owned()
            } else if max_r >= policy.pill_radius_threshold - EPS {
                "pill".to_owned()
            } else if max_r > EPS {
                "rounded-rect".to_owned()
            } else {
                "square".to_owned()
            }
        }
    }
}

fn check_flat_borders_and_corners(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    shape: &str,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if style.border_widths.iter().any(Option::is_some) {
        let sides = style.border_widths.map(|v| v.unwrap_or(0.0));
        if policy.button_type.uniform_border && sides.iter().any(|&v| (v - sides[0]).abs() > EPS) {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_TYPE,
                "border_width",
                &format!(
                    "asymmetric border L={} R={} T={} B={}",
                    fmt_num(sides[0]),
                    fmt_num(sides[1]),
                    fmt_num(sides[2]),
                    fmt_num(sides[3])
                ),
                "uniform border width across all four sides",
            ));
        }
        check_allowed_border_widths(policy, style, loc, diagnostics);
    }
    let pill_allowed = shape == "pill"
        && policy
            .button_type
            .allowed_types
            .iter()
            .any(|ty| ty == "pill");
    if !pill_allowed {
        let max_r = style
            .corner_radii
            .iter()
            .flatten()
            .copied()
            .fold(0.0_f64, f64::max);
        if max_r > policy.button_type.max_corner_radius + EPS {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_TYPE,
                "corner_radius",
                &format!("corner radius {}px", fmt_num(max_r)),
                &format!(
                    "at most {}px",
                    fmt_num(policy.button_type.max_corner_radius)
                ),
            ));
        }
    }
}

pub(super) fn check_button_class_type(
    policy: &FileUiPolicy,
    class_name: &str,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_type {
        return;
    }
    for custom in &policy.button_type.custom_types {
        if custom.button_classes.iter().any(|cls| cls == class_name)
            && !policy
                .button_type
                .allowed_types
                .iter()
                .any(|allowed| allowed == &custom.name)
        {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_TYPE,
                loc.item,
                &format!("button type '{}' ({class_name})", custom.name),
                &format!("one of [{}]", policy.button_type.allowed_types.join(", ")),
            ));
        }
    }
}

pub(super) fn check_button_color(
    policy: &FileUiPolicy,
    role: ButtonColorRole,
    rgba: Rgba,
    loc: Loc<'_>,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_color || rgba.a <= 1e-4 {
        return;
    }
    if matches_ui_element(rgba, role, &policy.palette) {
        return;
    }
    let oklch = rgba.to_oklch();
    if oklch.c <= policy.oklch.neutral_max_chroma {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_COLOR,
            loc.item,
            &format!(
                "{} (neutral OKLCH L={:.2} C={:.3})",
                rgba.to_hex(),
                oklch.l,
                oklch.c
            ),
            "a configured neutral in [ui.colors].elements or a chromatic button color",
        ));
        return;
    }
    if role == ButtonColorRole::Fill {
        recorded_fills.push(RecordedButtonFill {
            path: loc.path.to_owned(),
            line: loc.line,
            column: loc.column,
            item: loc.item.to_owned(),
            rgba,
            oklch,
        });
    }
    validate_chromatic_oklch(policy, rgba, oklch, loc, diagnostics);
}

fn validate_chromatic_oklch(
    policy: &FileUiPolicy,
    rgba: Rgba,
    oklch: Oklch,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ok = &policy.oklch;
    let hex = rgba.to_hex();
    let deltas = if ok.shade_lightness_deltas.is_empty() {
        &[0.0][..]
    } else {
        ok.shade_lightness_deltas.as_slice()
    };
    let lightness_ok = ok.base_lightness.iter().any(|base_l| {
        deltas
            .iter()
            .any(|delta| (oklch.l - (base_l + delta)).abs() <= ok.lightness_tolerance + 1e-4)
    });
    if !lightness_ok {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_COLOR,
            loc.item,
            &format!(
                "{hex} (OKLCH L={:.2} C={:.3} H={:.0}°)",
                oklch.l, oklch.c, oklch.h
            ),
            &format!(
                "lightness within ±{:.2} of base_lightness + shade_lightness_deltas",
                ok.lightness_tolerance
            ),
        ));
        return;
    }
    if let Some(range) = ok.chroma
        && (oklch.c < range.min - 1e-4 || oklch.c > range.max + 1e-4)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_COLOR,
            loc.item,
            &format!(
                "{hex} (OKLCH L={:.2} C={:.3} H={:.0}°)",
                oklch.l, oklch.c, oklch.h
            ),
            &format!("OKLCH chroma in [{:.3}, {:.3}]", range.min, range.max),
        ));
        return;
    }
    if let Some(gf) = ok.gamut_fraction {
        let frac = gamut_fraction(oklch);
        if (frac - gf.target).abs() > gf.tolerance + 1e-4 {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                BUTTON_COLOR,
                loc.item,
                &format!(
                    "{hex} (OKLCH L={:.2} C={:.3} H={:.0}°, gamut {:.0}%)",
                    oklch.l,
                    oklch.c,
                    oklch.h,
                    frac * 100.0
                ),
                &format!(
                    "sRGB gamut chroma fraction {:.0}% ± {:.0}%",
                    gf.target * 100.0,
                    gf.tolerance * 100.0
                ),
            ));
            return;
        }
    }
    if !ok.base_colors.is_empty() && !matches_base_or_shade(rgba, oklch, ok) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_COLOR,
            loc.item,
            &format!(
                "{hex} (OKLCH L={:.2} C={:.3} H={:.0}°)",
                oklch.l, oklch.c, oklch.h
            ),
            "one of [ui.colors.button_oklch].base_colors or an allowed shade",
        ));
    }
}

pub(super) fn check_palette_color(
    policy: &FileUiPolicy,
    rgba: Rgba,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_palette || rgba.a <= 1e-4 {
        return;
    }
    let in_elements = policy
        .palette
        .elements
        .iter()
        .filter_map(|el| parse_hex_color(&el.hex))
        .any(|target| colors_match(rgba, target));
    if in_elements {
        return;
    }
    let oklch = rgba.to_oklch();
    if !policy.oklch.base_colors.is_empty() && matches_base_or_shade(rgba, oklch, &policy.oklch) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        COLOR_PALETTE,
        loc.item,
        &format!(
            "{} (OKLCH L={:.2} C={:.3} H={:.0}°)",
            rgba.to_hex(),
            oklch.l,
            oklch.c,
            oklch.h
        ),
        "a color from [ui.colors].elements or [ui.colors.button_oklch].base_colors",
    ));
}

fn matches_ui_element(rgba: Rgba, role: ButtonColorRole, palette: &ResolvedColorPalette) -> bool {
    palette.elements.iter().any(|element| {
        let Some(target) = parse_hex_color(&element.hex) else {
            return false;
        };
        if !colors_match(rgba, target) {
            return false;
        }
        match role {
            ButtonColorRole::Border | ButtonColorRole::Font => true,
            ButtonColorRole::Fill => {
                element.roles.is_empty()
                    || element.roles.iter().any(|r| {
                        matches!(
                            r.as_str(),
                            "button" | "disabled" | "focus" | "surface" | "neutral"
                        )
                    })
            }
        }
    })
}

pub(super) fn fmt_padding_spec(
    spec: crate::features::configuration::ui_models::UiPaddingSpec,
) -> String {
    let (al, ar, at, ab) = spec.as_sides();
    if (al - ar).abs() < EPS && (at - ab).abs() < EPS {
        format!("{}x{}", fmt_num(al), fmt_num(at))
    } else {
        format!(
            "[{}, {}, {}, {}]",
            fmt_num(al),
            fmt_num(ar),
            fmt_num(at),
            fmt_num(ab)
        )
    }
}

fn check_allowed_border_widths(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let allowed = &policy.button_type.allowed_border_widths;
    if allowed.is_empty() {
        return;
    }
    if let Some(width) = style
        .border_widths
        .into_iter()
        .flatten()
        .find(|&w| !contains_num(allowed, w))
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            BUTTON_TYPE,
            "border_width",
            &format!("border width {}px", fmt_num(width)),
            &format!("one of {}px", fmt_list(allowed)),
        ));
    }
}

pub(super) fn contains_num(list: &[f64], value: f64) -> bool {
    list.iter().any(|item| (value - *item).abs() <= EPS)
}

pub(super) fn side_matches(observed: Option<f64>, target: f64) -> bool {
    observed.is_none_or(|val| (val - target).abs() <= EPS)
}

pub(in crate::features::architecture::helpers) fn fmt_num(value: f64) -> String {
    if (value - value.round()).abs() < EPS {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    }
}

pub(super) fn fmt_opt(value: Option<f64>) -> String {
    value.map_or_else(|| "0".to_owned(), fmt_num)
}

pub(super) fn fmt_list(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| fmt_num(*v))
        .collect::<Vec<_>>()
        .join(", ")
}
