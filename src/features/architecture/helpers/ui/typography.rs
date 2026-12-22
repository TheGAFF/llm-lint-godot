use super::checks::{EPS, FileUiPolicy, contains_num, fmt_list, fmt_num};
use crate::{
    features::{
        architecture::helpers::accessibility::{
            eval::{
                ConstTable, EvalOutcome, LocalValue, conditional_branches, named_children,
                parse_number, text, unquote_gd_string, unwrap_parens,
            },
            wrappers::{font_size_arg_index, is_font_size_property},
        },
        configuration::helpers::ui::FONT_SCALE,
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Tree};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneSection {
    Other,
    Node,
    LabelSettings,
    Theme,
}

pub(super) fn check_scene(
    source: &Source,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_font_scale {
        return;
    }
    let mut root_type = SceneSection::Other;
    let mut section = SceneSection::Other;
    for (index, raw_line) in source.text.lines().enumerate() {
        let line_no = index + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') {
            section = next_scene_section(trimmed, &mut root_type);
            continue;
        }
        check_bbcode(source, trimmed, line_no, policy, diagnostics);
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let relevant = (section == SceneSection::Node
            && key.starts_with("theme_override_font_sizes/"))
            || (section == SceneSection::LabelSettings && key == "font_size")
            || (section == SceneSection::Theme && key == "default_font_size");
        if relevant && let Some(size) = parse_number(value.trim()) {
            check_size_value(source, line_no, 1, key, size, policy, diagnostics);
        }
    }
}

pub(super) fn check_script(
    source: &Source,
    tree: &Tree,
    policy: &FileUiPolicy,
    consts: &ConstTable,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_font_scale {
        return;
    }
    let mut checker = ScriptFontScaleChecker {
        source,
        policy,
        consts,
        diagnostics,
    };
    checker.visit(tree.root_node(), &mut BTreeMap::new());
}

struct ScriptFontScaleChecker<'a, 'b> {
    source: &'a Source,
    policy: &'a FileUiPolicy,
    consts: &'a ConstTable,
    diagnostics: &'b mut Vec<Diagnostic>,
}

impl ScriptFontScaleChecker<'_, '_> {
    fn visit(&mut self, node: Node<'_>, locals: &mut BTreeMap<String, LocalValue>) {
        if node.kind() == "comment" {
            return;
        }
        if node.kind() == "string" {
            if let Some(decoded) = unquote_gd_string(text(node, &self.source.text)) {
                check_bbcode(
                    self.source,
                    &decoded,
                    node.start_position().row + 1,
                    self.policy,
                    self.diagnostics,
                );
            }
            return;
        }
        match node.kind() {
            "function_definition" | "lambda" => {
                let mut fn_locals = if node.kind() == "lambda" {
                    locals.clone()
                } else {
                    BTreeMap::new()
                };
                if let Some(body) = node.child_by_field_name("body") {
                    self.visit(body, &mut fn_locals);
                }
                return;
            }
            "if_statement" | "while_statement" | "for_statement" | "match_statement" => {
                for child in named_children(node) {
                    let mut branch = locals.clone();
                    self.visit(child, &mut branch);
                }
                return;
            }
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.record_var(node, locals);
            }
            "assignment" => self.check_assignment(node, locals),
            "call" => self.check_bare_call(node, locals),
            "attribute" => self.check_attr_call(node, locals),
            _ => {}
        }
        for child in named_children(node) {
            self.visit(child, locals);
        }
    }

    fn record_var(&self, node: Node<'_>, locals: &mut BTreeMap<String, LocalValue>) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        if let Some(val) = node.child_by_field_name("value")
            && let Some(num) =
                self.consts
                    .eval_scalar(&self.source.path, val, &self.source.text, locals)
        {
            locals.insert(name, LocalValue::Scalar(EvalOutcome::Known(num, None)));
        } else {
            locals.remove(&name);
        }
    }

    fn check_assignment(&mut self, node: Node<'_>, locals: &mut BTreeMap<String, LocalValue>) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        if matches!(left.kind(), "identifier" | "name") {
            let name = text(left, &self.source.text).to_owned();
            if let Some(num) =
                self.consts
                    .eval_scalar(&self.source.path, right, &self.source.text, locals)
            {
                locals.insert(name, LocalValue::Scalar(EvalOutcome::Known(num, None)));
            } else {
                locals.remove(&name);
            }
            return;
        }
        if is_font_size_property(left, &self.source.text) {
            let line = node.start_position().row + 1;
            let col = column(node.start_byte(), &self.source.text);
            self.check_expr(right, line, col, text(left, &self.source.text), locals);
        }
    }

    fn check_bare_call(&mut self, node: Node<'_>, locals: &BTreeMap<String, LocalValue>) {
        let Some(callee) = node.named_child(0) else {
            return;
        };
        let Some(arg_list) = node.child_by_field_name("arguments") else {
            return;
        };
        let method = text(callee, &self.source.text);
        let args = named_children(arg_list);
        if let Some(idx) = font_size_arg_index(method, args.len()) {
            let line = node.start_position().row + 1;
            let col = column(node.start_byte(), &self.source.text);
            self.check_expr(args[idx], line, col, method, locals);
        }
    }

    fn check_attr_call(&mut self, node: Node<'_>, locals: &BTreeMap<String, LocalValue>) {
        let parts = named_children(node);
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        for part in parts.into_iter().skip(1) {
            if part.kind() != "attribute_call" {
                continue;
            }
            let Some(callee) = part.named_child(0) else {
                continue;
            };
            let Some(arg_list) = part.child_by_field_name("arguments") else {
                continue;
            };
            let method = text(callee, &self.source.text);
            let args = named_children(arg_list);
            if let Some(idx) = font_size_arg_index(method, args.len()) {
                self.check_expr(args[idx], line, col, method, locals);
            }
        }
    }

    fn check_expr(
        &mut self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        item: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) {
        let mut sizes = Vec::new();
        self.collect_expr_sizes(expr, locals, &mut sizes);
        let mut seen = BTreeSet::new();
        for size in sizes {
            let formatted = fmt_num(size);
            if seen.insert(formatted) {
                check_size_value(
                    self.source,
                    line,
                    col,
                    item,
                    size,
                    self.policy,
                    self.diagnostics,
                );
            }
        }
    }

    fn collect_expr_sizes(
        &self,
        expr: Node<'_>,
        locals: &BTreeMap<String, LocalValue>,
        out: &mut Vec<f64>,
    ) {
        let node = unwrap_parens(expr);
        if node.kind() == "conditional_expression" {
            for branch in conditional_branches(node) {
                self.collect_expr_sizes(branch, locals, out);
            }
            return;
        }
        if let Some(val) =
            self.consts
                .eval_scalar(&self.source.path, node, &self.source.text, locals)
        {
            out.push(val);
        }
    }
}

fn check_bbcode(
    source: &Source,
    raw: &str,
    line_no: usize,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut cursor = raw;
    while let Some(pos) = cursor.find("[font_size=") {
        let rest = &cursor[pos + "[font_size=".len()..];
        let Some(end) = rest.find(']') else {
            break;
        };
        if let Some(size) = parse_number(rest[..end].trim()) {
            check_size_value(source, line_no, 1, "[font_size]", size, policy, diagnostics);
        }
        cursor = &rest[end + 1..];
    }
}

fn check_size_value(
    source: &Source,
    line: usize,
    col: usize,
    item: &str,
    size: f64,
    policy: &FileUiPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if size <= EPS {
        return;
    }
    let typo = &policy.typography;
    if contains_num(&typo.allowed_sizes, size) || size >= typo.hero_min_size - EPS {
        return;
    }
    diagnostics.push(issue(
        &source.path,
        line,
        col,
        FONT_SCALE,
        item,
        &format!("font size {}px", fmt_num(size)),
        &format!(
            "one of [{}]px or >= {}px",
            fmt_list(&typo.allowed_sizes),
            fmt_num(typo.hero_min_size)
        ),
    ));
}

fn next_scene_section(header: &str, root_type: &mut SceneSection) -> SceneSection {
    if header.starts_with("[gd_resource ") {
        *root_type = section_from_type(header);
        SceneSection::Other
    } else if header.starts_with("[node ") {
        SceneSection::Node
    } else if header.starts_with("[sub_resource ") {
        section_from_type(header)
    } else if header == "[resource]" {
        *root_type
    } else {
        SceneSection::Other
    }
}

fn section_from_type(header: &str) -> SceneSection {
    if header.contains("type=\"LabelSettings\"") {
        SceneSection::LabelSettings
    } else if header.contains("type=\"Theme\"") {
        SceneSection::Theme
    } else {
        SceneSection::Other
    }
}
