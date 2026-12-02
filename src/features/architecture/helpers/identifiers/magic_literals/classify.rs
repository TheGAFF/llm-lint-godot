use crate::features::configuration::helpers::magic_literals::{
    MagicStringOptions, normalize_number,
};
use std::collections::BTreeSet;
use tree_sitter::Node;

const EXEMPT_CALLS: &[&str] = &[
    "print",
    "prints",
    "printt",
    "printerr",
    "print_rich",
    "print_debug",
    "print_verbose",
    "push_error",
    "push_warning",
    "tr",
    "tr_n",
    "load",
    "preload",
    "get_node",
    "get_node_or_null",
    "has_node",
    "find_child",
    "find_children",
    "tween_property",
    "tween_method",
    "set_shader_parameter",
    "get_shader_parameter",
    "add_theme_color_override",
    "add_theme_constant_override",
    "add_theme_font_override",
    "add_theme_font_size_override",
    "add_theme_icon_override",
    "add_theme_stylebox_override",
    "remove_theme_color_override",
    "remove_theme_constant_override",
    "remove_theme_font_override",
    "remove_theme_font_size_override",
    "remove_theme_icon_override",
    "remove_theme_stylebox_override",
    "get_theme_color",
    "get_theme_constant",
    "get_theme_font",
    "get_theme_font_size",
    "get_theme_icon",
    "get_theme_stylebox",
    "has_theme_color",
    "has_theme_color_override",
    "has_theme_constant",
    "has_theme_constant_override",
    "has_theme_font",
    "has_theme_font_override",
    "has_theme_font_size",
    "has_theme_font_size_override",
    "has_theme_icon",
    "has_theme_icon_override",
    "has_theme_stylebox",
    "has_theme_stylebox_override",
    "is_action_pressed",
    "is_action_just_pressed",
    "is_action_just_released",
    "get_action_strength",
    "get_setting",
    "get_setting_with_override",
    "has_setting",
    "set_setting",
    "error_string",
];

pub(super) fn decode_string(raw: &str) -> Option<String> {
    let body = raw
        .strip_prefix('&')
        .unwrap_or(raw)
        .strip_prefix('r')
        .unwrap_or_else(|| raw.strip_prefix('&').unwrap_or(raw));
    for quote in ["\"\"\"", "'''", "\"", "'"] {
        if let Some(inner) = body.strip_prefix(quote).and_then(|s| s.strip_suffix(quote)) {
            return Some(inner.to_owned());
        }
    }
    None
}

pub(super) fn is_resource_path(value: &str) -> bool {
    value.starts_with("res://") || value.starts_with("user://") || value.starts_with("uid://")
}

pub(super) fn is_trivial_string(value: &str) -> bool {
    if value.is_empty() || is_resource_path(value) {
        return true;
    }
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    if chars.next().is_none() {
        return !first.is_alphanumeric();
    }
    // Single escaped whitespace or punctuation like "\n", "\t", "\r", "\\".
    value.len() == 2 && first == '\\'
}

pub(super) fn is_prose(value: &str) -> bool {
    value.chars().any(char::is_whitespace)
}

pub(super) fn is_exempt_string(
    value: &str,
    strict_context: bool,
    options: &MagicStringOptions,
) -> bool {
    if is_trivial_string(value) || options.allowed_strings.contains(value) {
        return true;
    }
    if !strict_context && !options.check_prose && is_prose(value) {
        return true;
    }
    false
}

pub(super) fn is_exempt_call(name: &str, options: &MagicStringOptions) -> bool {
    EXEMPT_CALLS.contains(&name) || options.allowed_calls.contains(name)
}

pub(super) fn is_exempt_number(raw: &str, allowed: &BTreeSet<String>) -> bool {
    allowed.contains(&normalize_number(raw))
}

pub(super) fn is_numeric_unary(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "unary_operator" {
        return false;
    }
    let Some(operand) = node.named_child(0) else {
        return false;
    };
    if !matches!(operand.kind(), "integer" | "float") {
        return false;
    }
    let raw = &source[node.byte_range()];
    raw.starts_with('-') || raw.starts_with('+')
}

pub(super) fn is_export_variable(node: Node<'_>, source: &str, pending_export: bool) -> bool {
    if node.kind() == "export_variable_statement" {
        return true;
    }
    if !matches!(
        node.kind(),
        "variable_statement" | "onready_variable_statement"
    ) {
        return false;
    }
    if pending_export {
        return true;
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == "annotations")
        .any(|annotations| {
            let mut inner = annotations.walk();
            annotations
                .named_children(&mut inner)
                .any(|annotation| is_export_annotation(annotation, source))
        })
}

pub(super) fn is_export_annotation(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "annotation" {
        return false;
    }
    let Some(name) = node.named_child(0) else {
        return false;
    };
    let text = &source[name.byte_range()];
    text == "export" || text.starts_with("export_")
}
