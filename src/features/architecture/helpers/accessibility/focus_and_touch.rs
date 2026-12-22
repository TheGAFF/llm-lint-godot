use super::eval::{ConstTable, EvalOutcome, LocalValue, named_children, text, unwrap_parens};
use crate::{
    features::{
        architecture::helpers::{
            sources::ScriptTrees,
            ui::{
                checks::{ObservedStyleBox, fmt_num},
                eval_colors::{ColorTable, eval_vec2_expr},
                hierarchy::ClassHierarchy,
                load_full_ui_candidates,
                oklch::{Rgba, colors_match, parse_hex_color},
                scenes::{
                    build_stylebox, parse_scene, parse_scene_vec2, parse_sub_resource_id,
                    resolved_node_class,
                },
                scripts_style::StyleBoxBuilder,
                wrappers::{SizeAxis, SizeWrapperIndex},
            },
        },
        cache::models::CacheSession,
        configuration::{
            helpers::accessibility::{
                FOCUS_INDICATOR, FocusIndicatorOptions, MIN_TOUCH_TARGET, MinTouchTargetOptions,
                focus_indicator_options, is_focus_indicator_enabled_anywhere,
                is_min_touch_target_enabled_anywhere, min_touch_target_options,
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
use rayon::prelude::*;
use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

const EPS: f64 = 1e-3;

struct FocusTouchPolicy {
    check_focus: bool,
    check_touch: bool,
    focus: FocusIndicatorOptions,
    required_color: Option<Rgba>,
    touch: MinTouchTargetOptions,
}

impl FocusTouchPolicy {
    fn for_path(project: &Project, path: &str) -> Self {
        let r = &project.settings.rules;
        let o = &project.settings.overrides;
        let check_focus = rules::level(r, o, FOCUS_INDICATOR, path, "off") != "off";
        let check_touch = rules::level(r, o, MIN_TOUCH_TARGET, path, "off") != "off";
        let focus = focus_indicator_options(r, o, path);
        let required_color = focus.required_color.as_deref().and_then(parse_hex_color);
        let touch = min_touch_target_options(r, o, path);
        Self {
            check_focus,
            check_touch,
            focus,
            required_color,
            touch,
        }
    }

    fn any_active(&self) -> bool {
        self.check_focus || self.check_touch
    }
}

pub(in crate::features::architecture::helpers) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cache: Option<&CacheSession>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    let focus_on =
        is_focus_indicator_enabled_anywhere(&project.settings.rules, &project.settings.overrides);
    let touch_on =
        is_min_touch_target_enabled_anywhere(&project.settings.rules, &project.settings.overrides);
    if !focus_on && !touch_on {
        return Ok(());
    }
    let full_overrides = load_full_ui_candidates(&project.root, project, corpus, cache);
    let consts = ConstTable::build(corpus, trees);
    let colors = ColorTable::build(corpus, trees, &full_overrides, &consts);
    let hierarchy = ClassHierarchy::build(corpus);
    let size_wrappers = SizeWrapperIndex::build(corpus, trees, &full_overrides, &hierarchy);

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
                &colors,
                &hierarchy,
                &size_wrappers,
            )
        })
        .collect::<Outcome<Vec<_>>>()?;
    for items in per_source {
        diagnostics.extend(items);
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "Parallel accessibility worker borrows shared read-only indexes without cloning"
)]
fn check_source(
    project: &Project,
    source: &Source,
    trees: &ScriptTrees,
    full_overrides: &BTreeMap<String, (String, Tree)>,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    size_wrappers: &SizeWrapperIndex,
) -> Outcome<Vec<Diagnostic>> {
    let policy = FocusTouchPolicy::for_path(project, &source.path);
    if !policy.any_active() {
        return Ok(Vec::new());
    }
    let mut diagnostics = Vec::new();
    if source.path.ends_with(".tscn") || source.path.ends_with(".tres") {
        check_scene(source, &policy, hierarchy, &mut diagnostics);
        return Ok(diagnostics);
    }
    if !source.path.ends_with(".gd") {
        return Ok(diagnostics);
    }
    let owned_source;
    let (active_source, tree) =
        if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
            owned_source = super::clone_with_text(source, full_text.clone());
            (&owned_source, full_tree)
        } else {
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            (source, tree)
        };
    let mut checker = ScriptChecker {
        source: active_source,
        policy: &policy,
        consts,
        colors,
        hierarchy,
        size_wrappers,
        self_class: active_source
            .class_name
            .clone()
            .or_else(|| active_source.base.clone())
            .unwrap_or_default(),
        member_types: BTreeMap::new(),
        diagnostics: &mut diagnostics,
    };
    checker.run(tree.root_node());
    Ok(diagnostics)
}

fn check_scene(
    source: &Source,
    policy: &FocusTouchPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parsed = parse_scene(&source.text);
    for node in &parsed.nodes {
        let resolved = resolved_node_class(node, &parsed.ext_paths, hierarchy);
        let is_interactive = resolved
            .as_deref()
            .is_some_and(|c| hierarchy.is_interactive_control_class(c));
        for (key, value, line) in &node.props {
            if policy.check_touch
                && is_interactive
                && key == "custom_minimum_size"
                && let Some((w, h)) = parse_scene_vec2(value)
            {
                check_touch_dims(
                    &source.path,
                    *line,
                    1,
                    &node.name,
                    Some(w),
                    Some(h),
                    policy,
                    diagnostics,
                );
            } else if policy.check_focus
                && key == "theme_override_styles/focus"
                && let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_focus_stylebox(&source.path, &node.name, &style, policy, diagnostics);
            }
        }
    }
    if policy.check_focus
        && let Some(root_res) = &parsed.root_resource
        && root_res.res_type == "Theme"
    {
        for (key, value, _) in &root_res.props {
            if key.ends_with("/styles/focus")
                && let Some(sub_id) = parse_sub_resource_id(value)
                && let Some(res) = parsed.sub_resources.get(&sub_id)
            {
                let style = build_stylebox(
                    &res.res_type,
                    res.line,
                    &res.props,
                    &parsed.ext_paths,
                    hierarchy,
                );
                check_focus_stylebox(&source.path, key, &style, policy, diagnostics);
            }
        }
    }
}

fn check_focus_stylebox(
    path: &str,
    item: &str,
    style: &ObservedStyleBox,
    policy: &FocusTouchPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_focus {
        return;
    }
    let is_empty = style.is_empty
        || style.class_name == "StyleBoxEmpty"
        || (style.class_name == "StyleBoxFlat"
            && style.draw_center == Some(false)
            && style
                .border_widths
                .iter()
                .flatten()
                .all(|&w| w.abs() <= EPS));
    if is_empty {
        if policy.focus.forbid_empty_focus {
            diagnostics.push(issue(
                path,
                style.line,
                style.column,
                FOCUS_INDICATOR,
                item,
                "empty or invisible focus StyleBox",
                "a visible focus indicator StyleBox",
            ));
        }
        return;
    }
    if style.class_name != "StyleBoxFlat" {
        return;
    }
    check_focus_border_width(path, item, style, policy, diagnostics);
    check_focus_color(path, item, style, policy, diagnostics);
}

fn check_focus_border_width(
    path: &str,
    item: &str,
    style: &ObservedStyleBox,
    policy: &FocusTouchPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let widths: Vec<f64> = style.border_widths.into_iter().flatten().collect();
    let max_w = widths.iter().copied().fold(0.0_f64, f64::max);
    if !policy.focus.allowed_border_widths.is_empty() {
        let bad = if widths.is_empty() {
            (!policy
                .focus
                .allowed_border_widths
                .iter()
                .any(|&v| v.abs() <= EPS))
            .then_some(0.0)
        } else {
            widths.into_iter().find(|&w| {
                !policy
                    .focus
                    .allowed_border_widths
                    .iter()
                    .any(|&a| (w - a).abs() <= EPS)
            })
        };
        if let Some(val) = bad {
            let expected = policy
                .focus
                .allowed_border_widths
                .iter()
                .map(|v| fmt_num(*v))
                .collect::<Vec<_>>()
                .join(", ");
            diagnostics.push(issue(
                path,
                style.line,
                style.column,
                FOCUS_INDICATOR,
                item,
                &format!("focus border width {}px", fmt_num(val)),
                &format!("one of [{expected}]px"),
            ));
        }
        return;
    }
    if policy.focus.min_border_width > EPS && max_w < policy.focus.min_border_width - EPS {
        diagnostics.push(issue(
            path,
            style.line,
            style.column,
            FOCUS_INDICATOR,
            item,
            &format!("focus border width {}px", fmt_num(max_w)),
            &format!("at least {}px", fmt_num(policy.focus.min_border_width)),
        ));
    }
}

fn check_focus_color(
    path: &str,
    item: &str,
    style: &ObservedStyleBox,
    policy: &FocusTouchPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(expected) = policy.required_color else {
        return;
    };
    let observed = style.border_color.map(|(c, _, _)| c).or_else(|| {
        (style.draw_center != Some(false))
            .then(|| style.bg_color.map(|(c, _, _)| c))
            .flatten()
    });
    match observed {
        Some(actual) if colors_match(actual, expected) => {}
        Some(actual) => {
            diagnostics.push(issue(
                path,
                style.line,
                style.column,
                FOCUS_INDICATOR,
                item,
                &format!("focus indicator color {}", actual.to_hex()),
                &format!("configured focus color {}", expected.to_hex()),
            ));
        }
        None => {
            diagnostics.push(issue(
                path,
                style.line,
                style.column,
                FOCUS_INDICATOR,
                item,
                "focus indicator missing border_color",
                &format!("configured focus color {}", expected.to_hex()),
            ));
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Touch target validator accepts location, dimensions, policy, and output sink"
)]
fn check_touch_dims(
    path: &str,
    line: usize,
    col: usize,
    item: &str,
    w: Option<f64>,
    h: Option<f64>,
    policy: &FocusTouchPolicy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.check_touch {
        return;
    }
    let min_sz = policy.touch.min_size;
    if let Some(width) = w
        && width > EPS
        && width < min_sz - EPS
    {
        diagnostics.push(issue(
            path,
            line,
            col,
            MIN_TOUCH_TARGET,
            item,
            &format!("touch target width {}px", fmt_num(width)),
            &format!("at least {}px", fmt_num(min_sz)),
        ));
    }
    if let Some(height) = h
        && height > EPS
        && height < min_sz - EPS
    {
        diagnostics.push(issue(
            path,
            line,
            col,
            MIN_TOUCH_TARGET,
            item,
            &format!("touch target height {}px", fmt_num(height)),
            &format!("at least {}px", fmt_num(min_sz)),
        ));
    }
}

#[derive(Default)]
struct FnScope {
    var_types: BTreeMap<String, String>,
    scalar_locals: BTreeMap<String, LocalValue>,
    color_locals: BTreeMap<String, Rgba>,
    styleboxes: BTreeMap<String, (StyleBoxBuilder, bool)>,
}

struct ScriptChecker<'a, 'b> {
    source: &'a Source,
    policy: &'a FocusTouchPolicy,
    consts: &'a ConstTable,
    colors: &'a ColorTable,
    hierarchy: &'a ClassHierarchy,
    size_wrappers: &'a SizeWrapperIndex,
    self_class: String,
    member_types: BTreeMap<String, String>,
    diagnostics: &'b mut Vec<Diagnostic>,
}

impl ScriptChecker<'_, '_> {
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
    }

    fn record_member_var(&mut self, node: Node<'_>, empty: &FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let ty = self.declared_class(node).or_else(|| {
            node.child_by_field_name("value")
                .and_then(|v| self.infer_class(v, empty))
        });
        if let Some(cls) = ty {
            self.member_types.insert(name, cls);
        }
    }

    fn visit_function(&mut self, fn_node: Node<'_>) {
        let mut scope = FnScope {
            var_types: self.member_types.clone(),
            ..FnScope::default()
        };
        self.bind_params(fn_node, &mut scope);
        if let Some(body) = fn_node.child_by_field_name("body") {
            self.visit_node(body, &mut scope);
        }
        for (builder, is_focus) in scope.styleboxes.values() {
            if *is_focus {
                check_focus_stylebox(
                    &self.source.path,
                    "focus",
                    &builder.style,
                    self.policy,
                    self.diagnostics,
                );
            }
        }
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
            if let Some(ty) = self.declared_class(param) {
                scope.var_types.insert(name, ty);
            }
        }
    }

    fn visit_node(&mut self, node: Node<'_>, scope: &mut FnScope) {
        if matches!(node.kind(), "comment" | "string" | "string_name") {
            return;
        }
        match node.kind() {
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.handle_var_decl(node, scope);
            }
            "assignment" => self.handle_assignment(node, scope),
            "call" => self.handle_bare_call(node, scope),
            "attribute" => self.handle_attribute(node, scope),
            _ => {}
        }
        for child in named_children(node) {
            self.visit_node(child, scope);
        }
    }

    fn handle_var_decl(&self, node: Node<'_>, scope: &mut FnScope) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let value = node.child_by_field_name("value");
        let ty = self
            .declared_class(node)
            .or_else(|| value.and_then(|v| self.infer_class(v, scope)));
        if let Some(cls) = ty {
            if let Some(val) = value {
                let line = node.start_position().row + 1;
                let col = column(node.start_byte(), &self.source.text);
                self.track_stylebox_var(&name, val, line, col, scope);
            }
            scope.var_types.insert(name.clone(), cls);
        }
        if let Some(val) = value {
            self.update_local(&name, val, scope);
        }
    }

    fn update_local(&self, name: &str, val: Node<'_>, scope: &mut FnScope) {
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
            let ident = text(left, &self.source.text);
            if ident == "custom_minimum_size" && self.is_interactive("self", scope) {
                self.check_min_size_expr(right, line, col, ident, scope);
                return;
            }
            if let Some(cls) = self.infer_class(right, scope) {
                self.track_stylebox_var(ident, right, line, col, scope);
                scope.var_types.insert(ident.to_owned(), cls);
            }
            self.update_local(ident, right, scope);
            return;
        }
        if left.kind() != "attribute" {
            return;
        }
        let parts = named_children(left);
        self.handle_attr_assignment(&parts, right, line, col, scope);
    }

    fn track_stylebox_var(
        &self,
        ident: &str,
        expr: Node<'_>,
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        if let Some(new_cls) = self.direct_stylebox_new_class(unwrap_parens(expr)) {
            scope.styleboxes.insert(
                ident.to_owned(),
                (StyleBoxBuilder::new(new_cls, line, col, false), false),
            );
        }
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
            if self.try_nested_axis(parts[0], parts[1], right, line, col, scope) {
                return;
            }
            let owner = text(parts[0], &self.source.text);
            let prop = text(parts[1], &self.source.text);
            if prop == "custom_minimum_size" && self.is_interactive(owner, scope) {
                self.check_min_size_expr(right, line, col, &format!("{owner}.{prop}"), scope);
                return;
            }
            if owner == "custom_minimum_size" && self.is_interactive("self", scope) {
                self.check_axis_expr(prop, right, line, col, "custom_minimum_size", scope);
                return;
            }
            if let Some((builder, _)) = scope.styleboxes.get_mut(owner) {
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
            if mid == "custom_minimum_size" && self.is_interactive(owner, scope) {
                self.check_axis_expr(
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

    fn try_nested_axis(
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
            || !self.is_interactive(text(inner[0], &self.source.text), scope)
        {
            return false;
        }
        let owner = text(inner[0], &self.source.text);
        let axis = text(axis_node, &self.source.text);
        self.check_axis_expr(
            axis,
            right,
            line,
            col,
            &format!("{owner}.custom_minimum_size.{axis}"),
            scope,
        );
        true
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
        self.check_size_wrapper(&self.source.path.clone(), method, &args, line, col, scope);
        self.handle_method(method, &args, line, col, scope);
    }

    fn handle_attribute(&mut self, node: Node<'_>, scope: &mut FnScope) {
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
            if let Some((builder, _)) = scope.styleboxes.get_mut(owner) {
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
                self.check_size_wrapper(&target_file, method, &args, line, col, scope);
            }
            self.handle_method(method, &args, line, col, scope);
        }
    }

    fn handle_method(
        &mut self,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        scope: &mut FnScope,
    ) {
        let sb_arg = match method {
            "add_theme_stylebox_override"
                if args.len() >= 2
                    && self
                        .consts
                        .eval_string(&self.source.path, args[0], &self.source.text)
                        .as_deref()
                        == Some("focus") =>
            {
                Some(args[1])
            }
            "set_stylebox"
                if args.len() >= 3
                    && self
                        .consts
                        .eval_string(&self.source.path, args[0], &self.source.text)
                        .as_deref()
                        == Some("focus") =>
            {
                Some(args[2])
            }
            _ => None,
        };
        let Some(sb) = sb_arg else {
            return;
        };
        let arg = unwrap_parens(sb);
        if matches!(arg.kind(), "identifier" | "name") {
            let ident = text(arg, &self.source.text);
            if let Some((_, is_focus)) = scope.styleboxes.get_mut(ident) {
                *is_focus = true;
            }
            return;
        }
        if let Some(cls) = self.direct_stylebox_new_class(arg) {
            let is_empty = cls == "StyleBoxEmpty";
            let style = ObservedStyleBox {
                class_name: cls,
                line,
                column: col,
                is_empty,
                ..ObservedStyleBox::default()
            };
            check_focus_stylebox(
                &self.source.path,
                "focus",
                &style,
                self.policy,
                self.diagnostics,
            );
        }
    }

    fn direct_stylebox_new_class(&self, node: Node<'_>) -> Option<String> {
        if node.kind() != "attribute" {
            return None;
        }
        let parts = named_children(node);
        if parts.len() != 2 || parts[1].kind() != "attribute_call" {
            return None;
        }
        if parts[1]
            .named_child(0)
            .is_some_and(|c| text(c, &self.source.text) == "new")
        {
            let cls = text(parts[0], &self.source.text);
            if self.hierarchy.is_stylebox_class(cls) {
                return Some(cls.to_owned());
            }
        }
        None
    }

    fn check_size_wrapper(
        &mut self,
        target_file: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        scope: &FnScope,
    ) {
        if !self.policy.check_touch {
            return;
        }
        let Some(sinks) = self
            .size_wrappers
            .lookup_interactive(target_file, method, self.consts)
        else {
            return;
        };
        for sink in sinks {
            let Some(&arg) = args.get(sink.index) else {
                continue;
            };
            match sink.axis {
                SizeAxis::Vec2 => self.check_min_size_expr(arg, line, col, method, scope),
                SizeAxis::Width => self.check_axis_expr("x", arg, line, col, method, scope),
                SizeAxis::Height => self.check_axis_expr("y", arg, line, col, method, scope),
            }
        }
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
            check_touch_dims(
                &self.source.path,
                line,
                col,
                item,
                Some(w),
                Some(h),
                self.policy,
                self.diagnostics,
            );
        }
    }

    fn check_axis_expr(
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
        check_touch_dims(
            &self.source.path,
            line,
            col,
            item,
            w,
            h,
            self.policy,
            self.diagnostics,
        );
    }

    fn is_interactive(&self, owner: &str, scope: &FnScope) -> bool {
        if owner == "self" {
            return !self.self_class.is_empty()
                && self
                    .hierarchy
                    .is_interactive_control_class(&self.self_class);
        }
        scope
            .var_types
            .get(owner)
            .is_some_and(|ty| self.hierarchy.is_interactive_control_class(ty))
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

    fn declared_class(&self, node: Node<'_>) -> Option<String> {
        let ty = node
            .child_by_field_name("type")
            .filter(|t| t.kind() != "inferred_type")?;
        Some(text(ty, &self.source.text).trim().to_owned())
    }

    fn infer_class(&self, node: Node<'_>, scope: &FnScope) -> Option<String> {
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
            "attribute" => {
                let parts = named_children(node);
                if parts.len() != 2 || parts[1].kind() != "attribute_call" {
                    return None;
                }
                let owner = text(parts[0], &self.source.text);
                let method = text(parts[1].named_child(0)?, &self.source.text);
                if method == "new" {
                    return Some(owner.to_owned());
                }
                let target_file = self.resolve_owner_file(owner, scope)?;
                self.size_wrappers
                    .lookup_return_class(&target_file, method, self.consts)
                    .map(str::to_owned)
            }
            "call" => {
                let callee = text(node.named_child(0)?, &self.source.text);
                self.size_wrappers
                    .lookup_return_class(&self.source.path, callee, self.consts)
                    .map(str::to_owned)
            }
            _ => None,
        }
    }
}
