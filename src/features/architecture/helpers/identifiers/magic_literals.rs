mod classify;
mod duplicates;

use super::{children, text};
use crate::{
    features::{
        architecture::helpers::sources::ScriptTrees,
        cache::models::{CachedConstEntry, CachedFileRow},
        configuration::{
            helpers::magic_literals::{
                MAGIC_NUMBER, MAGIC_STRING, MagicNumberOptions, MagicStringOptions,
                magic_number_options, magic_string_options,
            },
            models::Project,
            rules,
        },
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome, Source},
    },
};
use classify::{
    decode_string, is_exempt_call, is_exempt_number, is_exempt_string, is_export_annotation,
    is_export_variable, is_numeric_unary,
};
use rayon::prelude::*;
use tree_sitter::Node;

const EXPECTED_STRING_DOMAIN: &str =
    "Extract to a shared enum, typed StringName (&\"...\") constant, or class constant";
const EXPECTED_STRING_GENERAL: &str =
    "Extract to a typed constant (const/enum) or shared *_constants.gd module";
const EXPECTED_NUMBER: &str = "Extract to a named constant, enum, or shared *_constants.gd module";

#[derive(Clone, Copy, Default)]
struct Context {
    strict_string: bool,
    exempt_string: bool,
}

struct Checker<'a, 'b> {
    source: &'a Source,
    check_strings: bool,
    check_numbers: bool,
    string_options: MagicStringOptions,
    number_options: MagicNumberOptions,
    diagnostics: &'b mut Vec<Diagnostic>,
}

pub(crate) fn extract_magic_and_consts(
    project: &Project,
    source: &Source,
    tree: &tree_sitter::Tree,
) -> (Vec<Diagnostic>, Vec<CachedConstEntry>) {
    let diags = check_source_tree(project, source, tree);
    let consts = duplicates::extract_cached_consts(project, source, tree);
    (diags, consts)
}

pub(super) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cached_files: Option<&std::collections::BTreeMap<String, CachedFileRow>>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    let (per_source, duplicate_diags) = rayon::join(
        || {
            corpus
                .sources
                .par_iter()
                .filter(|source| source.path.ends_with(".gd"))
                .map(|source| {
                    if let Some(payload) = cached_files
                        .and_then(|files| files.get(&source.path))
                        .and_then(|row| row.summary.source.as_ref())
                        .map(|(payload, _)| payload)
                    {
                        return Ok(payload.magic_diagnostics.clone());
                    }
                    check_source(project, source, trees)
                })
                .collect::<Outcome<Vec<_>>>()
        },
        || {
            let mut items = Vec::new();
            duplicates::check(project, corpus, trees, cached_files, &mut items);
            items
        },
    );
    for items in per_source? {
        diagnostics.extend(items);
    }
    diagnostics.extend(duplicate_diags);
    Ok(())
}

fn check_source(
    project: &Project,
    source: &Source,
    trees: &ScriptTrees,
) -> Outcome<Vec<Diagnostic>> {
    let tree = trees
        .get(&source.path)
        .ok_or("Missing GDScript syntax tree")?;
    Ok(check_source_tree(project, source, tree))
}

fn check_source_tree(
    project: &Project,
    source: &Source,
    tree: &tree_sitter::Tree,
) -> Vec<Diagnostic> {
    let check_strings = rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        MAGIC_STRING,
        &source.path,
        "error",
    ) != "off";
    let check_numbers = rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        MAGIC_NUMBER,
        &source.path,
        "error",
    ) != "off";
    if !check_strings && !check_numbers {
        return Vec::new();
    }
    let mut diagnostics = Vec::new();
    let mut checker = Checker {
        source,
        check_strings,
        check_numbers,
        string_options: magic_string_options(
            &project.settings.rules,
            &project.settings.overrides,
            &source.path,
        ),
        number_options: magic_number_options(
            &project.settings.rules,
            &project.settings.overrides,
            &source.path,
        ),
        diagnostics: &mut diagnostics,
    };
    checker.visit_block(tree.root_node(), Context::default());
    diagnostics
}

impl Checker<'_, '_> {
    fn raw(&self, node: Node<'_>) -> &str {
        text(node, &self.source.text)
    }

    fn visit_block(&mut self, node: Node<'_>, context: Context) {
        let mut pending_export = false;
        for child in children(node) {
            if child.kind() == "annotation" {
                pending_export |= is_export_annotation(child, &self.source.text);
                continue;
            }
            if matches!(child.kind(), "comment" | "region" | "end_region") {
                continue;
            }
            let skip = is_export_variable(child, &self.source.text, pending_export);
            pending_export = false;
            if skip {
                continue;
            }
            self.visit(child, context);
        }
    }

    fn visit(&mut self, node: Node<'_>, context: Context) {
        match node.kind() {
            "comment" | "region" | "end_region" | "annotation" | "annotations"
            | "const_statement" | "constant_statement" | "enum_definition" | "node_path"
            | "get_node" | "extends_statement" => return,
            "class_definition" => {
                if let Some(body) = node.child_by_field_name("body") {
                    self.visit_block(body, Context::default());
                }
                return;
            }
            "string" | "string_name" => {
                self.check_string(node, context);
                return;
            }
            "integer" | "float" => {
                self.check_number(node);
                return;
            }
            "unary_operator" if is_numeric_unary(node, &self.source.text) => {
                self.check_number(node);
                return;
            }
            "binary_operator" => {
                self.visit_binary(node, context);
                return;
            }
            "match_statement" => {
                self.visit_match(node, context);
                return;
            }
            "pair" => {
                self.visit_pair(node, context);
                return;
            }
            "subscript" => {
                self.visit_subscript(node, context);
                return;
            }
            "array" => {
                let child_ctx = Context {
                    strict_string: context.strict_string,
                    exempt_string: false,
                };
                for child in children(node) {
                    self.visit(child, child_ctx);
                }
                return;
            }
            "call" => {
                self.visit_call(node, context);
                return;
            }
            "attribute" => {
                self.visit_attribute(node, context);
                return;
            }
            _ => (),
        }
        let child_ctx = Context {
            strict_string: context.strict_string,
            exempt_string: false,
        };
        for child in children(node) {
            self.visit(child, child_ctx);
        }
    }

    fn visit_binary(&mut self, node: Node<'_>, context: Context) {
        let Some(op) = node.child_by_field_name("op") else {
            return;
        };
        let op_text = self.raw(op);
        let left = node.child_by_field_name("left");
        let right = node.child_by_field_name("right");
        if op_text == "%" {
            if let Some(left) = left {
                self.visit(
                    left,
                    Context {
                        strict_string: false,
                        exempt_string: true,
                    },
                );
            }
            if let Some(right) = right {
                self.visit(right, Context::default());
            }
            return;
        }
        let strict = context.strict_string || matches!(op_text, "==" | "!=" | "in" | "not in");
        let child_ctx = Context {
            strict_string: strict,
            exempt_string: false,
        };
        if let Some(left) = left {
            self.visit(left, child_ctx);
        }
        if let Some(right) = right {
            self.visit(right, child_ctx);
        }
    }

    fn visit_match(&mut self, node: Node<'_>, context: Context) {
        if let Some(value) = node.child_by_field_name("value") {
            self.visit(value, Context::default());
        }
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        for section in children(body) {
            self.visit_match_section(section, context);
        }
    }

    fn visit_match_section(&mut self, section: Node<'_>, context: Context) {
        let pattern_ctx = Context {
            strict_string: true,
            exempt_string: false,
        };
        for child in children(section) {
            let child_ctx = if child.kind() == "body" {
                context
            } else {
                pattern_ctx
            };
            self.visit(child, child_ctx);
        }
    }

    fn visit_pair(&mut self, node: Node<'_>, _context: Context) {
        if let Some(left) = node.child_by_field_name("left") {
            self.visit(
                left,
                Context {
                    strict_string: true,
                    exempt_string: false,
                },
            );
        }
        if let Some(value) = node.child_by_field_name("value") {
            self.visit(value, Context::default());
        }
    }

    fn visit_subscript(&mut self, node: Node<'_>, _context: Context) {
        let mut parts = children(node);
        if let Some(base) = parts.next() {
            self.visit(base, Context::default());
        }
        for index in parts {
            self.visit(
                index,
                Context {
                    strict_string: true,
                    exempt_string: false,
                },
            );
        }
    }

    fn visit_call(&mut self, node: Node<'_>, _context: Context) {
        let Some(callee) = node.named_child(0) else {
            return;
        };
        let name = self.raw(callee);
        let is_assert = name == "assert";
        let exempt_all = is_exempt_call(name, &self.string_options);
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return;
        };
        for (index, argument) in children(arguments).enumerate() {
            let exempt = exempt_all || (is_assert && index >= 1);
            self.visit(
                argument,
                Context {
                    strict_string: false,
                    exempt_string: exempt,
                },
            );
        }
    }

    fn visit_attribute(&mut self, node: Node<'_>, _context: Context) {
        let format_call = children(node)
            .last()
            .filter(|part| part.kind() == "attribute_call")
            .and_then(|part| part.named_child(0))
            .is_some_and(|name| self.raw(name) == "format");
        for (index, part) in children(node).enumerate() {
            if index == 0 && format_call {
                self.visit(
                    part,
                    Context {
                        strict_string: false,
                        exempt_string: true,
                    },
                );
                continue;
            }
            if part.kind() == "attribute_call" {
                self.visit_attribute_call(part);
            } else if part.kind() == "attribute_subscript" {
                self.visit_subscript(part, Context::default());
            } else {
                self.visit(part, Context::default());
            }
        }
    }

    fn visit_attribute_call(&mut self, node: Node<'_>) {
        let method = node.named_child(0).map_or("", |name| self.raw(name));
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return;
        };
        let exempt_all = is_exempt_call(method, &self.string_options);
        let lookup_key = matches!(method, "get" | "has" | "erase" | "get_or_add" | "set");
        for (index, argument) in children(arguments).enumerate() {
            self.visit(
                argument,
                Context {
                    strict_string: lookup_key && index == 0,
                    exempt_string: exempt_all,
                },
            );
        }
    }

    fn check_string(&mut self, node: Node<'_>, context: Context) {
        if !self.check_strings || context.exempt_string {
            return;
        }
        let raw = self.raw(node);
        let Some(decoded) = decode_string(raw) else {
            return;
        };
        if is_exempt_string(&decoded, context.strict_string, &self.string_options) {
            return;
        }
        let expected = if context.strict_string {
            EXPECTED_STRING_DOMAIN
        } else {
            EXPECTED_STRING_GENERAL
        };
        self.diagnostics.push(issue(
            &self.source.path,
            node.start_position().row + 1,
            column(node.start_byte(), &self.source.text),
            MAGIC_STRING,
            "<literal>",
            raw,
            expected,
        ));
    }

    fn check_number(&mut self, node: Node<'_>) {
        if !self.check_numbers {
            return;
        }
        let raw = self.raw(node);
        if is_exempt_number(raw, &self.number_options.allowed_numbers) {
            return;
        }
        self.diagnostics.push(issue(
            &self.source.path,
            node.start_position().row + 1,
            column(node.start_byte(), &self.source.text),
            MAGIC_NUMBER,
            "<literal>",
            raw,
            EXPECTED_NUMBER,
        ));
    }
}
