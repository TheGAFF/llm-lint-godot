use super::eval::{
    ConstTable, EvalOutcome, SinkComponent, conditional_branches, named_children, text,
    unwrap_parens, vec_component_from_name, vec2_ctor_args,
};
use crate::{
    features::{
        architecture::helpers::sources::ScriptTrees,
        cache::models::CacheSession,
        parsing::parsers::{parse_tree, script_parser},
    },
    shared::models::Corpus,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tree_sitter::{Node, Tree};

pub(super) type FuncKey = (String, String);
pub(super) type ArrayKey = (String, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ParamSink {
    pub index: usize,
    pub component: SinkComponent,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FlowOrigin {
    Param(ParamSink),
    MemberArray(String, SinkComponent),
}

#[derive(Clone)]
pub(super) struct ParamInfo {
    pub name: String,
    pub default_line: Option<usize>,
    pub default_column: Option<usize>,
}

pub(super) struct FuncMeta<'a> {
    pub path: String,
    pub params: Vec<ParamInfo>,
    pub param_types: BTreeMap<String, String>,
    pub default_nodes: Vec<Option<Node<'a>>>,
    pub body: Option<Node<'a>>,
    pub source: &'a str,
}

pub(super) struct WrapperIndex<'a> {
    pub funcs: BTreeMap<FuncKey, FuncMeta<'a>>,
    pub sinks: BTreeMap<FuncKey, BTreeSet<ParamSink>>,
    pub array_sinks: BTreeMap<ArrayKey, BTreeSet<SinkComponent>>,
}

impl WrapperIndex<'_> {
    pub(super) fn lookup_sinks(
        &self,
        target_file: &str,
        method: &str,
        consts: &ConstTable,
    ) -> Option<&BTreeSet<ParamSink>> {
        lookup_sinks_in(&self.funcs, &self.sinks, target_file, method, consts)
    }

    pub(super) fn lookup_array_sinks(
        &self,
        target_file: &str,
        field: &str,
        consts: &ConstTable,
    ) -> Option<&BTreeSet<SinkComponent>> {
        lookup_array_sinks_in(&self.array_sinks, target_file, field, consts)
    }
}

struct ScanCtx<'a> {
    meta: &'a FuncMeta<'a>,
    param_map: &'a BTreeMap<&'a str, usize>,
    consts: &'a ConstTable,
    funcs: &'a BTreeMap<FuncKey, FuncMeta<'a>>,
    sinks: &'a BTreeMap<FuncKey, BTreeSet<ParamSink>>,
    array_sinks: &'a BTreeMap<ArrayKey, BTreeSet<SinkComponent>>,
    min_size: f64,
}

#[derive(Default)]
struct ScanFound {
    params: BTreeSet<ParamSink>,
    arrays: BTreeMap<String, BTreeSet<SinkComponent>>,
}

impl ScanFound {
    fn record(&mut self, origin: FlowOrigin) {
        match origin {
            FlowOrigin::Param(sink) => {
                self.params.insert(sink);
            }
            FlowOrigin::MemberArray(field, comp) => {
                self.arrays.entry(field).or_default().insert(comp);
            }
        }
    }
}

#[derive(Clone, Default)]
struct ScanScope {
    var_types: BTreeMap<String, String>,
    local_origins: BTreeMap<String, BTreeSet<FlowOrigin>>,
}

pub(in crate::features::architecture::helpers) fn font_size_arg_index(
    method: &str,
    arg_count: usize,
) -> Option<usize> {
    match method {
        "add_theme_font_size_override" if arg_count >= 2 => Some(1),
        "set_font_size" if arg_count == 3 => Some(2),
        "set_default_font_size" | "push_font_size" if arg_count >= 1 => Some(0),
        "draw_string"
        | "draw_string_outline"
        | "draw_multiline_string"
        | "draw_multiline_string_outline"
            if arg_count >= 6 =>
        {
            Some(5)
        }
        "draw_char" | "draw_char_outline" if arg_count >= 4 => Some(3),
        _ => None,
    }
}

pub(super) fn load_full_candidates(
    root: &Path,
    corpus: &Corpus,
    cache: Option<&CacheSession>,
) -> BTreeMap<String, (String, Tree)> {
    let Some(session) = cache else {
        return BTreeMap::new();
    };
    let Ok(mut parser) = script_parser() else {
        return BTreeMap::new();
    };
    let mut loaded = BTreeMap::new();
    let all_gd: Vec<_> = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|s| s.path.ends_with(".gd"))
        .collect();
    for source in &all_gd {
        let is_direct = session
            .files
            .get(&source.path)
            .and_then(|row| row.summary.source.as_ref())
            .is_some_and(|(payload, _)| payload.has_direct_font_api);
        if is_direct
            && let Ok(full_text) = fs::read_to_string(root.join(&source.path))
            && let Ok(tree) = parse_tree(&mut parser, &full_text)
        {
            loaded.insert(source.path.clone(), (full_text, tree));
        }
    }
    let mut known_methods: BTreeSet<String> = loaded
        .values()
        .flat_map(|(src, tree)| function_names(src, tree.root_node()))
        .collect();
    for _ in 0..8 {
        let mut added = false;
        for source in &all_gd {
            if loaded.contains_key(&source.path) {
                continue;
            }
            let calls_known = session
                .files
                .get(&source.path)
                .and_then(|row| row.summary.source.as_ref())
                .is_some_and(|(payload, _)| {
                    payload
                        .called_methods
                        .iter()
                        .any(|m| known_methods.contains(m))
                });
            if calls_known
                && let Ok(full_text) = fs::read_to_string(root.join(&source.path))
                && let Ok(tree) = parse_tree(&mut parser, &full_text)
            {
                known_methods.extend(function_names(&full_text, tree.root_node()));
                loaded.insert(source.path.clone(), (full_text, tree));
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    loaded
}

fn function_names(source: &str, root: Node<'_>) -> Vec<String> {
    named_children(root)
        .into_iter()
        .filter(|child| child.kind() == "function_definition")
        .filter_map(|child| child.child_by_field_name("name"))
        .map(|name| text(name, source).to_owned())
        .collect()
}

pub(super) fn discover<'a>(
    corpus: &'a Corpus,
    trees: &'a ScriptTrees,
    full_overrides: &'a BTreeMap<String, (String, Tree)>,
    consts: &ConstTable,
    min_size: f64,
) -> WrapperIndex<'a> {
    let mut funcs = BTreeMap::new();
    let all_sources = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|source| source.path.ends_with(".gd"));
    for source in all_sources {
        let (src_text, tree) =
            if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
                (full_text.as_str(), full_tree)
            } else if let Some(tree) = trees.get(&source.path) {
                (source.text.as_str(), tree)
            } else {
                continue;
            };
        for child in named_children(tree.root_node()) {
            if child.kind() != "function_definition" {
                continue;
            }
            if let Some((name, meta)) = parse_function(&source.path, src_text, child, consts) {
                funcs.insert((source.path.clone(), name), meta);
            }
        }
    }
    let mut sinks: BTreeMap<FuncKey, BTreeSet<ParamSink>> = BTreeMap::new();
    let mut array_sinks: BTreeMap<ArrayKey, BTreeSet<SinkComponent>> = BTreeMap::new();
    for _ in 0..8 {
        let mut changed = false;
        for (key, meta) in &funcs {
            changed |= propagate_function(
                key,
                meta,
                consts,
                &funcs,
                &mut sinks,
                &mut array_sinks,
                min_size,
            );
        }
        if !changed {
            break;
        }
    }
    WrapperIndex {
        funcs,
        sinks,
        array_sinks,
    }
}

fn propagate_function(
    key: &FuncKey,
    meta: &FuncMeta<'_>,
    consts: &ConstTable,
    funcs: &BTreeMap<FuncKey, FuncMeta<'_>>,
    sinks: &mut BTreeMap<FuncKey, BTreeSet<ParamSink>>,
    array_sinks: &mut BTreeMap<ArrayKey, BTreeSet<SinkComponent>>,
    min_size: f64,
) -> bool {
    let Some(body) = meta.body else {
        return false;
    };
    let param_map: BTreeMap<&str, usize> = meta
        .params
        .iter()
        .enumerate()
        .map(|(idx, param)| (param.name.as_str(), idx))
        .collect();
    if param_map.is_empty() && !consts.has_any_member_vars(&meta.path) {
        return false;
    }
    let ctx = ScanCtx {
        meta,
        param_map: &param_map,
        consts,
        funcs,
        sinks,
        array_sinks,
        min_size,
    };
    let mut scope = ScanScope {
        var_types: meta.param_types.clone(),
        local_origins: BTreeMap::new(),
    };
    let mut found = ScanFound::default();
    scan_body(body, &ctx, &mut scope, &mut found);
    let mut changed = false;
    if !found.params.is_empty() {
        let entry = sinks.entry(key.clone()).or_default();
        let before = entry.len();
        entry.extend(found.params);
        changed |= entry.len() > before;
    }
    for (field, comps) in found.arrays {
        let entry = array_sinks.entry((meta.path.clone(), field)).or_default();
        let before = entry.len();
        entry.extend(comps);
        changed |= entry.len() > before;
    }
    changed
}

fn parse_function<'a>(
    path: &str,
    source: &'a str,
    node: Node<'a>,
    consts: &ConstTable,
) -> Option<(String, FuncMeta<'a>)> {
    let name = text(node.child_by_field_name("name")?, source).to_owned();
    let mut params = Vec::new();
    let mut param_types = BTreeMap::new();
    let mut default_nodes = Vec::new();
    if let Some(param_list) = node.child_by_field_name("parameters") {
        for param in named_children(param_list) {
            let Some(ident) = param.named_child(0).or(Some(param)) else {
                continue;
            };
            let param_name = if param.kind() == "identifier" {
                text(param, source).to_owned()
            } else {
                text(ident, source).to_owned()
            };
            if let Some(ty) = consts.declared_type_path(path, param, source) {
                param_types.insert(param_name.clone(), ty.to_owned());
            }
            let default_node = param.child_by_field_name("value");
            let (default_line, default_column) = default_node.map_or((None, None), |val| {
                (
                    Some(val.start_position().row + 1),
                    Some(val.start_position().column + 1),
                )
            });
            params.push(ParamInfo {
                name: param_name,
                default_line,
                default_column,
            });
            default_nodes.push(default_node);
        }
    }
    Some((
        name,
        FuncMeta {
            path: path.to_owned(),
            params,
            param_types,
            default_nodes,
            body: node.child_by_field_name("body"),
            source,
        },
    ))
}

fn scan_body(node: Node<'_>, ctx: &ScanCtx<'_>, scope: &mut ScanScope, found: &mut ScanFound) {
    if matches!(
        node.kind(),
        "comment" | "string" | "string_name" | "lambda" | "class_definition"
    ) {
        return;
    }
    match node.kind() {
        "if_statement" | "while_statement" | "match_statement" => {
            for child in named_children(node) {
                let mut branch = scope.clone();
                scan_body(child, ctx, &mut branch, found);
            }
            return;
        }
        "for_statement" => {
            scan_for_statement(node, ctx, scope, found);
            return;
        }
        "variable_statement" | "export_variable_statement" | "onready_variable_statement" => {
            record_scan_var(node, ctx, scope);
        }
        "assignment" => scan_assignment(node, ctx, scope, found),
        "call" => scan_bare_call(node, ctx, scope, found),
        "attribute" => scan_attribute_call(node, ctx, scope, found),
        _ => {}
    }
    for child in named_children(node) {
        scan_body(child, ctx, scope, found);
    }
}

fn scan_for_statement(node: Node<'_>, ctx: &ScanCtx<'_>, scope: &ScanScope, found: &mut ScanFound) {
    let mut branch = scope.clone();
    if let Some(left) = node.child_by_field_name("left")
        && let Some(ty) = ctx
            .consts
            .declared_type_path(&ctx.meta.path, node, ctx.meta.source)
    {
        branch
            .var_types
            .insert(text(left, ctx.meta.source).to_owned(), ty.to_owned());
    }
    for child in named_children(node) {
        scan_body(child, ctx, &mut branch, found);
    }
}

fn record_scan_var(node: Node<'_>, ctx: &ScanCtx<'_>, scope: &mut ScanScope) {
    let Some(name_node) = node
        .child_by_field_name("name")
        .or_else(|| node.named_child(0))
    else {
        return;
    };
    let name = text(name_node, ctx.meta.source).to_owned();
    let value = node.child_by_field_name("value");
    let inferred = ctx
        .consts
        .declared_type_path(&ctx.meta.path, node, ctx.meta.source)
        .or_else(|| {
            ctx.consts
                .infer_expr_type(&ctx.meta.path, value?, ctx.meta.source, &scope.var_types)
        })
        .map(str::to_owned);
    if let Some(ty) = inferred {
        scope.var_types.insert(name.clone(), ty);
    } else {
        scope.var_types.remove(&name);
    }
    if let Some(val) = value {
        let mut origins = BTreeSet::new();
        extract_origins(
            val,
            SinkComponent::Scalar,
            ctx,
            &scope.local_origins,
            &mut origins,
        );
        if origins.is_empty() {
            scope.local_origins.remove(&name);
        } else {
            scope.local_origins.insert(name, origins);
        }
    } else {
        scope.local_origins.remove(&name);
    }
}

fn scan_assignment(
    node: Node<'_>,
    ctx: &ScanCtx<'_>,
    scope: &mut ScanScope,
    found: &mut ScanFound,
) {
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    if matches!(left.kind(), "identifier" | "name") {
        let name = text(left, ctx.meta.source).to_owned();
        if let Some(ty) =
            ctx.consts
                .infer_expr_type(&ctx.meta.path, right, ctx.meta.source, &scope.var_types)
        {
            scope.var_types.insert(name.clone(), ty.to_owned());
        }
        let mut origins = BTreeSet::new();
        extract_origins(
            right,
            SinkComponent::Scalar,
            ctx,
            &scope.local_origins,
            &mut origins,
        );
        if origins.is_empty() {
            scope.local_origins.remove(&name);
        } else {
            scope.local_origins.insert(name, origins);
        }
        return;
    }
    if is_font_size_property(left, ctx.meta.source) {
        record_unclamped_sink(
            right,
            SinkComponent::Scalar,
            ctx,
            &scope.local_origins,
            found,
        );
    }
}

fn scan_bare_call(node: Node<'_>, ctx: &ScanCtx<'_>, scope: &ScanScope, found: &mut ScanFound) {
    let Some(callee) = node.named_child(0) else {
        return;
    };
    let Some(arg_list) = node.child_by_field_name("arguments") else {
        return;
    };
    let method = text(callee, ctx.meta.source);
    let args = named_children(arg_list);
    if let Some(idx) = font_size_arg_index(method, args.len()) {
        record_unclamped_sink(
            args[idx],
            SinkComponent::Scalar,
            ctx,
            &scope.local_origins,
            found,
        );
    }
    check_wrapper_args(
        &ctx.meta.path,
        method,
        &args,
        ctx,
        &scope.local_origins,
        found,
    );
}

fn scan_attribute_call(
    node: Node<'_>,
    ctx: &ScanCtx<'_>,
    scope: &ScanScope,
    found: &mut ScanFound,
) {
    let parts = named_children(node);
    for idx in 1..parts.len() {
        let part = parts[idx];
        if part.kind() != "attribute_call" {
            continue;
        }
        let Some(callee) = part.named_child(0) else {
            continue;
        };
        let Some(arg_list) = part.child_by_field_name("arguments") else {
            continue;
        };
        let method = text(callee, ctx.meta.source);
        let args = named_children(arg_list);
        if let Some(arg_idx) = font_size_arg_index(method, args.len()) {
            record_unclamped_sink(
                args[arg_idx],
                SinkComponent::Scalar,
                ctx,
                &scope.local_origins,
                found,
            );
            continue;
        }
        if matches!(method, "append" | "push_back" | "push_front")
            && args.len() == 1
            && let Some(field) = resolve_member_array_field(
                &parts[..idx],
                &ctx.meta.path,
                ctx.meta.source,
                ctx.consts,
            )
            && let Some(comps) =
                lookup_array_sinks_in(ctx.array_sinks, &ctx.meta.path, field, ctx.consts)
        {
            for &comp in comps {
                record_unclamped_sink(args[0], comp, ctx, &scope.local_origins, found);
            }
            continue;
        }
        if let Some(file) = resolve_receiver_file(
            &parts[..idx],
            &ctx.meta.path,
            ctx.meta.source,
            ctx.consts,
            &scope.var_types,
        ) {
            check_wrapper_args(file, method, &args, ctx, &scope.local_origins, found);
        }
    }
}

fn check_wrapper_args(
    target_file: &str,
    method: &str,
    args: &[Node<'_>],
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    found: &mut ScanFound,
) {
    let Some(param_sinks) = lookup_sinks_in(ctx.funcs, ctx.sinks, target_file, method, ctx.consts)
    else {
        return;
    };
    for &sink in param_sinks {
        if let Some(&arg) = args.get(sink.index) {
            record_unclamped_sink(arg, sink.component, ctx, local_origins, found);
        }
    }
}

fn lookup_sinks_in<'a>(
    funcs: &BTreeMap<FuncKey, FuncMeta<'_>>,
    sinks: &'a BTreeMap<FuncKey, BTreeSet<ParamSink>>,
    target_file: &str,
    method: &str,
    consts: &ConstTable,
) -> Option<&'a BTreeSet<ParamSink>> {
    let mut current = Some(target_file);
    let mut visited = BTreeSet::new();
    while let Some(path) = current {
        if !visited.insert(path) {
            break;
        }
        let key = (path.to_owned(), method.to_owned());
        if let Some(found) = sinks.get(&key) {
            return Some(found);
        }
        if funcs.contains_key(&key) {
            return None;
        }
        current = consts.parent_file(path);
    }
    None
}

fn lookup_array_sinks_in<'a>(
    array_sinks: &'a BTreeMap<ArrayKey, BTreeSet<SinkComponent>>,
    target_file: &str,
    field: &str,
    consts: &ConstTable,
) -> Option<&'a BTreeSet<SinkComponent>> {
    let mut current = Some(target_file);
    let mut visited = BTreeSet::new();
    while let Some(path) = current {
        if !visited.insert(path) {
            break;
        }
        if let Some(found) = array_sinks.get(&(path.to_owned(), field.to_owned())) {
            return Some(found);
        }
        current = consts.parent_file(path);
    }
    None
}

pub(super) fn resolve_receiver_file<'a>(
    receiver_parts: &[Node<'_>],
    current_file: &'a str,
    source: &str,
    consts: &'a ConstTable,
    var_types: &'a BTreeMap<String, String>,
) -> Option<&'a str> {
    consts.resolve_chain_type(receiver_parts, current_file, source, var_types)
}

pub(super) fn resolve_member_array_field<'a>(
    receiver_parts: &[Node<'_>],
    current_file: &str,
    source: &'a str,
    consts: &ConstTable,
) -> Option<&'a str> {
    let field = match receiver_parts {
        [only] if matches!(only.kind(), "identifier" | "name") => text(*only, source),
        [owner, member]
            if text(*owner, source) == "self" && matches!(member.kind(), "identifier" | "name") =>
        {
            text(*member, source)
        }
        _ => return None,
    };
    consts.has_member_var(current_file, field).then_some(field)
}

pub(in crate::features::architecture::helpers) fn is_font_size_property(
    node: Node<'_>,
    source: &str,
) -> bool {
    if node.kind() != "attribute" {
        return false;
    }
    let parts = named_children(node);
    parts.last().is_some_and(|prop| {
        matches!(
            text(*prop, source),
            "font_size" | "default_font_size" | "minimum_font_size"
        )
    })
}

fn record_unclamped_sink(
    expr: Node<'_>,
    wanted: SinkComponent,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    found: &mut ScanFound,
) {
    let mut origins = BTreeSet::new();
    extract_origins(expr, wanted, ctx, local_origins, &mut origins);
    for origin in origins {
        found.record(origin);
    }
}

fn extract_origins(
    expr: Node<'_>,
    wanted: SinkComponent,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    out: &mut BTreeSet<FlowOrigin>,
) {
    let expr = unwrap_parens(expr);
    let empty = BTreeMap::new();
    if wanted == SinkComponent::Scalar
        && matches!(
            ctx.consts
                .eval_font_size(&ctx.meta.path, expr, ctx.meta.source, &empty, ctx.min_size),
            EvalOutcome::ClampedSafe
        )
    {
        return;
    }
    match expr.kind() {
        "identifier" | "name" => {
            extract_ident_origins(text(expr, ctx.meta.source), wanted, ctx, local_origins, out);
        }
        "subscript" => {
            if let Some(base) = expr.named_child(0)
                && matches!(base.kind(), "identifier" | "name")
            {
                let field = text(base, ctx.meta.source);
                if ctx.consts.has_member_var(&ctx.meta.path, field) {
                    out.insert(FlowOrigin::MemberArray(field.to_owned(), wanted));
                }
            }
        }
        "attribute" => extract_attribute_origins(expr, wanted, ctx, local_origins, out),
        "conditional_expression" => {
            for branch in conditional_branches(expr) {
                extract_origins(branch, wanted, ctx, local_origins, out);
            }
        }
        "call" => extract_call_origins(expr, wanted, ctx, local_origins, out),
        "binary_operator" if wanted == SinkComponent::Scalar => {
            extract_binary_origins(expr, ctx, local_origins, out);
        }
        _ => {}
    }
}

fn extract_ident_origins(
    ident: &str,
    wanted: SinkComponent,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    out: &mut BTreeSet<FlowOrigin>,
) {
    if let Some(&index) = ctx.param_map.get(ident) {
        out.insert(FlowOrigin::Param(ParamSink {
            index,
            component: wanted,
        }));
        return;
    }
    let Some(origins) = local_origins.get(ident) else {
        return;
    };
    for origin in origins {
        match origin {
            FlowOrigin::Param(sink) if sink.component == SinkComponent::Scalar => {
                out.insert(FlowOrigin::Param(ParamSink {
                    index: sink.index,
                    component: wanted,
                }));
            }
            FlowOrigin::MemberArray(field, SinkComponent::Scalar) => {
                out.insert(FlowOrigin::MemberArray(field.clone(), wanted));
            }
            _ if wanted == SinkComponent::Scalar => {
                out.insert(origin.clone());
            }
            _ => {}
        }
    }
}

fn extract_attribute_origins(
    expr: Node<'_>,
    wanted: SinkComponent,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    out: &mut BTreeSet<FlowOrigin>,
) {
    let parts = named_children(expr);
    if parts.len() == 2
        && wanted == SinkComponent::Scalar
        && let Some(comp) = vec_component_from_name(text(parts[1], ctx.meta.source))
    {
        extract_origins(parts[0], comp, ctx, local_origins, out);
        return;
    }
    if parts.len() == 2
        && text(parts[0], ctx.meta.source) == "self"
        && matches!(parts[1].kind(), "subscript" | "attribute_subscript")
        && let Some(member) = parts[1].named_child(0)
    {
        let field = text(member, ctx.meta.source);
        if ctx.consts.has_member_var(&ctx.meta.path, field) {
            out.insert(FlowOrigin::MemberArray(field.to_owned(), wanted));
        }
        return;
    }
    if parts.len() == 3
        && wanted == SinkComponent::Scalar
        && text(parts[0], ctx.meta.source) == "self"
        && matches!(parts[1].kind(), "subscript" | "attribute_subscript")
        && let Some(member) = parts[1].named_child(0)
        && let Some(comp) = vec_component_from_name(text(parts[2], ctx.meta.source))
    {
        let field = text(member, ctx.meta.source);
        if ctx.consts.has_member_var(&ctx.meta.path, field) {
            out.insert(FlowOrigin::MemberArray(field.to_owned(), comp));
        }
    }
}

fn extract_call_origins(
    expr: Node<'_>,
    wanted: SinkComponent,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    out: &mut BTreeSet<FlowOrigin>,
) {
    if wanted != SinkComponent::Scalar {
        if let Some((x_node, y_node)) = vec2_ctor_args(expr, ctx.meta.source) {
            let chosen = if wanted == SinkComponent::VecX {
                x_node
            } else {
                y_node
            };
            extract_origins(chosen, SinkComponent::Scalar, ctx, local_origins, out);
        }
        return;
    }
    let Some(callee) = expr.named_child(0) else {
        return;
    };
    let name = text(callee, ctx.meta.source);
    let Some(arg_list) = expr.child_by_field_name("arguments") else {
        return;
    };
    let args = named_children(arg_list);
    if matches!(
        name,
        "roundi" | "round" | "floori" | "floor" | "ceili" | "ceil" | "int" | "float"
    ) && let Some(&first) = args.first()
    {
        extract_origins(first, SinkComponent::Scalar, ctx, local_origins, out);
    } else if matches!(name, "mini" | "minf" | "min" | "maxi" | "maxf" | "max") {
        for arg in args {
            extract_origins(arg, SinkComponent::Scalar, ctx, local_origins, out);
        }
    }
}

fn extract_binary_origins(
    expr: Node<'_>,
    ctx: &ScanCtx<'_>,
    local_origins: &BTreeMap<String, BTreeSet<FlowOrigin>>,
    out: &mut BTreeSet<FlowOrigin>,
) {
    let (Some(left), Some(right), Some(op_node)) = (
        expr.child_by_field_name("left"),
        expr.child_by_field_name("right"),
        expr.child_by_field_name("op"),
    ) else {
        return;
    };
    let op = text(op_node, ctx.meta.source);
    if !matches!(op, "*" | "/") {
        return;
    }
    let empty = BTreeMap::new();
    let left_const = ctx
        .consts
        .eval_scalar(&ctx.meta.path, left, ctx.meta.source, &empty);
    let right_const = ctx
        .consts
        .eval_scalar(&ctx.meta.path, right, ctx.meta.source, &empty);
    let mut candidate = BTreeSet::new();
    if right_const.is_none_or(|val| val < 6.0) {
        extract_origins(
            left,
            SinkComponent::Scalar,
            ctx,
            local_origins,
            &mut candidate,
        );
    }
    if op == "*" && left_const.is_none_or(|val| val < 6.0) {
        extract_origins(
            right,
            SinkComponent::Scalar,
            ctx,
            local_origins,
            &mut candidate,
        );
    }
    for origin in candidate {
        if matches!(
            origin,
            FlowOrigin::MemberArray(_, SinkComponent::VecX | SinkComponent::VecY)
        ) {
            out.insert(origin);
        }
    }
}
