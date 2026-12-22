use super::{
    checks::{EPS, FileUiPolicy, Loc, ObservedStyleBox, contains_num, fmt_list, fmt_num},
    hierarchy::{
        BUILTIN_CHECK_CLASSES, BUILTIN_INPUT_CLASSES, BUILTIN_PROGRESS_CLASSES,
        BUILTIN_SCROLLBAR_CLASSES, BUILTIN_SEPARATOR_CLASSES, BUILTIN_SLIDER_CLASSES,
        BUILTIN_TAB_CLASSES, ClassHierarchy,
    },
    panels::{check_inline_panel_override, check_panel_stylebox},
    scenes::{
        ParsedScene, SceneNode, SceneResource, build_stylebox, parse_scene_vec2,
        parse_sub_resource_id, resolved_node_class,
    },
};
use crate::{
    features::{
        architecture::helpers::accessibility::eval::parse_number,
        configuration::helpers::{
            rules,
            ui::{
                BADGE_STYLE, INPUT_STYLE, PROGRESS_STYLE, SCROLLBAR_STYLE, SEPARATOR_STYLE,
                SLIDER_STYLE, TOGGLE_REUSABLE,
            },
        },
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::BTreeSet;

pub(super) fn is_allowed_component(
    path: &str,
    class_name: &str,
    allowed: &[String],
    hierarchy: &ClassHierarchy,
) -> bool {
    allowed
        .iter()
        .any(|entry| rules::matches(entry, path) || (!class_name.is_empty() && entry == class_name))
        || (!class_name.is_empty() && hierarchy.inherits_any_owned(class_name, allowed))
}

pub(super) fn is_empty_stylebox(style: &ObservedStyleBox) -> bool {
    if style.is_empty || style.class_name == "StyleBoxEmpty" {
        return true;
    }
    style.class_name == "StyleBoxFlat"
        && style.draw_center == Some(false)
        && style
            .border_widths
            .iter()
            .flatten()
            .all(|&w| w.abs() <= EPS)
}

pub(super) fn is_badge_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("badge") || lower.contains("pill") || lower.contains("chip")
}

pub(super) fn check_uniform_border(
    rule: &str,
    label: &str,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if style.class_name != "StyleBoxFlat" || !style.border_widths.iter().any(Option::is_some) {
        return;
    }
    let sides = style.border_widths.map(|v| v.unwrap_or(0.0));
    if sides.iter().any(|&v| (v - sides[0]).abs() > EPS) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            rule,
            "border_width",
            &format!(
                "asymmetric {label} border L={} R={} T={} B={}",
                fmt_num(sides[0]),
                fmt_num(sides[1]),
                fmt_num(sides[2]),
                fmt_num(sides[3])
            ),
            "uniform border width across all four sides",
        ));
    }
}

pub(super) fn check_max_corner_radius(
    rule: &str,
    label: &str,
    max_radius: f64,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if style.class_name != "StyleBoxFlat" {
        return;
    }
    let max_r = style
        .corner_radii
        .iter()
        .flatten()
        .copied()
        .fold(0.0_f64, f64::max);
    if max_r > max_radius + EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            rule,
            "corner_radius",
            &format!("{label} corner radius {}px", fmt_num(max_r)),
            &format!("at most {}px", fmt_num(max_radius)),
        ));
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Height validator accepts rule id, label, range bounds, step, location, and output sink"
)]
pub(super) fn check_height_range(
    rule: &str,
    label: &str,
    value: f64,
    min_h: f64,
    max_h: f64,
    step: Option<f64>,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value <= EPS {
        return;
    }
    if value < min_h - EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            rule,
            loc.item,
            &format!("{label} height {}px", fmt_num(value)),
            &format!("at least {}px", fmt_num(min_h)),
        ));
        return;
    }
    if value > max_h + EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            rule,
            loc.item,
            &format!("{label} height {}px", fmt_num(value)),
            &format!("at most {}px", fmt_num(max_h)),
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
                rule,
                loc.item,
                &format!("{label} height {}px", fmt_num(value)),
                &format!("a multiple of {}px", fmt_num(grid)),
            ));
        }
    }
}

pub(super) fn input_max_height(cls: &str, policy: &FileUiPolicy) -> f64 {
    if cls == "TextEdit" {
        f64::INFINITY
    } else {
        policy.inputs.max_height
    }
}

pub(super) fn check_input_stylebox(
    policy: &FileUiPolicy,
    key: &str,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_input {
        return;
    }
    if key == "focus" && policy.inputs.forbid_empty_focus && is_empty_stylebox(style) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            INPUT_STYLE,
            "focus",
            "empty or invisible input focus StyleBox",
            "a visible focus indicator StyleBox",
        ));
        return;
    }
    if policy.inputs.uniform_border {
        check_uniform_border(INPUT_STYLE, "input", style, loc, diagnostics);
    }
    check_max_corner_radius(
        INPUT_STYLE,
        "input",
        policy.inputs.max_corner_radius,
        style,
        loc,
        diagnostics,
    );
}

pub(super) fn check_slider_stylebox(
    policy: &FileUiPolicy,
    key: &str,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_slider {
        return;
    }
    check_max_corner_radius(
        SLIDER_STYLE,
        "slider",
        policy.sliders.max_corner_radius,
        style,
        loc,
        diagnostics,
    );
    if key == "slider"
        && let Some(allowed) = &policy.sliders.allowed_track_heights
        && !allowed.is_empty()
    {
        let track = style.thickness.or_else(|| {
            let t = style.content_margins[2]?;
            let b = style.content_margins[3]?;
            Some(t + b)
        });
        if let Some(h) = track
            && h > EPS
            && !contains_num(allowed, h)
        {
            diagnostics.push(issue(
                loc.path,
                loc.line,
                loc.column,
                SLIDER_STYLE,
                "slider",
                &format!("slider track height {}px", fmt_num(h)),
                &format!("one of {}px", fmt_list(allowed)),
            ));
        }
    }
}

pub(super) fn check_separator_stylebox(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_separator || policy.separators.allowed_thicknesses.is_empty() {
        return;
    }
    let thickness = style.thickness.or_else(|| {
        if style.class_name != "StyleBoxFlat" {
            return None;
        }
        let margin_h = match (style.content_margins[2], style.content_margins[3]) {
            (Some(t), Some(b)) if t + b > EPS => Some(t + b),
            _ => None,
        };
        margin_h.or(style.border_widths[2].filter(|&w| w > EPS))
    });
    if let Some(val) = thickness
        && val > EPS
        && !contains_num(&policy.separators.allowed_thicknesses, val)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            SEPARATOR_STYLE,
            "thickness",
            &format!("separator thickness {}px", fmt_num(val)),
            &format!(
                "one of {}px",
                fmt_list(&policy.separators.allowed_thicknesses)
            ),
        ));
    }
}

pub(super) fn check_color_rect_hairline(
    policy: &FileUiPolicy,
    self_class: &str,
    width: Option<f64>,
    height: Option<f64>,
    loc: Loc<'_>,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_separator || !policy.separators.forbid_color_rect_hairline {
        return;
    }
    if is_allowed_component(
        loc.path,
        self_class,
        &policy.separators.allowed_components,
        hierarchy,
    ) {
        return;
    }
    let max_t = policy.separators.hairline_max_thickness;
    let is_h_hairline = height.is_some_and(|h| h > EPS && h <= max_t + EPS)
        && width.is_none_or(|w| w <= EPS || w >= max_t * 4.0 - EPS);
    let is_v_hairline = width.is_some_and(|w| w > EPS && w <= max_t + EPS)
        && height.is_none_or(|h| h <= EPS || h >= max_t * 4.0 - EPS);
    if is_h_hairline || is_v_hairline {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            SEPARATOR_STYLE,
            loc.item,
            "ColorRect used as a hairline divider",
            "use a styled HSeparator/VSeparator or configured separator component",
        ));
    }
}

pub(super) fn check_scrollbar_stylebox(
    policy: &FileUiPolicy,
    is_vertical: bool,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_scrollbar {
        return;
    }
    check_max_corner_radius(
        SCROLLBAR_STYLE,
        "scrollbar",
        policy.scrollbars.max_corner_radius,
        style,
        loc,
        diagnostics,
    );
    let thickness = if is_vertical {
        match (style.content_margins[0], style.content_margins[1]) {
            (Some(l), Some(r)) if l + r > EPS => Some(l + r),
            _ => None,
        }
    } else {
        match (style.content_margins[2], style.content_margins[3]) {
            (Some(t), Some(b)) if t + b > EPS => Some(t + b),
            _ => None,
        }
    };
    if let Some(val) = thickness {
        check_scrollbar_thickness(policy, val, loc, diagnostics);
    }
}

pub(super) fn check_scrollbar_thickness(
    policy: &FileUiPolicy,
    val: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_scrollbar || val <= EPS {
        return;
    }
    if val < policy.scrollbars.min_thickness - EPS || val > policy.scrollbars.max_thickness + EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            SCROLLBAR_STYLE,
            loc.item,
            &format!("scrollbar thickness {}px", fmt_num(val)),
            &format!(
                "between {}px and {}px",
                fmt_num(policy.scrollbars.min_thickness),
                fmt_num(policy.scrollbars.max_thickness)
            ),
        ));
    }
}

pub(super) fn is_allowed_scrollbar_theme_file(path: &str, policy: &FileUiPolicy) -> bool {
    policy
        .scrollbars
        .allowed_theme_files
        .iter()
        .any(|pattern| rules::matches(pattern, path))
}

pub(super) fn check_progress_stylebox(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_progress {
        return;
    }
    if policy.progress_bars.uniform_border {
        check_uniform_border(PROGRESS_STYLE, "progress bar", style, loc, diagnostics);
    }
    check_max_corner_radius(
        PROGRESS_STYLE,
        "progress bar",
        policy.progress_bars.max_corner_radius,
        style,
        loc,
        diagnostics,
    );
}

pub(super) fn check_progress_height(
    policy: &FileUiPolicy,
    height: f64,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_progress || policy.progress_bars.allowed_heights.is_empty() || height <= EPS {
        return;
    }
    if !contains_num(&policy.progress_bars.allowed_heights, height) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PROGRESS_STYLE,
            loc.item,
            &format!("progress bar height {}px", fmt_num(height)),
            &format!(
                "one of {}px",
                fmt_list(&policy.progress_bars.allowed_heights)
            ),
        ));
    }
}

pub(super) fn check_badge_stylebox(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_badge {
        return;
    }
    if policy.badges.uniform_border {
        check_uniform_border(BADGE_STYLE, "badge", style, loc, diagnostics);
    }
    check_max_corner_radius(
        BADGE_STYLE,
        "badge",
        policy.badges.max_corner_radius,
        style,
        loc,
        diagnostics,
    );
}

pub(super) fn check_scene_controls(
    source: &Source,
    parsed: &ParsedScene,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.any_control_rule_active() {
        return;
    }
    for node in &parsed.nodes {
        check_scene_node(source, parsed, node, policy, hierarchy, diagnostics);
    }
    if let Some(root_res) = &parsed.root_resource {
        check_scene_root_resource(source, parsed, root_res, policy, hierarchy, diagnostics);
    }
}

fn check_scene_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(cls) = resolved_node_class(node, &parsed.ext_paths, hierarchy) else {
        return;
    };
    let loc = Loc {
        path: &source.path,
        line: node.line,
        column: 1,
        item: &node.name,
    };
    if hierarchy.is_panel_class(&cls) {
        check_scene_panel_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_input_class(&cls) {
        check_scene_input_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_slider_class(&cls) {
        check_scene_slider_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_separator_class(&cls) {
        check_scene_separator_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_color_rect_class(&cls) {
        check_scene_color_rect_node(source, node, policy, hierarchy, diagnostics);
    } else if hierarchy.is_scrollbar_class(&cls) {
        check_scene_scrollbar_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_scroll_container_class(&cls) {
        check_scene_scroll_container_node(source, node, policy, diagnostics);
    } else if hierarchy.is_progress_class(&cls) {
        check_scene_progress_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    } else if hierarchy.is_label_class(&cls) {
        check_scene_label_badge_node(source, parsed, node, &cls, policy, hierarchy, diagnostics);
    }
    check_scene_toggle_node(source, &cls, loc, policy, hierarchy, diagnostics);
}

fn check_scene_panel_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let badge_panel = is_badge_name(&node.name) || is_badge_name(cls);
    for (key, value, line) in &node.props {
        if key != "theme_override_styles/panel" {
            continue;
        }
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: &node.name,
        };
        check_inline_panel_override(policy, &source.path, cls, value, loc, diagnostics);
        if let Some(sub_id) = parse_sub_resource_id(value)
            && let Some(res) = parsed.sub_resources.get(&sub_id)
        {
            let style = build_stylebox(
                &res.res_type,
                res.line,
                &res.props,
                &parsed.ext_paths,
                hierarchy,
            );
            let sb_loc = Loc {
                path: &source.path,
                line: style.line,
                column: 1,
                item: &node.name,
            };
            if badge_panel {
                check_badge_stylebox(policy, &style, sb_loc, diagnostics);
            } else {
                check_panel_stylebox(policy, &style, sb_loc, diagnostics);
            }
        }
    }
}

fn check_scene_input_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_input {
        return;
    }
    if !policy.inputs.allowed_components.is_empty()
        && BUILTIN_INPUT_CLASSES.contains(&cls)
        && !is_allowed_component(
            &source.path,
            cls,
            &policy.inputs.allowed_components,
            hierarchy,
        )
    {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            INPUT_STYLE,
            &node.name,
            &format!("raw {cls} node outside allowed input components"),
            "use a configured reusable input component",
        ));
    }
    let mut has_normal = false;
    let mut has_focus = false;
    let mut has_caret = false;
    for (key, value, line) in &node.props {
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: &node.name,
        };
        if key == "custom_minimum_size"
            && let Some((_, h)) = parse_scene_vec2(value)
        {
            check_height_range(
                INPUT_STYLE,
                "input",
                h,
                policy.inputs.min_height,
                input_max_height(cls, policy),
                policy.inputs.height_step,
                loc,
                diagnostics,
            );
        } else if key == "theme_override_colors/caret_color" {
            has_caret = true;
        } else if let Some(style_key) = key.strip_prefix("theme_override_styles/") {
            if style_key == "normal" {
                has_normal = true;
            } else if style_key == "focus" {
                has_focus = true;
            }
            if let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_input_stylebox(
                    policy,
                    style_key,
                    &style,
                    Loc {
                        line: style.line,
                        ..loc
                    },
                    diagnostics,
                );
            }
        }
    }
    if policy.inputs.require_focus_style && has_normal && !has_focus {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            INPUT_STYLE,
            &node.name,
            "input styles 'normal' without defining a 'focus' StyleBox",
            "add a visible theme_override_styles/focus StyleBox",
        ));
    }
    if policy.inputs.require_caret_color && has_normal && !has_caret {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            INPUT_STYLE,
            &node.name,
            "styled input is missing caret_color",
            "set theme_override_colors/caret_color",
        ));
    }
}

fn check_scene_slider_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_slider {
        return;
    }
    if !policy.sliders.allowed_components.is_empty()
        && BUILTIN_SLIDER_CLASSES.contains(&cls)
        && !is_allowed_component(
            &source.path,
            cls,
            &policy.sliders.allowed_components,
            hierarchy,
        )
    {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            SLIDER_STYLE,
            &node.name,
            &format!("raw {cls} node outside allowed slider components"),
            "use a configured reusable slider component",
        ));
    }
    let mut has_track = false;
    let mut has_focus = false;
    for (key, value, line) in &node.props {
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: &node.name,
        };
        if key == "custom_minimum_size"
            && let Some((w, h)) = parse_scene_vec2(value)
        {
            let size = if cls == "VSlider" { w } else { h };
            check_height_range(
                SLIDER_STYLE,
                "slider",
                size,
                policy.sliders.min_height,
                policy.sliders.max_height,
                policy.sliders.height_step,
                loc,
                diagnostics,
            );
        } else if let Some(style_key) = key.strip_prefix("theme_override_styles/") {
            if matches!(
                style_key,
                "slider" | "grabber_area" | "grabber_area_highlight"
            ) {
                has_track = true;
            } else if style_key == "focus" {
                has_focus = true;
            }
            if let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_slider_stylebox(
                    policy,
                    style_key,
                    &style,
                    Loc {
                        line: style.line,
                        ..loc
                    },
                    diagnostics,
                );
            }
        }
    }
    if policy.sliders.require_focus_style && has_track && !has_focus {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            SLIDER_STYLE,
            &node.name,
            "slider styled without a 'focus' StyleBox",
            "add a visible theme_override_styles/focus StyleBox",
        ));
    }
}

fn check_scene_separator_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_separator {
        return;
    }
    let allowed_comp = is_allowed_component(
        &source.path,
        cls,
        &policy.separators.allowed_components,
        hierarchy,
    );
    if !policy.separators.allowed_components.is_empty()
        && BUILTIN_SEPARATOR_CLASSES.contains(&cls)
        && !allowed_comp
    {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            SEPARATOR_STYLE,
            &node.name,
            &format!("raw {cls} node outside allowed separator components"),
            "use a configured reusable separator component",
        ));
    }
    let mut has_style = false;
    for (key, value, line) in &node.props {
        if key == "theme_override_styles/separator" {
            has_style = true;
            if let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_separator_stylebox(
                    policy,
                    &style,
                    Loc {
                        path: &source.path,
                        line: style.line,
                        column: 1,
                        item: &node.name,
                    },
                    diagnostics,
                );
            }
        } else if key == "custom_minimum_size"
            && let Some((w, h)) = parse_scene_vec2(value)
        {
            let thickness = if cls == "VSeparator" { w } else { h };
            if thickness > EPS && !contains_num(&policy.separators.allowed_thicknesses, thickness) {
                diagnostics.push(issue(
                    &source.path,
                    *line,
                    1,
                    SEPARATOR_STYLE,
                    &node.name,
                    &format!("separator thickness {}px", fmt_num(thickness)),
                    &format!(
                        "one of {}px",
                        fmt_list(&policy.separators.allowed_thicknesses)
                    ),
                ));
            }
        }
    }
    if policy.separators.forbid_unstyled_separator
        && BUILTIN_SEPARATOR_CLASSES.contains(&cls)
        && !allowed_comp
        && !has_style
    {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            SEPARATOR_STYLE,
            &node.name,
            &format!("unstyled raw {cls} node"),
            "apply a styled separator StyleBox or use a reusable separator component",
        ));
    }
}

fn check_scene_color_rect_node(
    source: &Source,
    node: &SceneNode,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (key, value, line) in &node.props {
        if key == "custom_minimum_size"
            && let Some((w, h)) = parse_scene_vec2(value)
        {
            check_color_rect_hairline(
                policy,
                "",
                Some(w),
                Some(h),
                Loc {
                    path: &source.path,
                    line: *line,
                    column: 1,
                    item: &node.name,
                },
                hierarchy,
                diagnostics,
            );
        }
    }
}

fn check_scene_scrollbar_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_scrollbar {
        return;
    }
    let is_vertical = cls != "HScrollBar";
    let theme_allowed = is_allowed_scrollbar_theme_file(&source.path, policy);
    for (key, value, line) in &node.props {
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: &node.name,
        };
        if key == "custom_minimum_size"
            && let Some((w, h)) = parse_scene_vec2(value)
        {
            check_scrollbar_thickness(policy, if is_vertical { w } else { h }, loc, diagnostics);
        } else if key.starts_with("theme_override_styles/") {
            if policy.scrollbars.forbid_inline_scrollbar_override && !theme_allowed {
                diagnostics.push(issue(
                    &source.path,
                    *line,
                    1,
                    SCROLLBAR_STYLE,
                    &node.name,
                    "inline scrollbar theme_override_styles in scene",
                    "define scrollbar styles in an allowed shared Theme file",
                ));
            }
            if let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_scrollbar_stylebox(
                    policy,
                    is_vertical,
                    &style,
                    Loc {
                        line: style.line,
                        ..loc
                    },
                    diagnostics,
                );
            }
        }
    }
}

fn check_scene_scroll_container_node(
    source: &Source,
    node: &SceneNode,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_scrollbar || !policy.scrollbars.require_follow_focus {
        return;
    }
    let has_follow_focus = node
        .props
        .iter()
        .any(|(k, v, _)| k == "follow_focus" && v.trim() == "true");
    if !has_follow_focus {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            SCROLLBAR_STYLE,
            &node.name,
            "ScrollContainer is missing follow_focus = true",
            "enable follow_focus = true for keyboard/gamepad navigation",
        ));
    }
}

fn check_scene_progress_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_progress {
        return;
    }
    if !policy.progress_bars.allowed_components.is_empty()
        && BUILTIN_PROGRESS_CLASSES.contains(&cls)
        && !is_allowed_component(
            &source.path,
            cls,
            &policy.progress_bars.allowed_components,
            hierarchy,
        )
    {
        diagnostics.push(issue(
            &source.path,
            node.line,
            1,
            PROGRESS_STYLE,
            &node.name,
            &format!("raw {cls} node outside allowed progress bar components"),
            "use a configured reusable progress bar component",
        ));
    }
    for (key, value, line) in &node.props {
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: &node.name,
        };
        if key == "custom_minimum_size"
            && let Some((_, h)) = parse_scene_vec2(value)
        {
            check_progress_height(policy, h, loc, diagnostics);
        } else if key.starts_with("theme_override_styles/")
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some(res) = parsed.sub_resources.get(&sub_id)
        {
            let style = build_stylebox(
                &res.res_type,
                res.line,
                &res.props,
                &parsed.ext_paths,
                hierarchy,
            );
            check_progress_stylebox(
                policy,
                &style,
                Loc {
                    line: style.line,
                    ..loc
                },
                diagnostics,
            );
        }
    }
}

fn check_scene_label_badge_node(
    source: &Source,
    parsed: &ParsedScene,
    node: &SceneNode,
    cls: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_badge {
        return;
    }
    let normal_prop = node
        .props
        .iter()
        .find(|(k, _, _)| k == "theme_override_styles/normal");
    let Some((_, value, line)) = normal_prop else {
        return;
    };
    if !policy.badges.allowed_components.is_empty()
        && !is_allowed_component(
            &source.path,
            cls,
            &policy.badges.allowed_components,
            hierarchy,
        )
    {
        diagnostics.push(issue(
            &source.path,
            *line,
            1,
            BADGE_STYLE,
            &node.name,
            "inline Label badge StyleBox outside allowed badge components",
            "use a configured reusable badge component",
        ));
    }
    if let Some(sub_id) = parse_sub_resource_id(value)
        && let Some(res) = parsed.sub_resources.get(&sub_id)
    {
        let style = build_stylebox(
            &res.res_type,
            res.line,
            &res.props,
            &parsed.ext_paths,
            hierarchy,
        );
        check_badge_stylebox(
            policy,
            &style,
            Loc {
                path: &source.path,
                line: style.line,
                column: 1,
                item: &node.name,
            },
            diagnostics,
        );
    }
    if policy.badges.require_single_line
        && let Some((_, wrap_val, wrap_line)) =
            node.props.iter().find(|(k, _, _)| k == "autowrap_mode")
        && parse_number(wrap_val).is_some_and(|mode| mode > EPS)
    {
        diagnostics.push(issue(
            &source.path,
            *wrap_line,
            1,
            BADGE_STYLE,
            &node.name,
            "badge Label enables multi-line autowrap_mode",
            "keep badges single-line (autowrap_mode = AUTOWRAP_OFF)",
        ));
    }
}

fn check_scene_toggle_node(
    source: &Source,
    cls: &str,
    loc: Loc<'_>,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_toggle {
        return;
    }
    if is_allowed_component(
        &source.path,
        cls,
        &policy.toggles.allowed_components,
        hierarchy,
    ) {
        return;
    }
    if policy.toggles.forbid_raw_check_controls && BUILTIN_CHECK_CLASSES.contains(&cls) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            TOGGLE_REUSABLE,
            loc.item,
            &format!("raw {cls} control outside reusable toggle components"),
            "use a reusable toggle/switch component",
        ));
    } else if !policy.toggles.allowed_components.is_empty() && BUILTIN_TAB_CLASSES.contains(&cls) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            TOGGLE_REUSABLE,
            loc.item,
            &format!("raw {cls} control outside reusable tab components"),
            "use a configured reusable tab component",
        ));
    }
}

fn check_scene_root_resource(
    source: &Source,
    parsed: &ParsedScene,
    root_res: &SceneResource,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if root_res.res_type == "Theme" {
        check_theme_resource(source, parsed, root_res, policy, hierarchy, diagnostics);
        return;
    }
    if policy.check_panel
        && hierarchy.is_stylebox_class(&root_res.res_type)
        && source.path.to_ascii_lowercase().contains("panel")
    {
        let style = build_stylebox(
            &root_res.res_type,
            root_res.line,
            &root_res.props,
            &parsed.ext_paths,
            hierarchy,
        );
        check_panel_stylebox(
            policy,
            &style,
            Loc {
                path: &source.path,
                line: style.line,
                column: 1,
                item: &style.class_name,
            },
            diagnostics,
        );
    }
}

fn check_theme_resource(
    source: &Source,
    parsed: &ParsedScene,
    root_res: &SceneResource,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut input_normal = BTreeSet::new();
    let mut input_focus = BTreeSet::new();
    let mut slider_track = BTreeSet::new();
    let mut slider_focus = BTreeSet::new();
    for (key, value, line) in &root_res.props {
        let Some((cls, rest)) = key.split_once('/') else {
            continue;
        };
        let Some(style_key) = rest.strip_prefix("styles/") else {
            continue;
        };
        if BUILTIN_INPUT_CLASSES.contains(&cls) {
            if style_key == "normal" {
                input_normal.insert(cls);
            } else if style_key == "focus" {
                input_focus.insert(cls);
            }
        } else if BUILTIN_SLIDER_CLASSES.contains(&cls) {
            if matches!(style_key, "slider" | "grabber_area") {
                slider_track.insert(cls);
            } else if style_key == "focus" {
                slider_focus.insert(cls);
            }
        }
        let Some(sub_id) = parse_sub_resource_id(value) else {
            continue;
        };
        let Some(res) = parsed.sub_resources.get(&sub_id) else {
            continue;
        };
        let style = build_stylebox(
            &res.res_type,
            res.line,
            &res.props,
            &parsed.ext_paths,
            hierarchy,
        );
        let loc = Loc {
            path: &source.path,
            line: style.line,
            column: 1,
            item: key,
        };
        dispatch_theme_stylebox(
            source,
            cls,
            style_key,
            &style,
            *line,
            loc,
            policy,
            diagnostics,
        );
    }
    if policy.check_input && policy.inputs.require_focus_style {
        for cls in input_normal.difference(&input_focus) {
            diagnostics.push(issue(
                &source.path,
                root_res.line,
                1,
                INPUT_STYLE,
                cls,
                &format!("Theme styles {cls}/styles/normal without {cls}/styles/focus"),
                "define a visible focus StyleBox in Theme",
            ));
        }
    }
    if policy.check_slider && policy.sliders.require_focus_style {
        for cls in slider_track.difference(&slider_focus) {
            diagnostics.push(issue(
                &source.path,
                root_res.line,
                1,
                SLIDER_STYLE,
                cls,
                &format!("Theme styles {cls} track without {cls}/styles/focus"),
                "define a visible focus StyleBox in Theme",
            ));
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Theme stylebox dispatcher routes resolved Theme entries without allocating"
)]
fn dispatch_theme_stylebox(
    source: &Source,
    cls: &str,
    style_key: &str,
    style: &ObservedStyleBox,
    prop_line: usize,
    loc: Loc<'_>,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if matches!(cls, "Panel" | "PanelContainer") && style_key == "panel" {
        check_panel_stylebox(policy, style, loc, diagnostics);
    } else if BUILTIN_INPUT_CLASSES.contains(&cls) {
        check_input_stylebox(policy, style_key, style, loc, diagnostics);
    } else if BUILTIN_SLIDER_CLASSES.contains(&cls) {
        check_slider_stylebox(policy, style_key, style, loc, diagnostics);
    } else if BUILTIN_SEPARATOR_CLASSES.contains(&cls) && style_key == "separator" {
        check_separator_stylebox(policy, style, loc, diagnostics);
    } else if BUILTIN_SCROLLBAR_CLASSES.contains(&cls) {
        if policy.check_scrollbar
            && policy.scrollbars.forbid_inline_scrollbar_override
            && !is_allowed_scrollbar_theme_file(&source.path, policy)
        {
            diagnostics.push(issue(
                &source.path,
                prop_line,
                1,
                SCROLLBAR_STYLE,
                loc.item,
                "scrollbar Theme style override outside allowed_theme_files",
                "define scrollbar styles inside an allowed shared Theme file",
            ));
        }
        check_scrollbar_stylebox(policy, cls != "HScrollBar", style, loc, diagnostics);
    } else if BUILTIN_PROGRESS_CLASSES.contains(&cls) {
        check_progress_stylebox(policy, style, loc, diagnostics);
    }
}
