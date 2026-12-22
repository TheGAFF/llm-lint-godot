use super::checks::{
    EPS, FileUiPolicy, Loc, ObservedStyleBox, contains_num, fmt_list, fmt_num, fmt_opt,
    fmt_padding_spec, side_matches,
};
use crate::{
    features::configuration::helpers::{rules, ui::PANEL_STYLE},
    shared::{helpers::issue, models::Diagnostic},
};

pub(super) fn check_panel_stylebox(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_panel || style.class_name != "StyleBoxFlat" {
        return;
    }
    check_panel_borders(policy, style, loc, diagnostics);
    check_panel_corners(policy, style, loc, diagnostics);
    check_panel_padding(policy, style, loc, diagnostics);
    check_panel_shadows(policy, style, loc, diagnostics);
}

pub(super) fn check_inline_panel_override(
    policy: &FileUiPolicy,
    path: &str,
    self_class: &str,
    arg_expr: &str,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_panel || !policy.panels.forbid_inline_stylebox_override {
        return;
    }
    if is_allowed_panel_helper(path, self_class, arg_expr, &policy.panels.allowed_helpers) {
        return;
    }
    diagnostics.push(issue(
        loc.path,
        loc.line,
        loc.column,
        PANEL_STYLE,
        loc.item,
        "inline panel StyleBox override outside an allowed panel helper",
        "use a configured panel style helper or shared Theme preset",
    ));
}

fn is_allowed_panel_helper(
    path: &str,
    self_class: &str,
    arg_expr: &str,
    allowed: &[String],
) -> bool {
    allowed.iter().any(|entry| {
        rules::matches(entry, path)
            || (!self_class.is_empty() && entry == self_class)
            || (!arg_expr.is_empty() && arg_expr.contains(entry.as_str()))
    })
}

fn check_panel_borders(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !style.border_widths.iter().any(Option::is_some) {
        return;
    }
    let sides = style.border_widths.map(|v| v.unwrap_or(0.0));
    if policy.panels.uniform_border && sides.iter().any(|&v| (v - sides[0]).abs() > EPS) {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "border_width",
            &format!(
                "asymmetric panel border L={} R={} T={} B={}",
                fmt_num(sides[0]),
                fmt_num(sides[1]),
                fmt_num(sides[2]),
                fmt_num(sides[3])
            ),
            "uniform border width across all four sides",
        ));
    }
    let allowed = &policy.panels.allowed_border_widths;
    if !allowed.is_empty()
        && let Some(width) = style
            .border_widths
            .into_iter()
            .flatten()
            .find(|&w| !contains_num(allowed, w))
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "border_width",
            &format!("panel border width {}px", fmt_num(width)),
            &format!("one of {}px", fmt_list(allowed)),
        ));
    }
}

fn check_panel_corners(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let max_r = style
        .corner_radii
        .iter()
        .flatten()
        .copied()
        .fold(0.0_f64, f64::max);
    if max_r >= policy.panels.pill_radius_threshold - EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "corner_radius",
            &format!("pill-style panel corner radius {}px", fmt_num(max_r)),
            &format!(
                "at most {}px (below pill threshold {}px)",
                fmt_num(policy.panels.max_corner_radius),
                fmt_num(policy.panels.pill_radius_threshold)
            ),
        ));
    } else if max_r > policy.panels.max_corner_radius + EPS {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "corner_radius",
            &format!("panel corner radius {}px", fmt_num(max_r)),
            &format!("at most {}px", fmt_num(policy.panels.max_corner_radius)),
        ));
    }
    if let Some(allowed) = &policy.panels.allowed_corner_details
        && !allowed.is_empty()
        && let Some(detail) = style.corner_detail
        && !contains_num(allowed, detail)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "corner_detail",
            &format!("panel corner_detail {}", fmt_num(detail)),
            &format!("one of {}", fmt_list(allowed)),
        ));
    }
}

fn check_panel_padding(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if policy.panels.allowed_paddings.is_empty() {
        return;
    }
    let margins = style
        .content_margins
        .map(|side| side.filter(|v| (*v + 1.0).abs() > EPS));
    if margins.iter().all(Option::is_none) {
        return;
    }
    let [left, right, top, bottom] = margins;
    let matched = policy.panels.allowed_paddings.iter().any(|spec| {
        let (al, ar, at, ab) = spec.as_sides();
        side_matches(left, al)
            && side_matches(right, ar)
            && side_matches(top, at)
            && side_matches(bottom, ab)
    });
    if !matched {
        let actual = format!(
            "panel padding L={} R={} T={} B={}",
            fmt_opt(left),
            fmt_opt(right),
            fmt_opt(top),
            fmt_opt(bottom)
        );
        let expected = policy
            .panels
            .allowed_paddings
            .iter()
            .map(|spec| fmt_padding_spec(*spec))
            .collect::<Vec<_>>()
            .join(", ");
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "content_margin",
            &actual,
            &format!("configured panel padding ({expected})"),
        ));
    }
}

fn check_panel_shadows(
    policy: &FileUiPolicy,
    style: &ObservedStyleBox,
    loc: Loc<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(allowed) = &policy.panels.allowed_shadow_sizes else {
        return;
    };
    if allowed.is_empty() {
        return;
    }
    if let Some(size) = style.shadow_size
        && !contains_num(allowed, size)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "shadow_size",
            &format!("panel shadow_size {}px", fmt_num(size)),
            &format!("one of {}px", fmt_list(allowed)),
        ));
    }
    if let Some((ox, oy)) = style.shadow_offset
        && (ox.abs() > EPS || oy.abs() > EPS)
        && allowed.iter().all(|&v| v.abs() <= EPS)
    {
        diagnostics.push(issue(
            loc.path,
            loc.line,
            loc.column,
            PANEL_STYLE,
            "shadow_offset",
            &format!("panel shadow_offset ({}, {})", fmt_num(ox), fmt_num(oy)),
            "no shadow offset when shadow_size is restricted to 0",
        ));
    }
}
