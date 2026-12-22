use super::eval::{ConstTable, LocalValue, named_children, text, unquote_gd_string, unwrap_parens};
use crate::{
    features::architecture::helpers::{
        sources::ScriptTrees,
        ui::{eval_colors::ColorTable, hierarchy::ClassHierarchy, oklch::Rgba},
    },
    shared::models::Corpus,
};
use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

#[derive(Clone, Debug)]
pub(super) struct BoxFactoryInfo {
    pub bg_param: usize,
    pub default_bg: Option<Rgba>,
}

#[derive(Clone, Debug)]
pub(super) struct LabelFactoryInfo {
    pub color_param: Option<usize>,
    pub default_color: Option<Rgba>,
    pub font_size_param: Option<usize>,
    pub default_font_size: Option<f64>,
}

#[derive(Clone, Debug)]
pub(super) enum ButtonStylerKind {
    SingleToneOrColor {
        button_param: usize,
        tone_param: usize,
        default_tone: Option<String>,
    },
    ToggleTones {
        button_param: usize,
        idle_param: usize,
        selected_param: usize,
    },
}

#[derive(Clone, Debug)]
pub(super) enum ButtonFactoryKind {
    SingleTone {
        tone_param: usize,
        default_tone: Option<String>,
    },
    ToggleTones {
        idle_param: usize,
        selected_param: usize,
        default_idle: Option<String>,
        default_selected: Option<String>,
    },
}

#[derive(Clone, Debug, Default)]
pub(super) struct TonePalette {
    pub base: BTreeMap<String, Rgba>,
    pub hover: BTreeMap<String, Rgba>,
    pub pressed: BTreeMap<String, Rgba>,
    pub disabled: BTreeMap<String, Rgba>,
    pub disabled_fill: Option<Rgba>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ContrastHelperIndex {
    pub color_dicts: BTreeMap<(String, String), BTreeMap<String, Rgba>>,
    pub tone_palettes: BTreeMap<String, TonePalette>,
    pub box_factories: BTreeMap<(String, String), BoxFactoryInfo>,
    pub label_factories: BTreeMap<(String, String), LabelFactoryInfo>,
    pub button_stylers: BTreeMap<(String, String), ButtonStylerKind>,
    pub button_factories: BTreeMap<(String, String), ButtonFactoryKind>,
}

struct ParamInfo<'a> {
    name: String,
    type_name: Option<String>,
    default_node: Option<Node<'a>>,
}

pub(super) struct ToneEvalCtx<'a> {
    pub file: &'a str,
    pub source: &'a str,
    pub consts: &'a ConstTable,
    pub colors: &'a ColorTable,
    pub scalar_locals: &'a BTreeMap<String, LocalValue>,
    pub color_locals: &'a BTreeMap<String, Rgba>,
}

impl ContrastHelperIndex {
    pub(super) fn build(
        corpus: &Corpus,
        trees: &ScriptTrees,
        full_overrides: &BTreeMap<String, (String, Tree)>,
        consts: &ConstTable,
        colors: &ColorTable,
        hierarchy: &ClassHierarchy,
    ) -> Self {
        let mut index = Self::default();
        let scripts: Vec<(&str, &str, &Tree)> = corpus
            .sources
            .iter()
            .chain(&corpus.excluded_sources)
            .filter(|s| s.path.ends_with(".gd"))
            .filter_map(|s| {
                if let Some((full_text, full_tree)) = full_overrides.get(&s.path) {
                    Some((s.path.as_str(), full_text.as_str(), full_tree))
                } else {
                    trees
                        .get(&s.path)
                        .map(|tree| (s.path.as_str(), s.text.as_str(), tree))
                }
            })
            .collect();
        for &(path, src, tree) in &scripts {
            index.collect_color_dicts(path, src, tree.root_node(), consts, colors);
        }
        for &(path, src, tree) in &scripts {
            index.collect_functions(path, src, tree.root_node(), consts, colors, hierarchy);
        }
        index
    }

    pub(super) fn resolve_tone_states(
        &self,
        expr: Node<'_>,
        ctx: &ToneEvalCtx<'_>,
    ) -> BTreeMap<String, Rgba> {
        let node = unwrap_parens(expr);
        if let Some(states) = self.resolve_enum_tone(ctx.file, text(node, ctx.source), ctx.consts) {
            return states;
        }
        if let Some(rgba) = ctx.colors.eval_single_color(
            ctx.file,
            node,
            ctx.source,
            ctx.consts,
            ctx.scalar_locals,
            ctx.color_locals,
        ) {
            return states_from_single_color(rgba);
        }
        BTreeMap::new()
    }

    pub(super) fn resolve_enum_tone(
        &self,
        file: &str,
        raw_expr: &str,
        consts: &ConstTable,
    ) -> Option<BTreeMap<String, Rgba>> {
        let trimmed = raw_expr.trim();
        let parts: Vec<&str> = trimmed.split('.').collect();
        let (target_file, variant_key) = match parts.as_slice() {
            [owner, enum_name, variant] => {
                let path = consts.resolve_class_path(file, owner)?;
                (path.to_owned(), format!("{enum_name}.{variant}"))
            }
            [enum_name, variant] => {
                if let Some(path) =
                    self.find_palette_for_enum_key(&format!("{enum_name}.{variant}"))
                {
                    (path, format!("{enum_name}.{variant}"))
                } else {
                    (file.to_owned(), format!("{enum_name}.{variant}"))
                }
            }
            _ => return None,
        };
        let palette = self.tone_palettes.get(&target_file)?;
        let &normal = palette.base.get(&variant_key)?;
        let mut out = BTreeMap::new();
        out.insert("normal".to_owned(), normal);
        if let Some(&hover) = palette.hover.get(&variant_key) {
            out.insert("hover".to_owned(), hover);
        }
        if let Some(&pressed) = palette.pressed.get(&variant_key) {
            out.insert("pressed".to_owned(), pressed);
            out.insert("hover_pressed".to_owned(), pressed);
        }
        if let Some(disabled) = palette
            .disabled
            .get(&variant_key)
            .copied()
            .or(palette.disabled_fill)
        {
            out.insert("disabled".to_owned(), disabled);
        }
        Some(out)
    }

    pub(super) fn lookup_dict_color(
        &self,
        file: &str,
        owner: Option<&str>,
        dict_name: &str,
        key: &str,
        consts: &ConstTable,
    ) -> Option<Rgba> {
        let target = match owner {
            Some("self") | None => file,
            Some(cls) => consts.resolve_class_path(file, cls)?,
        };
        self.color_dicts
            .get(&(target.to_owned(), dict_name.to_owned()))?
            .get(key)
            .copied()
    }

    fn find_palette_for_enum_key(&self, key: &str) -> Option<String> {
        let mut found: Option<&str> = None;
        for (path, palette) in &self.tone_palettes {
            if !palette.base.contains_key(key) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(path.as_str());
        }
        found.map(str::to_owned)
    }

    fn collect_color_dicts(
        &mut self,
        path: &str,
        source: &str,
        root: Node<'_>,
        consts: &ConstTable,
        colors: &ColorTable,
    ) {
        let empty_scalars = BTreeMap::new();
        let empty_colors = BTreeMap::new();
        let mut palette = TonePalette::default();
        for child in named_children(root) {
            if child.kind() != "const_statement" {
                continue;
            }
            let Some(name_node) = child
                .child_by_field_name("name")
                .or_else(|| child.named_child(0))
            else {
                continue;
            };
            let Some(val) = child.child_by_field_name("value") else {
                continue;
            };
            let name = text(name_node, source);
            if name == "DISABLED_FILL"
                && let Some(rgba) = colors.eval_single_color(
                    path,
                    val,
                    source,
                    consts,
                    &empty_scalars,
                    &empty_colors,
                )
            {
                palette.disabled_fill = Some(rgba);
                continue;
            }
            let dict_node = unwrap_parens(val);
            if dict_node.kind() != "dictionary" {
                continue;
            }
            let entries = extract_color_dict(
                path,
                dict_node,
                source,
                consts,
                colors,
                &empty_scalars,
                &empty_colors,
            );
            if entries.is_empty() {
                continue;
            }
            if name == "BASE_COLORS" {
                palette.base = entries.clone();
            } else if name == "HOVER_COLORS" {
                palette.hover = entries.clone();
            } else if name == "PRESSED_COLORS" {
                palette.pressed = entries.clone();
            } else if name == "DISABLED_COLORS" {
                palette.disabled = entries.clone();
            }
            self.color_dicts
                .insert((path.to_owned(), name.to_owned()), entries);
        }
        if !palette.base.is_empty() {
            self.tone_palettes.insert(path.to_owned(), palette);
        }
    }

    fn collect_functions(
        &mut self,
        path: &str,
        source: &str,
        root: Node<'_>,
        consts: &ConstTable,
        colors: &ColorTable,
        hierarchy: &ClassHierarchy,
    ) {
        for child in named_children(root) {
            if child.kind() != "function_definition" {
                continue;
            }
            let Some(name_node) = child.child_by_field_name("name") else {
                continue;
            };
            let fn_name = text(name_node, source);
            let params = parse_params(child, source);
            let return_type = child
                .child_by_field_name("return_type")
                .map(|n| text(n, source).trim().to_owned());
            let Some(body) = child.child_by_field_name("body") else {
                continue;
            };
            if let Some(info) = detect_box_factory(
                path,
                source,
                return_type.as_deref(),
                &params,
                body,
                consts,
                colors,
                hierarchy,
            ) {
                self.box_factories
                    .insert((path.to_owned(), fn_name.to_owned()), info);
            }
            if let Some(info) = detect_label_factory(
                path,
                source,
                return_type.as_deref(),
                &params,
                body,
                consts,
                colors,
                hierarchy,
            ) {
                self.label_factories
                    .insert((path.to_owned(), fn_name.to_owned()), info);
            }
            if let Some(kind) = detect_button_styler(source, &params, body, hierarchy) {
                self.button_stylers
                    .insert((path.to_owned(), fn_name.to_owned()), kind);
            }
            if let Some(kind) =
                detect_button_factory(source, return_type.as_deref(), &params, body, hierarchy)
            {
                self.button_factories
                    .insert((path.to_owned(), fn_name.to_owned()), kind);
            }
        }
    }
}

pub(super) fn eval_string_expr(
    file: &str,
    node: Node<'_>,
    source: &str,
    consts: &ConstTable,
) -> Option<String> {
    let node = unwrap_parens(node);
    if matches!(node.kind(), "string" | "string_name") {
        return unquote_gd_string(text(node, source));
    }
    if matches!(node.kind(), "identifier" | "name") {
        return lookup_const_string(file, text(node, source), consts);
    }
    if node.kind() == "attribute" {
        let parts = named_children(node);
        if parts.len() == 2 {
            let owner = text(parts[0], source);
            let member = text(parts[1], source);
            let target = if owner == "self" {
                file
            } else {
                consts.resolve_class_path(file, owner)?
            };
            return lookup_const_string(target, member, consts);
        }
    }
    None
}

fn lookup_const_string(file: &str, name: &str, consts: &ConstTable) -> Option<String> {
    consts
        .strings
        .get(&(file.to_owned(), name.to_owned()))
        .cloned()
}

fn states_from_single_color(rgba: Rgba) -> BTreeMap<String, Rgba> {
    let mut out = BTreeMap::new();
    out.insert("normal".to_owned(), rgba);
    out
}

fn extract_color_dict(
    path: &str,
    dict_node: Node<'_>,
    source: &str,
    consts: &ConstTable,
    colors: &ColorTable,
    empty_scalars: &BTreeMap<String, LocalValue>,
    empty_colors: &BTreeMap<String, Rgba>,
) -> BTreeMap<String, Rgba> {
    let mut out = BTreeMap::new();
    for pair in named_children(dict_node) {
        if pair.kind() != "pair" {
            continue;
        }
        let (Some(k), Some(v)) = (
            pair.child_by_field_name("key")
                .or_else(|| pair.named_child(0)),
            pair.child_by_field_name("value")
                .or_else(|| pair.named_child(1)),
        ) else {
            continue;
        };
        let key_str =
            unquote_gd_string(text(k, source)).unwrap_or_else(|| text(k, source).trim().to_owned());
        if let Some(rgba) =
            colors.eval_single_color(path, v, source, consts, empty_scalars, empty_colors)
        {
            out.insert(key_str, rgba);
        }
    }
    out
}

fn parse_params<'a>(fn_node: Node<'a>, source: &str) -> Vec<ParamInfo<'a>> {
    let Some(param_list) = fn_node.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut params = Vec::new();
    for param in named_children(param_list) {
        let name = if param.kind() == "identifier" {
            text(param, source).to_owned()
        } else if let Some(first) = param.named_child(0) {
            text(first, source).to_owned()
        } else {
            continue;
        };
        let type_name = param
            .child_by_field_name("type")
            .filter(|n| n.kind() != "inferred_type")
            .map(|n| text(n, source).trim().to_owned());
        let default_node = param.child_by_field_name("value");
        params.push(ParamInfo {
            name,
            type_name,
            default_node,
        });
    }
    params
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal AST factory detector borrows corpus indexes without allocating a wrapper"
)]
fn detect_box_factory(
    path: &str,
    source: &str,
    return_type: Option<&str>,
    params: &[ParamInfo<'_>],
    body: Node<'_>,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
) -> Option<BoxFactoryInfo> {
    let returns_style = return_type.is_some_and(|ty| hierarchy.is_stylebox_class(ty));
    let body_text = text(body, source);
    if !returns_style && !body_text.contains("StyleBoxFlat.new") {
        return None;
    }
    let param_names: BTreeMap<&str, usize> = params
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let bg_param = find_assigned_param(body, source, &["bg_color", "color"], &param_names)?;
    let empty_scalars = BTreeMap::new();
    let empty_colors = BTreeMap::new();
    let default_bg = params.get(bg_param).and_then(|p| {
        colors.eval_single_color(
            path,
            p.default_node?,
            source,
            consts,
            &empty_scalars,
            &empty_colors,
        )
    });
    Some(BoxFactoryInfo {
        bg_param,
        default_bg,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal AST label factory detector borrows corpus indexes without allocating a wrapper"
)]
fn detect_label_factory(
    path: &str,
    source: &str,
    return_type: Option<&str>,
    params: &[ParamInfo<'_>],
    body: Node<'_>,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
) -> Option<LabelFactoryInfo> {
    let is_label =
        return_type.is_some_and(|ty| hierarchy.inherits_any(ty, &["Label", "RichTextLabel"]));
    if !is_label {
        return None;
    }
    let param_names: BTreeMap<&str, usize> = params
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let mut color_param = None;
    let mut const_color = None;
    let mut font_size_param = None;
    let mut const_font_size = None;
    let empty_scalars = BTreeMap::new();
    let empty_colors = BTreeMap::new();
    scan_label_overrides(
        path,
        body,
        source,
        consts,
        colors,
        &param_names,
        &mut color_param,
        &mut const_color,
        &mut font_size_param,
        &mut const_font_size,
    );
    if color_param.is_none() && const_color.is_none() {
        return None;
    }
    let default_color = color_param
        .and_then(|idx| params.get(idx)?.default_node)
        .and_then(|n| {
            colors.eval_single_color(path, n, source, consts, &empty_scalars, &empty_colors)
        })
        .or(const_color);
    let default_font_size = font_size_param
        .and_then(|idx| params.get(idx)?.default_node)
        .and_then(|n| consts.eval_scalar(path, n, source, &empty_scalars))
        .or(const_font_size);
    Some(LabelFactoryInfo {
        color_param,
        default_color,
        font_size_param,
        default_font_size,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "Recursive AST scan collects color and font size override bindings in one pass"
)]
fn scan_label_overrides(
    path: &str,
    node: Node<'_>,
    source: &str,
    consts: &ConstTable,
    colors: &ColorTable,
    param_names: &BTreeMap<&str, usize>,
    color_param: &mut Option<usize>,
    const_color: &mut Option<Rgba>,
    font_size_param: &mut Option<usize>,
    const_font_size: &mut Option<f64>,
) {
    if node.kind() == "attribute_call"
        && let (Some(callee), Some(arg_list)) =
            (node.named_child(0), node.child_by_field_name("arguments"))
    {
        let method = text(callee, source);
        let args = named_children(arg_list);
        if method == "add_theme_color_override"
            && args.len() >= 2
            && matches!(
                eval_string_expr(path, args[0], source, consts).as_deref(),
                Some("font_color" | "default_color")
            )
        {
            let val_text = text(unwrap_parens(args[1]), source);
            if let Some(&idx) = param_names.get(val_text) {
                *color_param = Some(idx);
            } else if let Some(rgba) = colors.eval_single_color(
                path,
                args[1],
                source,
                consts,
                &BTreeMap::new(),
                &BTreeMap::new(),
            ) {
                *const_color = Some(rgba);
            }
        } else if method == "add_theme_font_size_override"
            && args.len() >= 2
            && matches!(
                eval_string_expr(path, args[0], source, consts).as_deref(),
                Some("font_size" | "normal_font_size")
            )
        {
            let val_text = text(unwrap_parens(args[1]), source);
            if let Some(&idx) = param_names.get(val_text) {
                *font_size_param = Some(idx);
            } else if let Some(found) = find_param_mention(args[1], source, param_names) {
                *font_size_param = Some(found);
            } else if let Some(sz) = consts.eval_scalar(path, args[1], source, &BTreeMap::new()) {
                *const_font_size = Some(sz);
            }
        }
    }
    for child in named_children(node) {
        scan_label_overrides(
            path,
            child,
            source,
            consts,
            colors,
            param_names,
            color_param,
            const_color,
            font_size_param,
            const_font_size,
        );
    }
}

fn detect_button_styler(
    source: &str,
    params: &[ParamInfo<'_>],
    body: Node<'_>,
    hierarchy: &ClassHierarchy,
) -> Option<ButtonStylerKind> {
    let first = params.first()?;
    if !first
        .type_name
        .as_deref()
        .is_some_and(|ty| hierarchy.is_button_class(ty))
    {
        return None;
    }
    let body_text = text(body, source);
    let installs_styles = body_text.contains("add_theme_stylebox_override")
        || body_text.contains("_install_style_map");
    if !installs_styles {
        return None;
    }
    let tone_params: Vec<usize> = params
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, p)| is_tone_or_color_param(p))
        .map(|(i, _)| i)
        .collect();
    match tone_params.as_slice() {
        [idle, selected, ..]
            if params[*idle].name.contains("idle") || params[*selected].name.contains("select") =>
        {
            Some(ButtonStylerKind::ToggleTones {
                button_param: 0,
                idle_param: *idle,
                selected_param: *selected,
            })
        }
        [tone] => Some(ButtonStylerKind::SingleToneOrColor {
            button_param: 0,
            tone_param: *tone,
            default_tone: params[*tone]
                .default_node
                .map(|n| text(n, source).trim().to_owned()),
        }),
        _ => None,
    }
}

fn detect_button_factory(
    source: &str,
    return_type: Option<&str>,
    params: &[ParamInfo<'_>],
    body: Node<'_>,
    hierarchy: &ClassHierarchy,
) -> Option<ButtonFactoryKind> {
    if !return_type.is_some_and(|ty| hierarchy.is_button_class(ty)) {
        return None;
    }
    let body_text = text(body, source);
    let tone_params: Vec<usize> = params
        .iter()
        .enumerate()
        .filter(|(_, p)| is_tone_param(p))
        .map(|(i, _)| i)
        .collect();
    if tone_params.len() >= 2 && body_text.contains("toggle") {
        let idle = tone_params[0];
        let selected = tone_params[1];
        return Some(ButtonFactoryKind::ToggleTones {
            idle_param: idle,
            selected_param: selected,
            default_idle: params[idle]
                .default_node
                .map(|n| text(n, source).trim().to_owned()),
            default_selected: params[selected]
                .default_node
                .map(|n| text(n, source).trim().to_owned()),
        });
    }
    if let Some(&tone) = tone_params.first() {
        return Some(ButtonFactoryKind::SingleTone {
            tone_param: tone,
            default_tone: params[tone]
                .default_node
                .map(|n| text(n, source).trim().to_owned()),
        });
    }
    None
}

fn is_tone_param(param: &ParamInfo<'_>) -> bool {
    param
        .type_name
        .as_deref()
        .is_some_and(|ty| ty.ends_with(".Tone") || ty == "Tone")
}

fn is_tone_or_color_param(param: &ParamInfo<'_>) -> bool {
    is_tone_param(param) || param.type_name.as_deref() == Some("Color")
}

fn find_assigned_param(
    node: Node<'_>,
    source: &str,
    props: &[&str],
    param_names: &BTreeMap<&str, usize>,
) -> Option<usize> {
    if node.kind() == "assignment"
        && let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        )
        && left.kind() == "attribute"
    {
        let parts = named_children(left);
        if parts.len() == 2 && props.contains(&text(parts[1], source)) {
            let rhs = text(unwrap_parens(right), source);
            if let Some(&idx) = param_names.get(rhs) {
                return Some(idx);
            }
        }
    }
    for child in named_children(node) {
        if let Some(found) = find_assigned_param(child, source, props, param_names) {
            return Some(found);
        }
    }
    None
}

fn find_param_mention(
    node: Node<'_>,
    source: &str,
    param_names: &BTreeMap<&str, usize>,
) -> Option<usize> {
    if matches!(node.kind(), "identifier" | "name")
        && let Some(&idx) = param_names.get(text(node, source))
    {
        return Some(idx);
    }
    for child in named_children(node) {
        if let Some(found) = find_param_mention(child, source, param_names) {
            return Some(found);
        }
    }
    None
}
