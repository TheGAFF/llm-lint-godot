use super::oklch::{Rgba, from_hsv, from_ok_hsl, named_godot_color, parse_hex_color};
use crate::{
    features::architecture::helpers::{
        accessibility::eval::{
            ConstTable, LocalValue, conditional_branches, named_children, text, unquote_gd_string,
            unwrap_parens, vec2_ctor_args,
        },
        sources::ScriptTrees,
    },
    shared::models::Corpus,
};
use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(in crate::features::architecture::helpers) struct ColorTable {
    pub colors: BTreeMap<(String, String), Rgba>,
}

struct RawColorConst<'a> {
    path: String,
    name: String,
    value: Node<'a>,
    source: &'a str,
}

impl ColorTable {
    pub(in crate::features::architecture::helpers) fn build(
        corpus: &Corpus,
        trees: &ScriptTrees,
        full_overrides: &BTreeMap<String, (String, Tree)>,
        consts: &ConstTable,
    ) -> Self {
        let mut table = Self::default();
        let mut pending = Vec::new();
        for source in corpus
            .sources
            .iter()
            .chain(&corpus.excluded_sources)
            .filter(|s| s.path.ends_with(".gd"))
        {
            let (src_text, tree) =
                if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
                    (full_text.as_str(), full_tree)
                } else if let Some(tree) = trees.get(&source.path) {
                    (source.text.as_str(), tree)
                } else {
                    continue;
                };
            collect_color_consts(&source.path, src_text, tree.root_node(), &mut pending);
        }
        let empty_locals = BTreeMap::new();
        let empty_colors = BTreeMap::new();
        for _ in 0..8 {
            if !table.resolve_const_pass(&pending, consts, &empty_locals, &empty_colors) {
                break;
            }
        }
        table
    }

    fn resolve_const_pass(
        &mut self,
        pending: &[RawColorConst<'_>],
        consts: &ConstTable,
        empty_locals: &BTreeMap<String, LocalValue>,
        empty_colors: &BTreeMap<String, Rgba>,
    ) -> bool {
        let mut progressed = false;
        for item in pending {
            let key = (item.path.clone(), item.name.clone());
            if self.colors.contains_key(&key) {
                continue;
            }
            if let Some(rgba) = self.eval_single_color(
                &item.path,
                item.value,
                item.source,
                consts,
                empty_locals,
                empty_colors,
            ) {
                self.colors.insert(key, rgba);
                progressed = true;
            }
        }
        progressed
    }

    pub(in crate::features::architecture::helpers) fn lookup(
        &self,
        file: &str,
        name: &str,
        consts: &ConstTable,
    ) -> Option<Rgba> {
        let mut current = Some(file);
        let mut visited = std::collections::BTreeSet::new();
        while let Some(path) = current {
            if !visited.insert(path) {
                break;
            }
            if let Some(&color) = self.colors.get(&(path.to_owned(), name.to_owned())) {
                return Some(color);
            }
            current = consts
                .parents
                .get(path)
                .and_then(|parent| consts.classes.get(parent))
                .map(String::as_str);
        }
        None
    }

    pub(in crate::features::architecture::helpers) fn eval_colors(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Vec<Rgba> {
        let node = unwrap_parens(node);
        if node.kind() == "conditional_expression" {
            let mut out = Vec::new();
            for branch in conditional_branches(node) {
                out.extend(self.eval_colors(
                    file,
                    branch,
                    source,
                    consts,
                    scalar_locals,
                    color_locals,
                ));
            }
            return out;
        }
        self.eval_single_color(file, node, source, consts, scalar_locals, color_locals)
            .into_iter()
            .collect()
    }

    pub(in crate::features::architecture::helpers) fn eval_single_color(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<Rgba> {
        let node = unwrap_parens(node);
        match node.kind() {
            "call" => self.eval_color_call(file, node, source, consts, scalar_locals, color_locals),
            "attribute" => {
                self.eval_color_attribute(file, node, source, consts, scalar_locals, color_locals)
            }
            "identifier" | "name" => {
                let ident = text(node, source);
                color_locals
                    .get(ident)
                    .copied()
                    .or_else(|| self.lookup(file, ident, consts))
            }
            _ => None,
        }
    }

    fn eval_color_call(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<Rgba> {
        let callee = text(node.named_child(0)?, source);
        let args = named_children(node.child_by_field_name("arguments")?);
        match callee {
            "Color" => {
                self.eval_color_ctor(file, &args, source, consts, scalar_locals, color_locals)
            }
            "Color8" => eval_color8(file, &args, source, consts, scalar_locals),
            _ => None,
        }
    }

    fn eval_color_ctor(
        &self,
        file: &str,
        args: &[Node<'_>],
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<Rgba> {
        match args {
            [only] => {
                if let Some(raw) = unquote_gd_string(text(*only, source)) {
                    return parse_hex_color(&raw)
                        .or_else(|| named_godot_color(&raw.to_ascii_uppercase()));
                }
                self.eval_single_color(file, *only, source, consts, scalar_locals, color_locals)
            }
            [base, alpha_node] => {
                let mut color = if let Some(raw) = unquote_gd_string(text(*base, source)) {
                    parse_hex_color(&raw)
                        .or_else(|| named_godot_color(&raw.to_ascii_uppercase()))?
                } else {
                    self.eval_single_color(
                        file,
                        *base,
                        source,
                        consts,
                        scalar_locals,
                        color_locals,
                    )?
                };
                let alpha = consts.eval_scalar(file, *alpha_node, source, scalar_locals)?;
                color.a = alpha.clamp(0.0, 1.0);
                Some(color)
            }
            [r, g, b] => Some(
                Rgba::new(
                    consts.eval_scalar(file, *r, source, scalar_locals)?,
                    consts.eval_scalar(file, *g, source, scalar_locals)?,
                    consts.eval_scalar(file, *b, source, scalar_locals)?,
                    1.0,
                )
                .clamped(),
            ),
            [r, g, b, a] => Some(
                Rgba::new(
                    consts.eval_scalar(file, *r, source, scalar_locals)?,
                    consts.eval_scalar(file, *g, source, scalar_locals)?,
                    consts.eval_scalar(file, *b, source, scalar_locals)?,
                    consts.eval_scalar(file, *a, source, scalar_locals)?,
                )
                .clamped(),
            ),
            _ => None,
        }
    }

    fn eval_color_attribute(
        &self,
        file: &str,
        node: Node<'_>,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<Rgba> {
        let parts = named_children(node);
        if parts.len() < 2 {
            return None;
        }
        let first = text(parts[0], source);
        let (mut current, start_idx) = if first == "Color" {
            let initial = eval_color_static(file, parts[1], source, consts, scalar_locals)?;
            (initial, 2)
        } else if parts.len() == 2 && parts[1].kind() != "attribute_call" {
            let target = if first == "self" {
                file
            } else {
                consts.resolve_class_path(file, first)?
            };
            return self.lookup(target, text(parts[1], source), consts);
        } else {
            self.resolve_attr_base(file, &parts, source, consts, scalar_locals, color_locals)?
        };
        for &part in &parts[start_idx..] {
            current = self.apply_color_method(
                file,
                current,
                part,
                source,
                consts,
                scalar_locals,
                color_locals,
            )?;
        }
        Some(current)
    }

    fn resolve_attr_base(
        &self,
        file: &str,
        parts: &[Node<'_>],
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<(Rgba, usize)> {
        let first = text(parts[0], source);
        if parts.len() >= 2 && parts[1].kind() != "attribute_call" {
            let target = if first == "self" {
                file
            } else {
                consts.resolve_class_path(file, first)?
            };
            return Some((self.lookup(target, text(parts[1], source), consts)?, 2));
        }
        let rgba =
            self.eval_single_color(file, parts[0], source, consts, scalar_locals, color_locals)?;
        Some((rgba, 1))
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Color method chain evaluator forwards immutable lookup tables and local scopes"
    )]
    fn apply_color_method(
        &self,
        file: &str,
        current: Rgba,
        part: Node<'_>,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) -> Option<Rgba> {
        if part.kind() != "attribute_call" {
            return None;
        }
        let method = text(part.named_child(0)?, source);
        let args = named_children(part.child_by_field_name("arguments")?);
        match method {
            "lightened" if args.len() == 1 => {
                let amount = consts.eval_scalar(file, args[0], source, scalar_locals)?;
                Some(current.lightened(amount))
            }
            "darkened" if args.len() == 1 => {
                let amount = consts.eval_scalar(file, args[0], source, scalar_locals)?;
                Some(current.darkened(amount))
            }
            "lerp" if args.len() == 2 => {
                let other = self.eval_single_color(
                    file,
                    args[0],
                    source,
                    consts,
                    scalar_locals,
                    color_locals,
                )?;
                let weight = consts.eval_scalar(file, args[1], source, scalar_locals)?;
                Some(current.lerp(other, weight))
            }
            "inverted" if args.is_empty() => Some(current.inverted()),
            _ => None,
        }
    }
}

fn eval_color8(
    file: &str,
    args: &[Node<'_>],
    source: &str,
    consts: &ConstTable,
    scalar_locals: &BTreeMap<String, LocalValue>,
) -> Option<Rgba> {
    match args {
        [r, g, b] => Some(
            Rgba::new(
                consts.eval_scalar(file, *r, source, scalar_locals)? / 255.0,
                consts.eval_scalar(file, *g, source, scalar_locals)? / 255.0,
                consts.eval_scalar(file, *b, source, scalar_locals)? / 255.0,
                1.0,
            )
            .clamped(),
        ),
        [r, g, b, a] => Some(
            Rgba::new(
                consts.eval_scalar(file, *r, source, scalar_locals)? / 255.0,
                consts.eval_scalar(file, *g, source, scalar_locals)? / 255.0,
                consts.eval_scalar(file, *b, source, scalar_locals)? / 255.0,
                consts.eval_scalar(file, *a, source, scalar_locals)? / 255.0,
            )
            .clamped(),
        ),
        _ => None,
    }
}

fn eval_color_static(
    file: &str,
    part: Node<'_>,
    source: &str,
    consts: &ConstTable,
    scalar_locals: &BTreeMap<String, LocalValue>,
) -> Option<Rgba> {
    if part.kind() != "attribute_call" {
        return named_godot_color(text(part, source));
    }
    let method = text(part.named_child(0)?, source);
    let args = named_children(part.child_by_field_name("arguments")?);
    match method {
        "html" if args.len() == 1 => {
            let raw = unquote_gd_string(text(args[0], source))?;
            parse_hex_color(&raw)
        }
        "hex" if args.len() == 1 => {
            let val = consts.eval_scalar(file, args[0], source, scalar_locals)? as u32;
            Some(Rgba::from_u8(
                ((val >> 24) & 0xff) as u8,
                ((val >> 16) & 0xff) as u8,
                ((val >> 8) & 0xff) as u8,
                (val & 0xff) as u8,
            ))
        }
        "from_rgba8" => eval_color8(file, &args, source, consts, scalar_locals),
        "from_hsv" if args.len() >= 3 => {
            let h = consts.eval_scalar(file, args[0], source, scalar_locals)?;
            let s = consts.eval_scalar(file, args[1], source, scalar_locals)?;
            let v = consts.eval_scalar(file, args[2], source, scalar_locals)?;
            let a = args
                .get(3)
                .and_then(|node| consts.eval_scalar(file, *node, source, scalar_locals))
                .unwrap_or(1.0);
            Some(from_hsv(h, s, v, a))
        }
        "from_ok_hsl" if args.len() >= 3 => {
            let h = consts.eval_scalar(file, args[0], source, scalar_locals)?;
            let s = consts.eval_scalar(file, args[1], source, scalar_locals)?;
            let l = consts.eval_scalar(file, args[2], source, scalar_locals)?;
            let a = args
                .get(3)
                .and_then(|node| consts.eval_scalar(file, *node, source, scalar_locals))
                .unwrap_or(1.0);
            Some(from_ok_hsl(h, s, l, a))
        }
        _ => None,
    }
}

fn collect_color_consts<'a>(
    path: &str,
    source: &'a str,
    root: Node<'a>,
    out: &mut Vec<RawColorConst<'a>>,
) {
    for child in named_children(root) {
        if child.kind() != "const_statement" {
            continue;
        }
        let Some(name_node) = child
            .child_by_field_name("name")
            .or_else(|| child.named_child(0))
        else {
            continue;
        };
        let Some(value) = child.child_by_field_name("value") else {
            continue;
        };
        out.push(RawColorConst {
            path: path.to_owned(),
            name: text(name_node, source).to_owned(),
            value,
            source,
        });
    }
}

pub(in crate::features::architecture::helpers) fn eval_vec2_expr(
    file: &str,
    node: Node<'_>,
    source: &str,
    consts: &ConstTable,
    scalar_locals: &BTreeMap<String, LocalValue>,
) -> Option<(f64, f64)> {
    let node = unwrap_parens(node);
    if let Some((x_node, y_node)) = vec2_ctor_args(node, source) {
        let x = consts.eval_scalar(file, x_node, source, scalar_locals)?;
        let y = consts.eval_scalar(file, y_node, source, scalar_locals)?;
        return Some((x, y));
    }
    if matches!(node.kind(), "identifier" | "name") {
        let ident = text(node, source);
        if let Some(LocalValue::Vec2(x, y)) = scalar_locals.get(ident)
            && let (
                crate::features::architecture::helpers::accessibility::eval::EvalOutcome::Known(
                    xv,
                    _,
                ),
                crate::features::architecture::helpers::accessibility::eval::EvalOutcome::Known(
                    yv,
                    _,
                ),
            ) = (x.as_ref(), y.as_ref())
        {
            return Some((*xv, *yv));
        }
        return consts.lookup_vec2(file, ident);
    }
    if node.kind() == "attribute" {
        let parts = named_children(node);
        if parts.len() == 2 {
            let owner = text(parts[0], source);
            let member = text(parts[1], source);
            if matches!(owner, "Vector2" | "Vector2i") && member == "ZERO" {
                return Some((0.0, 0.0));
            }
            let target = if owner == "self" {
                file
            } else {
                consts.resolve_class_path(file, owner)?
            };
            return consts.lookup_vec2(target, member);
        }
    }
    None
}
