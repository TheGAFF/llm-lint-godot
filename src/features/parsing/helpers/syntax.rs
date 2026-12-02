use crate::shared::models::{Function, Token};
use std::collections::BTreeSet;
use tree_sitter::Node;

mod duplicate_units;

pub fn resource_loader_alias(node: Node<'_>, text: &str, receiver: &str) -> bool {
    let scopes: Vec<_> = std::iter::successors(Some(node), tree_sitter::Node::parent)
        .filter(|parent| matches!(parent.kind(), "function_definition" | "source"))
        .collect();
    scopes
        .iter()
        .any(|scope| loader_binding(*scope, text, receiver))
}

fn loader_binding(node: Node<'_>, text: &str, receiver: &str) -> bool {
    if matches!(
        node.kind(),
        "variable_statement" | "const_statement" | "constant_statement"
    ) && node
        .child_by_field_name("name")
        .is_some_and(|name| value(name, text) == receiver)
        && node
            .child_by_field_name("value")
            .is_some_and(|value_node| value(value_node, text) == "ResourceLoader")
    {
        return true;
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| !matches!(child.kind(), "function_definition" | "lambda"))
        .any(|child| loader_binding(child, text, receiver))
}

pub fn code_lines(node: Node<'_>, text: &str) -> usize {
    let mut rows = vec![0_u64; node.end_position().row / 64 + 1];
    mark_code_lines(node, text, &mut rows);
    rows.iter().map(|word| word.count_ones() as usize).sum()
}

fn mark_code_lines(node: Node<'_>, text: &str, rows: &mut [u64]) {
    if matches!(node.kind(), "comment" | "region" | "end_region")
        || node.start_byte() == node.end_byte()
    {
        return;
    }
    if node.child_count() == 0 || node.kind() == "string" {
        if value(node, text).trim().is_empty() {
            return;
        }
        for row in node.start_position().row..=node.end_position().row {
            if let Some(word) = rows.get_mut(row / 64) {
                *word |= 1_u64 << (row % 64);
            }
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        mark_code_lines(child, text, rows);
    }
}

pub fn function_summary(node: Node<'_>, text: &str, name: String) -> Function {
    let end_line = node
        .child_by_field_name("body")
        .map_or(0, |body| last_token_end_line(body, text));
    let mut cursor = node.walk();
    let static_method = node
        .named_children(&mut cursor)
        .any(|child| child.kind() == "static_keyword");
    Function {
        fingerprint: String::new(),
        semantic: Vec::new(),
        operators: Vec::new(),
        data_only: false,
        name,
        static_method,
        line: node.start_position().row + 1,
        end_line,
        column: column_at(node, text),
        tokens: Vec::new(),
        shape: Vec::new(),
        blockers: Vec::new(),
    }
}

fn last_token_end_line(node: Node<'_>, text: &str) -> usize {
    if matches!(node.kind(), "comment" | "region" | "end_region")
        || node.start_byte() == node.end_byte()
    {
        return 0;
    }
    if node.child_count() == 0 || node.kind() == "string" {
        return if value(node, text).trim().is_empty() {
            0
        } else {
            node.end_position().row + 1
        };
    }
    let mut cursor = node.walk();
    let mut last = 0;
    for child in node.children(&mut cursor) {
        let candidate = last_token_end_line(child, text);
        if candidate > 0 {
            last = candidate;
        }
    }
    last
}

pub fn tokens(node: Node<'_>, text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    leaves(node, text, &mut tokens);
    tokens
}

pub fn function_unit(node: Node<'_>, text: &str, name: String) -> Function {
    let body = node.child_by_field_name("body");
    let mut tokens = body.map_or_else(Vec::new, |body| tokens(body, text));
    let end_line = tokens.last().map_or(0, |token| token.end_line);
    let (fingerprint, semantic, operators, data_only) =
        duplicate_units::describe(node, text, &mut tokens);
    let mut shape = Vec::new();
    if let Some(body) = body {
        structure(body, &mut shape);
    }
    let mut blockers = BTreeSet::new();
    for token in &tokens {
        if token.kind == "identifier"
            && token
                .text
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            blockers.insert(format!(
                "References type or captured constant {}",
                token.text
            ));
        }
        if [
            "self",
            "super",
            "await",
            "emit_signal",
            "emit",
            "get_node",
            "FileAccess",
            "ResourceLoader",
            "ResourceSaver",
            "DirAccess",
        ]
        .contains(&token.text.as_str())
        {
            blockers.insert(format!("Depends on {}", token.text));
        }
    }
    let mut cursor = node.walk();
    let static_method = node
        .named_children(&mut cursor)
        .any(|child| child.kind() == "static_keyword");
    if !static_method {
        blockers.insert("Instance method; inspect state and node dependencies".into());
    }
    Function {
        fingerprint,
        semantic,
        operators,
        data_only,
        name,
        static_method,
        line: node.start_position().row + 1,
        end_line,
        column: column_at(node, text),
        tokens,
        shape,
        blockers: blockers.into_iter().collect(),
    }
}

fn structure(node: Node<'_>, shape: &mut Vec<&'static str>) {
    if matches!(node.kind(), "comment" | "region" | "end_region") {
        return;
    }
    if node.is_named() {
        shape.push(node.kind());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        structure(child, shape);
    }
}

fn leaves(node: Node<'_>, text: &str, tokens: &mut Vec<Token>) {
    if matches!(node.kind(), "comment" | "region" | "end_region")
        || node.start_byte() == node.end_byte()
    {
        return;
    }
    if node.child_count() == 0 || node.kind() == "string" {
        let value = value(node, text);
        if value.trim().is_empty() {
            return;
        }
        tokens.push(Token {
            binding: None,
            text: value.into(),
            kind: node.kind(),
            start: node.start_byte(),
            end: node.end_byte(),
            line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            column: column_at(node, text),
        });
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        leaves(child, text, tokens);
    }
}

pub fn column_at(node: Node<'_>, text: &str) -> usize {
    let offset = node.start_byte();
    let line_start = text[..offset].rfind('\n').map_or(0, |index| index + 1);
    let prefix = &text[line_start..offset];
    if prefix.is_ascii() {
        prefix.len() + 1
    } else {
        prefix.chars().count() + 1
    }
}

pub fn column(offset: usize, text: &str) -> usize {
    let line_start = text[..offset].rfind('\n').map_or(0, |index| index + 1);
    let prefix = &text[line_start..offset];
    if prefix.is_ascii() {
        prefix.len() + 1
    } else {
        prefix.chars().count() + 1
    }
}

fn value<'a>(node: Node<'_>, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

pub fn unquote(value: &str) -> String {
    value
        .trim_start_matches('&')
        .trim_start_matches('^')
        .trim_matches(['\'', '"'])
        .replace("\\\"", "\"")
        .replace("\\'", "'")
}
