pub(super) mod contrast;
mod contrast_helpers;
mod contrast_scenes;
mod contrast_scripts;
pub(super) mod eval;
pub(super) mod focus_and_touch;
mod scenes;
pub(in crate::features::architecture::helpers) mod wrappers;

use super::sources::ScriptTrees;
use crate::{
    features::{
        cache::{helpers::policy::sha256_hex, models::CacheSession},
        configuration::{
            helpers::accessibility::{MIN_FONT_SIZE, is_enabled_anywhere, min_font_size_options},
            models::Project,
            rules,
        },
        parsing::{
            helpers::column,
            parsers::{parse_tree, script_parser},
        },
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome, Source},
    },
};
use eval::{
    ConstTable, LocalValue, SinkComponent, collect_violations, named_children, text,
    unquote_gd_string,
};
use rayon::prelude::*;
use scenes::{check_bbcode_line, format_size};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use tree_sitter::Node;
use wrappers::{
    ParamSink, WrapperIndex, font_size_arg_index, is_font_size_property,
    resolve_member_array_field, resolve_receiver_file,
};

const ACCESSIBILITY_SIG_VERSION: &str = "v2";

type AccessibilityPatch = (String, String, String, Vec<Diagnostic>);

#[derive(Clone, Default)]
struct VisitScope {
    locals: BTreeMap<String, LocalValue>,
    var_types: BTreeMap<String, String>,
}

pub(super) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cache: Option<&CacheSession>,
    stub_sig: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<Vec<AccessibilityPatch>> {
    if !is_enabled_anywhere(&project.settings.rules, &project.settings.overrides) {
        return Ok(Vec::new());
    }
    let consts = ConstTable::build(corpus, trees);
    let global_min = min_font_size_options(&project.settings.rules, &project.settings.overrides, "")
        .min_size as f64;
    let full_overrides = wrappers::load_full_candidates(&project.root, corpus, cache);
    let wrapper_index = wrappers::discover(corpus, trees, &full_overrides, &consts, global_min);
    let acc_sig = stub_sig.map(|base| compute_accessibility_sig(base, &wrapper_index));
    let per_source = corpus
        .sources
        .par_iter()
        .map(|source| {
            check_source(
                project,
                source,
                trees,
                &full_overrides,
                &consts,
                &wrapper_index,
                cache,
                acc_sig.as_deref(),
            )
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut patches = Vec::new();
    for (items, patch) in per_source {
        diagnostics.extend(items);
        if let Some(patch) = patch {
            patches.push(patch);
        }
    }
    Ok(patches)
}

fn compute_accessibility_sig(stub_sig: &str, wrappers: &WrapperIndex<'_>) -> String {
    let mut payload = String::from(ACCESSIBILITY_SIG_VERSION);
    payload.push('|');
    payload.push_str(stub_sig);
    for ((path, func), sinks) in &wrappers.sinks {
        payload.push('|');
        payload.push_str(path);
        payload.push(':');
        payload.push_str(func);
        payload.push('=');
        for sink in sinks {
            payload.push_str(&sink.index.to_string());
            payload.push(sink.component.tag());
            payload.push(',');
        }
    }
    for ((path, field), comps) in &wrappers.array_sinks {
        payload.push('|');
        payload.push_str(path);
        payload.push('#');
        payload.push_str(field);
        payload.push('=');
        for comp in comps {
            payload.push(comp.tag());
            payload.push(',');
        }
    }
    sha256_hex(payload.as_bytes())
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal parallel worker threads read-only indexes and cache context without cloning"
)]
fn check_source(
    project: &Project,
    source: &Source,
    trees: &ScriptTrees,
    full_overrides: &BTreeMap<String, (String, tree_sitter::Tree)>,
    consts: &ConstTable,
    wrappers: &WrapperIndex<'_>,
    cache: Option<&CacheSession>,
    acc_sig: Option<&str>,
) -> Outcome<(Vec<Diagnostic>, Option<AccessibilityPatch>)> {
    let level = rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        MIN_FONT_SIZE,
        &source.path,
        "off",
    );
    if level == "off" {
        return Ok((Vec::new(), None));
    }
    let min_size = min_font_size_options(
        &project.settings.rules,
        &project.settings.overrides,
        &source.path,
    )
    .min_size;
    let mut diagnostics = Vec::new();
    if source.path.ends_with(".tscn") || source.path.ends_with(".tres") {
        scenes::check_source(source, min_size, &mut diagnostics);
        return Ok((diagnostics, None));
    }
    if !source.path.ends_with(".gd") {
        return Ok((diagnostics, None));
    }
    if let (Some(session), Some(sig)) = (cache, acc_sig)
        && let Some(file_row) = session.files.get(&source.path)
        && let Some(effect) = session.script_effects.get(&source.path)
        && effect.sha256 == file_row.sha256
        && effect.accessibility_sig == sig
    {
        return Ok((effect.accessibility_diagnostics.clone(), None));
    }
    let owned_full;
    let owned_source;
    let (active_source, tree) =
        if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
            owned_source = clone_with_text(source, full_text.clone());
            (&owned_source, full_tree)
        } else if cache
            .and_then(|session| session.files.get(&source.path))
            .and_then(|row| row.summary.source.as_ref())
            .and_then(|(payload, _)| payload.stub_text.as_ref())
            .is_some_and(|stub| stub == &source.text && stub.len() != fs_len(project, &source.path))
        {
            let full_text = fs::read_to_string(project.root.join(&source.path))?;
            let mut parser = script_parser()?;
            owned_full = parse_tree(&mut parser, &full_text)?;
            owned_source = clone_with_text(source, full_text);
            (&owned_source, &owned_full)
        } else {
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            (source, tree)
        };
    let mut checker = ScriptChecker {
        source: active_source,
        consts,
        wrappers,
        min_size,
        diagnostics: &mut diagnostics,
    };
    checker.check_wrapper_defaults();
    checker.visit(tree.root_node(), &mut VisitScope::default());
    let patch = if let (Some(session), Some(sig)) = (cache, acc_sig)
        && let Some(file_row) = session.files.get(&source.path)
    {
        Some((
            source.path.clone(),
            file_row.sha256.clone(),
            sig.to_owned(),
            diagnostics.clone(),
        ))
    } else {
        None
    };
    Ok((diagnostics, patch))
}

fn fs_len(project: &Project, path: &str) -> usize {
    project
        .root
        .join(path)
        .metadata()
        .map_or(0, |meta| usize::try_from(meta.len()).unwrap_or(0))
}

fn clone_with_text(source: &Source, text: String) -> Source {
    Source {
        path: source.path.clone(),
        text,
        owner: source.owner.clone(),
        layer: source.layer.clone(),
        testing: source.testing,
        class_name: source.class_name.clone(),
        base: source.base.clone(),
        functions: Vec::new(),
        references: Vec::new(),
        class_uses: Vec::new(),
        diagnostics: Vec::new(),
        code_lines: source.code_lines,
        instance_state: source.instance_state,
        native_suppressions: Vec::new(),
        first_content_line: source.first_content_line,
        lint_suppressions: Vec::new(),
        io_references: Vec::new(),
        ext_resources: Vec::new(),
    }
}

struct ScriptChecker<'a, 'b> {
    source: &'a Source,
    consts: &'a ConstTable,
    wrappers: &'a WrapperIndex<'a>,
    min_size: usize,
    diagnostics: &'b mut Vec<Diagnostic>,
}

impl ScriptChecker<'_, '_> {
    fn check_wrapper_defaults(&mut self) {
        let empty = BTreeMap::new();
        for ((path, func_name), sinks) in &self.wrappers.sinks {
            if path != &self.source.path {
                continue;
            }
            let Some(meta) = self.wrappers.funcs.get(&(path.clone(), func_name.clone())) else {
                continue;
            };
            self.check_func_defaults(meta, sinks, &empty);
        }
    }

    fn check_func_defaults(
        &mut self,
        meta: &wrappers::FuncMeta<'_>,
        sinks: &BTreeSet<ParamSink>,
        empty: &BTreeMap<String, LocalValue>,
    ) {
        for &sink in sinks {
            let Some(default_node) = meta.default_nodes.get(sink.index).and_then(|node| *node)
            else {
                continue;
            };
            let Some(param) = meta.params.get(sink.index) else {
                continue;
            };
            self.report_component_if_small(
                default_node,
                sink.component,
                param.default_line.unwrap_or(1),
                param.default_column.unwrap_or(1),
                &param.name,
                empty,
            );
        }
    }

    fn visit(&mut self, node: Node<'_>, scope: &mut VisitScope) {
        if node.kind() == "comment" {
            return;
        }
        if node.kind() == "string" {
            if let Some(decoded) = unquote_gd_string(text(node, &self.source.text)) {
                check_bbcode_line(
                    self.source,
                    &decoded,
                    node.start_position().row + 1,
                    self.min_size,
                    self.diagnostics,
                );
            }
            return;
        }
        match node.kind() {
            "function_definition" | "lambda" => {
                let mut fn_scope = if node.kind() == "lambda" {
                    scope.clone()
                } else {
                    VisitScope::default()
                };
                self.bind_param_types(node, &mut fn_scope);
                if let Some(body) = node.child_by_field_name("body") {
                    self.visit(body, &mut fn_scope);
                }
                return;
            }
            "for_statement" => {
                let mut branch = scope.clone();
                if let Some(left) = node.child_by_field_name("left")
                    && let Some(ty) =
                        self.consts
                            .declared_type_path(&self.source.path, node, &self.source.text)
                {
                    branch
                        .var_types
                        .insert(text(left, &self.source.text).to_owned(), ty.to_owned());
                }
                for child in named_children(node) {
                    self.visit(child, &mut branch);
                }
                return;
            }
            "if_statement" | "while_statement" | "match_statement" => {
                for child in named_children(node) {
                    let mut branch_scope = scope.clone();
                    self.visit(child, &mut branch_scope);
                }
                return;
            }
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.record_var_binding(node, scope);
            }
            "assignment" => {
                self.check_assignment(node, scope);
            }
            "call" => {
                self.check_bare_call(node, scope);
            }
            "attribute" => {
                self.check_attribute_call(node, scope);
            }
            _ => {}
        }
        for child in named_children(node) {
            self.visit(child, scope);
        }
    }

    fn bind_param_types(&self, node: Node<'_>, scope: &mut VisitScope) {
        let Some(param_list) = node.child_by_field_name("parameters") else {
            return;
        };
        for param in named_children(param_list) {
            let Some(ident) = param.named_child(0).or(Some(param)) else {
                continue;
            };
            let param_name = if param.kind() == "identifier" {
                text(param, &self.source.text).to_owned()
            } else {
                text(ident, &self.source.text).to_owned()
            };
            scope.locals.remove(&param_name);
            if let Some(ty) =
                self.consts
                    .declared_type_path(&self.source.path, param, &self.source.text)
            {
                scope.var_types.insert(param_name, ty.to_owned());
            } else {
                scope.var_types.remove(&param_name);
            }
        }
    }

    fn record_var_binding(&self, node: Node<'_>, scope: &mut VisitScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let value = node.child_by_field_name("value");
        let inferred_type = self
            .consts
            .declared_type_path(&self.source.path, node, &self.source.text)
            .or_else(|| {
                self.consts.infer_expr_type(
                    &self.source.path,
                    value?,
                    &self.source.text,
                    &scope.var_types,
                )
            })
            .map(str::to_owned);
        if let Some(ty) = inferred_type {
            scope.var_types.insert(name.clone(), ty);
        } else {
            scope.var_types.remove(&name);
        }
        if let Some(val_node) = value
            && let Some(val) = self.consts.eval_local_value(
                &self.source.path,
                val_node,
                &self.source.text,
                &scope.locals,
                self.min_size as f64,
            )
        {
            scope.locals.insert(name, val);
        } else {
            scope.locals.remove(&name);
        }
    }

    fn check_assignment(&mut self, node: Node<'_>, scope: &mut VisitScope) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        if matches!(left.kind(), "identifier" | "name") {
            let name = text(left, &self.source.text).to_owned();
            if let Some(ty) = self.consts.infer_expr_type(
                &self.source.path,
                right,
                &self.source.text,
                &scope.var_types,
            ) {
                scope.var_types.insert(name.clone(), ty.to_owned());
            }
            if let Some(val) = self.consts.eval_local_value(
                &self.source.path,
                right,
                &self.source.text,
                &scope.locals,
                self.min_size as f64,
            ) {
                scope.locals.insert(name, val);
            } else {
                scope.locals.remove(&name);
            }
            return;
        }
        if is_font_size_property(left, &self.source.text) {
            let line = node.start_position().row + 1;
            let col = column(node.start_byte(), &self.source.text);
            self.report_if_small(
                right,
                line,
                col,
                text(left, &self.source.text),
                &scope.locals,
            );
        }
    }

    fn check_bare_call(&mut self, node: Node<'_>, scope: &VisitScope) {
        let Some(callee) = node.named_child(0) else {
            return;
        };
        let Some(arg_list) = node.child_by_field_name("arguments") else {
            return;
        };
        let method = text(callee, &self.source.text);
        let args = named_children(arg_list);
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        if let Some(idx) = font_size_arg_index(method, args.len()) {
            self.report_if_small(args[idx], line, col, method, &scope.locals);
        }
        self.check_wrapper_call(
            &self.source.path.clone(),
            method,
            &args,
            line,
            col,
            &scope.locals,
        );
    }

    fn check_wrapper_call(
        &mut self,
        target_file: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        locals: &BTreeMap<String, LocalValue>,
    ) {
        let Some(sinks) = self
            .wrappers
            .lookup_sinks(target_file, method, self.consts)
            .cloned()
        else {
            return;
        };
        for sink in sinks {
            if let Some(&arg) = args.get(sink.index) {
                self.report_component_if_small(arg, sink.component, line, col, method, locals);
            }
        }
    }

    fn check_attribute_call(&mut self, node: Node<'_>, scope: &VisitScope) {
        let parts = named_children(node);
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        for idx in 1..parts.len() {
            if parts[idx].kind() == "attribute_call" {
                self.check_attribute_part(&parts[..idx], parts[idx], line, col, scope);
            }
        }
    }

    fn check_attribute_part(
        &mut self,
        receiver_parts: &[Node<'_>],
        part: Node<'_>,
        line: usize,
        col: usize,
        scope: &VisitScope,
    ) {
        let Some(callee) = part.named_child(0) else {
            return;
        };
        let Some(arg_list) = part.child_by_field_name("arguments") else {
            return;
        };
        let method = text(callee, &self.source.text);
        let args = named_children(arg_list);
        if let Some(arg_idx) = font_size_arg_index(method, args.len()) {
            self.report_if_small(args[arg_idx], line, col, method, &scope.locals);
            return;
        }
        if matches!(method, "append" | "push_back" | "push_front")
            && args.len() == 1
            && let Some(field) = resolve_member_array_field(
                receiver_parts,
                &self.source.path,
                &self.source.text,
                self.consts,
            )
            && let Some(comps) = self
                .wrappers
                .lookup_array_sinks(&self.source.path, field, self.consts)
                .cloned()
        {
            for comp in comps {
                self.report_component_if_small(args[0], comp, line, col, field, &scope.locals);
            }
            return;
        }
        if let Some(target_file) = resolve_receiver_file(
            receiver_parts,
            &self.source.path,
            &self.source.text,
            self.consts,
            &scope.var_types,
        ) {
            let target = target_file.to_owned();
            self.check_wrapper_call(&target, method, &args, line, col, &scope.locals);
        }
    }

    fn report_if_small(
        &mut self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        item: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) {
        self.report_component_if_small(expr, SinkComponent::Scalar, line, col, item, locals);
    }

    fn report_component_if_small(
        &mut self,
        expr: Node<'_>,
        component: SinkComponent,
        line: usize,
        col: usize,
        item: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) {
        let outcome = self.consts.eval_component_font_size(
            &self.source.path,
            expr,
            component,
            &self.source.text,
            locals,
            self.min_size as f64,
        );
        let mut violations = Vec::new();
        collect_violations(outcome, self.min_size as f64, &mut violations);
        let mut seen = BTreeSet::new();
        for (value, label) in violations {
            let formatted = format_size(value);
            if !seen.insert(formatted.clone()) {
                continue;
            }
            let actual = match label {
                Some(name) if !name.is_empty() => format!("font size {formatted} ({name})"),
                _ => format!("font size {formatted}"),
            };
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                MIN_FONT_SIZE,
                item,
                &actual,
                &format!("at least {}px", self.min_size),
            ));
        }
    }
}
