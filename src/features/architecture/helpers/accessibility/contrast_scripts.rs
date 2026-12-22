use super::{
    contrast::{
        ContrastCheck, INTERACTIVE_STATES, ResolvedContrastPolicy, check_pair,
        font_color_key_for_state, is_font_color_key, is_interactive_style_state, resolve_button_fg,
    },
    contrast_helpers::{
        ButtonFactoryKind, ButtonStylerKind, ContrastHelperIndex, ToneEvalCtx, eval_string_expr,
    },
    eval::{
        ConstTable, EvalOutcome, LocalValue, named_children, text, unquote_gd_string, unwrap_parens,
    },
};
use crate::{
    features::{
        architecture::helpers::ui::{
            eval_colors::ColorTable, hierarchy::ClassHierarchy, oklch::Rgba,
            scripts_style::StyleBoxBuilder,
        },
        parsing::helpers::column,
    },
    shared::models::{Diagnostic, Source},
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Tree};

#[derive(Clone, Debug, Default)]
struct ControlState {
    is_button: bool,
    is_label: bool,
    bg_fills: BTreeMap<Option<String>, (Rgba, usize, usize)>,
    fg_colors: BTreeMap<String, (Rgba, usize, usize)>,
    font_size: Option<f64>,
    empty_text: bool,
    is_toggle: bool,
    from_helper_style: bool,
}

#[derive(Clone, Debug, Default)]
struct ThemeState {
    bg_fills: BTreeMap<String, (Rgba, usize, usize)>,
    fg_colors: BTreeMap<String, (Rgba, usize, usize)>,
    font_size: Option<f64>,
}

#[derive(Clone, Default)]
struct FnScope {
    var_types: BTreeMap<String, String>,
    scalar_locals: BTreeMap<String, LocalValue>,
    color_locals: BTreeMap<String, Rgba>,
    styleboxes: BTreeMap<String, StyleBoxBuilder>,
    controls: BTreeMap<String, ControlState>,
    parent_of: BTreeMap<String, String>,
    themes: BTreeMap<(String, String), ThemeState>,
    theme_default_sizes: BTreeMap<String, f64>,
}

struct ScriptContrastChecker<'a, 'b> {
    source: &'a Source,
    policy: &'a ResolvedContrastPolicy,
    consts: &'a ConstTable,
    colors: &'a ColorTable,
    hierarchy: &'a ClassHierarchy,
    helpers: &'a ContrastHelperIndex,
    self_is_button: bool,
    member_types: BTreeMap<String, String>,
    dynamically_recolored: BTreeSet<String>,
    class_controls: BTreeMap<String, ControlState>,
    class_parent_of: BTreeMap<String, String>,
    diagnostics: &'b mut Vec<Diagnostic>,
}

#[allow(
    clippy::too_many_arguments,
    reason = "Script contrast checker entry point borrows read-only indexes and diagnostic sink"
)]
pub(super) fn check_source(
    source: &Source,
    tree: &Tree,
    policy: &ResolvedContrastPolicy,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    helpers: &ContrastHelperIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let self_is_button = hierarchy.is_button_file(&source.path);
    let root = tree.root_node();
    let dynamically_recolored = collect_dynamically_recolored(source, root, consts);
    let mut checker = ScriptContrastChecker {
        source,
        policy,
        consts,
        colors,
        hierarchy,
        helpers,
        self_is_button,
        member_types: BTreeMap::new(),
        dynamically_recolored,
        class_controls: BTreeMap::new(),
        class_parent_of: BTreeMap::new(),
        diagnostics,
    };
    checker.run(root);
}

impl ScriptContrastChecker<'_, '_> {
    fn run(&mut self, root: Node<'_>) {
        let empty = FnScope::default();
        for child in named_children(root) {
            if matches!(
                child.kind(),
                "variable_statement" | "export_variable_statement" | "onready_variable_statement"
            ) {
                self.record_member_var(child, &empty);
            }
        }
        for child in named_children(root) {
            if child.kind() == "function_definition" {
                self.visit_function(child);
            }
        }
        self.evaluate_class_cross_method();
    }

    fn record_member_var(&mut self, node: Node<'_>, empty: &FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        if let Some(ty) = self.declared_type_name(node) {
            self.member_types.insert(name, ty);
        } else if let Some(val) = node.child_by_field_name("value")
            && let Some(ty) = self.infer_type_name(val, empty)
        {
            self.member_types.insert(name, ty);
        }
    }

    fn visit_function(&mut self, fn_node: Node<'_>) {
        let fn_name = fn_node
            .child_by_field_name("name")
            .map_or("", |n| text(n, &self.source.text));
        let mut scope = FnScope {
            var_types: self.member_types.clone(),
            ..FnScope::default()
        };
        scope.controls.insert(
            "self".to_owned(),
            ControlState {
                is_button: self.self_is_button,
                is_label: self
                    .source
                    .base
                    .as_deref()
                    .is_some_and(|b| self.hierarchy.inherits_any(b, &["Label", "RichTextLabel"])),
                ..ControlState::default()
            },
        );
        self.bind_params(fn_node, &mut scope);
        if let Some(body) = fn_node.child_by_field_name("body") {
            self.visit_block(body, &mut scope);
        }
        self.evaluate_scope(&scope);
        if !is_dynamic_state_fn(fn_name) {
            self.merge_into_class_state(&scope);
        }
    }

    fn merge_into_class_state(&mut self, scope: &FnScope) {
        for (name, ctrl) in &scope.controls {
            if name != "self" && !self.member_types.contains_key(name) {
                continue;
            }
            let entry = self.class_controls.entry(name.clone()).or_default();
            entry.is_button |= ctrl.is_button;
            entry.is_label |= ctrl.is_label;
            entry.empty_text |= ctrl.empty_text;
            entry.is_toggle |= ctrl.is_toggle;
            entry.from_helper_style |= ctrl.from_helper_style;
            if let Some(sz) = ctrl.font_size {
                entry.font_size = Some(sz);
            }
            for (k, &v) in &ctrl.bg_fills {
                entry.bg_fills.entry(k.clone()).or_insert(v);
            }
            for (k, &v) in &ctrl.fg_colors {
                entry.fg_colors.entry(k.clone()).or_insert(v);
            }
        }
        for (child, parent) in &scope.parent_of {
            let child_is_member = self.member_types.contains_key(child);
            let parent_is_member = parent == "self" || self.member_types.contains_key(parent);
            if child_is_member && parent_is_member {
                self.class_parent_of
                    .entry(child.clone())
                    .or_insert_with(|| parent.clone());
            }
        }
    }

    fn evaluate_class_cross_method(&mut self) {
        if self.class_controls.is_empty() {
            return;
        }
        let scope = FnScope {
            controls: self.class_controls.clone(),
            parent_of: self.class_parent_of.clone(),
            ..FnScope::default()
        };
        self.evaluate_scope(&scope);
    }

    fn bind_params(&self, fn_node: Node<'_>, scope: &mut FnScope) {
        let Some(params) = fn_node.child_by_field_name("parameters") else {
            return;
        };
        for param in named_children(params) {
            let name = if param.kind() == "identifier" {
                text(param, &self.source.text).to_owned()
            } else if let Some(first) = param.named_child(0) {
                text(first, &self.source.text).to_owned()
            } else {
                continue;
            };
            if let Some(ty) = self.declared_type_name(param) {
                scope.var_types.insert(name, ty);
            }
        }
    }

    fn visit_block(&mut self, node: Node<'_>, scope: &mut FnScope) {
        for child in named_children(node) {
            self.visit_stmt(child, scope);
        }
    }

    fn visit_stmt(&mut self, node: Node<'_>, scope: &mut FnScope) {
        if matches!(node.kind(), "comment" | "string" | "string_name" | "lambda") {
            return;
        }
        match node.kind() {
            "if_statement" | "match_statement" => {
                self.visit_branching(node, scope);
                return;
            }
            "for_statement" | "while_statement" => {
                let mut loop_scope = scope.clone();
                if let Some(body) = node.child_by_field_name("body") {
                    self.visit_block(body, &mut loop_scope);
                }
                self.evaluate_scope(&loop_scope);
                return;
            }
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.handle_var_decl(node, scope);
                return;
            }
            "assignment" => {
                self.handle_assignment(node, scope);
                return;
            }
            "expression_statement" => {
                for child in named_children(node) {
                    self.visit_expr(child, scope);
                }
                return;
            }
            _ => {}
        }
        self.visit_expr(node, scope);
    }

    fn visit_branching(&mut self, node: Node<'_>, scope: &FnScope) {
        for child in named_children(node) {
            let kind = child.kind();
            if kind == "match_body" {
                self.visit_branching(child, scope);
                continue;
            }
            if !matches!(
                kind,
                "body" | "elif_clause" | "else_clause" | "pattern_section"
            ) {
                continue;
            }
            let mut branch_scope = scope.clone();
            let target = child.child_by_field_name("body").unwrap_or(child);
            self.visit_block(target, &mut branch_scope);
            self.evaluate_scope(&branch_scope);
        }
    }

    fn visit_expr(&mut self, node: Node<'_>, scope: &mut FnScope) {
        match node.kind() {
            "assignment" => self.handle_assignment(node, scope),
            "call" => self.handle_bare_call(node, scope),
            "attribute" => self.handle_attribute_expr(node, scope),
            _ => {
                for child in named_children(node) {
                    self.visit_expr(child, scope);
                }
            }
        }
    }

    fn handle_var_decl(&mut self, node: Node<'_>, scope: &mut FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let value = node.child_by_field_name("value");
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        let ty = self
            .declared_type_name(node)
            .or_else(|| value.and_then(|v| self.infer_type_name(v, scope)));
        if let Some(cls) = ty {
            self.register_typed_var(&name, &cls, line, col, scope);
            scope.var_types.insert(name.clone(), cls);
        }
        if let Some(val) = value {
            self.update_var_from_expr(&name, val, line, col, scope);
        }
    }

    fn register_typed_var(
        &self,
        name: &str,
        cls: &str,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if self.hierarchy.is_stylebox_class(cls) {
            scope.styleboxes.insert(
                name.to_owned(),
                StyleBoxBuilder::new(cls.to_owned(), line, col, false),
            );
            return;
        }
        let is_button = self.hierarchy.is_button_class(cls);
        let is_label = self
            .hierarchy
            .inherits_any(cls, &["Label", "RichTextLabel"]);
        if is_button || is_label {
            let entry = scope.controls.entry(name.to_owned()).or_default();
            entry.is_button |= is_button;
            entry.is_label |= is_label;
        }
    }

    fn update_var_from_expr(
        &mut self,
        name: &str,
        val: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if let Some(num) = self.consts.eval_scalar(
            &self.source.path,
            val,
            &self.source.text,
            &scope.scalar_locals,
        ) {
            scope.scalar_locals.insert(
                name.to_owned(),
                LocalValue::Scalar(EvalOutcome::Known(num, None)),
            );
        }
        if let Some(rgba) = self.eval_color(val, scope) {
            scope.color_locals.insert(name.to_owned(), rgba);
        }
        if let Some(sb) = self.try_eval_box_factory(val, line, col, scope) {
            scope.styleboxes.insert(name.to_owned(), sb);
        }
        if let Some(ctrl) = self.try_eval_label_factory(val, line, col, scope) {
            scope.controls.insert(name.to_owned(), ctrl);
        }
        if let Some(ctrl) = self.try_eval_button_factory(val, line, col, scope) {
            scope.controls.insert(name.to_owned(), ctrl);
        }
    }

    fn handle_assignment(&mut self, node: Node<'_>, scope: &mut FnScope) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        if matches!(left.kind(), "identifier" | "name") {
            self.handle_ident_assignment(text(left, &self.source.text), right, line, col, scope);
            return;
        }
        if left.kind() != "attribute" {
            return;
        }
        let parts = named_children(left);
        if parts.len() != 2 {
            return;
        }
        let owner = text(parts[0], &self.source.text);
        let prop = text(parts[1], &self.source.text);
        self.handle_attr_assignment(owner, prop, right, line, col, scope);
    }

    fn handle_ident_assignment(
        &mut self,
        ident: &str,
        right: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if ident == "color"
            && self
                .source
                .base
                .as_deref()
                .is_some_and(|b| self.hierarchy.inherits_any(b, &["ColorRect"]))
            && let Some(rgba) = self.eval_color(right, scope)
        {
            scope
                .controls
                .entry("self".to_owned())
                .or_default()
                .bg_fills
                .insert(None, (rgba, line, col));
            return;
        }
        if ident == "toggle_mode" && text(right, &self.source.text).trim() == "true" {
            scope
                .controls
                .entry("self".to_owned())
                .or_default()
                .is_toggle = true;
            return;
        }
        if ident == "text" && text(right, &self.source.text).trim() == "\"\"" {
            scope
                .controls
                .entry("self".to_owned())
                .or_default()
                .empty_text = true;
            return;
        }
        if let Some(cls) = self.infer_type_name(right, scope) {
            self.register_typed_var(ident, &cls, line, col, scope);
            scope.var_types.insert(ident.to_owned(), cls);
        }
        self.update_var_from_expr(ident, right, line, col, scope);
    }

    fn handle_attr_assignment(
        &mut self,
        owner: &str,
        prop: &str,
        right: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if let Some(builder) = scope.styleboxes.get_mut(owner) {
            builder.apply_property(
                prop,
                right,
                line,
                col,
                &self.source.path,
                &self.source.text,
                self.consts,
                self.colors,
                &scope.scalar_locals,
                &scope.color_locals,
            );
            return;
        }
        if prop == "color"
            && self.is_color_rect_var(owner, scope)
            && let Some(rgba) = self.eval_color(right, scope)
        {
            scope
                .controls
                .entry(owner.to_owned())
                .or_default()
                .bg_fills
                .insert(None, (rgba, line, col));
        } else if prop == "toggle_mode" && text(right, &self.source.text).trim() == "true" {
            scope
                .controls
                .entry(owner.to_owned())
                .or_default()
                .is_toggle = true;
        } else if prop == "text" && text(right, &self.source.text).trim() == "\"\"" {
            scope
                .controls
                .entry(owner.to_owned())
                .or_default()
                .empty_text = true;
        } else if prop == "default_font_size"
            && let Some(sz) = self.consts.eval_scalar(
                &self.source.path,
                right,
                &self.source.text,
                &scope.scalar_locals,
            )
        {
            scope.theme_default_sizes.insert(owner.to_owned(), sz);
        }
    }

    fn handle_bare_call(&mut self, node: Node<'_>, scope: &mut FnScope) {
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
        self.handle_control_call("self", method, &args, line, col, scope);
        self.try_apply_button_styler(&self.source.path.clone(), method, &args, line, col, scope);
    }

    fn handle_attribute_expr(&mut self, node: Node<'_>, scope: &mut FnScope) {
        let parts = named_children(node);
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        for idx in 1..parts.len() {
            if parts[idx].kind() != "attribute_call" {
                continue;
            }
            let Some(callee) = parts[idx].named_child(0) else {
                continue;
            };
            let Some(arg_list) = parts[idx].child_by_field_name("arguments") else {
                continue;
            };
            let method = text(callee, &self.source.text);
            let args = named_children(arg_list);
            let owner = text(parts[idx - 1], &self.source.text);
            if let Some(target_file) = self.resolve_owner_file(owner, scope) {
                self.try_apply_button_styler(&target_file, method, &args, line, col, scope);
            }
            self.handle_control_call(owner, method, &args, line, col, scope);
        }
    }

    fn handle_control_call(
        &mut self,
        owner: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        match method {
            "add_theme_stylebox_override" if args.len() >= 2 => {
                self.record_stylebox_override(owner, args[0], args[1], line, col, scope);
            }
            "add_theme_color_override" if args.len() >= 2 => {
                self.record_color_override(owner, args[0], args[1], line, col, scope);
            }
            "add_theme_font_size_override" if args.len() >= 2 => {
                self.record_font_size_override(owner, args[0], args[1], scope);
            }
            "add_child" if !args.is_empty() => {
                self.record_add_child(owner, args[0], line, col, scope);
            }
            "set_toggle_tones" if args.len() >= 2 => {
                self.apply_toggle_tones(owner, args[0], args[1], line, col, scope);
            }
            "set_tone" if !args.is_empty() => {
                self.apply_single_tone(owner, args[0], line, col, scope);
            }
            "set_stylebox" if args.len() >= 3 => {
                self.record_theme_stylebox(owner, args[0], args[1], args[2], line, col, scope);
            }
            "set_color" if args.len() >= 3 => {
                self.record_theme_color(owner, args[0], args[1], args[2], line, col, scope);
            }
            "set_font_size" if args.len() >= 3 => {
                self.record_theme_font_size(owner, args[0], args[1], args[2], scope);
            }
            _ => {}
        }
    }

    fn record_stylebox_override(
        &mut self,
        owner: &str,
        key_node: Node<'_>,
        sb_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let Some(state) =
            eval_string_expr(&self.source.path, key_node, &self.source.text, self.consts)
        else {
            return;
        };
        let fill_key = if state == "panel" {
            None
        } else if is_interactive_style_state(&state) {
            Some(state)
        } else {
            return;
        };
        let Some(rgba) = self.resolve_stylebox_arg_color(sb_node, scope) else {
            return;
        };
        let owner_is_label = scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.inherits_any(ty, &["Label", "RichTextLabel"]));
        let ctrl = scope.controls.entry(owner.to_owned()).or_default();
        if owner_is_label {
            ctrl.is_label = true;
        }
        if fill_key.is_some() && !ctrl.is_label {
            ctrl.is_button = true;
        }
        ctrl.bg_fills.insert(fill_key, (rgba, line, col));
    }

    fn record_color_override(
        &self,
        owner: &str,
        key_node: Node<'_>,
        color_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let Some(key) =
            eval_string_expr(&self.source.path, key_node, &self.source.text, self.consts)
        else {
            return;
        };
        if !is_font_color_key(&key) {
            return;
        }
        let Some(rgba) = self.eval_color(color_node, scope) else {
            return;
        };
        let ctrl = scope.controls.entry(owner.to_owned()).or_default();
        if key == "default_color" {
            ctrl.is_label = true;
        }
        ctrl.fg_colors.insert(key, (rgba, line, col));
    }

    fn record_font_size_override(
        &self,
        owner: &str,
        key_node: Node<'_>,
        size_node: Node<'_>,
        scope: &mut FnScope,
    ) {
        let Some(key) =
            eval_string_expr(&self.source.path, key_node, &self.source.text, self.consts)
        else {
            return;
        };
        if !matches!(key.as_str(), "font_size" | "normal_font_size") {
            return;
        }
        if let Some(sz) = self.consts.eval_scalar(
            &self.source.path,
            size_node,
            &self.source.text,
            &scope.scalar_locals,
        ) {
            scope
                .controls
                .entry(owner.to_owned())
                .or_default()
                .font_size = Some(sz);
        }
    }

    fn record_add_child(
        &mut self,
        parent: &str,
        child_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let arg = unwrap_parens(child_node);
        if matches!(arg.kind(), "identifier" | "name") {
            let child_name = text(arg, &self.source.text).to_owned();
            scope.parent_of.insert(child_name, parent.to_owned());
            return;
        }
        if let Some(ctrl) = self.try_eval_label_factory(arg, line, col, scope) {
            let synth = format!("__inline_label_{line}_{col}");
            scope.controls.insert(synth.clone(), ctrl);
            scope.parent_of.insert(synth, parent.to_owned());
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Theme stylebox recorder mirrors GDScript Theme.set_stylebox(name, type, sb) signature"
    )]
    fn record_theme_stylebox(
        &mut self,
        owner: &str,
        state_node: Node<'_>,
        type_node: Node<'_>,
        sb_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let (Some(state), Some(theme_type)) = (
            eval_string_expr(
                &self.source.path,
                state_node,
                &self.source.text,
                self.consts,
            ),
            eval_string_expr(&self.source.path, type_node, &self.source.text, self.consts),
        ) else {
            return;
        };
        if !is_interactive_style_state(&state) && state != "panel" {
            return;
        }
        let Some(rgba) = self.resolve_stylebox_arg_color(sb_node, scope) else {
            return;
        };
        scope
            .themes
            .entry((owner.to_owned(), theme_type))
            .or_default()
            .bg_fills
            .insert(state, (rgba, line, col));
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Theme color recorder mirrors GDScript Theme.set_color(name, type, color) signature"
    )]
    fn record_theme_color(
        &self,
        owner: &str,
        key_node: Node<'_>,
        type_node: Node<'_>,
        color_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let (Some(key), Some(theme_type)) = (
            eval_string_expr(&self.source.path, key_node, &self.source.text, self.consts),
            eval_string_expr(&self.source.path, type_node, &self.source.text, self.consts),
        ) else {
            return;
        };
        if !is_font_color_key(&key) {
            return;
        }
        let Some(rgba) = self.eval_color(color_node, scope) else {
            return;
        };
        scope
            .themes
            .entry((owner.to_owned(), theme_type))
            .or_default()
            .fg_colors
            .insert(key, (rgba, line, col));
    }

    fn record_theme_font_size(
        &self,
        owner: &str,
        key_node: Node<'_>,
        type_node: Node<'_>,
        size_node: Node<'_>,
        scope: &mut FnScope,
    ) {
        let (Some(key), Some(theme_type)) = (
            eval_string_expr(&self.source.path, key_node, &self.source.text, self.consts),
            eval_string_expr(&self.source.path, type_node, &self.source.text, self.consts),
        ) else {
            return;
        };
        if !matches!(key.as_str(), "font_size" | "normal_font_size") {
            return;
        }
        if let Some(sz) = self.consts.eval_scalar(
            &self.source.path,
            size_node,
            &self.source.text,
            &scope.scalar_locals,
        ) {
            scope
                .themes
                .entry((owner.to_owned(), theme_type))
                .or_default()
                .font_size = Some(sz);
        }
    }

    fn try_apply_button_styler(
        &self,
        target_file: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let Some(kind) = self
            .helpers
            .button_stylers
            .get(&(target_file.to_owned(), method.to_owned()))
        else {
            return;
        };
        match kind {
            ButtonStylerKind::SingleToneOrColor {
                button_param,
                tone_param,
                default_tone,
            } => {
                let Some(&btn_node) = args.get(*button_param) else {
                    return;
                };
                let btn_name = text(unwrap_parens(btn_node), &self.source.text);
                if let Some(&tone_node) = args.get(*tone_param) {
                    self.apply_single_tone(btn_name, tone_node, line, col, scope);
                } else if let Some(def) = default_tone
                    && let Some(states) =
                        self.helpers
                            .resolve_enum_tone(target_file, def, self.consts)
                {
                    insert_button_states(scope, btn_name, &states, line, col, false);
                }
            }
            ButtonStylerKind::ToggleTones {
                button_param,
                idle_param,
                selected_param,
            } => {
                let (Some(&btn_node), Some(&idle_node), Some(&sel_node)) = (
                    args.get(*button_param),
                    args.get(*idle_param),
                    args.get(*selected_param),
                ) else {
                    return;
                };
                let btn_name = text(unwrap_parens(btn_node), &self.source.text);
                self.apply_toggle_tones(btn_name, idle_node, sel_node, line, col, scope);
            }
        }
    }

    fn tone_ctx<'a>(&'a self, scope: &'a FnScope) -> ToneEvalCtx<'a> {
        ToneEvalCtx {
            file: &self.source.path,
            source: &self.source.text,
            consts: self.consts,
            colors: self.colors,
            scalar_locals: &scope.scalar_locals,
            color_locals: &scope.color_locals,
        }
    }

    fn apply_single_tone(
        &self,
        btn_name: &str,
        tone_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let states = self
            .helpers
            .resolve_tone_states(tone_node, &self.tone_ctx(scope));
        if !states.is_empty() {
            insert_button_states(scope, btn_name, &states, line, col, false);
        }
    }

    fn apply_toggle_tones(
        &self,
        btn_name: &str,
        idle_node: Node<'_>,
        sel_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let ctx = self.tone_ctx(scope);
        let idle = self.helpers.resolve_tone_states(idle_node, &ctx);
        let selected = self.helpers.resolve_tone_states(sel_node, &ctx);
        let merged = merge_toggle_states(&idle, &selected);
        if !merged.is_empty() {
            insert_button_states(scope, btn_name, &merged, line, col, true);
        }
    }

    fn try_eval_box_factory(
        &self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        scope: &FnScope,
    ) -> Option<StyleBoxBuilder> {
        let (target_file, method, args) = self.extract_call_target(expr, scope)?;
        let info = self.helpers.box_factories.get(&(target_file, method))?;
        let bg = args
            .get(info.bg_param)
            .and_then(|&arg| self.eval_color(arg, scope))
            .or(info.default_bg)?;
        let mut builder = StyleBoxBuilder::new("StyleBoxFlat".to_owned(), line, col, false);
        builder.style.bg_color = Some((bg, line, col));
        Some(builder)
    }

    fn try_eval_label_factory(
        &self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        scope: &FnScope,
    ) -> Option<ControlState> {
        let (target_file, method, args) = self.extract_call_target(expr, scope)?;
        let info = self.helpers.label_factories.get(&(target_file, method))?;
        let fg = match info.color_param.and_then(|idx| args.get(idx)) {
            Some(&arg) => self.eval_color(arg, scope),
            None => info.default_color,
        };
        let font_size = info
            .font_size_param
            .and_then(|idx| args.get(idx))
            .and_then(|&arg| {
                self.consts.eval_scalar(
                    &self.source.path,
                    arg,
                    &self.source.text,
                    &scope.scalar_locals,
                )
            })
            .or(info.default_font_size);
        let mut ctrl = ControlState {
            is_label: true,
            font_size,
            ..ControlState::default()
        };
        if let Some(color) = fg {
            ctrl.fg_colors
                .insert("font_color".to_owned(), (color, line, col));
        }
        Some(ctrl)
    }

    fn try_eval_button_factory(
        &self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        scope: &FnScope,
    ) -> Option<ControlState> {
        let (target_file, method, args) = self.extract_call_target(expr, scope)?;
        let kind = self
            .helpers
            .button_factories
            .get(&(target_file.clone(), method))?;
        let mut ctrl = ControlState {
            is_button: true,
            from_helper_style: true,
            ..ControlState::default()
        };
        match kind {
            ButtonFactoryKind::SingleTone {
                tone_param,
                default_tone,
            } => {
                let states = self.resolve_factory_tone(
                    &target_file,
                    args.get(*tone_param).copied(),
                    default_tone.as_deref(),
                    scope,
                );
                for (k, v) in states {
                    ctrl.bg_fills.insert(Some(k), (v, line, col));
                }
            }
            ButtonFactoryKind::ToggleTones {
                idle_param,
                selected_param,
                default_idle,
                default_selected,
            } => {
                ctrl.is_toggle = true;
                let idle = self.resolve_factory_tone(
                    &target_file,
                    args.get(*idle_param).copied(),
                    default_idle.as_deref(),
                    scope,
                );
                let sel = self.resolve_factory_tone(
                    &target_file,
                    args.get(*selected_param).copied(),
                    default_selected.as_deref(),
                    scope,
                );
                for (k, v) in merge_toggle_states(&idle, &sel) {
                    ctrl.bg_fills.insert(Some(k), (v, line, col));
                }
            }
        }
        Some(ctrl)
    }

    fn resolve_factory_tone(
        &self,
        target_file: &str,
        arg: Option<Node<'_>>,
        default_tone: Option<&str>,
        scope: &FnScope,
    ) -> BTreeMap<String, Rgba> {
        if let Some(node) = arg {
            let states = self
                .helpers
                .resolve_tone_states(node, &self.tone_ctx(scope));
            if !states.is_empty() {
                return states;
            }
        }
        if let Some(def) = default_tone
            && let Some(states) = self
                .helpers
                .resolve_enum_tone(target_file, def, self.consts)
        {
            return states;
        }
        BTreeMap::new()
    }

    fn resolve_stylebox_arg_color(&self, sb_node: Node<'_>, scope: &FnScope) -> Option<Rgba> {
        let arg = unwrap_parens(sb_node);
        if matches!(arg.kind(), "identifier" | "name") {
            let ident = text(arg, &self.source.text);
            let builder = scope.styleboxes.get(ident)?;
            if builder.style.draw_center == Some(false) {
                return None;
            }
            return builder.style.bg_color.map(|(rgba, _, _)| rgba);
        }
        let line = arg.start_position().row + 1;
        let col = column(arg.start_byte(), &self.source.text);
        let builder = self.try_eval_box_factory(arg, line, col, scope)?;
        builder.style.bg_color.map(|(rgba, _, _)| rgba)
    }

    fn eval_color(&self, expr: Node<'_>, scope: &FnScope) -> Option<Rgba> {
        if let Some(rgba) = self.colors.eval_single_color(
            &self.source.path,
            expr,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
            &scope.color_locals,
        ) {
            return Some(rgba);
        }
        self.eval_dict_subscript_color(expr)
    }

    fn eval_attr_subscript_color(&self, node: Node<'_>) -> Option<Rgba> {
        let parts = named_children(node);
        if parts.len() != 2 || !matches!(parts[1].kind(), "subscript" | "attribute_subscript") {
            return None;
        }
        let sub = named_children(parts[1]);
        if sub.len() < 2 {
            return None;
        }
        let key_node = unwrap_parens(sub[1]);
        let key = unquote_gd_string(text(key_node, &self.source.text))
            .unwrap_or_else(|| text(key_node, &self.source.text).trim().to_owned());
        self.helpers.lookup_dict_color(
            &self.source.path,
            Some(text(parts[0], &self.source.text)),
            text(sub[0], &self.source.text),
            &key,
            self.consts,
        )
    }

    fn eval_dict_subscript_color(&self, expr: Node<'_>) -> Option<Rgba> {
        let node = unwrap_parens(expr);
        if node.kind() == "attribute" {
            return self.eval_attr_subscript_color(node);
        }
        if node.kind() != "subscript" {
            return None;
        }
        let children = named_children(node);
        if children.len() != 2 {
            return None;
        }
        let key_node = unwrap_parens(children[1]);
        let key = unquote_gd_string(text(key_node, &self.source.text))
            .unwrap_or_else(|| text(key_node, &self.source.text).trim().to_owned());
        let base = unwrap_parens(children[0]);
        if base.kind() == "attribute" {
            let parts = named_children(base);
            if parts.len() == 2 {
                return self.helpers.lookup_dict_color(
                    &self.source.path,
                    Some(text(parts[0], &self.source.text)),
                    text(parts[1], &self.source.text),
                    &key,
                    self.consts,
                );
            }
        } else if matches!(base.kind(), "identifier" | "name") {
            return self.helpers.lookup_dict_color(
                &self.source.path,
                None,
                text(base, &self.source.text),
                &key,
                self.consts,
            );
        }
        None
    }

    fn evaluate_scope(&mut self, scope: &FnScope) {
        let has_child_labels = collect_controls_with_label_children(scope);
        for (name, ctrl) in &scope.controls {
            self.evaluate_same_control(name, ctrl, has_child_labels.contains(name), scope);
        }
        for (name, ctrl) in &scope.controls {
            if !ctrl.is_label && !scope.parent_of.contains_key(name) {
                continue;
            }
            self.evaluate_child_label(name, ctrl, scope);
        }
        self.evaluate_themes(scope);
    }

    fn evaluate_same_control(
        &mut self,
        name: &str,
        ctrl: &ControlState,
        has_child_labels: bool,
        scope: &FnScope,
    ) {
        if ctrl.bg_fills.is_empty() {
            return;
        }
        let backdrop = find_ancestor_opaque_bg(name, scope);
        let allow_default =
            ctrl.is_button && !has_child_labels && !ctrl.empty_text && !ctrl.from_helper_style;

        for (state_opt, &(bg, bg_line, bg_col)) in &ctrl.bg_fills {
            let (state_ref, fg_opt) = match state_opt.as_deref() {
                Some(state) => (
                    Some(state),
                    resolve_button_fg(
                        state,
                        &ctrl.fg_colors,
                        self.policy.default_foreground,
                        allow_default,
                    ),
                ),
                None => (
                    None,
                    ctrl.fg_colors
                        .get("font_color")
                        .or_else(|| ctrl.fg_colors.get("default_color"))
                        .map(|&(c, l, col)| (c, Some((l, col)))),
                ),
            };
            let Some((fg, fg_loc)) = fg_opt else {
                continue;
            };
            let (line, col) = fg_loc.unwrap_or((bg_line, bg_col));
            let item = match state_ref {
                Some(state) => format!("{name}.{}", font_color_key_for_state(state)),
                None => format!("{name}.font_color"),
            };
            check_pair(
                self.policy,
                ContrastCheck {
                    path: &self.source.path,
                    line,
                    column: col,
                    item: &item,
                    state: state_ref,
                    fg,
                    bg,
                    backdrop,
                    font_size: ctrl.font_size,
                },
                self.diagnostics,
            );
        }
    }

    fn evaluate_child_label(&mut self, name: &str, ctrl: &ControlState, scope: &FnScope) {
        let Some(&(fg, fg_line, fg_col)) = ctrl
            .fg_colors
            .get("font_color")
            .or_else(|| ctrl.fg_colors.get("default_color"))
        else {
            return;
        };
        let Some((ancestor_name, ancestor)) = find_nearest_bg_ancestor(name, scope) else {
            return;
        };
        let outer_backdrop = find_ancestor_opaque_bg(ancestor_name, scope);
        let is_recolored = self.dynamically_recolored.contains(name);
        for (state_opt, &(bg, _, _)) in &ancestor.bg_fills {
            if is_recolored
                && matches!(
                    state_opt.as_deref(),
                    Some("pressed" | "hover_pressed" | "disabled")
                )
            {
                continue;
            }
            let item = format!("{name}.font_color");
            check_pair(
                self.policy,
                ContrastCheck {
                    path: &self.source.path,
                    line: fg_line,
                    column: fg_col,
                    item: &item,
                    state: state_opt.as_deref(),
                    fg,
                    bg,
                    backdrop: outer_backdrop,
                    font_size: ctrl.font_size,
                },
                self.diagnostics,
            );
        }
    }

    fn evaluate_themes(&mut self, scope: &FnScope) {
        for ((theme_var, theme_type), state) in &scope.themes {
            let font_size = state
                .font_size
                .or_else(|| scope.theme_default_sizes.get(theme_var).copied());
            self.evaluate_theme_entry(theme_type, state, font_size);
        }
    }

    fn evaluate_theme_entry(
        &mut self,
        theme_type: &str,
        state: &ThemeState,
        font_size: Option<f64>,
    ) {
        for (style_key, &(bg, bg_line, bg_col)) in &state.bg_fills {
            let fg_opt = resolve_theme_fg(style_key, &state.fg_colors);
            let Some((fg, fg_loc)) = fg_opt else {
                continue;
            };
            let (line, col) = fg_loc.unwrap_or((bg_line, bg_col));
            let item = format!("{theme_type}/{style_key}");
            let state_label = (style_key != "panel").then_some(style_key.as_str());
            check_pair(
                self.policy,
                ContrastCheck {
                    path: &self.source.path,
                    line,
                    column: col,
                    item: &item,
                    state: state_label,
                    fg,
                    bg,
                    backdrop: None,
                    font_size,
                },
                self.diagnostics,
            );
        }
    }

    fn extract_call_target<'a>(
        &self,
        expr: Node<'a>,
        scope: &FnScope,
    ) -> Option<(String, String, Vec<Node<'a>>)> {
        let node = unwrap_parens(expr);
        if node.kind() == "call" {
            let callee = text(node.named_child(0)?, &self.source.text).to_owned();
            let args = named_children(node.child_by_field_name("arguments")?);
            return Some((self.source.path.clone(), callee, args));
        }
        if node.kind() == "attribute" {
            let parts = named_children(node);
            if parts.len() == 2 && parts[1].kind() == "attribute_call" {
                let owner = text(parts[0], &self.source.text);
                let target_file = self.resolve_owner_file(owner, scope)?;
                let callee = text(parts[1].named_child(0)?, &self.source.text).to_owned();
                let args = named_children(parts[1].child_by_field_name("arguments")?);
                return Some((target_file, callee, args));
            }
        }
        None
    }

    fn resolve_owner_file(&self, owner: &str, scope: &FnScope) -> Option<String> {
        if owner == "self" {
            return Some(self.source.path.clone());
        }
        if let Some(ty) = scope.var_types.get(owner)
            && let Some(path) = self.consts.resolve_class_path(&self.source.path, ty)
        {
            return Some(path.to_owned());
        }
        self.consts
            .resolve_class_path(&self.source.path, owner)
            .map(str::to_owned)
    }

    fn is_color_rect_var(&self, owner: &str, scope: &FnScope) -> bool {
        if owner == "self" {
            return self
                .source
                .base
                .as_deref()
                .is_some_and(|b| self.hierarchy.inherits_any(b, &["ColorRect"]));
        }
        scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.inherits_any(ty, &["ColorRect"]))
    }

    fn declared_type_name(&self, node: Node<'_>) -> Option<String> {
        let ty = node
            .child_by_field_name("type")
            .filter(|t| t.kind() != "inferred_type")?;
        let raw = text(ty, &self.source.text).trim();
        (!raw.is_empty()).then(|| raw.to_owned())
    }

    fn infer_type_name(&self, expr: Node<'_>, scope: &FnScope) -> Option<String> {
        let node = unwrap_parens(expr);
        if node.kind() == "attribute" {
            let parts = named_children(node);
            if parts.len() == 2
                && parts[1].kind() == "attribute_call"
                && parts[1]
                    .named_child(0)
                    .is_some_and(|n| text(n, &self.source.text) == "new")
            {
                return Some(text(parts[0], &self.source.text).to_owned());
            }
        }
        if matches!(node.kind(), "identifier" | "name") {
            return scope.var_types.get(text(node, &self.source.text)).cloned();
        }
        None
    }
}

fn resolve_theme_fg(
    style_key: &str,
    fg_colors: &BTreeMap<String, (Rgba, usize, usize)>,
) -> Option<(Rgba, Option<(usize, usize)>)> {
    if style_key == "panel" {
        return fg_colors
            .get("font_color")
            .or_else(|| fg_colors.get("default_color"))
            .map(|&(c, l, col)| (c, Some((l, col))));
    }
    resolve_button_fg(style_key, fg_colors, None, false)
}

fn insert_button_states(
    scope: &mut FnScope,
    btn_name: &str,
    states: &BTreeMap<String, Rgba>,
    line: usize,
    col: usize,
    is_toggle: bool,
) {
    let ctrl = scope.controls.entry(btn_name.to_owned()).or_default();
    ctrl.is_button = true;
    ctrl.from_helper_style = true;
    ctrl.is_toggle |= is_toggle;
    for state in INTERACTIVE_STATES {
        if let Some(&rgba) = states.get(state) {
            ctrl.bg_fills
                .insert(Some(state.to_owned()), (rgba, line, col));
        }
    }
}

fn merge_toggle_states(
    idle: &BTreeMap<String, Rgba>,
    selected: &BTreeMap<String, Rgba>,
) -> BTreeMap<String, Rgba> {
    let mut out = BTreeMap::new();
    if let Some(&normal) = idle.get("normal") {
        out.insert("normal".to_owned(), normal);
    }
    if let Some(&hover) = idle.get("hover") {
        out.insert("hover".to_owned(), hover);
    }
    if let Some(&pressed) = selected.get("normal") {
        out.insert("pressed".to_owned(), pressed);
    }
    if let Some(&hover_pressed) = selected.get("hover").or_else(|| selected.get("normal")) {
        out.insert("hover_pressed".to_owned(), hover_pressed);
    }
    if let Some(&disabled) = idle.get("disabled").or_else(|| selected.get("disabled")) {
        out.insert("disabled".to_owned(), disabled);
    }
    out
}

fn collect_controls_with_label_children(scope: &FnScope) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for (child_name, ctrl) in &scope.controls {
        if !ctrl.is_label {
            continue;
        }
        let mut cursor = scope.parent_of.get(child_name).map(String::as_str);
        let mut visited = BTreeSet::new();
        while let Some(parent) = cursor {
            if !visited.insert(parent) {
                break;
            }
            if scope.controls.get(parent).is_some_and(|c| c.is_button) {
                result.insert(parent.to_owned());
                break;
            }
            cursor = scope.parent_of.get(parent).map(String::as_str);
        }
    }
    result
}

fn find_nearest_bg_ancestor<'a>(
    child_name: &str,
    scope: &'a FnScope,
) -> Option<(&'a str, &'a ControlState)> {
    let mut cursor = scope.parent_of.get(child_name).map(String::as_str);
    let mut visited = BTreeSet::new();
    while let Some(parent) = cursor {
        if !visited.insert(parent) {
            break;
        }
        if let Some(ctrl) = scope.controls.get(parent)
            && !ctrl.bg_fills.is_empty()
        {
            return Some((parent, ctrl));
        }
        cursor = scope.parent_of.get(parent).map(String::as_str);
    }
    None
}

fn find_ancestor_opaque_bg(name: &str, scope: &FnScope) -> Option<Rgba> {
    let mut cursor = scope.parent_of.get(name).map(String::as_str);
    let mut visited = BTreeSet::new();
    while let Some(parent) = cursor {
        if !visited.insert(parent) {
            break;
        }
        if let Some(ctrl) = scope.controls.get(parent)
            && let Some(opaque) = ctrl
                .bg_fills
                .get(&None)
                .or_else(|| ctrl.bg_fills.get(&Some("normal".to_owned())))
                .filter(|(c, _, _)| c.a >= 1.0 - 1e-4)
        {
            return Some(opaque.0);
        }
        cursor = scope.parent_of.get(parent).map(String::as_str);
    }
    None
}

fn is_dynamic_state_fn(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("toggle")
        || lower.contains("select")
        || lower.contains("active")
        || lower.contains("refresh")
        || lower.contains("sync")
        || lower.contains("state")
}

fn collect_dynamically_recolored(
    source: &Source,
    root: Node<'_>,
    consts: &ConstTable,
) -> BTreeSet<String> {
    let mut toggled_handlers = BTreeSet::new();
    let mut recolored = BTreeSet::new();
    scan_toggled_connections(source, root, consts, &mut toggled_handlers, &mut recolored);
    for child in named_children(root) {
        if child.kind() != "function_definition" {
            continue;
        }
        let fn_name = child
            .child_by_field_name("name")
            .map_or("", |n| text(n, &source.text));
        if is_dynamic_state_fn(fn_name) || toggled_handlers.contains(fn_name) {
            collect_recolored_targets(source, child, consts, &mut recolored);
        }
    }
    recolored
}

fn scan_toggled_connections(
    source: &Source,
    node: Node<'_>,
    consts: &ConstTable,
    handlers: &mut BTreeSet<String>,
    recolored: &mut BTreeSet<String>,
) {
    if node.kind() == "attribute" {
        let parts = named_children(node);
        for idx in 1..parts.len() {
            if parts[idx].kind() == "attribute_call"
                && parts[idx - 1].kind() != "attribute_call"
                && text(parts[idx - 1], &source.text) == "toggled"
                && parts[idx]
                    .named_child(0)
                    .is_some_and(|n| text(n, &source.text) == "connect")
                && let Some(arg_list) = parts[idx].child_by_field_name("arguments")
                && let Some(cb) = named_children(arg_list).first().copied()
            {
                record_toggled_callback(source, cb, consts, handlers, recolored);
            }
        }
    }
    for child in named_children(node) {
        scan_toggled_connections(source, child, consts, handlers, recolored);
    }
}

fn record_toggled_callback(
    source: &Source,
    cb: Node<'_>,
    consts: &ConstTable,
    handlers: &mut BTreeSet<String>,
    recolored: &mut BTreeSet<String>,
) {
    let cb = unwrap_parens(cb);
    if cb.kind() == "lambda" {
        collect_recolored_targets(source, cb, consts, recolored);
        return;
    }
    if matches!(cb.kind(), "identifier" | "name") {
        handlers.insert(text(cb, &source.text).to_owned());
        return;
    }
    if cb.kind() == "attribute" {
        let parts = named_children(cb);
        if let Some(first) = parts.first() {
            handlers.insert(text(*first, &source.text).to_owned());
        }
    }
}

fn collect_recolored_targets(
    source: &Source,
    node: Node<'_>,
    consts: &ConstTable,
    recolored: &mut BTreeSet<String>,
) {
    if node.kind() == "attribute" {
        let parts = named_children(node);
        for idx in 1..parts.len() {
            if parts[idx].kind() == "attribute_call"
                && parts[idx]
                    .named_child(0)
                    .is_some_and(|n| text(n, &source.text) == "add_theme_color_override")
                && let Some(arg_list) = parts[idx].child_by_field_name("arguments")
                && let Some(first_arg) = named_children(arg_list).first().copied()
                && matches!(
                    eval_string_expr(&source.path, first_arg, &source.text, consts).as_deref(),
                    Some("font_color" | "default_color")
                )
            {
                recolored.insert(text(parts[idx - 1], &source.text).to_owned());
            }
        }
    }
    for child in named_children(node) {
        collect_recolored_targets(source, child, consts, recolored);
    }
}
