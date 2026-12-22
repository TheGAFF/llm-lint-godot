use super::{
    checks::{EPS, FileUiPolicy, Loc, ObservedStyleBox, contains_num, fmt_list, fmt_num},
    controls_rules::{
        check_badge_stylebox, check_color_rect_hairline, check_height_range, check_input_stylebox,
        check_progress_height, check_progress_stylebox, check_scene_controls,
        check_scrollbar_stylebox, check_scrollbar_thickness, check_separator_stylebox,
        check_slider_stylebox, input_max_height, is_allowed_component,
        is_allowed_scrollbar_theme_file, is_badge_name,
    },
    eval_colors::{ColorTable, eval_vec2_expr},
    hierarchy::{
        BUILTIN_CHECK_CLASSES, BUILTIN_INPUT_CLASSES, BUILTIN_PROGRESS_CLASSES,
        BUILTIN_SCROLLBAR_CLASSES, BUILTIN_SEPARATOR_CLASSES, BUILTIN_SLIDER_CLASSES,
        BUILTIN_TAB_CLASSES, ClassHierarchy,
    },
    oklch::Rgba,
    panels::{check_inline_panel_override, check_panel_stylebox},
    scenes::ParsedScene,
    scripts_style::StyleBoxBuilder,
    wrappers::SizeWrapperIndex,
};
use crate::{
    features::{
        architecture::helpers::accessibility::eval::{
            ConstTable, EvalOutcome, LocalValue, named_children, text, unwrap_parens,
        },
        configuration::helpers::ui::{
            BADGE_STYLE, INPUT_STYLE, PROGRESS_STYLE, SCROLLBAR_STYLE, SEPARATOR_STYLE,
            SLIDER_STYLE, TOGGLE_REUSABLE,
        },
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Tree};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum StyleRole {
    Panel,
    Input(String),
    Slider(String),
    Separator,
    ScrollBar(bool),
    Progress,
    Badge,
}

#[derive(Default)]
struct ControlTrack {
    class_name: String,
    line: usize,
    col: usize,
    constructed: bool,
    has_normal_style: bool,
    has_focus_style: bool,
    has_track_style: bool,
    has_sep_style: bool,
    has_caret_color: bool,
    has_font_color: bool,
    follow_focus: Option<bool>,
    badge_wrap_line: Option<(usize, usize)>,
}

#[derive(Default)]
struct FnState {
    var_types: BTreeMap<String, String>,
    scalar_locals: BTreeMap<String, LocalValue>,
    color_locals: BTreeMap<String, Rgba>,
    styleboxes: BTreeMap<String, (StyleBoxBuilder, BTreeSet<StyleRole>)>,
    tracks: BTreeMap<String, ControlTrack>,
    mentioned_classes: BTreeSet<String>,
}

pub(super) fn check_scene(
    source: &Source,
    parsed: &ParsedScene,
    policy: &FileUiPolicy,
    hierarchy: &ClassHierarchy,
    diagnostics: &mut Vec<Diagnostic>,
) {
    check_scene_controls(source, parsed, policy, hierarchy, diagnostics);
}

#[allow(
    clippy::too_many_arguments,
    reason = "Control script checker borrows shared read-only indexes and diagnostic output sink"
)]
pub(super) fn check_script(
    source: &Source,
    tree: &Tree,
    policy: &FileUiPolicy,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    size_wrappers: &SizeWrapperIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !policy.any_control_rule_active() {
        return;
    }
    let self_class = source
        .class_name
        .clone()
        .or_else(|| source.base.clone())
        .unwrap_or_default();
    let file_sets_follow_focus_true = source.text.contains("follow_focus = true");
    let mut checker = ControlScriptChecker {
        source,
        policy,
        consts,
        colors,
        hierarchy,
        size_wrappers,
        self_class,
        file_sets_follow_focus_true,
        member_types: BTreeMap::new(),
        diagnostics,
    };
    checker.run(tree.root_node());
}

struct ControlScriptChecker<'a, 'b> {
    source: &'a Source,
    policy: &'a FileUiPolicy,
    consts: &'a ConstTable,
    colors: &'a ColorTable,
    hierarchy: &'a ClassHierarchy,
    size_wrappers: &'a SizeWrapperIndex,
    self_class: String,
    file_sets_follow_focus_true: bool,
    member_types: BTreeMap<String, String>,
    diagnostics: &'b mut Vec<Diagnostic>,
}

impl ControlScriptChecker<'_, '_> {
    fn run(&mut self, root: Node<'_>) {
        let empty = FnState::default();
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

    fn record_member_var(&mut self, node: Node<'_>, empty: &FnState) {
        let Some(name_node) = node
            .child_by_field_name("name")
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let name = text(name_node, &self.source.text).to_owned();
        let ty = self.declared_class_name(node).or_else(|| {
            node.child_by_field_name("value")
                .and_then(|v| self.infer_class(v, empty))
        });
        if let Some(cls) = ty {
            self.member_types.insert(name, cls);
        }
    }

    fn visit_function(&mut self, fn_node: Node<'_>) {
        let fn_name = fn_node
            .child_by_field_name("name")
            .map_or("", |n| text(n, &self.source.text));
        let mut state = FnState {
            var_types: self.member_types.clone(),
            ..FnState::default()
        };
        self.bind_params(fn_node, &mut state);
        if let Some(body) = fn_node.child_by_field_name("body") {
            self.visit_node(body, fn_name, &mut state);
        }
        self.flush_function(&state);
    }

    fn bind_params(&self, fn_node: Node<'_>, state: &mut FnState) {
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
                state.var_types.insert(name, ty);
            }
        }
    }

    fn visit_node(&mut self, node: Node<'_>, fn_name: &str, state: &mut FnState) {
        if matches!(node.kind(), "comment" | "string" | "string_name") {
            return;
        }
        match node.kind() {
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                self.handle_var_decl(node, fn_name, state);
            }
            "assignment" => self.handle_assignment(node, fn_name, state),
            "call" => self.handle_bare_call(node, state),
            "attribute" => self.handle_attribute(node, state),
            _ => {}
        }
        for child in named_children(node) {
            self.visit_node(child, fn_name, state);
        }
    }

    fn handle_var_decl(&mut self, node: Node<'_>, fn_name: &str, state: &mut FnState) {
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
            .or_else(|| value.and_then(|v| self.infer_class(v, state)));
        let line = node.start_position().row + 1;
        let col = column(node.start_byte(), &self.source.text);
        if let Some(cls) = ty {
            self.maybe_track_stylebox(&name, &cls, line, col, fn_name, state);
            if value.is_some_and(|v| self.is_direct_new_call(v)) {
                let entry = state.tracks.entry(name.clone()).or_default();
                entry.class_name = cls.clone();
                entry.line = line;
                entry.col = col;
                entry.constructed = true;
            }
            state.var_types.insert(name.clone(), cls);
        }
        if let Some(val) = value {
            self.update_local_value(&name, val, state);
        }
    }

    fn maybe_track_stylebox(
        &self,
        var_name: &str,
        cls: &str,
        line: usize,
        col: usize,
        fn_name: &str,
        state: &mut FnState,
    ) {
        if !self.hierarchy.is_stylebox_class(cls) {
            return;
        }
        let mut roles = BTreeSet::new();
        let lower_fn = fn_name.to_ascii_lowercase();
        let lower_var = var_name.to_ascii_lowercase();
        let looks_other = lower_fn.contains("button")
            || lower_fn.contains("btn")
            || lower_var.contains("button")
            || lower_var.contains("btn")
            || is_badge_name(fn_name)
            || is_badge_name(var_name)
            || lower_fn.contains("input")
            || lower_fn.contains("slider")
            || lower_fn.contains("scroll")
            || lower_fn.contains("progress")
            || lower_fn.contains("separator");
        if self.hierarchy.is_panel_class(&self.self_class)
            || (!looks_other
                && (lower_fn.contains("panel")
                    || lower_fn.contains("card")
                    || lower_var.contains("panel")
                    || lower_var.contains("card")))
        {
            roles.insert(StyleRole::Panel);
        }
        state.styleboxes.insert(
            var_name.to_owned(),
            (
                StyleBoxBuilder::new(cls.to_owned(), line, col, false),
                roles,
            ),
        );
    }

    fn update_local_value(&self, name: &str, val: Node<'_>, state: &mut FnState) {
        if let Some((x, y)) = eval_vec2_expr(
            &self.source.path,
            val,
            &self.source.text,
            self.consts,
            &state.scalar_locals,
        ) {
            state.scalar_locals.insert(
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
            &state.scalar_locals,
        ) {
            state.scalar_locals.insert(
                name.to_owned(),
                LocalValue::Scalar(EvalOutcome::Known(num, None)),
            );
        }
        if let Some(rgba) = self.colors.eval_single_color(
            &self.source.path,
            val,
            &self.source.text,
            self.consts,
            &state.scalar_locals,
            &state.color_locals,
        ) {
            state.color_locals.insert(name.to_owned(), rgba);
        }
    }

    fn handle_assignment(&mut self, node: Node<'_>, fn_name: &str, state: &mut FnState) {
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
            if ident == "custom_minimum_size" {
                self.check_control_min_size("self", right, line, col, ident, state);
                return;
            }
            if ident == "follow_focus" {
                self.record_follow_focus("self", right, line, col, state);
                return;
            }
            if ident == "autowrap_mode" {
                self.record_autowrap("self", right, line, col, state);
                return;
            }
            if let Some(cls) = self.infer_class(right, state) {
                self.maybe_track_stylebox(ident, &cls, line, col, fn_name, state);
                state.var_types.insert(ident.to_owned(), cls);
            }
            self.update_local_value(ident, right, state);
            return;
        }
        if left.kind() != "attribute" {
            return;
        }
        let parts = named_children(left);
        self.handle_attr_assignment(&parts, right, line, col, state);
    }

    fn handle_attr_assignment(
        &mut self,
        parts: &[Node<'_>],
        right: Node<'_>,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        if parts.len() == 2 {
            if self.try_nested_min_size_axis(parts[0], parts[1], right, line, col, state) {
                return;
            }
            let owner = text(parts[0], &self.source.text);
            let prop = text(parts[1], &self.source.text);
            if prop == "custom_minimum_size" {
                self.check_control_min_size(
                    owner,
                    right,
                    line,
                    col,
                    &format!("{owner}.{prop}"),
                    state,
                );
                return;
            }
            if owner == "custom_minimum_size" {
                self.check_control_axis_size(
                    "self",
                    prop,
                    right,
                    Loc {
                        path: &self.source.path,
                        line,
                        column: col,
                        item: "custom_minimum_size",
                    },
                    state,
                );
                return;
            }
            if prop == "follow_focus" {
                self.record_follow_focus(owner, right, line, col, state);
                return;
            }
            if prop == "autowrap_mode" {
                self.record_autowrap(owner, right, line, col, state);
                return;
            }
            if let Some((builder, _)) = state.styleboxes.get_mut(owner) {
                builder.apply_property(
                    prop,
                    right,
                    line,
                    col,
                    &self.source.path,
                    &self.source.text,
                    self.consts,
                    self.colors,
                    &state.scalar_locals,
                    &state.color_locals,
                );
            }
            return;
        }
        if parts.len() == 3 {
            let owner = text(parts[0], &self.source.text);
            let mid = text(parts[1], &self.source.text);
            let axis = text(parts[2], &self.source.text);
            if mid == "custom_minimum_size" {
                let item = format!("{owner}.{mid}.{axis}");
                self.check_control_axis_size(
                    owner,
                    axis,
                    right,
                    Loc {
                        path: &self.source.path,
                        line,
                        column: col,
                        item: &item,
                    },
                    state,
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
        state: &FnState,
    ) -> bool {
        if base.kind() != "attribute" {
            return false;
        }
        let inner = named_children(base);
        if inner.len() != 2 || text(inner[1], &self.source.text) != "custom_minimum_size" {
            return false;
        }
        let owner = text(inner[0], &self.source.text);
        let axis = text(axis_node, &self.source.text);
        let item = format!("{owner}.custom_minimum_size.{axis}");
        self.check_control_axis_size(
            owner,
            axis,
            right,
            Loc {
                path: &self.source.path,
                line,
                column: col,
                item: &item,
            },
            state,
        );
        true
    }

    fn check_control_min_size(
        &mut self,
        owner: &str,
        expr: Node<'_>,
        line: usize,
        col: usize,
        item: &str,
        state: &FnState,
    ) {
        let Some((w, h)) = eval_vec2_expr(
            &self.source.path,
            expr,
            &self.source.text,
            self.consts,
            &state.scalar_locals,
        ) else {
            return;
        };
        let Some(cls) = self.receiver_class(owner, state) else {
            return;
        };
        self.validate_control_dimensions(&cls, Some(w), Some(h), line, col, item);
    }

    fn check_control_axis_size(
        &mut self,
        owner: &str,
        axis: &str,
        expr: Node<'_>,
        loc: Loc<'_>,
        state: &FnState,
    ) {
        let Some(val) = self.consts.eval_scalar(
            &self.source.path,
            expr,
            &self.source.text,
            &state.scalar_locals,
        ) else {
            return;
        };
        let Some(cls) = self.receiver_class(owner, state) else {
            return;
        };
        let (w, h) = match axis {
            "x" => (Some(val), None),
            "y" => (None, Some(val)),
            _ => return,
        };
        self.validate_control_dimensions(&cls, w, h, loc.line, loc.column, loc.item);
    }

    fn validate_control_dimensions(
        &mut self,
        cls: &str,
        w: Option<f64>,
        h: Option<f64>,
        line: usize,
        col: usize,
        item: &str,
    ) {
        let loc = Loc {
            path: &self.source.path,
            line,
            column: col,
            item,
        };
        if self.policy.check_input && self.hierarchy.is_input_class(cls) {
            if let Some(height) = h {
                check_height_range(
                    INPUT_STYLE,
                    "input",
                    height,
                    self.policy.inputs.min_height,
                    input_max_height(cls, self.policy),
                    self.policy.inputs.height_step,
                    loc,
                    self.diagnostics,
                );
            }
        } else if self.policy.check_slider && self.hierarchy.is_slider_class(cls) {
            let val = if cls == "VSlider" { w } else { h };
            if let Some(size) = val {
                check_height_range(
                    SLIDER_STYLE,
                    "slider",
                    size,
                    self.policy.sliders.min_height,
                    self.policy.sliders.max_height,
                    self.policy.sliders.height_step,
                    loc,
                    self.diagnostics,
                );
            }
        } else if self.policy.check_separator && self.hierarchy.is_color_rect_class(cls) {
            check_color_rect_hairline(
                self.policy,
                &self.self_class,
                w,
                h,
                loc,
                self.hierarchy,
                self.diagnostics,
            );
        } else if self.policy.check_separator && self.hierarchy.is_separator_class(cls) {
            let val = if cls == "VSeparator" { w } else { h };
            if let Some(t) = val
                && t > EPS
                && !contains_num(&self.policy.separators.allowed_thicknesses, t)
            {
                self.diagnostics.push(issue(
                    &self.source.path,
                    line,
                    col,
                    SEPARATOR_STYLE,
                    item,
                    &format!("separator thickness {}px", fmt_num(t)),
                    &format!(
                        "one of {}px",
                        fmt_list(&self.policy.separators.allowed_thicknesses)
                    ),
                ));
            }
        } else if self.policy.check_scrollbar && self.hierarchy.is_scrollbar_class(cls) {
            if let Some(val) = if cls == "HScrollBar" { h } else { w } {
                check_scrollbar_thickness(self.policy, val, loc, self.diagnostics);
            }
        } else if self.policy.check_progress
            && self.hierarchy.is_progress_class(cls)
            && let Some(height) = h
        {
            check_progress_height(self.policy, height, loc, self.diagnostics);
        }
    }

    fn record_follow_focus(
        &mut self,
        owner: &str,
        right: Node<'_>,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        let val = match text(right, &self.source.text).trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        let entry = state.tracks.entry(owner.to_owned()).or_default();
        entry.follow_focus = val;
        if entry.line == 0 {
            entry.line = line;
            entry.col = col;
        }
        if val == Some(false)
            && !self.file_sets_follow_focus_true
            && self.policy.check_scrollbar
            && self.policy.scrollbars.require_follow_focus
            && self
                .receiver_class(owner, state)
                .is_some_and(|cls| self.hierarchy.is_scroll_container_class(&cls))
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                SCROLLBAR_STYLE,
                "follow_focus",
                "ScrollContainer sets follow_focus = false",
                "enable follow_focus = true for keyboard/gamepad navigation",
            ));
        }
    }

    fn record_autowrap(
        &self,
        owner: &str,
        right: Node<'_>,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        let raw = text(right, &self.source.text).trim();
        let is_off = raw == "0" || raw == "AUTOWRAP_OFF" || raw.ends_with(".AUTOWRAP_OFF");
        if !is_off {
            let entry = state.tracks.entry(owner.to_owned()).or_default();
            entry.badge_wrap_line = Some((line, col));
        }
    }

    fn handle_bare_call(&mut self, node: Node<'_>, state: &mut FnState) {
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
        self.handle_control_method("self", method, &args, line, col, state);
    }

    fn handle_attribute(&mut self, node: Node<'_>, state: &mut FnState) {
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
                state.mentioned_classes.insert(owner.to_owned());
                self.handle_constructor_call(owner, line, col);
                continue;
            }
            if idx == 1 {
                state.mentioned_classes.insert(owner.to_owned());
            }
            if let Some((builder, _)) = state.styleboxes.get_mut(owner) {
                builder.apply_method(
                    method,
                    &args,
                    &self.source.path,
                    &self.source.text,
                    self.consts,
                    &state.scalar_locals,
                );
                continue;
            }
            let chained_sb_cls = self.chained_scrollbar_receiver(&parts[..idx]);
            if let Some(sb_cls) = chained_sb_cls {
                self.handle_scrollbar_method(sb_cls, method, &args, line, col, state);
                continue;
            }
            self.handle_control_method(owner, method, &args, line, col, state);
        }
    }

    fn chained_scrollbar_receiver(&self, prefix: &[Node<'_>]) -> Option<&'static str> {
        let last = prefix.last()?;
        if last.kind() != "attribute_call" {
            return None;
        }
        let callee = text(last.named_child(0)?, &self.source.text);
        match callee {
            "get_v_scroll_bar" => Some("VScrollBar"),
            "get_h_scroll_bar" => Some("HScrollBar"),
            _ => None,
        }
    }

    fn handle_constructor_call(&mut self, cls: &str, line: usize, col: usize) {
        if self.policy.check_input
            && !self.policy.inputs.allowed_components.is_empty()
            && BUILTIN_INPUT_CLASSES.contains(&cls)
            && !is_allowed_component(
                &self.source.path,
                &self.self_class,
                &self.policy.inputs.allowed_components,
                self.hierarchy,
            )
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                INPUT_STYLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside allowed input components"),
                "instantiate a configured reusable input component",
            ));
        }
        if self.policy.check_slider
            && !self.policy.sliders.allowed_components.is_empty()
            && BUILTIN_SLIDER_CLASSES.contains(&cls)
            && !is_allowed_component(
                &self.source.path,
                &self.self_class,
                &self.policy.sliders.allowed_components,
                self.hierarchy,
            )
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                SLIDER_STYLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside allowed slider components"),
                "instantiate a configured reusable slider component",
            ));
        }
        if self.policy.check_separator
            && !self.policy.separators.allowed_components.is_empty()
            && BUILTIN_SEPARATOR_CLASSES.contains(&cls)
            && !is_allowed_component(
                &self.source.path,
                &self.self_class,
                &self.policy.separators.allowed_components,
                self.hierarchy,
            )
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                SEPARATOR_STYLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside allowed separator components"),
                "instantiate a configured reusable separator component",
            ));
        }
        if self.policy.check_progress
            && !self.policy.progress_bars.allowed_components.is_empty()
            && BUILTIN_PROGRESS_CLASSES.contains(&cls)
            && !is_allowed_component(
                &self.source.path,
                &self.self_class,
                &self.policy.progress_bars.allowed_components,
                self.hierarchy,
            )
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                PROGRESS_STYLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside allowed progress bar components"),
                "instantiate a configured reusable progress bar component",
            ));
        }
        self.check_toggle_constructor(cls, line, col);
    }

    fn check_toggle_constructor(&mut self, cls: &str, line: usize, col: usize) {
        if !self.policy.check_toggle {
            return;
        }
        if is_allowed_component(
            &self.source.path,
            &self.self_class,
            &self.policy.toggles.allowed_components,
            self.hierarchy,
        ) {
            return;
        }
        if self.policy.toggles.forbid_raw_check_controls && BUILTIN_CHECK_CLASSES.contains(&cls) {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                TOGGLE_REUSABLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside reusable toggle components"),
                "use a reusable toggle/switch component",
            ));
        } else if !self.policy.toggles.allowed_components.is_empty()
            && BUILTIN_TAB_CLASSES.contains(&cls)
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                TOGGLE_REUSABLE,
                &format!("{cls}.new"),
                &format!("raw {cls}.new() outside reusable tab components"),
                "use a configured reusable tab component",
            ));
        }
    }

    fn handle_scrollbar_method(
        &mut self,
        sb_cls: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        if method != "add_theme_stylebox_override" || args.len() < 2 {
            return;
        }
        if self.policy.check_scrollbar
            && self.policy.scrollbars.forbid_inline_scrollbar_override
            && !is_allowed_scrollbar_theme_file(&self.source.path, self.policy)
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                SCROLLBAR_STYLE,
                "add_theme_stylebox_override",
                "inline scrollbar StyleBox override outside allowed_theme_files",
                "define scrollbar styles in an allowed shared Theme file",
            ));
        }
        self.tag_stylebox(
            args[1],
            StyleRole::ScrollBar(sb_cls != "HScrollBar"),
            line,
            col,
            state,
        );
    }

    fn handle_control_method(
        &mut self,
        owner: &str,
        method: &str,
        args: &[Node<'_>],
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        match method {
            "add_theme_stylebox_override" if args.len() >= 2 => {
                self.handle_stylebox_override(owner, args[0], args[1], line, col, state);
            }
            "set_stylebox" if args.len() >= 3 => {
                self.handle_theme_set_stylebox(args[0], args[1], args[2], line, col, state);
            }
            "add_theme_color_override" if args.len() >= 2 => {
                self.record_color_override(owner, args[0], state);
            }
            _ => {}
        }
    }

    fn record_color_override(&self, owner: &str, key_node: Node<'_>, state: &mut FnState) {
        let Some(key) = self
            .consts
            .eval_string(&self.source.path, key_node, &self.source.text)
        else {
            return;
        };
        let entry = state.tracks.entry(owner.to_owned()).or_default();
        match key.as_str() {
            "caret_color" => entry.has_caret_color = true,
            "font_color" => entry.has_font_color = true,
            _ => {}
        }
    }

    fn handle_stylebox_override(
        &mut self,
        owner: &str,
        key_node: Node<'_>,
        sb_arg: Node<'_>,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        let Some(key) = self
            .consts
            .eval_string(&self.source.path, key_node, &self.source.text)
        else {
            return;
        };
        let Some(cls) = self.receiver_class(owner, state) else {
            return;
        };
        let track = state.tracks.entry(owner.to_owned()).or_default();
        if track.class_name.is_empty() {
            track.class_name = cls.clone();
            track.line = line;
            track.col = col;
        }
        if self.hierarchy.is_panel_class(&cls) && key == "panel" {
            let loc = Loc {
                path: &self.source.path,
                line,
                column: col,
                item: "add_theme_stylebox_override",
            };
            if is_badge_name(owner) || is_badge_name(&cls) {
                self.tag_stylebox(sb_arg, StyleRole::Badge, line, col, state);
            } else {
                check_inline_panel_override(
                    self.policy,
                    &self.source.path,
                    &self.self_class,
                    text(sb_arg, &self.source.text),
                    loc,
                    self.diagnostics,
                );
                self.tag_stylebox(sb_arg, StyleRole::Panel, line, col, state);
            }
        } else if self.hierarchy.is_input_class(&cls) {
            if key == "normal" {
                track.has_normal_style = true;
            } else if key == "focus" {
                track.has_focus_style = true;
            }
            self.tag_stylebox(sb_arg, StyleRole::Input(key), line, col, state);
        } else if self.hierarchy.is_slider_class(&cls) {
            if matches!(
                key.as_str(),
                "slider" | "grabber_area" | "grabber_area_highlight"
            ) {
                track.has_track_style = true;
            } else if key == "focus" {
                track.has_focus_style = true;
            }
            self.tag_stylebox(sb_arg, StyleRole::Slider(key), line, col, state);
        } else if self.hierarchy.is_separator_class(&cls) && key == "separator" {
            track.has_sep_style = true;
            self.tag_stylebox(sb_arg, StyleRole::Separator, line, col, state);
        } else if self.hierarchy.is_scrollbar_class(&cls) {
            self.handle_scrollbar_method(
                &cls,
                "add_theme_stylebox_override",
                &[key_node, sb_arg],
                line,
                col,
                state,
            );
        } else if self.hierarchy.is_progress_class(&cls) {
            self.tag_stylebox(sb_arg, StyleRole::Progress, line, col, state);
        } else if self.hierarchy.is_label_class(&cls) && key == "normal" {
            track.has_normal_style = true;
            if self.policy.check_badge
                && !self.policy.badges.allowed_components.is_empty()
                && !is_allowed_component(
                    &self.source.path,
                    &self.self_class,
                    &self.policy.badges.allowed_components,
                    self.hierarchy,
                )
            {
                self.diagnostics.push(issue(
                    &self.source.path,
                    line,
                    col,
                    BADGE_STYLE,
                    "add_theme_stylebox_override",
                    "inline Label badge StyleBox override outside allowed badge components",
                    "use a configured reusable badge component",
                ));
            }
            self.tag_stylebox(sb_arg, StyleRole::Badge, line, col, state);
        }
    }

    fn handle_theme_set_stylebox(
        &mut self,
        key_node: Node<'_>,
        type_node: Node<'_>,
        sb_arg: Node<'_>,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        let Some(key) = self
            .consts
            .eval_string(&self.source.path, key_node, &self.source.text)
        else {
            return;
        };
        let Some(ty) = self
            .consts
            .eval_string(&self.source.path, type_node, &self.source.text)
        else {
            return;
        };
        if matches!(ty.as_str(), "Panel" | "PanelContainer") && key == "panel" {
            self.tag_stylebox(sb_arg, StyleRole::Panel, line, col, state);
        } else if BUILTIN_INPUT_CLASSES.contains(&ty.as_str()) {
            self.tag_stylebox(sb_arg, StyleRole::Input(key), line, col, state);
        } else if BUILTIN_SLIDER_CLASSES.contains(&ty.as_str()) {
            self.tag_stylebox(sb_arg, StyleRole::Slider(key), line, col, state);
        } else if BUILTIN_SEPARATOR_CLASSES.contains(&ty.as_str()) && key == "separator" {
            self.tag_stylebox(sb_arg, StyleRole::Separator, line, col, state);
        } else if BUILTIN_SCROLLBAR_CLASSES.contains(&ty.as_str()) {
            self.handle_scrollbar_method(
                &ty,
                "add_theme_stylebox_override",
                &[key_node, sb_arg],
                line,
                col,
                state,
            );
        } else if BUILTIN_PROGRESS_CLASSES.contains(&ty.as_str()) {
            self.tag_stylebox(sb_arg, StyleRole::Progress, line, col, state);
        }
    }

    fn tag_stylebox(
        &mut self,
        sb_arg: Node<'_>,
        role: StyleRole,
        line: usize,
        col: usize,
        state: &mut FnState,
    ) {
        let arg = unwrap_parens(sb_arg);
        if matches!(arg.kind(), "identifier" | "name") {
            let ident = text(arg, &self.source.text);
            if let Some((_, roles)) = state.styleboxes.get_mut(ident) {
                roles.insert(role);
            }
            return;
        }
        if self.is_direct_new_call(arg)
            && let Some(cls) = self.infer_class(arg, state)
            && self.hierarchy.is_stylebox_class(&cls)
        {
            let is_empty = cls == "StyleBoxEmpty";
            let style = ObservedStyleBox {
                class_name: cls,
                line,
                column: col,
                is_empty,
                ..ObservedStyleBox::default()
            };
            self.validate_stylebox_role(&style, &role);
        }
    }

    fn flush_function(&mut self, state: &FnState) {
        for (builder, roles) in state.styleboxes.values() {
            for role in roles {
                self.validate_stylebox_role(&builder.style, role);
            }
        }
        for track in state.tracks.values() {
            self.flush_track(track, &state.mentioned_classes);
        }
    }

    fn validate_stylebox_role(&mut self, style: &ObservedStyleBox, role: &StyleRole) {
        let loc = Loc {
            path: &self.source.path,
            line: style.line,
            column: style.column,
            item: &style.class_name,
        };
        match role {
            StyleRole::Panel => check_panel_stylebox(self.policy, style, loc, self.diagnostics),
            StyleRole::Input(key) => {
                check_input_stylebox(self.policy, key, style, loc, self.diagnostics);
            }
            StyleRole::Slider(key) => {
                check_slider_stylebox(self.policy, key, style, loc, self.diagnostics);
            }
            StyleRole::Separator => {
                check_separator_stylebox(self.policy, style, loc, self.diagnostics);
            }
            StyleRole::ScrollBar(is_v) => {
                check_scrollbar_stylebox(self.policy, *is_v, style, loc, self.diagnostics);
            }
            StyleRole::Progress => {
                check_progress_stylebox(self.policy, style, loc, self.diagnostics);
            }
            StyleRole::Badge => check_badge_stylebox(self.policy, style, loc, self.diagnostics),
        }
    }

    fn flush_track(&mut self, track: &ControlTrack, mentioned: &BTreeSet<String>) {
        let cls = track.class_name.as_str();
        if self.policy.check_input && self.hierarchy.is_input_class(cls) {
            self.flush_input_track(track, mentioned);
        } else if self.policy.check_slider && self.hierarchy.is_slider_class(cls) {
            self.flush_slider_track(track, mentioned);
        } else if self.policy.check_separator
            && self.policy.separators.forbid_unstyled_separator
            && track.constructed
            && BUILTIN_SEPARATOR_CLASSES.contains(&cls)
            && !track.has_sep_style
            && !is_allowed_component(
                &self.source.path,
                &self.self_class,
                &self.policy.separators.allowed_components,
                self.hierarchy,
            )
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                SEPARATOR_STYLE,
                cls,
                &format!("unstyled raw {cls}.new()"),
                "apply a separator StyleBox override or use a reusable separator component",
            ));
        } else if self.policy.check_scrollbar
            && self.policy.scrollbars.require_follow_focus
            && track.constructed
            && cls == "ScrollContainer"
            && track.follow_focus.is_none()
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                SCROLLBAR_STYLE,
                cls,
                "ScrollContainer is missing follow_focus = true",
                "set follow_focus = true for keyboard/gamepad navigation",
            ));
        } else if self.policy.check_badge
            && self.policy.badges.require_single_line
            && self.hierarchy.is_label_class(cls)
            && track.has_normal_style
            && let Some((line, col)) = track.badge_wrap_line
        {
            self.diagnostics.push(issue(
                &self.source.path,
                line,
                col,
                BADGE_STYLE,
                "autowrap_mode",
                "badge Label enables multi-line autowrap_mode",
                "keep badges single-line (TextServer.AUTOWRAP_OFF)",
            ));
        }
    }

    fn flush_input_track(&mut self, track: &ControlTrack, mentioned: &BTreeSet<String>) {
        if self.policy.inputs.require_focus_style
            && track.has_normal_style
            && !track.has_focus_style
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                INPUT_STYLE,
                &track.class_name,
                "input styled with 'normal' StyleBox without 'focus' indicator",
                "add a visible 'focus' StyleBox override",
            ));
        }
        if self.policy.inputs.require_caret_color
            && (track.has_normal_style || track.has_font_color)
            && !track.has_caret_color
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                INPUT_STYLE,
                &track.class_name,
                "styled input is missing caret_color override",
                "set add_theme_color_override(\"caret_color\", ...)",
            ));
        }
        if track.constructed
            && !self.policy.inputs.required_child_helpers.is_empty()
            && !is_allowed_component(
                &self.source.path,
                &track.class_name,
                &self.policy.inputs.allowed_components,
                self.hierarchy,
            )
            && !self
                .policy
                .inputs
                .required_child_helpers
                .iter()
                .any(|h| mentioned.contains(h))
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                INPUT_STYLE,
                &track.class_name,
                "input control constructed without required child helper",
                &format!(
                    "attach one of [{}]",
                    self.policy.inputs.required_child_helpers.join(", ")
                ),
            ));
        }
    }

    fn flush_slider_track(&mut self, track: &ControlTrack, mentioned: &BTreeSet<String>) {
        if self.policy.sliders.require_focus_style
            && track.has_track_style
            && !track.has_focus_style
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                SLIDER_STYLE,
                &track.class_name,
                "slider styled without a 'focus' indicator",
                "add a visible 'focus' StyleBox override",
            ));
        }
        if track.constructed
            && !self.policy.sliders.required_child_helpers.is_empty()
            && !is_allowed_component(
                &self.source.path,
                &track.class_name,
                &self.policy.sliders.allowed_components,
                self.hierarchy,
            )
            && !self
                .policy
                .sliders
                .required_child_helpers
                .iter()
                .any(|h| mentioned.contains(h))
        {
            self.diagnostics.push(issue(
                &self.source.path,
                track.line,
                track.col,
                SLIDER_STYLE,
                &track.class_name,
                "slider control constructed without required child helper",
                &format!(
                    "attach one of [{}]",
                    self.policy.sliders.required_child_helpers.join(", ")
                ),
            ));
        }
    }

    fn receiver_class(&self, owner: &str, state: &FnState) -> Option<String> {
        if owner == "self" {
            return (!self.self_class.is_empty()).then(|| self.self_class.clone());
        }
        state.var_types.get(owner).cloned()
    }

    fn declared_class_name(&self, node: Node<'_>) -> Option<String> {
        let ty = node
            .child_by_field_name("type")
            .filter(|t| t.kind() != "inferred_type")?;
        Some(text(ty, &self.source.text).trim().to_owned())
    }

    fn is_direct_new_call(&self, node: Node<'_>) -> bool {
        let node = unwrap_parens(node);
        if node.kind() != "attribute" {
            return false;
        }
        let parts = named_children(node);
        parts.len() == 2
            && parts[1].kind() == "attribute_call"
            && parts[1]
                .named_child(0)
                .is_some_and(|c| text(c, &self.source.text) == "new")
    }

    fn infer_class(&self, node: Node<'_>, state: &FnState) -> Option<String> {
        let node = unwrap_parens(node);
        match node.kind() {
            "identifier" | "name" => self.receiver_class(text(node, &self.source.text), state),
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
                match method {
                    "new" => Some(owner.to_owned()),
                    "get_v_scroll_bar" => Some("VScrollBar".to_owned()),
                    "get_h_scroll_bar" => Some("HScrollBar".to_owned()),
                    _ => {
                        let target_file =
                            self.consts.resolve_class_path(&self.source.path, owner)?;
                        self.size_wrappers
                            .lookup_return_class(target_file, method, self.consts)
                            .map(str::to_owned)
                    }
                }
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
