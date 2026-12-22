use super::{
    checks::{
        ButtonColorRole, FileUiPolicy, Loc, ObservedStyleBox, check_button_class_type,
        check_button_color, check_container_margin, check_container_separation,
        check_icon_separation, check_observed_stylebox, check_palette_color, check_size,
    },
    hierarchy::ClassHierarchy,
    oklch::{RecordedButtonFill, parse_scene_color},
};
use crate::{
    features::{
        architecture::helpers::accessibility::eval::parse_number,
        configuration::helpers::ui::BUTTON_REUSABLE,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::features::architecture::helpers) type SceneProp = (String, String, usize);

pub(in crate::features::architecture::helpers) struct SceneResource {
    pub res_type: String,
    pub line: usize,
    pub props: Vec<SceneProp>,
}

struct SceneSection {
    kind: SectionKind,
    line: usize,
    props: Vec<SceneProp>,
}

enum SectionKind {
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

pub(in crate::features::architecture::helpers) struct ParsedScene {
    pub ext_paths: BTreeMap<String, String>,
    pub sub_resources: BTreeMap<String, SceneResource>,
    pub root_resource: Option<SceneResource>,
    pub nodes: Vec<SceneNode>,
}

pub(in crate::features::architecture::helpers) struct SceneNode {
    pub name: String,
    pub node_type: Option<String>,
    pub parent: Option<String>,
    pub line: usize,
    pub props: Vec<SceneProp>,
}

pub(super) fn check_source(
    source: &Source,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parsed = parse_scene(&source.text);
    if policy.check_palette {
        check_scene_palette(source, policy, diagnostics);
    }
    let button_sub_ids = collect_button_sub_ids(&parsed, hierarchy);
    let container_paths = collect_button_parent_paths(&parsed, hierarchy);
    check_nodes(
        source,
        &parsed,
        &container_paths,
        policy,
        hierarchy,
        recorded_fills,
        diagnostics,
    );
    check_button_sub_resources(
        source,
        &parsed,
        &button_sub_ids,
        policy,
        hierarchy,
        recorded_fills,
        diagnostics,
    );
    check_root_resource(
        source,
        &parsed,
        policy,
        hierarchy,
        recorded_fills,
        diagnostics,
    );
}

pub(in crate::features::architecture::helpers) fn parse_scene(text: &str) -> ParsedScene {
    let mut ext_paths = BTreeMap::new();
    let mut root_res_type = String::new();
    let mut sections: Vec<SceneSection> = Vec::new();
    let mut current: Option<SceneSection> = None;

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
            current = parse_section_header(trimmed, line_no, &mut root_res_type, &mut ext_paths);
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
    assemble_parsed_scene(ext_paths, sections)
}

fn parse_section_header(
    trimmed: &str,
    line_no: usize,
    root_res_type: &mut String,
    ext_paths: &mut BTreeMap<String, String>,
) -> Option<SceneSection> {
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
        SectionKind::SubResource {
            id: header_attr(trimmed, "id").unwrap_or_default(),
            res_type: header_attr(trimmed, "type").unwrap_or_default(),
        }
    } else if trimmed == "[resource]" {
        SectionKind::RootResource {
            res_type: root_res_type.clone(),
        }
    } else if trimmed.starts_with("[node ") {
        SectionKind::Node {
            name: header_attr(trimmed, "name").unwrap_or_default(),
            node_type: header_attr(trimmed, "type"),
            parent: header_attr(trimmed, "parent"),
        }
    } else {
        SectionKind::Other
    };
    Some(SceneSection {
        kind,
        line: line_no,
        props: Vec::new(),
    })
}

fn assemble_parsed_scene(
    ext_paths: BTreeMap<String, String>,
    sections: Vec<SceneSection>,
) -> ParsedScene {
    let mut sub_resources = BTreeMap::new();
    let mut root_resource = None;
    let mut nodes = Vec::new();
    for sec in sections {
        match sec.kind {
            SectionKind::SubResource { id, res_type } => {
                sub_resources.insert(
                    id,
                    SceneResource {
                        res_type,
                        line: sec.line,
                        props: sec.props,
                    },
                );
            }
            SectionKind::RootResource { res_type } => {
                root_resource = Some(SceneResource {
                    res_type,
                    line: sec.line,
                    props: sec.props,
                });
            }
            SectionKind::Node {
                name,
                node_type,
                parent,
            } => {
                nodes.push(SceneNode {
                    name,
                    node_type,
                    parent,
                    line: sec.line,
                    props: sec.props,
                });
            }
            SectionKind::Other => {}
        }
    }
    ParsedScene {
        ext_paths,
        sub_resources,
        root_resource,
        nodes,
    }
}

fn check_scene_palette(source: &Source, policy: &FileUiPolicy, diagnostics: &mut Vec<Diagnostic>) {
    for (index, raw_line) in source.text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('[') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let Some(rgba) = parse_scene_color(value.trim()) else {
            continue;
        };
        check_palette_color(
            policy,
            rgba,
            Loc {
                path: &source.path,
                line: index + 1,
                column: 1,
                item: key.trim(),
            },
            diagnostics,
        );
    }
}

fn collect_button_sub_ids(parsed: &ParsedScene, hierarchy: &ClassHierarchy) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for node in &parsed.nodes {
        let resolved = resolved_node_class(node, &parsed.ext_paths, hierarchy);
        if !resolved
            .as_deref()
            .is_some_and(|c| hierarchy.is_button_class(c))
        {
            continue;
        }
        for (key, value, _) in &node.props {
            if key.starts_with("theme_override_styles/")
                && let Some(sub_id) = parse_sub_resource_id(value)
            {
                ids.insert(sub_id);
            }
        }
    }
    if let Some(root_res) = &parsed.root_resource
        && root_res.res_type == "Theme"
    {
        for (key, value, _) in &root_res.props {
            if is_theme_button_style_key(key)
                && let Some(sub_id) = parse_sub_resource_id(value)
            {
                ids.insert(sub_id);
            }
        }
    }
    ids
}

fn collect_button_parent_paths(
    parsed: &ParsedScene,
    hierarchy: &ClassHierarchy,
) -> BTreeSet<String> {
    let mut parents = BTreeSet::new();
    for node in &parsed.nodes {
        let resolved = resolved_node_class(node, &parsed.ext_paths, hierarchy);
        let is_button = resolved
            .as_deref()
            .is_some_and(|cls| hierarchy.is_button_class(cls));
        if is_button && let Some(parent) = &node.parent {
            parents.insert(parent.clone());
        }
    }
    parents
}

fn check_nodes(
    source: &Source,
    parsed: &ParsedScene,
    button_parents: &BTreeSet<String>,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let scene_is_owner = ClassHierarchy::is_reusable_scene_path(&source.path, &policy.reusable);
    for node in &parsed.nodes {
        let resolved = resolved_node_class(node, &parsed.ext_paths, hierarchy);
        let is_button = resolved
            .as_deref()
            .is_some_and(|cls| hierarchy.is_button_class(cls));
        if is_button {
            check_button_node(
                source,
                node,
                resolved.as_deref().unwrap_or("Button"),
                scene_is_owner,
                policy,
                recorded_fills,
                diagnostics,
            );
            continue;
        }
        let node_path = scene_node_path(node);
        if !button_parents.contains(&node_path) {
            continue;
        }
        if let Some(cls) = resolved.as_deref() {
            check_container_node(source, node, cls, policy, hierarchy, diagnostics);
        }
    }
}

fn check_button_node(
    source: &Source,
    node: &SceneNode,
    class_name: &str,
    scene_is_owner: bool,
    policy: &FileUiPolicy,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let is_root = node.parent.is_none();
    check_button_class_type(
        policy,
        class_name,
        Loc {
            path: &source.path,
            line: node.line,
            column: 1,
            item: &node.name,
        },
        diagnostics,
    );
    let mut inline_style_line = None;
    for (key, value, line) in &node.props {
        if key == "custom_minimum_size"
            && let Some((w, h)) = parse_scene_vec2(value)
        {
            check_size(
                policy,
                Some(w),
                Some(h),
                Loc {
                    path: &source.path,
                    line: *line,
                    column: 1,
                    item: &node.name,
                },
                diagnostics,
            );
        } else if key == "theme_override_constants/h_separation"
            && let Some(sep) = parse_number(value)
        {
            check_icon_separation(
                policy,
                sep,
                Loc {
                    path: &source.path,
                    line: *line,
                    column: 1,
                    item: key,
                },
                diagnostics,
            );
        } else if key.starts_with("theme_override_colors/")
            && let Some(rgba) = parse_scene_color(value)
        {
            check_button_color(
                policy,
                ButtonColorRole::Font,
                rgba,
                Loc {
                    path: &source.path,
                    line: *line,
                    column: 1,
                    item: key,
                },
                recorded_fills,
                diagnostics,
            );
        } else if key.starts_with("theme_override_styles/") && inline_style_line.is_none() {
            inline_style_line = Some(*line);
        }
    }
    check_scene_button_reusable(
        source,
        node,
        is_root,
        scene_is_owner,
        inline_style_line,
        policy,
        diagnostics,
    );
}

fn check_scene_button_reusable(
    source: &Source,
    node: &SceneNode,
    is_root: bool,
    scene_is_owner: bool,
    inline_style_line: Option<usize>,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_reusable || scene_is_owner {
        return;
    }
    if is_root && policy.reusable.allow_button_root_scenes {
        return;
    }
    if let Some(style_line) = inline_style_line
        && policy.reusable.forbid_inline_stylebox_override
    {
        diagnostics.push(issue(
            &source.path,
            style_line,
            1,
            BUTTON_REUSABLE,
            &node.name,
            "inline button theme_override_styles in scene",
            "instance a reusable button scene/component or inherit from a shared Theme",
        ));
    }
}

fn check_container_node(
    source: &Source,
    node: &SceneNode,
    class_name: &str,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let is_sep = hierarchy.is_separation_container(class_name);
    let is_margin = hierarchy.is_margin_container(class_name);
    for (key, value, line) in &node.props {
        let Some(num) = parse_number(value) else {
            continue;
        };
        let loc = Loc {
            path: &source.path,
            line: *line,
            column: 1,
            item: key,
        };
        if is_sep
            && matches!(
                key.as_str(),
                "theme_override_constants/separation"
                    | "theme_override_constants/h_separation"
                    | "theme_override_constants/v_separation"
            )
        {
            check_container_separation(policy, num, loc, diagnostics);
        } else if is_margin
            && matches!(
                key.as_str(),
                "theme_override_constants/margin_left"
                    | "theme_override_constants/margin_right"
                    | "theme_override_constants/margin_top"
                    | "theme_override_constants/margin_bottom"
            )
        {
            check_container_margin(policy, num, loc, diagnostics);
        }
    }
}

fn check_button_sub_resources(
    source: &Source,
    parsed: &ParsedScene,
    button_sub_ids: &BTreeSet<String>,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for sub_id in button_sub_ids {
        let Some(res) = parsed.sub_resources.get(sub_id) else {
            continue;
        };
        let style = build_stylebox(
            &res.res_type,
            res.line,
            &res.props,
            &parsed.ext_paths,
            hierarchy,
        );
        check_observed_stylebox(policy, &source.path, &style, recorded_fills, diagnostics);
    }
}

fn check_root_resource(
    source: &Source,
    parsed: &ParsedScene,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(root_res) = &parsed.root_resource else {
        return;
    };
    let res_type = &root_res.res_type;
    let line = &root_res.line;
    let props = &root_res.props;
    if res_type == "Theme" {
        for (key, value, prop_line) in props {
            if is_theme_button_color_key(key)
                && let Some(rgba) = parse_scene_color(value)
            {
                check_button_color(
                    policy,
                    ButtonColorRole::Font,
                    rgba,
                    Loc {
                        path: &source.path,
                        line: *prop_line,
                        column: 1,
                        item: key,
                    },
                    recorded_fills,
                    diagnostics,
                );
            } else if is_theme_button_sep_key(key)
                && let Some(val) = parse_number(value)
            {
                check_icon_separation(
                    policy,
                    val,
                    Loc {
                        path: &source.path,
                        line: *prop_line,
                        column: 1,
                        item: key,
                    },
                    diagnostics,
                );
            }
        }
        return;
    }
    let resolved_class = resolve_resource_class(res_type, props, &parsed.ext_paths, hierarchy);
    let is_custom_button_sb = policy.button_type.custom_types.iter().any(|custom| {
        custom
            .stylebox_classes
            .iter()
            .any(|cls| cls == &resolved_class)
    });
    if is_custom_button_sb
        || (hierarchy.is_stylebox_class(&resolved_class) && source.path.contains("button"))
    {
        let style = build_stylebox(res_type, *line, props, &parsed.ext_paths, hierarchy);
        check_observed_stylebox(policy, &source.path, &style, recorded_fills, diagnostics);
    }
}

pub(in crate::features::architecture::helpers) fn build_stylebox(
    res_type: &str,
    line: usize,
    props: &[(String, String, usize)],
    ext_paths: &BTreeMap<String, String>,
    hierarchy: &ClassHierarchy,
) -> ObservedStyleBox {
    let class_name = resolve_resource_class(res_type, props, ext_paths, hierarchy);
    let is_empty = class_name == "StyleBoxEmpty";
    let mut style = ObservedStyleBox {
        class_name,
        line,
        column: 1,
        is_empty,
        ..ObservedStyleBox::default()
    };
    for (key, value, prop_line) in props {
        match key.as_str() {
            "draw_center" => {
                style.draw_center = match value.trim() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            "bg_color" | "color" => {
                if let Some(rgba) = parse_scene_color(value) {
                    style.bg_color = Some((rgba, *prop_line, 1));
                }
            }
            "border_color" | "rim_color" => {
                if let Some(rgba) = parse_scene_color(value) {
                    style.border_color = Some((rgba, *prop_line, 1));
                }
            }
            "border_width_left" => style.border_widths[0] = parse_number(value),
            "border_width_right" => style.border_widths[1] = parse_number(value),
            "border_width_top" => style.border_widths[2] = parse_number(value),
            "border_width_bottom" => style.border_widths[3] = parse_number(value),
            "corner_radius_top_left" => style.corner_radii[0] = parse_number(value),
            "corner_radius_top_right" => style.corner_radii[1] = parse_number(value),
            "corner_radius_bottom_left" => style.corner_radii[2] = parse_number(value),
            "corner_radius_bottom_right" => style.corner_radii[3] = parse_number(value),
            "corner_detail" => style.corner_detail = parse_number(value),
            "content_margin_left" => style.content_margins[0] = parse_number(value),
            "content_margin_right" => style.content_margins[1] = parse_number(value),
            "content_margin_top" => style.content_margins[2] = parse_number(value),
            "content_margin_bottom" => style.content_margins[3] = parse_number(value),
            "expand_margin_left" => style.expand_margins[0] = parse_number(value),
            "expand_margin_right" => style.expand_margins[1] = parse_number(value),
            "expand_margin_top" => style.expand_margins[2] = parse_number(value),
            "expand_margin_bottom" => style.expand_margins[3] = parse_number(value),
            "shadow_size" => style.shadow_size = parse_number(value),
            "shadow_offset" => style.shadow_offset = parse_scene_vec2(value),
            "thickness" => style.thickness = parse_number(value),
            "vertical" => {
                style.vertical = match value.trim() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    style
}

pub(in crate::features::architecture::helpers) fn resolved_node_class(
    node: &SceneNode,
    ext_paths: &BTreeMap<String, String>,
    hierarchy: &ClassHierarchy,
) -> Option<String> {
    if let Some(script_class) = script_class_from_props(&node.props, ext_paths, hierarchy) {
        return Some(script_class);
    }
    node.node_type.clone()
}

pub(in crate::features::architecture::helpers) fn resolve_resource_class(
    res_type: &str,
    props: &[(String, String, usize)],
    ext_paths: &BTreeMap<String, String>,
    hierarchy: &ClassHierarchy,
) -> String {
    script_class_from_props(props, ext_paths, hierarchy).unwrap_or_else(|| res_type.to_owned())
}

fn script_class_from_props(
    props: &[(String, String, usize)],
    ext_paths: &BTreeMap<String, String>,
    hierarchy: &ClassHierarchy,
) -> Option<String> {
    let (_, value, _) = props.iter().find(|(k, _, _)| k == "script")?;
    let ext_id = parse_ext_resource_id(value)?;
    let res_path = ext_paths.get(&ext_id)?;
    hierarchy.class_for_res_path(res_path).map(str::to_owned)
}

pub(in crate::features::architecture::helpers) fn scene_node_path(node: &SceneNode) -> String {
    match node.parent.as_deref() {
        None => ".".to_owned(),
        Some(".") => node.name.clone(),
        Some(parent) => format!("{parent}/{}", node.name),
    }
}

fn is_theme_button_style_key(key: &str) -> bool {
    let Some((cls, rest)) = key.split_once('/') else {
        return false;
    };
    ClassHierarchy::is_builtin_button(cls) && rest.starts_with("styles/")
}

fn is_theme_button_color_key(key: &str) -> bool {
    let Some((cls, rest)) = key.split_once('/') else {
        return false;
    };
    ClassHierarchy::is_builtin_button(cls) && rest.starts_with("colors/")
}

fn is_theme_button_sep_key(key: &str) -> bool {
    let Some((cls, rest)) = key.split_once('/') else {
        return false;
    };
    ClassHierarchy::is_builtin_button(cls) && rest == "constants/h_separation"
}

fn header_attr(header: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let (_, rest) = header.split_once(&needle)?;
    let (val, _) = rest.split_once('"')?;
    Some(val.to_owned())
}

pub(in crate::features::architecture::helpers) fn parse_sub_resource_id(
    value: &str,
) -> Option<String> {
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

pub(in crate::features::architecture::helpers) fn parse_scene_vec2(
    value: &str,
) -> Option<(f64, f64)> {
    let trimmed = value.trim();
    let inner = trimmed
        .strip_prefix("Vector2(")
        .or_else(|| trimmed.strip_prefix("Vector2i("))?
        .strip_suffix(')')?;
    let (x, y) = inner.split_once(',')?;
    Some((parse_number(x)?, parse_number(y)?))
}
