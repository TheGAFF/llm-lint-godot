use super::hierarchy::ClassHierarchy;
use crate::{
    features::architecture::helpers::{
        accessibility::eval::{ConstTable, named_children, text, unwrap_parens, vec2_ctor_args},
        sources::ScriptTrees,
    },
    shared::models::Corpus,
};
use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::features::architecture::helpers) enum SizeAxis {
    Width,
    Height,
    Vec2,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::features::architecture::helpers) struct SizeParamSink {
    pub index: usize,
    pub axis: SizeAxis,
}

#[derive(Default)]
pub(in crate::features::architecture::helpers) struct SizeWrapperIndex {
    pub sinks: BTreeMap<(String, String), Vec<SizeParamSink>>,
    pub interactive_sinks: BTreeMap<(String, String), Vec<SizeParamSink>>,
    pub return_classes: BTreeMap<(String, String), String>,
}

impl SizeWrapperIndex {
    pub(in crate::features::architecture::helpers) fn build(
        corpus: &Corpus,
        trees: &ScriptTrees,
        full_overrides: &BTreeMap<String, (String, Tree)>,
        hierarchy: &ClassHierarchy,
    ) -> Self {
        let mut index = Self::default();
        for source in corpus
            .sources
            .iter()
            .chain(&corpus.excluded_sources)
            .filter(|s| s.path.ends_with(".gd"))
        {
            let (src_text, tree) =
                if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
                    (full_text.as_str(), full_tree)
                } else if let Some(tree) = trees.get(&source.path) {
                    (source.text.as_str(), tree)
                } else {
                    continue;
                };
            let self_is_button = hierarchy.is_button_file(&source.path);
            let self_is_interactive = source.base.as_deref().is_some_and(|b| {
                hierarchy.is_interactive_control_class(b.trim_matches(['"', '\'']))
            });
            for child in named_children(tree.root_node())
                .into_iter()
                .filter(|child| child.kind() == "function_definition")
            {
                scan_fn_for_size_sinks(
                    &source.path,
                    src_text,
                    child,
                    self_is_button,
                    self_is_interactive,
                    hierarchy,
                    &mut index,
                );
            }
        }
        index
    }

    pub(in crate::features::architecture::helpers) fn lookup_return_class(
        &self,
        file: &str,
        method: &str,
        consts: &ConstTable,
    ) -> Option<&str> {
        let mut current = Some(file);
        let mut visited = std::collections::BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(found) = self
                .return_classes
                .get(&(path.to_owned(), method.to_owned()))
            {
                return Some(found.as_str());
            }
            current = consts
                .parents
                .get(path)
                .and_then(|parent| consts.classes.get(parent))
                .map(String::as_str);
        }
        None
    }

    pub(super) fn lookup(
        &self,
        file: &str,
        method: &str,
        consts: &ConstTable,
    ) -> Option<&[SizeParamSink]> {
        lookup_in_map(&self.sinks, file, method, consts)
    }

    pub(in crate::features::architecture::helpers) fn lookup_interactive(
        &self,
        file: &str,
        method: &str,
        consts: &ConstTable,
    ) -> Option<&[SizeParamSink]> {
        lookup_in_map(&self.interactive_sinks, file, method, consts)
    }
}

fn lookup_in_map<'a>(
    map: &'a BTreeMap<(String, String), Vec<SizeParamSink>>,
    file: &str,
    method: &str,
    consts: &ConstTable,
) -> Option<&'a [SizeParamSink]> {
    let mut current = Some(file);
    let mut visited = std::collections::BTreeSet::new();
    while let Some(path) = current {
        if !visited.insert(path) {
            break;
        }
        if let Some(found) = map.get(&(path.to_owned(), method.to_owned())) {
            return Some(found.as_slice());
        }
        current = consts
            .parents
            .get(path)
            .and_then(|parent| consts.classes.get(parent))
            .map(String::as_str);
    }
    None
}

fn scan_fn_for_size_sinks(
    path: &str,
    source: &str,
    fn_node: Node<'_>,
    self_is_button: bool,
    self_is_interactive: bool,
    hierarchy: &ClassHierarchy,
    index: &mut SizeWrapperIndex,
) {
    let Some(fn_name_node) = fn_node.child_by_field_name("name") else {
        return;
    };
    let fn_name = text(fn_name_node, source).to_owned();
    if let Some(ret) = fn_node.child_by_field_name("return_type") {
        let ret_ty = text(ret, source).trim();
        if !ret_ty.is_empty() && ret_ty != "void" {
            index
                .return_classes
                .insert((path.to_owned(), fn_name.clone()), ret_ty.to_owned());
        }
    }
    let Some(param_list) = fn_node.child_by_field_name("parameters") else {
        return;
    };
    let Some(body) = fn_node.child_by_field_name("body") else {
        return;
    };
    let mut param_map = BTreeMap::new();
    let mut var_types = BTreeMap::new();
    for (idx, param) in named_children(param_list).into_iter().enumerate() {
        let Some(ident) = param.named_child(0).or(Some(param)) else {
            continue;
        };
        let name = if param.kind() == "identifier" {
            text(param, source).to_owned()
        } else {
            text(ident, source).to_owned()
        };
        if let Some(ty) = param
            .child_by_field_name("type")
            .filter(|t| t.kind() != "inferred_type")
        {
            var_types.insert(name.clone(), text(ty, source).trim().to_owned());
        }
        param_map.insert(name, idx);
    }
    if param_map.is_empty() {
        return;
    }
    let mut found_btn = Vec::new();
    let mut found_interactive = Vec::new();
    let mut ctx = SinkWalkCtx {
        source,
        self_is_button,
        self_is_interactive,
        hierarchy,
        param_map: &param_map,
        var_types: &mut var_types,
        found_btn: &mut found_btn,
        found_interactive: &mut found_interactive,
    };
    walk_body_for_sinks(body, &mut ctx);
    if !found_btn.is_empty() {
        index
            .sinks
            .insert((path.to_owned(), fn_name.clone()), found_btn);
    }
    if !found_interactive.is_empty() {
        index
            .interactive_sinks
            .insert((path.to_owned(), fn_name), found_interactive);
    }
}

struct SinkWalkCtx<'a> {
    source: &'a str,
    self_is_button: bool,
    self_is_interactive: bool,
    hierarchy: &'a ClassHierarchy,
    param_map: &'a BTreeMap<String, usize>,
    var_types: &'a mut BTreeMap<String, String>,
    found_btn: &'a mut Vec<SizeParamSink>,
    found_interactive: &'a mut Vec<SizeParamSink>,
}

fn walk_body_for_sinks(node: Node<'_>, ctx: &mut SinkWalkCtx<'_>) {
    if matches!(
        node.kind(),
        "comment" | "string" | "lambda" | "class_definition"
    ) {
        return;
    }
    if matches!(
        node.kind(),
        "variable_statement" | "export_variable_statement" | "onready_variable_statement"
    ) {
        record_var_type(node, ctx.source, ctx.var_types);
    } else if node.kind() == "assignment" {
        check_assignment_sink(node, ctx);
    }
    for child in named_children(node) {
        walk_body_for_sinks(child, ctx);
    }
}

fn record_var_type(node: Node<'_>, source: &str, var_types: &mut BTreeMap<String, String>) {
    let Some(name_node) = node
        .child_by_field_name("name")
        .or_else(|| node.named_child(0))
    else {
        return;
    };
    let name = text(name_node, source).to_owned();
    if let Some(ty) = node
        .child_by_field_name("type")
        .filter(|t| t.kind() != "inferred_type")
    {
        var_types.insert(name, text(ty, source).trim().to_owned());
        return;
    }
    if let Some(val) = node.child_by_field_name("value")
        && val.kind() == "attribute"
    {
        let parts = named_children(val);
        if parts.len() == 2
            && parts[1].kind() == "attribute_call"
            && parts[1]
                .named_child(0)
                .is_some_and(|c| text(c, source) == "new")
        {
            var_types.insert(name, text(parts[0], source).to_owned());
        }
    }
}

fn check_assignment_sink(node: Node<'_>, ctx: &mut SinkWalkCtx<'_>) {
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    let right = unwrap_parens(right);
    if matches!(left.kind(), "identifier" | "name")
        && text(left, ctx.source) == "custom_minimum_size"
    {
        if ctx.self_is_button {
            extract_vec2_sinks(right, ctx.source, ctx.param_map, ctx.found_btn);
        }
        if ctx.self_is_interactive {
            extract_vec2_sinks(right, ctx.source, ctx.param_map, ctx.found_interactive);
        }
        return;
    }
    if left.kind() != "attribute" {
        return;
    }
    let parts = named_children(left);
    if parts.len() == 2 {
        let owner = text(parts[0], ctx.source);
        let prop = text(parts[1], ctx.source);
        let is_btn = (owner == "self" && ctx.self_is_button)
            || ctx
                .var_types
                .get(owner)
                .is_some_and(|ty| ctx.hierarchy.is_button_class(ty));
        let is_inter = (owner == "self" && ctx.self_is_interactive)
            || ctx
                .var_types
                .get(owner)
                .is_some_and(|ty| ctx.hierarchy.is_interactive_control_class(ty));
        if prop == "custom_minimum_size" {
            if is_btn {
                extract_vec2_sinks(right, ctx.source, ctx.param_map, ctx.found_btn);
            }
            if is_inter {
                extract_vec2_sinks(right, ctx.source, ctx.param_map, ctx.found_interactive);
            }
        } else if owner == "custom_minimum_size" {
            if ctx.self_is_button {
                extract_axis_sink(prop, right, ctx.source, ctx.param_map, ctx.found_btn);
            }
            if ctx.self_is_interactive {
                extract_axis_sink(
                    prop,
                    right,
                    ctx.source,
                    ctx.param_map,
                    ctx.found_interactive,
                );
            }
        }
    } else if parts.len() == 3 {
        let owner = text(parts[0], ctx.source);
        let mid = text(parts[1], ctx.source);
        let axis = text(parts[2], ctx.source);
        if mid != "custom_minimum_size" {
            return;
        }
        let is_btn = (owner == "self" && ctx.self_is_button)
            || ctx
                .var_types
                .get(owner)
                .is_some_and(|ty| ctx.hierarchy.is_button_class(ty));
        let is_inter = (owner == "self" && ctx.self_is_interactive)
            || ctx
                .var_types
                .get(owner)
                .is_some_and(|ty| ctx.hierarchy.is_interactive_control_class(ty));
        if is_btn {
            extract_axis_sink(axis, right, ctx.source, ctx.param_map, ctx.found_btn);
        }
        if is_inter {
            extract_axis_sink(
                axis,
                right,
                ctx.source,
                ctx.param_map,
                ctx.found_interactive,
            );
        }
    }
}

fn extract_vec2_sinks(
    right: Node<'_>,
    source: &str,
    param_map: &BTreeMap<String, usize>,
    found: &mut Vec<SizeParamSink>,
) {
    if matches!(right.kind(), "identifier" | "name") {
        if let Some(&index) = param_map.get(text(right, source)) {
            found.push(SizeParamSink {
                index,
                axis: SizeAxis::Vec2,
            });
        }
        return;
    }
    if let Some((x_node, y_node)) = vec2_ctor_args(right, source) {
        extract_axis_sink("x", unwrap_parens(x_node), source, param_map, found);
        extract_axis_sink("y", unwrap_parens(y_node), source, param_map, found);
    }
}

fn extract_axis_sink(
    axis_name: &str,
    expr: Node<'_>,
    source: &str,
    param_map: &BTreeMap<String, usize>,
    found: &mut Vec<SizeParamSink>,
) {
    let axis = match axis_name {
        "x" => SizeAxis::Width,
        "y" => SizeAxis::Height,
        _ => return,
    };
    if matches!(expr.kind(), "identifier" | "name")
        && let Some(&index) = param_map.get(text(expr, source))
    {
        found.push(SizeParamSink { index, axis });
    }
}
