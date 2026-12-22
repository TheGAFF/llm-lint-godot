use super::{
    checks::FileUiPolicy,
    hierarchy::ClassHierarchy,
    scenes::{ParsedScene, resolved_node_class, scene_node_path},
    wrappers::SizeWrapperIndex,
};
use crate::{
    features::{
        architecture::helpers::accessibility::eval::{
            ConstTable, named_children, text, unquote_gd_string, unwrap_parens,
        },
        configuration::helpers::{rules, ui::CONTROL_CONTAINMENT},
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Tree};

pub(super) fn check_scene(
    source: &Source,
    parsed: &ParsedScene,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_containment || !policy.containment.forbid_unsized_button_children {
        return;
    }
    let mut node_classes = BTreeMap::new();
    for node in &parsed.nodes {
        if let Some(cls) = resolved_node_class(node, &parsed.ext_paths, hierarchy) {
            node_classes.insert(scene_node_path(node), cls);
        }
    }
    for node in &parsed.nodes {
        let Some(parent_path) = node.parent.as_deref() else {
            continue;
        };
        let Some(parent_cls) = node_classes.get(parent_path) else {
            continue;
        };
        let Some(child_cls) = resolved_node_class(node, &parsed.ext_paths, hierarchy) else {
            continue;
        };
        if hierarchy.is_button_class(parent_cls)
            && hierarchy.is_layout_child_class(&child_cls)
            && !is_allowed_card(
                &source.path,
                parent_cls,
                &policy.containment.allowed_card_components,
                hierarchy,
            )
        {
            diagnostics.push(issue(
                &source.path,
                node.line,
                1,
                CONTROL_CONTAINMENT,
                &node.name,
                &format!("layout child '{child_cls}' mounted directly under BaseButton '{parent_cls}'"),
                "use a whitelisted auto-sizing card button component or sync custom_minimum_size via minimum_size_changed",
            ));
        }
    }
}

pub(super) fn check_script(
    source: &Source,
    tree: &Tree,
    policy: &FileUiPolicy,
    consts: &ConstTable,
    hierarchy: &ClassHierarchy,
    size_wrappers: &SizeWrapperIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_containment {
        return;
    }
    let self_class = source
        .class_name
        .clone()
        .or_else(|| source.base.clone())
        .unwrap_or_default();
    let root = tree.root_node();
    let mut member_types = BTreeMap::new();
    for child in named_children(root) {
        if matches!(
            child.kind(),
            "variable_statement" | "export_variable_statement" | "onready_variable_statement"
        ) {
            record_var_type(
                child,
                source,
                &self_class,
                consts,
                size_wrappers,
                &mut member_types,
            );
        }
    }
    let file_connects_min_size = subtree_connects_min_size(root, &source.text);
    let ctx = ContainmentCtx {
        source,
        policy,
        consts,
        hierarchy,
        size_wrappers,
        self_class: &self_class,
        member_types: &member_types,
        file_connects_min_size,
    };
    for child in named_children(root) {
        if child.kind() == "function_definition" {
            check_function(&ctx, child, diagnostics);
        }
    }
    if policy.containment.forbid_layout_mutation_in_draw {
        super::draw_mutations::check_script(source, tree, &self_class, diagnostics);
    }
}

struct ContainmentCtx<'a> {
    source: &'a Source,
    policy: &'a FileUiPolicy,
    consts: &'a ConstTable,
    hierarchy: &'a ClassHierarchy,
    size_wrappers: &'a SizeWrapperIndex,
    self_class: &'a str,
    member_types: &'a BTreeMap<String, String>,
    file_connects_min_size: bool,
}

fn check_function(ctx: &ContainmentCtx<'_>, fn_node: Node<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let Some(body) = fn_node.child_by_field_name("body") else {
        return;
    };
    let fn_name = fn_node
        .child_by_field_name("name")
        .map_or("", |n| text(n, &ctx.source.text));
    let is_static = is_static_fn(fn_node, &ctx.source.text);
    let is_live_layout = is_live_layout_callback(fn_name)
        || text(body, &ctx.source.text).contains("is_inside_tree()");
    let mut var_types = ctx.member_types.clone();
    bind_param_types(fn_node, &ctx.source.text, &mut var_types);
    let fn_connects_min_size = subtree_connects_min_size(body, &ctx.source.text);
    let mut snapshot_vars = BTreeSet::new();
    let flags = FnFlags {
        is_static,
        is_live_layout,
        fn_connects_min_size,
    };
    visit_body(
        ctx,
        body,
        flags,
        &mut var_types,
        &mut snapshot_vars,
        diagnostics,
    );
}

#[derive(Clone, Copy)]
struct FnFlags {
    is_static: bool,
    is_live_layout: bool,
    fn_connects_min_size: bool,
}

fn is_live_layout_callback(name: &str) -> bool {
    matches!(
        name,
        "_layout" | "_resized" | "_on_resized" | "_update_layout" | "_sync_layout" | "_relayout"
    )
}

fn visit_body(
    ctx: &ContainmentCtx<'_>,
    node: Node<'_>,
    flags: FnFlags,
    var_types: &mut BTreeMap<String, String>,
    snapshot_vars: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if matches!(node.kind(), "comment" | "string" | "string_name") {
        return;
    }
    match node.kind() {
        "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
            record_var_type(
                node,
                ctx.source,
                ctx.self_class,
                ctx.consts,
                ctx.size_wrappers,
                var_types,
            );
            track_snapshot_var(node, &ctx.source.text, snapshot_vars);
        }
        "assignment" => {
            check_snapshot_assignment(ctx, node, flags, var_types, snapshot_vars, diagnostics);
        }
        "call" => {
            check_bare_add_child(
                ctx,
                node,
                flags.fn_connects_min_size,
                var_types,
                diagnostics,
            );
        }
        "attribute" => {
            check_attr_add_child(
                ctx,
                node,
                flags.fn_connects_min_size,
                var_types,
                diagnostics,
            );
        }
        _ => {}
    }
    for child in named_children(node) {
        visit_body(ctx, child, flags, var_types, snapshot_vars, diagnostics);
    }
}

fn check_bare_add_child(
    ctx: &ContainmentCtx<'_>,
    node: Node<'_>,
    fn_connects_min_size: bool,
    var_types: &BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(callee) = node.named_child(0) else {
        return;
    };
    if text(callee, &ctx.source.text) != "add_child" {
        return;
    }
    let Some(arg_list) = node.child_by_field_name("arguments") else {
        return;
    };
    let args = named_children(arg_list);
    let Some(&child_arg) = args.first() else {
        return;
    };
    let synced = fn_connects_min_size || ctx.file_connects_min_size;
    check_button_child_mount(ctx, "self", child_arg, node, synced, var_types, diagnostics);
}

fn check_attr_add_child(
    ctx: &ContainmentCtx<'_>,
    node: Node<'_>,
    fn_connects_min_size: bool,
    var_types: &BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parts = named_children(node);
    for idx in 1..parts.len() {
        if parts[idx].kind() != "attribute_call" {
            continue;
        }
        let Some(callee) = parts[idx].named_child(0) else {
            continue;
        };
        if text(callee, &ctx.source.text) != "add_child" {
            continue;
        }
        let Some(arg_list) = parts[idx].child_by_field_name("arguments") else {
            continue;
        };
        let args = named_children(arg_list);
        let Some(&child_arg) = args.first() else {
            continue;
        };
        let owner = text(parts[idx - 1], &ctx.source.text);
        let synced = fn_connects_min_size || (owner == "self" && ctx.file_connects_min_size);
        check_button_child_mount(ctx, owner, child_arg, node, synced, var_types, diagnostics);
    }
}

fn check_button_child_mount(
    ctx: &ContainmentCtx<'_>,
    owner: &str,
    child_arg: Node<'_>,
    call_node: Node<'_>,
    has_min_size_sync: bool,
    var_types: &BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !ctx.policy.containment.forbid_unsized_button_children {
        return;
    }
    let Some(recv_cls) = receiver_class(owner, ctx.self_class, var_types) else {
        return;
    };
    if !ctx.hierarchy.is_button_class(&recv_cls) {
        return;
    }
    if is_allowed_card(
        &ctx.source.path,
        &recv_cls,
        &ctx.policy.containment.allowed_card_components,
        ctx.hierarchy,
    ) {
        return;
    }
    let Some(child_cls) = infer_expr_class(
        child_arg,
        ctx.source,
        ctx.self_class,
        ctx.consts,
        ctx.size_wrappers,
        var_types,
    ) else {
        return;
    };
    if !ctx.hierarchy.is_layout_child_class(&child_cls) {
        return;
    }
    if ctx.policy.containment.require_minimum_size_sync && has_min_size_sync {
        return;
    }
    let line = call_node.start_position().row + 1;
    let col = column(call_node.start_byte(), &ctx.source.text);
    diagnostics.push(issue(
        &ctx.source.path,
        line,
        col,
        CONTROL_CONTAINMENT,
        "add_child",
        &format!("layout child '{child_cls}' added directly to BaseButton '{recv_cls}' without minimum_size_changed sync"),
        "use a whitelisted auto-sizing card button component or connect minimum_size_changed to sync custom_minimum_size",
    ));
}

fn check_snapshot_assignment(
    ctx: &ContainmentCtx<'_>,
    node: Node<'_>,
    flags: FnFlags,
    var_types: &mut BTreeMap<String, String>,
    snapshot_vars: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    if matches!(left.kind(), "identifier" | "name") {
        let ident = text(left, &ctx.source.text);
        if ident != "custom_minimum_size" {
            if let Some(cls) = infer_expr_class(
                right,
                ctx.source,
                ctx.self_class,
                ctx.consts,
                ctx.size_wrappers,
                var_types,
            ) {
                var_types.insert(ident.to_owned(), cls);
            }
            if is_direct_combined_min_size_expr(right, &ctx.source.text, snapshot_vars) {
                snapshot_vars.insert(ident.to_owned());
            }
            return;
        }
    }
    if !ctx.policy.containment.forbid_pre_mount_size_snapshot
        || flags.is_live_layout
        || flags.fn_connects_min_size
        || !is_custom_min_size_target(left, &ctx.source.text)
        || is_scroll_container_target(left, ctx, var_types)
        || !is_direct_combined_min_size_expr(right, &ctx.source.text, snapshot_vars)
    {
        return;
    }
    if !flags.is_static
        && (ctx.file_connects_min_size
            || is_allowed_card(
                &ctx.source.path,
                ctx.self_class,
                &ctx.policy.containment.allowed_card_components,
                ctx.hierarchy,
            ))
    {
        return;
    }
    let line = node.start_position().row + 1;
    let col = column(node.start_byte(), &ctx.source.text);
    diagnostics.push(issue(
        &ctx.source.path,
        line,
        col,
        CONTROL_CONTAINMENT,
        "custom_minimum_size",
        "one-shot custom_minimum_size snapshot from get_combined_minimum_size() without connecting minimum_size_changed",
        "connect minimum_size_changed to keep custom_minimum_size synchronized after fonts and layout settle",
    ));
}

fn is_scroll_container_target(
    left: Node<'_>,
    ctx: &ContainmentCtx<'_>,
    var_types: &BTreeMap<String, String>,
) -> bool {
    let raw = text(left, &ctx.source.text).trim();
    let owner = raw.split('.').next().unwrap_or("");
    let target = if owner == "custom_minimum_size" {
        "self"
    } else {
        owner
    };
    receiver_class(target, ctx.self_class, var_types)
        .is_some_and(|cls| ctx.hierarchy.is_scroll_container_class(&cls))
}

fn is_custom_min_size_target(left: Node<'_>, source: &str) -> bool {
    let raw = text(left, source).trim();
    raw == "custom_minimum_size"
        || raw.ends_with(".custom_minimum_size")
        || raw.ends_with(".custom_minimum_size.x")
        || raw.ends_with(".custom_minimum_size.y")
        || raw == "custom_minimum_size.x"
        || raw == "custom_minimum_size.y"
}

fn track_snapshot_var(node: Node<'_>, source: &str, snapshot_vars: &mut BTreeSet<String>) {
    let Some(name_node) = node
        .child_by_field_name("name")
        .or_else(|| node.named_child(0))
    else {
        return;
    };
    let Some(val) = node.child_by_field_name("value") else {
        return;
    };
    if is_direct_combined_min_size_expr(val, source, snapshot_vars) {
        snapshot_vars.insert(text(name_node, source).to_owned());
    }
}

fn is_direct_combined_min_size_expr(
    node: Node<'_>,
    source: &str,
    snapshot_vars: &BTreeSet<String>,
) -> bool {
    let node = unwrap_parens(node);
    match node.kind() {
        "comment" | "string" | "string_name" => false,
        "identifier" | "name" => snapshot_vars.contains(text(node, source).trim()),
        "attribute" => {
            let parts = named_children(node);
            parts.iter().any(|p| {
                p.kind() == "attribute_call"
                    && p.named_child(0)
                        .is_some_and(|c| text(c, source) == "get_combined_minimum_size")
            }) || parts.first().is_some_and(|first| {
                is_direct_combined_min_size_expr(*first, source, snapshot_vars)
            })
        }
        "call" => {
            let Some(callee) = node.named_child(0) else {
                return false;
            };
            let name = text(callee, source);
            if name == "get_combined_minimum_size" {
                return true;
            }
            if !matches!(
                name,
                "max"
                    | "maxf"
                    | "maxi"
                    | "min"
                    | "minf"
                    | "mini"
                    | "clamp"
                    | "clampf"
                    | "clampi"
                    | "ceil"
                    | "ceili"
                    | "round"
                    | "roundi"
                    | "floor"
                    | "floori"
                    | "int"
                    | "float"
                    | "Vector2"
                    | "Vector2i"
            ) {
                return false;
            }
            node.child_by_field_name("arguments").is_some_and(|args| {
                named_children(args)
                    .into_iter()
                    .any(|arg| is_direct_combined_min_size_expr(arg, source, snapshot_vars))
            })
        }
        "binary_operator" | "unary_operator" | "conditional_expression" => named_children(node)
            .into_iter()
            .any(|child| is_direct_combined_min_size_expr(child, source, snapshot_vars)),
        _ => false,
    }
}

fn subtree_connects_min_size(node: Node<'_>, source: &str) -> bool {
    if matches!(node.kind(), "comment" | "string_name") {
        return false;
    }
    if node.kind() == "attribute" {
        let parts = named_children(node);
        for idx in 1..parts.len() {
            if parts[idx].kind() == "attribute_call"
                && parts[idx]
                    .named_child(0)
                    .is_some_and(|c| text(c, source) == "connect")
                && text(parts[idx - 1], source) == "minimum_size_changed"
            {
                return true;
            }
            if parts[idx].kind() == "attribute_call"
                && parts[idx]
                    .named_child(0)
                    .is_some_and(|c| text(c, source) == "connect")
                && first_arg_is_min_size_changed(parts[idx], source)
            {
                return true;
            }
        }
    }
    if node.kind() == "call"
        && node
            .named_child(0)
            .is_some_and(|c| text(c, source) == "connect")
        && first_arg_is_min_size_changed(node, source)
    {
        return true;
    }
    named_children(node)
        .into_iter()
        .any(|child| subtree_connects_min_size(child, source))
}

fn first_arg_is_min_size_changed(call_node: Node<'_>, source: &str) -> bool {
    let Some(arg_list) = call_node.child_by_field_name("arguments") else {
        return false;
    };
    let args = named_children(arg_list);
    args.first()
        .and_then(|arg| unquote_gd_string(text(*arg, source)))
        .is_some_and(|name| name == "minimum_size_changed")
}

fn is_static_fn(fn_node: Node<'_>, source: &str) -> bool {
    text(fn_node, source)
        .lines()
        .next()
        .is_some_and(|line| line.trim_start().starts_with("static "))
}

fn is_allowed_card(
    path: &str,
    class_name: &str,
    allowed: &[String],
    hierarchy: &ClassHierarchy,
) -> bool {
    allowed
        .iter()
        .any(|entry| rules::matches(entry, path) || entry == class_name)
        || hierarchy.inherits_any_owned(class_name, allowed)
}

fn receiver_class(
    owner: &str,
    self_class: &str,
    var_types: &BTreeMap<String, String>,
) -> Option<String> {
    if owner == "self" {
        return (!self_class.is_empty()).then(|| self_class.to_owned());
    }
    var_types.get(owner).cloned()
}

fn bind_param_types(fn_node: Node<'_>, source: &str, var_types: &mut BTreeMap<String, String>) {
    let Some(params) = fn_node.child_by_field_name("parameters") else {
        return;
    };
    for param in named_children(params) {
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
            var_types.insert(name, text(ty, source).trim().to_owned());
        }
    }
}

fn record_var_type(
    node: Node<'_>,
    source: &Source,
    self_class: &str,
    consts: &ConstTable,
    size_wrappers: &SizeWrapperIndex,
    var_types: &mut BTreeMap<String, String>,
) {
    let Some(name_node) = node
        .child_by_field_name("name")
        .or_else(|| node.named_child(0))
    else {
        return;
    };
    let name = text(name_node, &source.text).to_owned();
    let ty = node
        .child_by_field_name("type")
        .filter(|t| t.kind() != "inferred_type")
        .map(|t| text(t, &source.text).trim().to_owned())
        .or_else(|| {
            node.child_by_field_name("value").and_then(|val| {
                infer_expr_class(val, source, self_class, consts, size_wrappers, var_types)
            })
        });
    if let Some(cls) = ty {
        var_types.insert(name, cls);
    }
}

fn infer_expr_class(
    node: Node<'_>,
    source: &Source,
    self_class: &str,
    consts: &ConstTable,
    size_wrappers: &SizeWrapperIndex,
    var_types: &BTreeMap<String, String>,
) -> Option<String> {
    let node = unwrap_parens(node);
    match node.kind() {
        "identifier" | "name" => receiver_class(text(node, &source.text), self_class, var_types),
        "binary_operator" => {
            let op = text(node.child_by_field_name("op")?, &source.text).trim();
            if op != "as" {
                return None;
            }
            Some(
                text(node.child_by_field_name("right")?, &source.text)
                    .trim()
                    .to_owned(),
            )
        }
        "attribute" => {
            let parts = named_children(node);
            if parts.len() != 2 || parts[1].kind() != "attribute_call" {
                return None;
            }
            let owner = text(parts[0], &source.text);
            let method = text(parts[1].named_child(0)?, &source.text);
            if method == "new" {
                return Some(owner.to_owned());
            }
            let target_file = consts.resolve_class_path(&source.path, owner)?;
            size_wrappers
                .lookup_return_class(target_file, method, consts)
                .map(str::to_owned)
        }
        "call" => {
            let callee = text(node.named_child(0)?, &source.text);
            size_wrappers
                .lookup_return_class(&source.path, callee, consts)
                .map(str::to_owned)
        }
        _ => None,
    }
}
