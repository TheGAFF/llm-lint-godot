use crate::features::architecture::helpers::sources::ScriptTrees;
use crate::shared::models::{Corpus, Source};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

const MIN_SCALED_BASE_FONT: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SinkComponent {
    Scalar,
    VecX,
    VecY,
}

impl SinkComponent {
    pub(super) fn tag(self) -> char {
        match self {
            Self::Scalar => 's',
            Self::VecX => 'x',
            Self::VecY => 'y',
        }
    }

    pub(super) fn suffix(self) -> &'static str {
        match self {
            Self::Scalar => "",
            Self::VecX => ".x",
            Self::VecY => ".y",
        }
    }

    pub(super) fn pick<T>(self, x: T, y: T) -> T {
        if self == Self::VecX { x } else { y }
    }
}

#[derive(Clone, Debug)]
pub(in crate::features::architecture::helpers) enum EvalOutcome {
    Known(f64, Option<String>),
    ClampedSafe,
    Violations(Vec<(f64, Option<String>)>),
    Dynamic,
}

#[derive(Clone, Debug)]
pub(in crate::features::architecture::helpers) enum LocalValue {
    Scalar(EvalOutcome),
    Vec2(Box<EvalOutcome>, Box<EvalOutcome>),
}

#[derive(Default)]
pub(in crate::features::architecture::helpers) struct ConstTable {
    pub classes: BTreeMap<String, String>,
    pub parents: BTreeMap<String, String>,
    pub aliases: BTreeMap<(String, String), String>,
    pub path_aliases: BTreeMap<(String, String), String>,
    pub file_paths: BTreeSet<String>,
    pub scalars: BTreeMap<(String, String), f64>,
    pub arrays: BTreeMap<(String, String), Vec<f64>>,
    pub vec2s: BTreeMap<(String, String), (f64, f64)>,
    pub strings: BTreeMap<(String, String), String>,
    pub member_types: BTreeMap<(String, String), String>,
    pub return_types: BTreeMap<(String, String), String>,
    pub member_vars: BTreeMap<String, BTreeSet<String>>,
}

pub(in crate::features::architecture::helpers) fn text<'a>(
    node: Node<'_>,
    source: &'a str,
) -> &'a str {
    &source[node.byte_range()]
}

pub(in crate::features::architecture::helpers) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let mut items = Vec::new();
    if cursor.goto_first_child() {
        loop {
            let child = cursor.node();
            if child.is_named() {
                items.push(child);
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    items
}

pub(in crate::features::architecture::helpers) fn conditional_branches(
    node: Node<'_>,
) -> Vec<Node<'_>> {
    if let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) {
        return vec![left, right];
    }
    let condition = node.child_by_field_name("condition");
    let children = named_children(node);
    if condition.is_some() {
        return children
            .into_iter()
            .filter(|child| Some(*child) != condition)
            .collect();
    }
    if children.len() == 3 {
        return vec![children[0], children[2]];
    }
    children
}

pub(in crate::features::architecture::helpers) fn unquote_gd_string(raw: &str) -> Option<String> {
    let body = raw.strip_prefix('&').unwrap_or(raw);
    let inner = body
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            body.strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })?;
    Some(inner.to_owned())
}

pub(in crate::features::architecture::helpers) fn parse_number(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace('_', "");
    if let Some(hex) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        return i64::from_str_radix(hex, 16).ok().map(|v| v as f64);
    }
    if let Some(bin) = cleaned
        .strip_prefix("0b")
        .or_else(|| cleaned.strip_prefix("0B"))
    {
        return i64::from_str_radix(bin, 2).ok().map(|v| v as f64);
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

struct RawConst<'a> {
    path: String,
    name: String,
    value: Node<'a>,
    source: &'a str,
}

struct RawMember<'a> {
    path: String,
    name: String,
    node: Node<'a>,
    source: &'a str,
}

struct RawReturn {
    path: String,
    name: String,
    return_type: String,
}

impl ConstTable {
    pub(in crate::features::architecture::helpers) fn build(
        corpus: &Corpus,
        trees: &ScriptTrees,
    ) -> Self {
        let mut table = Self::default();
        let mut pending = Vec::new();
        let mut pending_members = Vec::new();
        let mut pending_returns = Vec::new();
        let all_sources = corpus
            .sources
            .iter()
            .chain(&corpus.excluded_sources)
            .filter(|source| source.path.ends_with(".gd"));
        for source in all_sources {
            table.file_paths.insert(source.path.clone());
            if let Some(class) = &source.class_name {
                table.classes.insert(class.clone(), source.path.clone());
            }
            let Some(tree) = trees.get(&source.path) else {
                continue;
            };
            collect_source_metadata(
                source,
                tree.root_node(),
                &mut table,
                &mut pending,
                &mut pending_members,
                &mut pending_returns,
            );
        }
        resolve_aliases(&pending, &mut table);
        resolve_returns(&pending_returns, &mut table);
        resolve_members(&pending_members, &mut table);
        resolve_constants(&pending, &mut table);
        table
    }

    pub(in crate::features::architecture::helpers) fn resolve_class_path(
        &self,
        file: &str,
        ident: &str,
    ) -> Option<&str> {
        let key = (file.to_owned(), ident.to_owned());
        if let Some(path) = self.path_aliases.get(&key) {
            return Some(path.as_str());
        }
        if let Some(target_class) = self.aliases.get(&key)
            && let Some(path) = self.classes.get(target_class)
        {
            return Some(path.as_str());
        }
        self.classes.get(ident).map(String::as_str)
    }

    pub(super) fn parent_file(&self, file: &str) -> Option<&str> {
        self.parents
            .get(file)
            .and_then(|parent| self.classes.get(parent))
            .map(String::as_str)
    }

    pub(super) fn has_member_var(&self, file: &str, name: &str) -> bool {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if self
                .member_vars
                .get(path)
                .is_some_and(|vars| vars.contains(name))
            {
                return true;
            }
            current = self.parent_file(path);
        }
        false
    }

    pub(super) fn has_any_member_vars(&self, file: &str) -> bool {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if self
                .member_vars
                .get(path)
                .is_some_and(|vars| !vars.is_empty())
            {
                return true;
            }
            current = self.parent_file(path);
        }
        false
    }

    pub(super) fn lookup_member_type(&self, file: &str, name: &str) -> Option<&str> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(ty) = self.member_types.get(&(path.to_owned(), name.to_owned())) {
                return Some(ty.as_str());
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(super) fn lookup_return_type(&self, file: &str, name: &str) -> Option<&str> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(ty) = self.return_types.get(&(path.to_owned(), name.to_owned())) {
                return Some(ty.as_str());
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(super) fn declared_type_path<'a>(
        &'a self,
        file: &'a str,
        node: Node<'_>,
        source: &str,
    ) -> Option<&'a str> {
        let ty = node
            .child_by_field_name("type")
            .filter(|ty| ty.kind() != "inferred_type")?;
        self.resolve_class_path(file, text(ty, source).trim())
    }

    pub(super) fn infer_expr_type<'a>(
        &'a self,
        file: &'a str,
        node: Node<'_>,
        source: &str,
        var_types: &'a BTreeMap<String, String>,
    ) -> Option<&'a str> {
        match node.kind() {
            "parenthesized_expression" => {
                self.infer_expr_type(file, node.named_child(0)?, source, var_types)
            }
            "binary_operator" => {
                let op = text(node.child_by_field_name("op")?, source).trim();
                if op != "as" {
                    return None;
                }
                let right = node.child_by_field_name("right")?;
                self.resolve_class_path(file, text(right, source).trim())
            }
            "identifier" | "name" => {
                let ident = text(node, source);
                if ident == "self" {
                    return Some(file);
                }
                if ident == "super" {
                    return self.parent_file(file);
                }
                var_types
                    .get(ident)
                    .map(String::as_str)
                    .or_else(|| self.lookup_member_type(file, ident))
                    .or_else(|| self.resolve_class_path(file, ident))
            }
            "call" => self.infer_call_type(file, node, source),
            "attribute" => {
                let parts = named_children(node);
                self.resolve_chain_type(&parts, file, source, var_types)
            }
            "conditional_expression" => conditional_branches(node)
                .into_iter()
                .find_map(|branch| self.infer_expr_type(file, branch, source, var_types)),
            _ => None,
        }
    }

    fn infer_call_type(&self, file: &str, node: Node<'_>, source: &str) -> Option<&str> {
        let callee = text(node.named_child(0)?, source);
        if matches!(callee, "preload" | "load") {
            let arg = node.child_by_field_name("arguments")?.named_child(0)?;
            let raw = unquote_gd_string(text(arg, source))?;
            let rel = raw.strip_prefix("res://").unwrap_or(&raw);
            return self.file_paths.get(rel).map(String::as_str);
        }
        self.lookup_return_type(file, callee)
    }

    pub(super) fn resolve_chain_type<'a>(
        &'a self,
        parts: &[Node<'_>],
        file: &'a str,
        source: &str,
        var_types: &'a BTreeMap<String, String>,
    ) -> Option<&'a str> {
        let first = *parts.first()?;
        let mut current = self.infer_expr_type(file, first, source, var_types)?;
        for part in &parts[1..] {
            current = self.step_chain_type(current, *part, source)?;
        }
        Some(current)
    }

    fn step_chain_type<'a>(
        &'a self,
        current: &'a str,
        part: Node<'_>,
        source: &str,
    ) -> Option<&'a str> {
        match part.kind() {
            "identifier" | "name" => self.lookup_member_type(current, text(part, source)),
            "attribute_call" => {
                let method = text(part.named_child(0)?, source);
                if method == "new" {
                    Some(current)
                } else {
                    self.lookup_return_type(current, method)
                }
            }
            _ => None,
        }
    }

    pub(super) fn lookup_scalar(&self, file: &str, name: &str) -> Option<f64> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(&val) = self.scalars.get(&(path.to_owned(), name.to_owned())) {
                return Some(val);
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(super) fn lookup_array(&self, file: &str, name: &str) -> Option<&[f64]> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(vals) = self.arrays.get(&(path.to_owned(), name.to_owned())) {
                return Some(vals.as_slice());
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(in crate::features::architecture::helpers) fn lookup_vec2(
        &self,
        file: &str,
        name: &str,
    ) -> Option<(f64, f64)> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(&pair) = self.vec2s.get(&(path.to_owned(), name.to_owned())) {
                return Some(pair);
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(in crate::features::architecture::helpers) fn eval_string(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
    ) -> Option<String> {
        let node = unwrap_parens(node);
        if let Some(lit) = unquote_gd_string(text(node, source)) {
            return Some(lit);
        }
        match node.kind() {
            "identifier" | "name" => self
                .lookup_string(file, text(node, source))
                .map(str::to_owned),
            "attribute" => {
                let parts = named_children(node);
                if parts.len() != 2 {
                    return None;
                }
                let target_file = self.resolve_class_path(file, text(parts[0], source))?;
                self.lookup_string(target_file, text(parts[1], source))
                    .map(str::to_owned)
            }
            _ => None,
        }
    }

    fn lookup_string(&self, file: &str, name: &str) -> Option<&str> {
        let mut current = Some(file);
        let mut visited = BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(val) = self.strings.get(&(path.to_owned(), name.to_owned())) {
                return Some(val.as_str());
            }
            current = self.parent_file(path);
        }
        None
    }

    pub(in crate::features::architecture::helpers) fn eval_scalar(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        match node.kind() {
            "integer" | "float" => parse_number(text(node, source)),
            "unary_operator" => {
                let raw = text(node, source).trim();
                let operand = node.named_child(0)?;
                let val = self.eval_scalar(file, operand, source, locals)?;
                if raw.starts_with('-') {
                    Some(-val)
                } else if raw.starts_with('+') {
                    Some(val)
                } else {
                    None
                }
            }
            "parenthesized_expression" => {
                self.eval_scalar(file, node.named_child(0)?, source, locals)
            }
            "identifier" | "name" => {
                let ident = text(node, source);
                match locals.get(ident) {
                    Some(LocalValue::Scalar(EvalOutcome::Known(val, _))) => Some(*val),
                    Some(_) => None,
                    None => self.lookup_scalar(file, ident),
                }
            }
            "attribute" => self.eval_attribute_scalar(file, node, source, locals),
            "binary_operator" => self.eval_binary_scalar(file, node, source, locals),
            "call" => self.eval_call_scalar(file, node, source, locals),
            "subscript" => self.eval_subscript_scalar(file, node, source, locals),
            _ => None,
        }
    }

    fn eval_attribute_scalar(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let parts = named_children(node);
        if parts.len() != 2 {
            return None;
        }
        let member_text = text(parts[1], source);
        if let Some(comp) = vec_component_from_name(member_text)
            && let Some(val) = self.eval_vec_component_scalar(file, parts[0], comp, source, locals)
        {
            return Some(val);
        }
        let owner = text(parts[0], source);
        let target_path = if owner == "self" {
            file
        } else {
            self.resolve_class_path(file, owner)?
        };
        if matches!(parts[1].kind(), "subscript" | "attribute_subscript") {
            let member = text(parts[1].named_child(0)?, source);
            let array = self.lookup_array(target_path, member)?;
            return self.index_array(file, parts[1], array, source, locals);
        }
        self.lookup_scalar(target_path, member_text)
    }

    fn eval_vec_component_scalar(
        &self,
        file: &str,
        base: Node<'_>,
        comp: SinkComponent,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let base = unwrap_parens(base);
        if let Some((x_node, y_node)) = vec2_ctor_args(base, source) {
            let chosen = match comp {
                SinkComponent::VecX => x_node,
                SinkComponent::VecY => y_node,
                SinkComponent::Scalar => return None,
            };
            return self.eval_scalar(file, chosen, source, locals);
        }
        if matches!(base.kind(), "identifier" | "name") {
            let ident = text(base, source);
            if let Some(LocalValue::Vec2(x, y)) = locals.get(ident) {
                let target = match comp {
                    SinkComponent::VecX => x.as_ref(),
                    SinkComponent::VecY => y.as_ref(),
                    SinkComponent::Scalar => return None,
                };
                return match target {
                    EvalOutcome::Known(v, _) => Some(*v),
                    _ => None,
                };
            }
            if let Some((x, y)) = self.lookup_vec2(file, ident) {
                return Some(comp.pick(x, y));
            }
        }
        None
    }

    fn eval_binary_scalar(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let left = self.eval_scalar(file, node.child_by_field_name("left")?, source, locals)?;
        let right = self.eval_scalar(file, node.child_by_field_name("right")?, source, locals)?;
        let op = text(node.child_by_field_name("op")?, source);
        match op {
            "+" => Some(left + right),
            "-" => Some(left - right),
            "*" => Some(left * right),
            "/" if right != 0.0 => Some(left / right),
            _ => None,
        }
    }

    fn eval_call_scalar(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let callee = text(node.named_child(0)?, source);
        let args = named_children(node.child_by_field_name("arguments")?);
        match callee {
            "int" | "float" => self.eval_scalar(file, *args.first()?, source, locals),
            "roundi" | "round" => self
                .eval_scalar(file, *args.first()?, source, locals)
                .map(f64::round),
            "floori" | "floor" => self
                .eval_scalar(file, *args.first()?, source, locals)
                .map(f64::floor),
            "ceili" | "ceil" => self
                .eval_scalar(file, *args.first()?, source, locals)
                .map(f64::ceil),
            "abs" | "absi" | "absf" => self
                .eval_scalar(file, *args.first()?, source, locals)
                .map(f64::abs),
            "maxi" | "maxf" | "max" if args.len() >= 2 => {
                let mut best = f64::NEG_INFINITY;
                for arg in args {
                    best = best.max(self.eval_scalar(file, arg, source, locals)?);
                }
                Some(best)
            }
            "mini" | "minf" | "min" if args.len() >= 2 => {
                let mut best = f64::INFINITY;
                for arg in args {
                    best = best.min(self.eval_scalar(file, arg, source, locals)?);
                }
                Some(best)
            }
            "clampi" | "clampf" | "clamp" if args.len() == 3 => {
                let val = self.eval_scalar(file, args[0], source, locals)?;
                let lo = self.eval_scalar(file, args[1], source, locals)?;
                let hi = self.eval_scalar(file, args[2], source, locals)?;
                Some(val.clamp(lo, hi))
            }
            _ => None,
        }
    }

    fn eval_subscript_scalar(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let base = node.named_child(0)?;
        let array = self.lookup_array_expr(file, base, source)?;
        self.index_array(file, node, array, source, locals)
    }

    fn index_array(
        &self,
        file: &str,
        subscript: Node<'_>,
        array: &[f64],
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
    ) -> Option<f64> {
        let idx_node = subscript
            .child_by_field_name("arguments")
            .and_then(|args| args.named_child(0))
            .or_else(|| subscript.named_child(1))?;
        let idx = self.eval_scalar(file, idx_node, source, locals)?;
        let index = if idx < 0.0 {
            let neg = (-idx) as usize;
            array.len().checked_sub(neg)?
        } else {
            idx as usize
        };
        array.get(index).copied()
    }

    pub(super) fn lookup_array_expr(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
    ) -> Option<&[f64]> {
        match node.kind() {
            "identifier" | "name" => self.lookup_array(file, text(node, source)),
            "attribute" => {
                let parts = named_children(node);
                if parts.len() != 2 {
                    return None;
                }
                let owner = text(parts[0], source);
                let member = text(parts[1], source);
                if owner == "self" {
                    return self.lookup_array(file, member);
                }
                let target = self.resolve_class_path(file, owner)?;
                self.lookup_array(target, member)
            }
            _ => None,
        }
    }

    pub(super) fn eval_local_value(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> Option<LocalValue> {
        let unwrapped = unwrap_parens(node);
        if let Some((x_node, y_node)) = vec2_ctor_args(unwrapped, source) {
            let x = self.eval_font_size(file, x_node, source, locals, min_size);
            let y = self.eval_font_size(file, y_node, source, locals, min_size);
            return Some(LocalValue::Vec2(Box::new(x), Box::new(y)));
        }
        if matches!(unwrapped.kind(), "identifier" | "name") {
            let ident = text(unwrapped, source);
            if let Some(LocalValue::Vec2(x, y)) = locals.get(ident) {
                return Some(LocalValue::Vec2(x.clone(), y.clone()));
            }
            if let Some((x, y)) = self.lookup_vec2(file, ident) {
                return Some(LocalValue::Vec2(
                    Box::new(EvalOutcome::Known(x, Some(format!("{ident}.x")))),
                    Box::new(EvalOutcome::Known(y, Some(format!("{ident}.y")))),
                ));
            }
        }
        let outcome = self.eval_font_size(file, unwrapped, source, locals, min_size);
        if matches!(outcome, EvalOutcome::Dynamic) {
            None
        } else {
            Some(LocalValue::Scalar(outcome))
        }
    }

    pub(super) fn eval_component_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        component: SinkComponent,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        if component == SinkComponent::Scalar {
            return self.eval_font_size(file, node, source, locals, min_size);
        }
        let unwrapped = unwrap_parens(node);
        if let Some((x_node, y_node)) = vec2_ctor_args(unwrapped, source) {
            let chosen = if component == SinkComponent::VecX {
                x_node
            } else {
                y_node
            };
            return self.eval_font_size(file, chosen, source, locals, min_size);
        }
        match unwrapped.kind() {
            "conditional_expression" => {
                let mut violations = Vec::new();
                for branch in conditional_branches(unwrapped) {
                    collect_violations(
                        self.eval_component_font_size(
                            file, branch, component, source, locals, min_size,
                        ),
                        min_size,
                        &mut violations,
                    );
                }
                if violations.is_empty() {
                    EvalOutcome::Dynamic
                } else {
                    EvalOutcome::Violations(violations)
                }
            }
            "identifier" | "name" => {
                let ident = text(unwrapped, source);
                let suffix = component.suffix();
                if let Some(LocalValue::Vec2(x, y)) = locals.get(ident) {
                    return relabel_outcome(component.pick(x, y), &format!("{ident}{suffix}"));
                }
                if let Some((x, y)) = self.lookup_vec2(file, ident) {
                    return EvalOutcome::Known(
                        component.pick(x, y),
                        Some(format!("{ident}{suffix}")),
                    );
                }
                EvalOutcome::Dynamic
            }
            "attribute" => {
                let parts = named_children(unwrapped);
                if parts.len() != 2 {
                    return EvalOutcome::Dynamic;
                }
                let owner = text(parts[0], source);
                let member = text(parts[1], source);
                let target = if owner == "self" {
                    file
                } else if let Some(path) = self.resolve_class_path(file, owner) {
                    path
                } else {
                    return EvalOutcome::Dynamic;
                };
                let Some((x, y)) = self.lookup_vec2(target, member) else {
                    return EvalOutcome::Dynamic;
                };
                let val = if component == SinkComponent::VecX {
                    x
                } else {
                    y
                };
                EvalOutcome::Known(val, Some(format!("{owner}.{member}{}", component.suffix())))
            }
            _ => EvalOutcome::Dynamic,
        }
    }

    pub(super) fn eval_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let node = unwrap_parens(node);
        if let Some(val) = self.eval_scalar(file, node, source, locals) {
            let label = expr_label(node, source);
            return EvalOutcome::Known(val, label);
        }
        match node.kind() {
            "identifier" | "name" => {
                let ident = text(node, source);
                match locals.get(ident) {
                    Some(LocalValue::Scalar(outcome)) => relabel_outcome(outcome, ident),
                    _ => EvalOutcome::Dynamic,
                }
            }
            "conditional_expression" => {
                self.eval_conditional_font_size(file, node, source, locals, min_size)
            }
            "binary_operator" => self.eval_binary_font_size(file, node, source, locals, min_size),
            "call" => self.eval_call_font_size(file, node, source, locals, min_size),
            "subscript" => self.eval_subscript_font_size(file, node, source),
            "attribute" => self.eval_attribute_font_size(file, node, source, locals, min_size),
            _ => EvalOutcome::Dynamic,
        }
    }

    fn eval_conditional_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let branches = conditional_branches(node);
        let mut violations = Vec::new();
        let mut all_safe = !branches.is_empty();
        for branch in branches {
            let outcome = self.eval_font_size(file, branch, source, locals, min_size);
            let is_safe = matches!(outcome, EvalOutcome::ClampedSafe)
                || matches!(outcome, EvalOutcome::Known(v, _) if v >= min_size);
            if !is_safe {
                all_safe = false;
            }
            collect_violations(outcome, min_size, &mut violations);
        }
        if !violations.is_empty() {
            EvalOutcome::Violations(violations)
        } else if all_safe {
            EvalOutcome::ClampedSafe
        } else {
            EvalOutcome::Dynamic
        }
    }

    fn eval_binary_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let (Some(left), Some(right), Some(op_node)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            node.child_by_field_name("op"),
        ) else {
            return EvalOutcome::Dynamic;
        };
        let op = text(op_node, source);
        if !matches!(op, "*" | "/") {
            return EvalOutcome::Dynamic;
        }
        let left_scalar = self.eval_scalar(file, left, source, locals);
        let right_scalar = self.eval_scalar(file, right, source, locals);
        let mut violations = Vec::new();
        if op == "*" {
            self.collect_scaled_mul(
                file,
                left,
                right,
                left_scalar,
                right_scalar,
                source,
                locals,
                min_size,
                &mut violations,
            );
        } else {
            self.collect_scaled_div(
                file,
                left,
                left_scalar,
                right_scalar,
                source,
                locals,
                min_size,
                &mut violations,
            );
        }
        if violations.is_empty() {
            EvalOutcome::Dynamic
        } else {
            EvalOutcome::Violations(violations)
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Binary multiplication scaling helper forwards already-evaluated scalar operands without recomputation"
    )]
    fn collect_scaled_mul(
        &self,
        file: &str,
        left: Node<'_>,
        right: Node<'_>,
        left_scalar: Option<f64>,
        right_scalar: Option<f64>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
        out: &mut Vec<(f64, Option<String>)>,
    ) {
        if let Some(k) = left_scalar {
            if k >= MIN_SCALED_BASE_FONT && k < min_size {
                out.push((k, expr_label(left, source)));
            } else if k > 0.0 {
                let right_out = self.eval_font_size(file, right, source, locals, min_size);
                collect_scaled_outcome(right_out, k, min_size, out);
            }
            return;
        }
        if let Some(k) = right_scalar {
            if k >= MIN_SCALED_BASE_FONT && k < min_size {
                out.push((k, expr_label(right, source)));
            } else if k > 0.0 {
                let left_out = self.eval_font_size(file, left, source, locals, min_size);
                collect_scaled_outcome(left_out, k, min_size, out);
            }
            return;
        }
        collect_base_violations(
            self.eval_font_size(file, left, source, locals, min_size),
            min_size,
            out,
        );
        collect_base_violations(
            self.eval_font_size(file, right, source, locals, min_size),
            min_size,
            out,
        );
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Binary division scaling helper forwards already-evaluated scalar operands without recomputation"
    )]
    fn collect_scaled_div(
        &self,
        file: &str,
        left: Node<'_>,
        left_scalar: Option<f64>,
        right_scalar: Option<f64>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
        out: &mut Vec<(f64, Option<String>)>,
    ) {
        if let Some(k) = left_scalar {
            if k >= MIN_SCALED_BASE_FONT && k < min_size {
                out.push((k, expr_label(left, source)));
            }
            return;
        }
        let left_out = self.eval_font_size(file, left, source, locals, min_size);
        if let Some(k) = right_scalar {
            if k > 0.0 {
                collect_scaled_outcome(left_out, 1.0 / k, min_size, out);
            }
        } else {
            collect_base_violations(left_out, min_size, out);
        }
    }

    fn eval_call_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let Some(callee_node) = node.named_child(0) else {
            return EvalOutcome::Dynamic;
        };
        let callee = text(callee_node, source);
        let Some(arg_list) = node.child_by_field_name("arguments") else {
            return EvalOutcome::Dynamic;
        };
        let args = named_children(arg_list);
        match callee {
            "maxi" | "maxf" | "max" if args.len() >= 2 => {
                self.eval_max_font_size(file, &args, source, locals, min_size)
            }
            "clampi" | "clampf" | "clamp" if args.len() == 3 => {
                self.eval_clamp_font_size(file, args[1], source, locals, min_size)
            }
            "mini" | "minf" | "min" if args.len() >= 2 => {
                let mut violations = Vec::new();
                for arg in args {
                    collect_violations(
                        self.eval_font_size(file, arg, source, locals, min_size),
                        min_size,
                        &mut violations,
                    );
                }
                if violations.is_empty() {
                    EvalOutcome::Dynamic
                } else {
                    EvalOutcome::Violations(violations)
                }
            }
            "roundi" | "round" | "floori" | "floor" | "ceili" | "ceil" | "int" | "float"
                if !args.is_empty() =>
            {
                self.eval_font_size(file, args[0], source, locals, min_size)
            }
            _ => EvalOutcome::Dynamic,
        }
    }

    fn eval_max_font_size(
        &self,
        file: &str,
        args: &[Node<'_>],
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let mut known_vals = Vec::new();
        for &arg in args {
            match self.eval_font_size(file, arg, source, locals, min_size) {
                EvalOutcome::ClampedSafe => return EvalOutcome::ClampedSafe,
                EvalOutcome::Known(v, _) if v >= min_size => return EvalOutcome::ClampedSafe,
                EvalOutcome::Known(v, label) if v > 0.0 => known_vals.push((v, label)),
                EvalOutcome::Violations(items) => {
                    known_vals.extend(items.into_iter().filter(|(v, _)| *v > 0.0 && *v < min_size));
                }
                _ => {}
            }
        }
        if known_vals.is_empty() {
            EvalOutcome::Dynamic
        } else {
            EvalOutcome::Violations(known_vals)
        }
    }

    fn eval_clamp_font_size(
        &self,
        file: &str,
        lo_node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        match self.eval_font_size(file, lo_node, source, locals, min_size) {
            EvalOutcome::ClampedSafe => EvalOutcome::ClampedSafe,
            EvalOutcome::Known(v, label) => {
                if v >= min_size {
                    EvalOutcome::ClampedSafe
                } else if v > 0.0 {
                    EvalOutcome::Violations(vec![(v, label)])
                } else {
                    EvalOutcome::Dynamic
                }
            }
            other => other,
        }
    }

    fn eval_subscript_font_size(&self, file: &str, node: Node<'_>, source: &str) -> EvalOutcome {
        let Some(base) = node.named_child(0) else {
            return EvalOutcome::Dynamic;
        };
        let Some(array) = self.lookup_array_expr(file, base, source) else {
            return EvalOutcome::Dynamic;
        };
        min_array_outcome(array, text(base, source))
    }

    fn eval_attribute_font_size(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        locals: &BTreeMap<String, LocalValue>,
        min_size: f64,
    ) -> EvalOutcome {
        let parts = named_children(node);
        if parts.len() != 2 {
            return EvalOutcome::Dynamic;
        }
        if let Some(comp) = vec_component_from_name(text(parts[1], source)) {
            let outcome =
                self.eval_component_font_size(file, parts[0], comp, source, locals, min_size);
            if !matches!(outcome, EvalOutcome::Dynamic) {
                return outcome;
            }
        }
        if !matches!(parts[1].kind(), "subscript" | "attribute_subscript") {
            return EvalOutcome::Dynamic;
        }
        let owner = text(parts[0], source);
        let Some(member_node) = parts[1].named_child(0) else {
            return EvalOutcome::Dynamic;
        };
        let member = text(member_node, source);
        let target_path = if owner == "self" {
            file
        } else if let Some(path) = self.resolve_class_path(file, owner) {
            path
        } else {
            return EvalOutcome::Dynamic;
        };
        let Some(array) = self.lookup_array(target_path, member) else {
            return EvalOutcome::Dynamic;
        };
        min_array_outcome(array, &format!("{owner}.{member}"))
    }
}

pub(in crate::features::architecture::helpers) fn unwrap_parens(mut node: Node<'_>) -> Node<'_> {
    while node.kind() == "parenthesized_expression" {
        let Some(inner) = node.named_child(0) else {
            break;
        };
        node = inner;
    }
    node
}

pub(in crate::features::architecture::helpers) fn vec2_ctor_args<'a>(
    node: Node<'a>,
    source: &str,
) -> Option<(Node<'a>, Node<'a>)> {
    if node.kind() != "call" {
        return None;
    }
    let callee = text(node.named_child(0)?, source);
    if !matches!(callee, "Vector2i" | "Vector2") {
        return None;
    }
    let args = named_children(node.child_by_field_name("arguments")?);
    if args.len() == 2 {
        Some((args[0], args[1]))
    } else {
        None
    }
}

pub(super) fn vec_component_from_name(name: &str) -> Option<SinkComponent> {
    match name {
        "x" => Some(SinkComponent::VecX),
        "y" => Some(SinkComponent::VecY),
        _ => None,
    }
}

fn relabel_outcome(outcome: &EvalOutcome, fallback: &str) -> EvalOutcome {
    match outcome {
        EvalOutcome::Known(v, label) => {
            EvalOutcome::Known(*v, label.clone().or_else(|| Some(fallback.to_owned())))
        }
        EvalOutcome::ClampedSafe => EvalOutcome::ClampedSafe,
        EvalOutcome::Violations(items) => EvalOutcome::Violations(
            items
                .iter()
                .map(|(v, label)| (*v, label.clone().or_else(|| Some(fallback.to_owned()))))
                .collect(),
        ),
        EvalOutcome::Dynamic => EvalOutcome::Dynamic,
    }
}

fn collect_scaled_outcome(
    outcome: EvalOutcome,
    factor: f64,
    min_size: f64,
    out: &mut Vec<(f64, Option<String>)>,
) {
    match outcome {
        EvalOutcome::Known(v, label) if v >= MIN_SCALED_BASE_FONT => {
            let scaled = v * factor;
            if scaled > 0.0 && scaled < min_size {
                out.push((scaled, label));
            }
        }
        EvalOutcome::Violations(items) => {
            for (v, label) in items {
                let scaled = v * factor;
                if v >= MIN_SCALED_BASE_FONT && scaled > 0.0 && scaled < min_size {
                    out.push((scaled, label));
                }
            }
        }
        _ => {}
    }
}

fn collect_base_violations(
    outcome: EvalOutcome,
    min_size: f64,
    out: &mut Vec<(f64, Option<String>)>,
) {
    match outcome {
        EvalOutcome::Known(v, label) if v >= MIN_SCALED_BASE_FONT && v < min_size => {
            out.push((v, label));
        }
        EvalOutcome::Violations(items) => {
            for (v, label) in items {
                if v >= MIN_SCALED_BASE_FONT && v < min_size {
                    out.push((v, label));
                }
            }
        }
        _ => {}
    }
}

fn min_array_outcome(array: &[f64], label: &str) -> EvalOutcome {
    let min_val = array
        .iter()
        .copied()
        .filter(|&v| v > 0.0)
        .fold(f64::INFINITY, f64::min);
    if min_val.is_finite() {
        EvalOutcome::Known(min_val, Some(label.to_owned()))
    } else {
        EvalOutcome::Dynamic
    }
}

pub(super) fn collect_violations(
    outcome: EvalOutcome,
    min_size: f64,
    out: &mut Vec<(f64, Option<String>)>,
) {
    match outcome {
        EvalOutcome::Known(v, label) if v > 0.0 && v < min_size => out.push((v, label)),
        EvalOutcome::Violations(items) => {
            for (v, label) in items {
                if v > 0.0 && v < min_size {
                    out.push((v, label));
                }
            }
        }
        _ => {}
    }
}

fn expr_label(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(node.kind(), "integer" | "float" | "unary_operator") {
        None
    } else {
        Some(text(node, source).trim().to_owned())
    }
}

fn collect_source_metadata<'a>(
    source: &'a Source,
    root: Node<'a>,
    table: &mut ConstTable,
    pending: &mut Vec<RawConst<'a>>,
    pending_members: &mut Vec<RawMember<'a>>,
    pending_returns: &mut Vec<RawReturn>,
) {
    for child in named_children(root) {
        match child.kind() {
            "extends_statement" => record_parent(source, child, table),
            "const_statement" | "constant_statement" => record_raw_const(source, child, pending),
            "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
                record_raw_member(source, child, table, pending_members);
            }
            "function_definition" => record_raw_return(source, child, pending_returns),
            _ => {}
        }
    }
}

fn record_parent(source: &Source, child: Node<'_>, table: &mut ConstTable) {
    let Some(base) = child.named_child(0) else {
        return;
    };
    let name = text(base, &source.text).trim();
    if !name.is_empty() && !name.starts_with('"') {
        table.parents.insert(source.path.clone(), name.to_owned());
    }
}

fn record_raw_const<'a>(source: &'a Source, child: Node<'a>, pending: &mut Vec<RawConst<'a>>) {
    let name = child
        .child_by_field_name("name")
        .or_else(|| child.named_child(0));
    let value = child.child_by_field_name("value");
    if let (Some(name), Some(value)) = (name, value) {
        pending.push(RawConst {
            path: source.path.clone(),
            name: text(name, &source.text).to_owned(),
            value,
            source: &source.text,
        });
    }
}

fn record_raw_member<'a>(
    source: &'a Source,
    child: Node<'a>,
    table: &mut ConstTable,
    pending: &mut Vec<RawMember<'a>>,
) {
    let Some(name_node) = child
        .child_by_field_name("name")
        .or_else(|| child.named_child(0))
    else {
        return;
    };
    let name = text(name_node, &source.text).to_owned();
    table
        .member_vars
        .entry(source.path.clone())
        .or_default()
        .insert(name.clone());
    pending.push(RawMember {
        path: source.path.clone(),
        name,
        node: child,
        source: &source.text,
    });
}

fn record_raw_return(source: &Source, child: Node<'_>, pending: &mut Vec<RawReturn>) {
    let (Some(name_node), Some(ret_node)) = (
        child.child_by_field_name("name"),
        child.child_by_field_name("return_type"),
    ) else {
        return;
    };
    let return_type = text(ret_node, &source.text).trim().to_owned();
    if !return_type.is_empty() {
        pending.push(RawReturn {
            path: source.path.clone(),
            name: text(name_node, &source.text).to_owned(),
            return_type,
        });
    }
}

fn resolve_aliases(pending: &[RawConst<'_>], table: &mut ConstTable) {
    for item in pending {
        if matches!(item.value.kind(), "identifier" | "name") {
            let target = text(item.value, item.source);
            if table.classes.contains_key(target) {
                table
                    .aliases
                    .insert((item.path.clone(), item.name.clone()), target.to_owned());
            }
        } else if item.value.kind() == "call" {
            if let Some(path) = table.infer_call_type(&item.path, item.value, item.source) {
                let target = path.to_owned();
                table
                    .path_aliases
                    .insert((item.path.clone(), item.name.clone()), target);
            }
        } else if matches!(item.value.kind(), "string" | "string_name")
            && let Some(decoded) = unquote_gd_string(text(item.value, item.source))
        {
            table
                .strings
                .insert((item.path.clone(), item.name.clone()), decoded);
        }
    }
}

fn resolve_returns(pending: &[RawReturn], table: &mut ConstTable) {
    for item in pending {
        if let Some(target) = table.resolve_class_path(&item.path, &item.return_type) {
            let owned = target.to_owned();
            table
                .return_types
                .insert((item.path.clone(), item.name.clone()), owned);
        }
    }
}

fn resolve_members(pending: &[RawMember<'_>], table: &mut ConstTable) {
    let empty = BTreeMap::new();
    for _ in 0..3 {
        let mut progressed = false;
        for item in pending {
            let key = (item.path.clone(), item.name.clone());
            if table.member_types.contains_key(&key) {
                continue;
            }
            let inferred = table
                .declared_type_path(&item.path, item.node, item.source)
                .or_else(|| {
                    let val = item.node.child_by_field_name("value")?;
                    table.infer_expr_type(&item.path, val, item.source, &empty)
                })
                .map(str::to_owned);
            if let Some(target) = inferred {
                table.member_types.insert(key, target);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
}

fn resolve_constants(pending: &[RawConst<'_>], table: &mut ConstTable) {
    let empty = BTreeMap::new();
    for _ in 0..8 {
        let mut progressed = false;
        for item in pending {
            progressed |= resolve_one_const(item, table, &empty);
        }
        if !progressed {
            break;
        }
    }
}

fn resolve_one_const(
    item: &RawConst<'_>,
    table: &mut ConstTable,
    empty: &BTreeMap<String, LocalValue>,
) -> bool {
    let key = (item.path.clone(), item.name.clone());
    if table.scalars.contains_key(&key)
        || table.arrays.contains_key(&key)
        || table.vec2s.contains_key(&key)
    {
        return false;
    }
    if item.value.kind() == "array" {
        let elems: Option<Vec<f64>> = named_children(item.value)
            .into_iter()
            .map(|elem| table.eval_scalar(&item.path, elem, item.source, empty))
            .collect();
        if let Some(vals) = elems
            && !vals.is_empty()
        {
            table.arrays.insert(key, vals);
            return true;
        }
        return false;
    }
    if let Some((x_node, y_node)) = vec2_ctor_args(unwrap_parens(item.value), item.source)
        && let (Some(x), Some(y)) = (
            table.eval_scalar(&item.path, x_node, item.source, empty),
            table.eval_scalar(&item.path, y_node, item.source, empty),
        )
    {
        table.vec2s.insert(key, (x, y));
        return true;
    }
    if let Some(val) = table.eval_scalar(&item.path, item.value, item.source, empty) {
        table.scalars.insert(key, val);
        return true;
    }
    false
}
