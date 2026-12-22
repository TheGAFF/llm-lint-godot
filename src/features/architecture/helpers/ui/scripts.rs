use super::{
    checks::{
        ButtonColorRole, FileUiPolicy, Loc, ObservedStyleBox, check_button_class_type,
        check_button_color, check_container_margin, check_container_separation,
        check_icon_separation, check_observed_stylebox, check_palette_color, check_size,
    },
    eval_colors::{ColorTable, eval_vec2_expr},
    hierarchy::ClassHierarchy,
    oklch::{RecordedButtonFill, Rgba},
    scripts_style::StyleBoxBuilder,
    wrappers::{SizeAxis, SizeWrapperIndex},
};
use crate::{
    features::{
        architecture::helpers::accessibility::eval::{
            ConstTable, EvalOutcome, LocalValue, named_children, text, unquote_gd_string,
            unwrap_parens,
        },
        configuration::helpers::ui::BUTTON_REUSABLE,
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

#[derive(Clone, Default)]
struct FnScope {
    var_types: BTreeMap<String, String>,
    scalar_locals: BTreeMap<String, LocalValue>,
    color_locals: BTreeMap<String, Rgba>,
    styleboxes: BTreeMap<String, StyleBoxBuilder>,
}

struct ScriptUiChecker<'a, 'b> {
    source: &'a Source,
    policy: &'a FileUiPolicy,
    consts: &'a ConstTable,
    colors: &'a ColorTable,
    hierarchy: &'a ClassHierarchy,
    size_wrappers: &'a SizeWrapperIndex,
    self_class: String,
    self_is_button: bool,
    self_is_sep_container: bool,
    self_is_margin_container: bool,
    is_reusable_owner: bool,
    member_types: BTreeMap<String, String>,
    recorded_fills: &'b mut Vec<RecordedButtonFill>,
    diagnostics: &'b mut Vec<Diagnostic>,
}

#[allow(
    clippy::too_many_arguments,
    reason = "Script UI checker entry point borrows read-only indexes and output sinks"
)]
pub(super) fn check_source(
    source: &Source,
    tree: &Tree,
    policy: &FileUiPolicy,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    size_wrappers: &SizeWrapperIndex,
    recorded_fills: &mut Vec<RecordedButtonFill>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let self_class = source
        .class_name
        .clone()
        .or_else(|| source.base.clone())
        .unwrap_or_default();
    let self_is_button = hierarchy.is_button_file(&source.path);
    let self_is_sep_container = source
        .base
        .as_deref()
        .is_some_and(|b| hierarchy.is_separation_container(b));
    let self_is_margin_container = source
        .base
        .as_deref()
        .is_some_and(|b| hierarchy.is_margin_container(b));
    let is_reusable_owner = hierarchy.is_reusable_script_owner(source, &policy.reusable);
    let mut checker = ScriptUiChecker {
        source,
        policy,
        consts,
        colors,
        hierarchy,
        size_wrappers,
        self_class,
        self_is_button,
        self_is_sep_container,
        self_is_margin_container,
        is_reusable_owner,
        member_types: BTreeMap::new(),
        recorded_fills,
        diagnostics,
    };
    checker.run(tree.root_node());
}

impl ScriptUiChecker<'_, '_> {
    fn run(&mut self, root: Node<'_>) {
        if let Some(base) = &self.source.base {
            check_button_class_type(
                self.policy,
                base.trim_matches(['"', '\'']),
                Loc {
                    path: &self.source.path,
                    line: 1,
                    column: 1,
                    item: &self.self_class,
                },
                self.diagnostics,
            );
        }
        let empty = FnScope::default();
        for child in named_children(root) {
            match child.kind() {
                "variable_statement"
                | "export_variable_statement"
                | "onready_variable_statement" => {
                    self.record_member_var(child, &empty);
                }
                "const_statement" => self.check_top_level_const(child, &empty),
                _ => {}
            }
        }
        for child in named_children(root) {
            if child.kind() == "function_definition" {
                self.visit_function(child);
            }
        }
    }

    fn check_top_level_const(&mut self, node: Node<'_>, empty: &FnScope) {
        if let Some(val) = node.child_by_field_name("value") {
            self.check_palette_in_expr(val, empty);
        }
    }

    fn record_member_var(&mut self, node: Node<'_>, empty: &FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        if let Some(ty) = self.declared_class_name(node) {
            self.member_types.insert(name, ty);
        } else if let Some(val) = node.child_by_field_name("value")
            && let Some(ty) = self.infer_class_name(val, empty)
        {
            self.member_types.insert(name, ty);
        }
        if let Some(val) = node.child_by_field_name("value") {
            self.check_palette_in_expr(val, empty);
        }
    }

    fn visit_function(&mut self, node: Node<'_>) {
        let fn_name = node
            .child_by_field_name("name")
            .map_or("", |n| text(n, &self.source.text));
        let mut scope = FnScope {
            var_types: self.member_types.clone(),
            ..FnScope::default()
        };
        self.bind_params(node, &mut scope);
        if let Some(body) = node.child_by_field_name("body") {
            self.visit_node(body, fn_name, &mut scope);
        }
        self.flush_styleboxes(&scope);
    }

    fn bind_params(&self, fn_node: Node<'_>, scope: &mut FnScope) {
        let Some(params) = fn_node.child_by_field_name("parameters") else {
            return;
        };
        for param in named_children(params) {
            let Some(ident) = param.named_child(0).or(Some(param)) else {
                continue;
            };
            let name = if param.kind() == "identifier" {
                text(param, &self.source.text).to_owned()
            } else {
                text(ident, &self.source.text).to_owned()
            };
            if let Some(ty) = self.declared_class_name(param) {
                scope.var_types.insert(name, ty);
            }
        }
    }

    fn flush_styleboxes(&mut self, scope: &FnScope) {
        for builder in scope.styleboxes.values() {
            if builder.is_button_style {
                check_observed_stylebox(
                    self.policy,
                    &self.source.path,
                    &builder.style,
                    self.recorded_fills,
                    self.diagnostics,
                );
            }
        }
    }

    fn visit_node(&mut self, node: Node<'_>, fn_name: &str, scope: &mut FnScope) {
        if matches!(node.kind(), "comment" | "string" | "string_name") {
            return;
        }
        if self.policy.check_palette && self.is_root_color_expr(node) {
            self.emit_palette_for_expr(node, scope);
            return;
        }
        match node.kind() {
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.handle_var_decl(node, fn_name, scope);
            }
            "assignment" => self.handle_assignment(node, fn_name, scope),
            "call" => self.handle_bare_call(node, scope),
            "attribute" => self.handle_attribute_expr(node, scope),
            _ => {}
        }
        for child in named_children(node) {
            self.visit_node(child, fn_name, scope);
        }
    }

    fn handle_var_decl(&mut self, node: Node<'_>, fn_name: &str, scope: &mut FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let value = node.child_by_field_name("value");
        let ty = self
            .declared_class_name(node)
            .or_else(|| value.and_then(|v| self.infer_class_name(v, scope)));
        if let Some(cls) = ty {
            self.maybe_track_stylebox(&name, &cls, node, fn_name, scope);
            scope.var_types.insert(name.clone(), cls);
        }
        if let Some(val) = value {
            self.update_local_value(&name, val, scope);
        }
    }

    fn maybe_track_stylebox(
        &self,
        var_name: &str,
        cls: &str,
        node: Node<'_>,
        fn_name: &str,
        scope: &mut FnScope,
    ) {
        let is_custom_sb = self.is_custom_stylebox_class(cls);
        if !self.hierarchy.is_stylebox_class(cls) && !is_custom_sb {
            return;
        }
        let lower_fn = fn_name.to_ascii_lowercase();
        let lower_var = var_name.to_ascii_lowercase();
        let is_btn = self.self_is_button
            || is_custom_sb
            || lower_fn.contains("button")
            || lower_fn.contains("btn")
            || lower_var.contains("button")
            || lower_var.contains("btn");
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        scope.styleboxes.insert(
            var_name.to_owned(),
            StyleBoxBuilder::new(cls.to_owned(), line, col, is_btn),
        );
    }

    fn update_local_value(&self, name: &str, val: Node<'_>, scope: &mut FnScope) {
        if let Some((x, y)) = eval_vec2_expr(
            &self.source.path,
            val,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
        ) {
            scope.scalar_locals.insert(
                name.to_owned(),
                LocalValue::Vec2(
                    Box::new(EvalOutcome::Known(x, None)),
                    Box::new(EvalOutcome::Known(y, None)),
                ),
            );
        } else if let Some(num) = self.consts.eval_scalar(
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
        if let Some(rgba) = self.colors.eval_single_color(
            &self.source.path,
            val,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
            &scope.color_locals,
        ) {
            scope.color_locals.insert(name.to_owned(), rgba);
        }
    }

    fn handle_assignment(&mut self, node: Node<'_>, fn_name: &str, scope: &mut FnScope) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        if matches!(left.kind(), "identifier" | "name") {
            let ident = text(left, &self.source.text);
            if ident == "custom_minimum_size" && self.self_is_button {
                self.check_min_size_expr(right, line, col, ident, scope);
                return;
            }
            if let Some(cls) = self.infer_class_name(right, scope) {
                self.maybe_track_stylebox(ident, &cls, node, fn_name, scope);
                scope.var_types.insert(ident.to_owned(), cls);
            }
            self.update_local_value(ident, right, scope);
            return;
        }
        if left.kind() != "attribute" {
            return;
        }
        let parts = named_children(left);
        self.handle_attr_assignment(&parts, right, line, col, scope);
    }

    fn handle_attr_assignment(
        &mut self,
        parts: &[Node<'_>],
        right: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if parts.len() == 2 {
            if self.try_nested_min_size_axis(parts[0], parts[1], right, line, col, scope) {
                return;
            }
            let owner = text(parts[0], &self.source.text);
            let prop = text(parts[1], &self.source.text);
            if prop == "custom_minimum_size" && self.is_button_receiver(owner, scope) {
                self.check_min_size_expr(right, line, col, &format!("{owner}.{prop}"), scope);
                return;
            }
            if owner == "custom_minimum_size" && self.self_is_button {
                self.check_axis_min_size(prop, right, line, col, "custom_minimum_size", scope);
                return;
            }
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
            }
            return;
        }
        if parts.len() == 3 {
            let owner = text(parts[0], &self.source.text);
            let mid = text(parts[1], &self.source.text);
            let axis = text(parts[2], &self.source.text);
            if mid == "custom_minimum_size" && self.is_button_receiver(owner, scope) {
                self.check_axis_min_size(
                    axis,
                    right,
                    line,
                    col,
                    &format!("{owner}.{mid}.{axis}"),
                    scope,
                );
            }
        }
    }

    fn try_nested_min_size_axis(
        &mut self,
        base: Node<'_>,
        axis_node: Node<'_>,
        right: Node<'_>,
        line: usize,
        col: usize,
        scope: &FnScope,
    ) -> bool {
        if base.kind() != "attribute" {
            return false;
        }
        let inner = named_children(base);
        if inner.len() != 2
            || text(inner[1], &self.source.text) != "custom_minimum_size"
            || !self.is_button_receiver(text(inner[0], &self.source.text), scope)
        {
            return false;
        }
        let axis = text(axis_node, &self.source.text);
        let owner = text(inner[0], &self.source.text);
        self.check_axis_min_size(
            axis,
            right,
            line,
            col,
            &format!("{owner}.custom_minimum_size.{axis}"),
            scope,
        );
        true
    }

    fn check_min_size_expr(
        &mut self,
        expr: Node<'_>,
        line: usize,
        col: usize,
        item: &str,
        scope: &FnScope,
    ) {
        if let Some((w, h)) = eval_vec2_expr(
            &self.source.path,
            expr,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
        ) {
            check_size(
                self.policy,
                Some(w),
                Some(h),
                Loc {
                    path: &self.source.path,
                    line,
                    column: col,
                    item,
                },
                self.diagnostics,
            );
        }
    }

    fn check_axis_min_size(
        &mut self,
        axis: &str,
        expr: Node<'_>,
        line: usize,
        col: usize,
        item: &str,
        scope: &FnScope,
    ) {
        let Some(val) = self.consts.eval_scalar(
            &self.source.path,
            expr,
            &self.source.text,
            &scope.scalar_locals,
        ) else {
            return;
        };
        let (w, h) = match axis {
            "x" => (Some(val), None),
            "y" => (None, Some(val)),
            _ => return,
        };
        check_size(
            self.policy,
            w,
            h,
            Loc {
                path: &self.source.path,
                line,
                column: col,
                item,
            },
            self.diagnostics,
        );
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
        self.check_size_wrapper_call(&self.source.path.clone(), method, &args, line, col, scope);
        self.handle_control_method("self", method, &args, line, col, scope);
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
            if method == "new" && idx == 1 {
                self.handle_constructor_call(owner, line, col);
                continue;
            }
            if let Some(builder) = scope.styleboxes.get_mut(owner) {
                builder.apply_method(
                    method,
                    &args,
                    &self.source.path,
                    &self.source.text,
                    self.consts,
                    &scope.scalar_locals,
                );
                continue;
            }
            if let Some(target_file) = self.resolve_owner_file(owner, scope) {
                self.check_size_wrapper_call(&target_file, method, &args, line, col, scope);
            }
            self.handle_control_method(owner, method, &args, line, col, scope);
        }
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

    fn check_size_wrapper_call(
        &mut self,
        target_file: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        scope: &FnScope,
    ) {
        let Some(sinks) = self.size_wrappers.lookup(target_file, method, self.consts) else {
            return;
        };
        for sink in sinks {
            let Some(&arg) = args.get(sink.index) else {
                continue;
            };
            match sink.axis {
                SizeAxis::Vec2 => self.check_min_size_expr(arg, line, col, method, scope),
                SizeAxis::Width => self.check_axis_min_size("x", arg, line, col, method, scope),
                SizeAxis::Height => self.check_axis_min_size("y", arg, line, col, method, scope),
            }
        }
    }

    fn handle_constructor_call(&mut self, class_name: &str, line: usize, col: usize) {
        check_button_class_type(
            self.policy,
            class_name,
            Loc {
                path: &self.source.path,
                line,
                column: col,
                item: class_name,
            },
            self.diagnostics,
        );
        if self.policy.check_reusable
            && !self.is_reusable_owner
            && ClassHierarchy::is_builtin_button(class_name)
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                BUTTON_REUSABLE,
                &format!("{class_name}.new"),
                &format!("raw {class_name}.new() outside a reusable button component"),
                "instantiate a dedicated BaseButton subclass, reusable button .tscn, or configured factory",
            ));
        }
    }

    fn handle_control_method(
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
                if self.is_button_receiver(owner, scope) {
                    self.handle_button_stylebox_override(args[1], line, col, scope);
                }
            }
            "set_stylebox" if args.len() >= 3 => {
                if is_button_theme_type_arg(args[1], &self.source.text) {
                    self.attach_stylebox_arg(args[2], line, col, scope);
                }
            }
            "add_theme_color_override" if args.len() >= 2 => {
                if self.is_button_receiver(owner, scope) {
                    let key = unquote_gd_string(text(args[0], &self.source.text))
                        .unwrap_or_else(|| "color".to_owned());
                    self.check_color_expr_arg(
                        args[1],
                        ButtonColorRole::Font,
                        line,
                        col,
                        &key,
                        scope,
                    );
                }
            }
            "set_color" if args.len() >= 3 => {
                if is_button_theme_type_arg(args[1], &self.source.text) {
                    let key = unquote_gd_string(text(args[0], &self.source.text))
                        .unwrap_or_else(|| "color".to_owned());
                    self.check_color_expr_arg(
                        args[2],
                        ButtonColorRole::Font,
                        line,
                        col,
                        &key,
                        scope,
                    );
                }
            }
            "add_theme_constant_override" if args.len() >= 2 => {
                self.handle_constant_override(owner, args[0], args[1], line, col, scope);
            }
            "set_constant" if args.len() >= 3 => {
                if is_button_theme_type_arg(args[1], &self.source.text)
                    && unquote_gd_string(text(args[0], &self.source.text)).as_deref()
                        == Some("h_separation")
                    && let Some(val) = self.consts.eval_scalar(
                        &self.source.path,
                        args[2],
                        &self.source.text,
                        &scope.scalar_locals,
                    )
                {
                    check_icon_separation(
                        self.policy,
                        val,
                        Loc {
                            path: &self.source.path,
                            line,
                            column: col,
                            item: "h_separation",
                        },
                        self.diagnostics,
                    );
                }
            }
            _ => {}
        }
    }

    fn handle_button_stylebox_override(
        &mut self,
        sb_arg: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        self.attach_stylebox_arg(sb_arg, line, col, scope);
        if self.policy.check_reusable
            && !self.is_reusable_owner
            && self.policy.reusable.forbid_inline_stylebox_override
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                BUTTON_REUSABLE,
                "add_theme_stylebox_override",
                "inline button StyleBox override outside a reusable button/theme file",
                "define button styles inside a reusable button component or theme owner",
            ));
        }
    }

    fn attach_stylebox_arg(
        &mut self,
        sb_arg: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let arg = unwrap_parens(sb_arg);
        if matches!(arg.kind(), "identifier" | "name") {
            let ident = text(arg, &self.source.text);
            if let Some(builder) = scope.styleboxes.get_mut(ident) {
                builder.is_button_style = true;
            }
            return;
        }
        if let Some(cls) = self.infer_class_name(arg, scope)
            && (self.hierarchy.is_stylebox_class(&cls) || self.is_custom_stylebox_class(&cls))
        {
            let style = ObservedStyleBox {
                class_name: cls,
                line,
                column: col,
                ..ObservedStyleBox::default()
            };
            check_observed_stylebox(
                self.policy,
                &self.source.path,
                &style,
                self.recorded_fills,
                self.diagnostics,
            );
        }
    }

    fn check_color_expr_arg(
        &mut self,
        expr: Node<'_>,
        role: ButtonColorRole,
        line: usize,
        col: usize,
        item: &str,
        scope: &FnScope,
    ) {
        for rgba in self.colors.eval_colors(
            &self.source.path,
            expr,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
            &scope.color_locals,
        ) {
            check_button_color(
                self.policy,
                role,
                rgba,
                Loc {
                    path: &self.source.path,
                    line,
                    column: col,
                    item,
                },
                self.recorded_fills,
                self.diagnostics,
            );
        }
    }

    fn handle_constant_override(
        &mut self,
        owner: &str,
        key_node: Node<'_>,
        val_node: Node<'_>,
        line: usize,
        col: usize,
        scope: &FnScope,
    ) {
        let Some(key) = unquote_gd_string(text(key_node, &self.source.text)) else {
            return;
        };
        let Some(val) = self.consts.eval_scalar(
            &self.source.path,
            val_node,
            &self.source.text,
            &scope.scalar_locals,
        ) else {
            return;
        };
        let loc = Loc {
            path: &self.source.path,
            line,
            column: col,
            item: &key,
        };
        if key == "h_separation" && self.is_button_receiver(owner, scope) {
            check_icon_separation(self.policy, val, loc, self.diagnostics);
        } else if matches!(key.as_str(), "separation" | "h_separation" | "v_separation")
            && self.is_sep_container_receiver(owner, scope)
        {
            check_container_separation(self.policy, val, loc, self.diagnostics);
        } else if matches!(
            key.as_str(),
            "margin_left" | "margin_right" | "margin_top" | "margin_bottom"
        ) && self.is_margin_container_receiver(owner, scope)
        {
            check_container_margin(self.policy, val, loc, self.diagnostics);
        }
    }

    fn is_button_receiver(&self, owner: &str, scope: &FnScope) -> bool {
        if owner == "self" {
            return self.self_is_button;
        }
        scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.is_button_class(ty))
    }

    fn is_sep_container_receiver(&self, owner: &str, scope: &FnScope) -> bool {
        if owner == "self" {
            return self.self_is_sep_container;
        }
        scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.is_separation_container(ty))
    }

    fn is_margin_container_receiver(&self, owner: &str, scope: &FnScope) -> bool {
        if owner == "self" {
            return self.self_is_margin_container;
        }
        scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.is_margin_container(ty))
    }

    fn is_custom_stylebox_class(&self, cls: &str) -> bool {
        self.policy
            .button_type
            .custom_types
            .iter()
            .any(|custom| custom.stylebox_classes.iter().any(|c| c == cls))
    }

    fn declared_class_name(&self, node: Node<'_>) -> Option<String> {
        let ty = node
            .child_by_field_name("type")
            .filter(|t| t.kind() != "inferred_type")?;
        Some(text(ty, &self.source.text).trim().to_owned())
    }

    fn infer_class_name(&self, node: Node<'_>, scope: &FnScope) -> Option<String> {
        let node = unwrap_parens(node);
        match node.kind() {
            "identifier" | "name" => {
                let ident = text(node, &self.source.text);
                if ident == "self" {
                    Some(self.self_class.clone())
                } else {
                    scope.var_types.get(ident).cloned()
                }
            }
            "binary_operator" => {
                let op = text(node.child_by_field_name("op")?, &self.source.text).trim();
                if op != "as" {
                    return None;
                }
                Some(
                    text(node.child_by_field_name("right")?, &self.source.text)
                        .trim()
                        .to_owned(),
                )
            }
            "attribute" => self.infer_attr_class(node, scope),
            "call" => {
                let callee = text(node.named_child(0)?, &self.source.text);
                if self
                    .policy
                    .reusable
                    .allowed_factories
                    .iter()
                    .any(|f| f == callee)
                {
                    return Some("Button".to_owned());
                }
                self.size_wrappers
                    .lookup_return_class(&self.source.path, callee, self.consts)
                    .map(str::to_owned)
            }
            _ => None,
        }
    }

    fn infer_attr_class(&self, node: Node<'_>, scope: &FnScope) -> Option<String> {
        let parts = named_children(node);
        if parts.len() != 2 || parts[1].kind() != "attribute_call" {
            return None;
        }
        let owner = text(parts[0], &self.source.text);
        let method = text(parts[1].named_child(0)?, &self.source.text);
        if method == "new" {
            return Some(owner.to_owned());
        }
        let qualified = format!("{owner}.{method}");
        if self
            .policy
            .reusable
            .allowed_factories
            .iter()
            .any(|f| f == &qualified)
        {
            return Some("Button".to_owned());
        }
        let target_file = self.resolve_owner_file(owner, scope)?;
        self.size_wrappers
            .lookup_return_class(&target_file, method, self.consts)
            .map(str::to_owned)
    }

    fn check_palette_in_expr(&mut self, node: Node<'_>, scope: &FnScope) {
        if !self.policy.check_palette || matches!(node.kind(), "comment" | "string" | "string_name")
        {
            return;
        }
        if self.is_root_color_expr(node) {
            self.emit_palette_for_expr(node, scope);
            return;
        }
        for child in named_children(node) {
            self.check_palette_in_expr(child, scope);
        }
    }

    fn is_root_color_expr(&self, node: Node<'_>) -> bool {
        match node.kind() {
            "call" => node
                .named_child(0)
                .is_some_and(|c| matches!(text(c, &self.source.text), "Color" | "Color8")),
            "attribute" => {
                let parts = named_children(node);
                if parts.len() < 2 {
                    return false;
                }
                let first = parts[0];
                if text(first, &self.source.text) == "Color" {
                    return true;
                }
                if first.kind() == "call"
                    && first
                        .named_child(0)
                        .is_some_and(|c| matches!(text(c, &self.source.text), "Color" | "Color8"))
                {
                    return true;
                }
                parts
                    .last()
                    .is_some_and(|last| self.is_color_transform_call(*last))
            }
            _ => false,
        }
    }

    fn is_color_transform_call(&self, node: Node<'_>) -> bool {
        if node.kind() != "attribute_call" {
            return false;
        }
        let Some(callee) = node.named_child(0) else {
            return false;
        };
        matches!(
            text(callee, &self.source.text),
            "lightened" | "darkened" | "lerp" | "inverted"
        )
    }

    fn emit_palette_for_expr(&mut self, node: Node<'_>, scope: &FnScope) {
        let Some(rgba) = self.colors.eval_single_color(
            &self.source.path,
            node,
            &self.source.text,
            self.consts,
            &scope.scalar_locals,
            &scope.color_locals,
        ) else {
            return;
        };
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        check_palette_color(
            self.policy,
            rgba,
            Loc {
                path: &self.source.path,
                line,
                column: col,
                item: "Color",
            },
            self.diagnostics,
        );
    }
}

fn is_button_theme_type_arg(node: Node<'_>, source: &str) -> bool {
    unquote_gd_string(text(node, source))
        .is_some_and(|name| ClassHierarchy::is_builtin_button(&name))
}
