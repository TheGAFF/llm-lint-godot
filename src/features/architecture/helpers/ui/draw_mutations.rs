use crate::{
    features::{
        architecture::helpers::accessibility::eval::{
            named_children, text, unquote_gd_string, unwrap_parens,
        },
        configuration::helpers::ui::CONTROL_CONTAINMENT,
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use tree_sitter::{Node, Tree};

const FORBIDDEN_DRAW_CALLS: &[&str] = &[
    "add_theme_font_override",
    "add_theme_font_size_override",
    "add_theme_stylebox_override",
    "add_theme_constant_override",
    "add_theme_icon_override",
    "remove_theme_font_override",
    "remove_theme_font_size_override",
    "remove_theme_stylebox_override",
    "remove_theme_constant_override",
    "remove_theme_icon_override",
    "set_custom_minimum_size",
];

pub(super) fn check_script(
    source: &Source,
    tree: &Tree,
    self_class: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let root = tree.root_node();
    let mut fn_bodies: BTreeMap<String, Node<'_>> = BTreeMap::new();
    for child in named_children(root) {
        if child.kind() == "function_definition"
            && let Some(name) = child.child_by_field_name("name")
            && let Some(body) = child.child_by_field_name("body")
        {
            fn_bodies.insert(text(name, &source.text).to_owned(), body);
        }
    }

    let mut draw_roots: BTreeSet<String> = BTreeSet::new();
    let mut draw_lambdas: Vec<Node<'_>> = Vec::new();
    if fn_bodies.contains_key("_draw") {
        draw_roots.insert("_draw".to_owned());
    }
    collect_draw_connections(
        root,
        &source.text,
        self_class,
        &mut draw_roots,
        &mut draw_lambdas,
    );
    if draw_roots.is_empty() && draw_lambdas.is_empty() {
        return;
    }

    let reachable = propagate_sync_calls(&fn_bodies, &draw_roots, &source.text, self_class);
    for fn_name in &reachable {
        if let Some(&body) = fn_bodies.get(fn_name) {
            check_body(source, body, fn_name, diagnostics);
        }
    }
    for lambda in draw_lambdas {
        if let Some(body) = lambda.child_by_field_name("body") {
            check_body(source, body, "draw lambda", diagnostics);
        }
    }
}

fn collect_draw_connections<'a>(
    node: Node<'a>,
    source: &str,
    self_class: &str,
    draw_roots: &mut BTreeSet<String>,
    draw_lambdas: &mut Vec<Node<'a>>,
) {
    if matches!(node.kind(), "comment" | "string" | "string_name") {
        return;
    }
    if node.kind() == "attribute" {
        inspect_attr_draw_connect(node, source, self_class, draw_roots, draw_lambdas);
    } else if node.kind() == "call" {
        inspect_bare_draw_connect(node, source, self_class, draw_roots, draw_lambdas);
    }
    for child in named_children(node) {
        collect_draw_connections(child, source, self_class, draw_roots, draw_lambdas);
    }
}

fn inspect_attr_draw_connect<'a>(
    node: Node<'a>,
    source: &str,
    self_class: &str,
    draw_roots: &mut BTreeSet<String>,
    draw_lambdas: &mut Vec<Node<'a>>,
) {
    let parts = named_children(node);
    for idx in 1..parts.len() {
        if parts[idx].kind() != "attribute_call" {
            continue;
        }
        let Some(callee) = parts[idx].named_child(0) else {
            continue;
        };
        if text(callee, source) != "connect" {
            continue;
        }
        let Some(arg_list) = parts[idx].child_by_field_name("arguments") else {
            continue;
        };
        let args = named_children(arg_list);
        if text(parts[idx - 1], source) == "draw" {
            record_connected_callback(&args, 0, source, self_class, draw_roots, draw_lambdas);
        } else if args
            .first()
            .is_some_and(|a| is_draw_signal_literal(*a, source))
        {
            record_connected_callback(&args, 1, source, self_class, draw_roots, draw_lambdas);
        }
    }
}

fn inspect_bare_draw_connect<'a>(
    node: Node<'a>,
    source: &str,
    self_class: &str,
    draw_roots: &mut BTreeSet<String>,
    draw_lambdas: &mut Vec<Node<'a>>,
) {
    let Some(callee) = node.named_child(0) else {
        return;
    };
    if text(callee, source) != "connect" {
        return;
    }
    let Some(arg_list) = node.child_by_field_name("arguments") else {
        return;
    };
    let args = named_children(arg_list);
    if args
        .first()
        .is_some_and(|a| is_draw_signal_literal(*a, source))
    {
        record_connected_callback(&args, 1, source, self_class, draw_roots, draw_lambdas);
    }
}

fn is_draw_signal_literal(node: Node<'_>, source: &str) -> bool {
    unquote_gd_string(text(node, source)).is_some_and(|s| s == "draw")
}

fn record_connected_callback<'a>(
    args: &[Node<'a>],
    cb_index: usize,
    source: &str,
    self_class: &str,
    draw_roots: &mut BTreeSet<String>,
    draw_lambdas: &mut Vec<Node<'a>>,
) {
    let Some(&cb_node) = args.get(cb_index) else {
        return;
    };
    let deferred_flag = args
        .iter()
        .skip(cb_index + 1)
        .any(|flag| text(*flag, source).contains("CONNECT_DEFERRED"));
    if deferred_flag {
        return;
    }
    let cb = unwrap_parens(cb_node);
    if cb.kind() == "lambda" {
        draw_lambdas.push(cb);
        return;
    }
    if let Some(target) = extract_sync_same_file_callable(cb, source, self_class) {
        draw_roots.insert(target);
    }
}

fn extract_sync_same_file_callable(
    node: Node<'_>,
    source: &str,
    self_class: &str,
) -> Option<String> {
    let node = unwrap_parens(node);
    match node.kind() {
        "identifier" | "name" => Some(text(node, source).to_owned()),
        "attribute" => {
            let parts = named_children(node);
            if parts.iter().any(|p| is_call_deferred_part(*p, source)) {
                return None;
            }
            let first = text(parts.first().copied()?, source);
            if first == "self" || (!self_class.is_empty() && first == self_class) {
                return parts
                    .get(1)
                    .and_then(|p| leading_ident(*p, source))
                    .map(str::to_owned);
            }
            if parts.get(1).is_some_and(|p| is_bind_call(*p, source)) {
                return Some(first.to_owned());
            }
            None
        }
        _ => None,
    }
}

fn is_call_deferred_part(node: Node<'_>, source: &str) -> bool {
    let name = if node.kind() == "attribute_call" {
        node.named_child(0).map(|c| text(c, source))
    } else {
        Some(text(node, source))
    };
    name == Some("call_deferred")
}

fn is_bind_call(node: Node<'_>, source: &str) -> bool {
    node.kind() == "attribute_call"
        && node
            .named_child(0)
            .is_some_and(|c| matches!(text(c, source), "bind" | "bindv" | "unbind"))
}

fn leading_ident<'a>(node: Node<'a>, source: &'a str) -> Option<&'a str> {
    match node.kind() {
        "identifier" | "name" => Some(text(node, source)),
        _ => None,
    }
}

fn propagate_sync_calls(
    fn_bodies: &BTreeMap<String, Node<'_>>,
    roots: &BTreeSet<String>,
    source: &str,
    self_class: &str,
) -> BTreeSet<String> {
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for root in roots {
        if fn_bodies.contains_key(root) && visited.insert(root.clone()) {
            queue.push_back(root.clone());
        }
    }
    while let Some(current) = queue.pop_front() {
        let Some(&body) = fn_bodies.get(&current) else {
            continue;
        };
        let mut callees = BTreeSet::new();
        collect_sync_callees(body, source, self_class, &mut callees);
        for callee in callees {
            if fn_bodies.contains_key(&callee) && visited.insert(callee.clone()) {
                queue.push_back(callee);
            }
        }
    }
    visited
}

fn collect_sync_callees(
    node: Node<'_>,
    source: &str,
    self_class: &str,
    callees: &mut BTreeSet<String>,
) {
    if matches!(node.kind(), "comment" | "string" | "string_name" | "lambda") {
        return;
    }
    if node.kind() == "call"
        && let Some(callee) = node.named_child(0)
    {
        callees.insert(text(callee, source).to_owned());
    } else if node.kind() == "attribute" {
        let parts = named_children(node);
        if parts.len() == 2
            && parts[1].kind() == "attribute_call"
            && let Some(method) = parts[1].named_child(0)
        {
            let recv = text(parts[0], source);
            if recv == "self" || (!self_class.is_empty() && recv == self_class) {
                callees.insert(text(method, source).to_owned());
            }
        }
    }
    for child in named_children(node) {
        collect_sync_callees(child, source, self_class, callees);
    }
}

fn check_body(source: &Source, node: Node<'_>, fn_name: &str, diagnostics: &mut Vec<Diagnostic>) {
    if matches!(node.kind(), "comment" | "string" | "string_name" | "lambda") {
        return;
    }
    match node.kind() {
        "call" => check_bare_call(source, node, fn_name, diagnostics),
        "attribute" => check_attr_call(source, node, fn_name, diagnostics),
        "assignment" => check_assignment(source, node, fn_name, diagnostics),
        _ => {}
    }
    for child in named_children(node) {
        check_body(source, child, fn_name, diagnostics);
    }
}

fn check_bare_call(
    source: &Source,
    node: Node<'_>,
    fn_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(callee) = node.named_child(0) else {
        return;
    };
    let name = text(callee, &source.text);
    if FORBIDDEN_DRAW_CALLS.contains(&name) {
        report_draw_mutation(source, node, name, fn_name, diagnostics);
    }
}

fn check_attr_call(
    source: &Source,
    node: Node<'_>,
    fn_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parts = named_children(node);
    for part in parts.iter().skip(1) {
        if part.kind() != "attribute_call" {
            continue;
        }
        let Some(callee) = part.named_child(0) else {
            continue;
        };
        let name = text(callee, &source.text);
        if FORBIDDEN_DRAW_CALLS.contains(&name) {
            report_draw_mutation(source, *part, name, fn_name, diagnostics);
        }
    }
}

fn check_assignment(
    source: &Source,
    node: Node<'_>,
    fn_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(left) = node.child_by_field_name("left") else {
        return;
    };
    let raw = text(left, &source.text).trim();
    if let Some(prop) = layout_mutation_property(raw) {
        report_draw_mutation(source, node, prop, fn_name, diagnostics);
    }
}

fn layout_mutation_property(raw: &str) -> Option<&'static str> {
    if raw == "custom_minimum_size"
        || raw == "custom_minimum_size.x"
        || raw == "custom_minimum_size.y"
        || raw.ends_with(".custom_minimum_size")
        || raw.ends_with(".custom_minimum_size.x")
        || raw.ends_with(".custom_minimum_size.y")
    {
        return Some("custom_minimum_size");
    }
    if raw == "autowrap_mode" || raw.ends_with(".autowrap_mode") {
        return Some("autowrap_mode");
    }
    if raw == "theme" || raw.ends_with(".theme") {
        return Some("theme");
    }
    None
}

fn report_draw_mutation(
    source: &Source,
    node: Node<'_>,
    op: &str,
    fn_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let line = node.start_position().row + 1;
    let col = column(node.start_byte(), &source.text);
    diagnostics.push(issue(
        &source.path,
        line,
        col,
        CONTROL_CONTAINMENT,
        op,
        &format!("synchronous layout/theme mutation '{op}' inside draw callback '{fn_name}'"),
        "defer layout or theme overrides with call_deferred() or apply them in _theme_changed / minimum_size_changed instead of during draw",
    ));
}
