use super::{
    contrast::{
        ContrastCheck, INTERACTIVE_STATES, ResolvedContrastPolicy, check_pair,
        font_color_key_for_state, is_font_color_key, is_interactive_style_state, resolve_button_fg,
    },
    eval::parse_number,
};
use crate::{
    features::architecture::helpers::ui::{
        hierarchy::ClassHierarchy,
        oklch::{Rgba, parse_scene_color},
    },
    shared::models::{Diagnostic, Source},
};
use std::collections::{BTreeMap, BTreeSet};

type SceneProp = (String, String, usize);

struct StyleBoxFill {
    bg_color: Option<(Rgba, usize)>,
    draw_center: bool,
}

struct LabelSettingsInfo {
    font_color: Option<(Rgba, usize)>,
    font_size: Option<f64>,
}

struct ThemeSection {
    props: Vec<SceneProp>,
}

struct SceneNode {
    name: String,
    node_type: Option<String>,
    parent: Option<String>,
    props: Vec<SceneProp>,
}

struct ParsedContrastScene {
    ext_paths: BTreeMap<String, String>,
    styleboxes: BTreeMap<String, StyleBoxFill>,
    label_settings: BTreeMap<String, LabelSettingsInfo>,
    themes: Vec<ThemeSection>,
    nodes: Vec<SceneNode>,
}

#[derive(Clone)]
struct NodeFill {
    state: Option<String>,
    color: Rgba,
}

pub(super) fn check_source(
    source: &Source,
    policy: &ResolvedContrastPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parsed = parse_scene(&source.text);
    for theme in &parsed.themes {
        check_theme(source, theme, &parsed.styleboxes, policy, diagnostics);
    }
    if parsed.nodes.is_empty() {
        return;
    }
    let node_index = build_node_index(&parsed.nodes);
    let buttons_with_label_children = collect_buttons_with_label_children(&parsed, hierarchy);
    for (idx, node) in parsed.nodes.iter().enumerate() {
        let Some(cls) = resolved_node_class(node, &parsed.ext_paths, hierarchy) else {
            continue;
        };
        if hierarchy.is_button_class(&cls) {
            let path_key = scene_node_path(node);
            let has_child_labels = buttons_with_label_children.contains(&path_key);
            check_button_node(
                source,
                node,
                &parsed,
                &node_index,
                has_child_labels,
                policy,
                diagnostics,
            );
        } else if hierarchy.inherits_any(&cls, &["Label", "RichTextLabel"]) {
            check_label_node(source, idx, node, &parsed, &node_index, policy, diagnostics);
        }
    }
}

fn check_button_node(
    source: &Source,
    node: &SceneNode,
    parsed: &ParsedContrastScene,
    node_index: &BTreeMap<String, usize>,
    has_child_labels: bool,
    policy: &ResolvedContrastPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let fills = extract_button_fills(node, &parsed.styleboxes);
    if fills.is_empty() {
        return;
    }
    let fg_colors = extract_node_font_colors(node, &parsed.label_settings);
    let font_size = extract_node_font_size(node, &parsed.label_settings);
    let empty_text = node
        .props
        .iter()
        .any(|(k, v, _)| k == "text" && v.trim() == "\"\"");
    let allow_default = !has_child_labels && !empty_text;
    let backdrop = nearest_opaque_ancestor_bg(node.parent.as_deref(), parsed, node_index);

    for state in INTERACTIVE_STATES {
        let Some(&(bg, bg_line)) = fills.get(state) else {
            continue;
        };
        let Some((fg, fg_loc)) =
            resolve_button_fg(state, &fg_colors, policy.default_foreground, allow_default)
        else {
            continue;
        };
        let line = fg_loc.map_or(bg_line, |(l, _)| l);
        let item = format!("{}.{}", node.name, font_color_key_for_state(state));
        check_pair(
            policy,
            ContrastCheck {
                path: &source.path,
                line,
                column: 1,
                item: &item,
                state: Some(state),
                fg,
                bg,
                backdrop,
                font_size,
            },
            diagnostics,
        );
    }
}

fn check_label_node(
    source: &Source,
    _idx: usize,
    node: &SceneNode,
    parsed: &ParsedContrastScene,
    node_index: &BTreeMap<String, usize>,
    policy: &ResolvedContrastPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let fg_colors = extract_node_font_colors(node, &parsed.label_settings);
    let explicit_fg = fg_colors
        .get("font_color")
        .or_else(|| fg_colors.get("default_color"))
        .copied();
    let Some((fg, line, _)) = explicit_fg else {
        return;
    };
    let font_size = extract_node_font_size(node, &parsed.label_settings);
    let Some((ancestor_fills, outer_backdrop)) =
        find_nearest_ancestor_fills(node.parent.as_deref(), parsed, node_index)
    else {
        return;
    };
    for fill in ancestor_fills {
        let item = format!("{}.font_color", node.name);
        check_pair(
            policy,
            ContrastCheck {
                path: &source.path,
                line,
                column: 1,
                item: &item,
                state: fill.state.as_deref(),
                fg,
                bg: fill.color,
                backdrop: outer_backdrop,
                font_size,
            },
            diagnostics,
        );
    }
}

fn check_theme(
    source: &Source,
    theme: &ThemeSection,
    styleboxes: &BTreeMap<String, StyleBoxFill>,
    policy: &ResolvedContrastPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut default_font_size = None;
    let mut styles_by_type: BTreeMap<String, BTreeMap<String, (Rgba, usize)>> = BTreeMap::new();
    let mut colors_by_type: BTreeMap<String, BTreeMap<String, (Rgba, usize, usize)>> =
        BTreeMap::new();
    let mut sizes_by_type: BTreeMap<String, f64> = BTreeMap::new();

    for (key, value, line) in &theme.props {
        if key == "default_font_size" {
            default_font_size = parse_number(value);
            continue;
        }
        let Some((ctrl_type, rest)) = key.split_once('/') else {
            continue;
        };
        if let Some(state) = rest.strip_prefix("styles/")
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some((bg, _)) = resolve_stylebox_fill(styleboxes, &sub_id)
        {
            styles_by_type
                .entry(ctrl_type.to_owned())
                .or_default()
                .insert(state.to_owned(), (bg, *line));
        } else if let Some(color_key) = rest.strip_prefix("colors/")
            && is_font_color_key(color_key)
            && let Some(rgba) = parse_scene_color(value)
        {
            colors_by_type
                .entry(ctrl_type.to_owned())
                .or_default()
                .insert(color_key.to_owned(), (rgba, *line, 1));
        } else if matches!(rest, "font_sizes/font_size" | "font_sizes/normal_font_size")
            && let Some(sz) = parse_number(value)
        {
            sizes_by_type.insert(ctrl_type.to_owned(), sz);
        }
    }

    for (ctrl_type, styles) in &styles_by_type {
        let Some(colors) = colors_by_type.get(ctrl_type) else {
            continue;
        };
        let font_size = sizes_by_type.get(ctrl_type).copied().or(default_font_size);
        for (state, &(bg, bg_line)) in styles {
            if !is_interactive_style_state(state) && state != "panel" {
                continue;
            }
            let fg_res = if state == "panel" {
                colors
                    .get("font_color")
                    .or_else(|| colors.get("default_color"))
                    .map(|&(c, l, col)| (c, Some((l, col))))
            } else {
                resolve_button_fg(state, colors, None, false)
            };
            let Some((fg, fg_loc)) = fg_res else {
                continue;
            };
            let line = fg_loc.map_or(bg_line, |(l, _)| l);
            let item = format!("{ctrl_type}/styles/{state}");
            check_pair(
                policy,
                ContrastCheck {
                    path: &source.path,
                    line,
                    column: 1,
                    item: &item,
                    state: if state == "panel" { None } else { Some(state) },
                    fg,
                    bg,
                    backdrop: None,
                    font_size,
                },
                diagnostics,
            );
        }
    }
}

fn find_nearest_ancestor_fills<'a>(
    mut parent_path: Option<&'a str>,
    parsed: &'a ParsedContrastScene,
    node_index: &BTreeMap<String, usize>,
) -> Option<(Vec<NodeFill>, Option<Rgba>)> {
    let mut visited = BTreeSet::new();
    while let Some(path) = parent_path {
        if !visited.insert(path) {
            break;
        }
        let &idx = node_index.get(path)?;
        let ancestor = &parsed.nodes[idx];
        let fills = extract_ancestor_node_fills(ancestor, &parsed.styleboxes);
        if !fills.is_empty() {
            let outer = nearest_opaque_ancestor_bg(ancestor.parent.as_deref(), parsed, node_index);
            return Some((fills, outer));
        }
        parent_path = ancestor.parent.as_deref();
    }
    None
}

fn nearest_opaque_ancestor_bg<'a>(
    mut parent_path: Option<&'a str>,
    parsed: &'a ParsedContrastScene,
    node_index: &BTreeMap<String, usize>,
) -> Option<Rgba> {
    let mut visited = BTreeSet::new();
    while let Some(path) = parent_path {
        if !visited.insert(path) {
            break;
        }
        let Some(&idx) = node_index.get(path) else {
            break;
        };
        let ancestor = &parsed.nodes[idx];
        let fills = extract_ancestor_node_fills(ancestor, &parsed.styleboxes);
        if let Some(opaque) = fills
            .into_iter()
            .find(|f| f.state.as_deref().is_none_or(|s| s == "normal") && f.color.a >= 1.0 - 1e-4)
        {
            return Some(opaque.color);
        }
        parent_path = ancestor.parent.as_deref();
    }
    None
}

fn extract_ancestor_node_fills(
    node: &SceneNode,
    styleboxes: &BTreeMap<String, StyleBoxFill>,
) -> Vec<NodeFill> {
    let mut out = Vec::new();
    for (key, value, _) in &node.props {
        if key == "color"
            && node.node_type.as_deref() == Some("ColorRect")
            && let Some(rgba) = parse_scene_color(value)
            && rgba.a > 1e-4
        {
            out.push(NodeFill {
                state: None,
                color: rgba,
            });
        } else if key == "theme_override_styles/panel"
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some((rgba, _)) = resolve_stylebox_fill(styleboxes, &sub_id)
        {
            out.push(NodeFill {
                state: None,
                color: rgba,
            });
        } else if let Some(state) = key.strip_prefix("theme_override_styles/")
            && is_interactive_style_state(state)
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some((rgba, _)) = resolve_stylebox_fill(styleboxes, &sub_id)
        {
            out.push(NodeFill {
                state: Some(state.to_owned()),
                color: rgba,
            });
        }
    }
    out
}

fn extract_button_fills(
    node: &SceneNode,
    styleboxes: &BTreeMap<String, StyleBoxFill>,
) -> BTreeMap<String, (Rgba, usize)> {
    let mut fills = BTreeMap::new();
    for (key, value, line) in &node.props {
        let Some(state) = key.strip_prefix("theme_override_styles/") else {
            continue;
        };
        if !is_interactive_style_state(state) {
            continue;
        }
        let Some(sub_id) = parse_sub_resource_id(value) else {
            continue;
        };
        if let Some((rgba, _)) = resolve_stylebox_fill(styleboxes, &sub_id) {
            fills.insert(state.to_owned(), (rgba, *line));
        }
    }
    fills
}

fn extract_node_font_colors(
    node: &SceneNode,
    label_settings: &BTreeMap<String, LabelSettingsInfo>,
) -> BTreeMap<String, (Rgba, usize, usize)> {
    let mut out = BTreeMap::new();
    for (key, value, line) in &node.props {
        if let Some(color_key) = key.strip_prefix("theme_override_colors/")
            && is_font_color_key(color_key)
            && let Some(rgba) = parse_scene_color(value)
        {
            out.insert(color_key.to_owned(), (rgba, *line, 1));
        } else if key == "label_settings"
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some(settings) = label_settings.get(&sub_id)
            && let Some((rgba, _)) = settings.font_color
        {
            out.entry("font_color".to_owned())
                .or_insert((rgba, *line, 1));
        }
    }
    out
}

fn extract_node_font_size(
    node: &SceneNode,
    label_settings: &BTreeMap<String, LabelSettingsInfo>,
) -> Option<f64> {
    for (key, value, _) in &node.props {
        if matches!(
            key.as_str(),
            "theme_override_font_sizes/font_size" | "theme_override_font_sizes/normal_font_size"
        ) && let Some(sz) = parse_number(value)
        {
            return Some(sz);
        }
    }
    for (key, value, _) in &node.props {
        if key == "label_settings"
            && let Some(sub_id) = parse_sub_resource_id(value)
            && let Some(settings) = label_settings.get(&sub_id)
            && let Some(sz) = settings.font_size
        {
            return Some(sz);
        }
    }
    None
}

fn resolve_stylebox_fill(
    styleboxes: &BTreeMap<String, StyleBoxFill>,
    sub_id: &str,
) -> Option<(Rgba, usize)> {
    let sb = styleboxes.get(sub_id)?;
    if !sb.draw_center {
        return None;
    }
    let (rgba, line) = sb.bg_color?;
    (rgba.a > 1e-4).then_some((rgba, line))
}

fn collect_buttons_with_label_children(
    parsed: &ParsedContrastScene,
    hierarchy: &ClassHierarchy,
) -> BTreeSet<String> {
    let node_index = build_node_index(&parsed.nodes);
    let mut result = BTreeSet::new();
    for node in &parsed.nodes {
        let Some(cls) = resolved_node_class(node, &parsed.ext_paths, hierarchy) else {
            continue;
        };
        if !hierarchy.inherits_any(&cls, &["Label", "RichTextLabel"]) {
            continue;
        }
        let mut cursor = node.parent.as_deref();
        let mut visited = BTreeSet::new();
        while let Some(path) = cursor {
            if !visited.insert(path) {
                break;
            }
            let Some(&idx) = node_index.get(path) else {
                break;
            };
            let ancestor = &parsed.nodes[idx];
            if resolved_node_class(ancestor, &parsed.ext_paths, hierarchy)
                .as_deref()
                .is_some_and(|c| hierarchy.is_button_class(c))
            {
                result.insert(path.to_owned());
                break;
            }
            cursor = ancestor.parent.as_deref();
        }
    }
    result
}

fn build_node_index(nodes: &[SceneNode]) -> BTreeMap<String, usize> {
    nodes
        .iter()
        .enumerate()
        .map(|(idx, node)| (scene_node_path(node), idx))
        .collect()
}

fn scene_node_path(node: &SceneNode) -> String {
    match node.parent.as_deref() {
        None => ".".to_owned(),
        Some(".") => node.name.clone(),
        Some(parent) => format!("{parent}/{}", node.name),
    }
}

fn resolved_node_class(
    node: &SceneNode,
    ext_paths: &BTreeMap<String, String>,
    hierarchy: &ClassHierarchy,
) -> Option<String> {
    if let Some((_, value, _)) = node.props.iter().find(|(k, _, _)| k == "script")
        && let Some(ext_id) = parse_ext_resource_id(value)
        && let Some(res_path) = ext_paths.get(&ext_id)
        && let Some(cls) = hierarchy.class_for_res_path(res_path)
    {
        return Some(cls.to_owned());
    }
    node.node_type.clone()
}

enum RawSectionKind {
    SubResource {
        id: String,
        res_type: String,
    },
    RootResource {
        res_type: String,
    },
    Node {
        name: String,
        node_type: Option<String>,
        parent: Option<String>,
    },
    Other,
}

struct RawSection {
    kind: RawSectionKind,
    props: Vec<SceneProp>,
}

fn parse_scene(text: &str) -> ParsedContrastScene {
    let mut ext_paths = BTreeMap::new();
    let mut root_res_type = String::new();
    let mut sections: Vec<RawSection> = Vec::new();
    let mut current: Option<RawSection> = None;

    for (index, raw_line) in text.lines().enumerate() {
        let line_no = index + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if let Some(sec) = current.take() {
                sections.push(sec);
            }
            current = parse_header(trimmed, &mut root_res_type, &mut ext_paths);
            continue;
        }
        if let Some(sec) = current.as_mut()
            && let Some((key, value)) = trimmed.split_once('=')
        {
            sec.props
                .push((key.trim().to_owned(), value.trim().to_owned(), line_no));
        }
    }
    if let Some(sec) = current {
        sections.push(sec);
    }
    assemble_scene(ext_paths, sections)
}

fn parse_header(
    trimmed: &str,
    root_res_type: &mut String,
    ext_paths: &mut BTreeMap<String, String>,
) -> Option<RawSection> {
    if trimmed.starts_with("[gd_resource ") {
        *root_res_type = header_attr(trimmed, "type").unwrap_or_default();
        return None;
    }
    if trimmed.starts_with("[ext_resource ") {
        if let (Some(id), Some(path)) = (header_attr(trimmed, "id"), header_attr(trimmed, "path")) {
            ext_paths.insert(id, path);
        }
        return None;
    }
    let kind = if trimmed.starts_with("[sub_resource ") {
        RawSectionKind::SubResource {
            id: header_attr(trimmed, "id").unwrap_or_default(),
            res_type: header_attr(trimmed, "type").unwrap_or_default(),
        }
    } else if trimmed == "[resource]" {
        RawSectionKind::RootResource {
            res_type: root_res_type.clone(),
        }
    } else if trimmed.starts_with("[node ") {
        RawSectionKind::Node {
            name: header_attr(trimmed, "name").unwrap_or_default(),
            node_type: header_attr(trimmed, "type"),
            parent: header_attr(trimmed, "parent"),
        }
    } else {
        RawSectionKind::Other
    };
    Some(RawSection {
        kind,
        props: Vec::new(),
    })
}

fn assemble_scene(
    ext_paths: BTreeMap<String, String>,
    sections: Vec<RawSection>,
) -> ParsedContrastScene {
    let mut styleboxes = BTreeMap::new();
    let mut label_settings = BTreeMap::new();
    let mut themes = Vec::new();
    let mut nodes = Vec::new();
    for sec in sections {
        match sec.kind {
            RawSectionKind::SubResource { id, res_type } => {
                if res_type == "Theme" {
                    themes.push(ThemeSection { props: sec.props });
                } else if res_type == "LabelSettings" {
                    label_settings.insert(id, parse_label_settings(&sec.props));
                } else if res_type.starts_with("StyleBox") || has_bg_prop(&sec.props) {
                    styleboxes.insert(id, parse_stylebox_fill(&sec.props));
                }
            }
            RawSectionKind::RootResource { res_type } if res_type == "Theme" => {
                themes.push(ThemeSection { props: sec.props });
            }
            RawSectionKind::Node {
                name,
                node_type,
                parent,
            } => nodes.push(SceneNode {
                name,
                node_type,
                parent,
                props: sec.props,
            }),
            RawSectionKind::RootResource { .. } | RawSectionKind::Other => {}
        }
    }
    ParsedContrastScene {
        ext_paths,
        styleboxes,
        label_settings,
        themes,
        nodes,
    }
}

fn has_bg_prop(props: &[SceneProp]) -> bool {
    props
        .iter()
        .any(|(k, _, _)| k == "bg_color" || k == "color")
}

fn parse_stylebox_fill(props: &[SceneProp]) -> StyleBoxFill {
    let mut bg_color = None;
    let mut draw_center = true;
    for (key, value, line) in props {
        if key == "draw_center" {
            draw_center = value.trim() != "false";
        } else if (key == "bg_color" || key == "color")
            && let Some(rgba) = parse_scene_color(value)
        {
            bg_color = Some((rgba, *line));
        }
    }
    StyleBoxFill {
        bg_color,
        draw_center,
    }
}

fn parse_label_settings(props: &[SceneProp]) -> LabelSettingsInfo {
    let mut font_color = None;
    let mut font_size = None;
    for (key, value, line) in props {
        if key == "font_color"
            && let Some(rgba) = parse_scene_color(value)
        {
            font_color = Some((rgba, *line));
        } else if key == "font_size" {
            font_size = parse_number(value);
        }
    }
    LabelSettingsInfo {
        font_color,
        font_size,
    }
}

fn header_attr(header: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let (_, rest) = header.split_once(&needle)?;
    let (val, _) = rest.split_once('"')?;
    Some(val.to_owned())
}

fn parse_sub_resource_id(value: &str) -> Option<String> {
    let inner = value
        .trim()
        .strip_prefix("SubResource(")?
        .strip_suffix(')')?
        .trim();
    Some(inner.trim_matches(['"', '\'']).to_owned())
}

fn parse_ext_resource_id(value: &str) -> Option<String> {
    let inner = value
        .trim()
        .strip_prefix("ExtResource(")?
        .strip_suffix(')')?
        .trim();
    Some(inner.trim_matches(['"', '\'']).to_owned())
}
