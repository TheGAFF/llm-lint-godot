mod literals;
mod magic_literals;
mod resources;
mod visibility;
pub(crate) use magic_literals::extract_magic_and_consts;
pub(crate) use visibility::{audit_symbols, reference_symbols};

use crate::{
    features::cache::{
        helpers::policy::compute_global_stub_sig,
        models::{
            CacheSession, CachedField, CachedIdentifierScript, CachedMethod,
            CachedVisibilityEffect, EffectPatches,
        },
    },
    shared::models::{Corpus, Diagnostic, Outcome, Source},
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Tree};

pub const NAME: &str = "architecture/resource-id-name";
pub const TYPE: &str = "architecture/resource-id-type";
pub const LITERAL: &str = "architecture/stringname-literal";

#[derive(Clone, Default)]
struct Field {
    ty: String,
    value: String,
    exported: bool,
    line: usize,
    column: usize,
}

#[derive(Clone, Default)]
struct Method {
    parameters: Vec<String>,
    output: String,
}

#[derive(Default)]
struct Script {
    base: String,
    fields: BTreeMap<String, Field>,
    methods: BTreeMap<String, Method>,
}

struct Scripts<'a> {
    scripts: BTreeMap<String, Script>,
    classes: BTreeMap<String, String>,
    sources: BTreeMap<String, &'a Source>,
    engine: &'static BTreeMap<String, String>,
}

pub(crate) fn extract_identifier_script(source: &Source, root: Node<'_>) -> CachedIdentifierScript {
    let script = metadata(source, root);
    CachedIdentifierScript {
        base: script.base,
        fields: script
            .fields
            .into_iter()
            .map(|(k, f)| {
                (
                    k,
                    CachedField {
                        ty: f.ty,
                        value: f.value,
                        exported: f.exported,
                        line: f.line,
                        column: f.column,
                    },
                )
            })
            .collect(),
        methods: script
            .methods
            .into_iter()
            .map(|(k, m)| {
                (
                    k,
                    CachedMethod {
                        parameters: m.parameters,
                        output: m.output,
                    },
                )
            })
            .collect(),
    }
}

fn script_from_cached(cached: &CachedIdentifierScript) -> Script {
    Script {
        base: cached.base.clone(),
        fields: cached
            .fields
            .iter()
            .map(|(k, f)| {
                (
                    k.clone(),
                    Field {
                        ty: f.ty.clone(),
                        value: f.value.clone(),
                        exported: f.exported,
                        line: f.line,
                        column: f.column,
                    },
                )
            })
            .collect(),
        methods: cached
            .methods
            .iter()
            .map(|(k, m)| {
                (
                    k.clone(),
                    Method {
                        parameters: m.parameters.clone(),
                        output: m.output.clone(),
                    },
                )
            })
            .collect(),
    }
}

pub(super) fn check(
    project: &crate::features::configuration::models::Project,
    corpus: &Corpus,
    trees: &super::sources::ScriptTrees,
    cache: Option<&CacheSession>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<EffectPatches> {
    let cached_files = cache.map(|session| &session.files);
    let (stub_sig, vis_sig) = signatures_for_corpus(project, corpus, cache);
    type VisibilityPatch = (String, String, String, CachedVisibilityEffect);
    type VisibilityPassOutcome = Outcome<(Vec<Diagnostic>, Vec<VisibilityPatch>)>;
    let ((resources_and_literals, magic), visibility_res) = rayon::join(
        || {
            rayon::join(
                || check_resources_and_literals(corpus, trees, cache, stub_sig.as_deref()),
                || -> Outcome<Vec<Diagnostic>> {
                    let mut items = Vec::new();
                    magic_literals::check(project, corpus, trees, cached_files, &mut items)?;
                    Ok(items)
                },
            )
        },
        || -> VisibilityPassOutcome {
            let mut items = Vec::new();
            let patches = visibility::check(
                project,
                corpus,
                trees,
                cache,
                vis_sig.as_deref(),
                &mut items,
            )?;
            Ok((items, patches))
        },
    );
    let (res_diags, lit_patches) = resources_and_literals?;
    let (vis_diags, vis_patches) = visibility_res?;
    diagnostics.extend(res_diags);
    diagnostics.extend(magic?);
    diagnostics.extend(vis_diags);
    Ok(EffectPatches {
        literals: lit_patches,
        visibility: vis_patches,
        accessibility: Vec::new(),
    })
}

pub(super) fn signatures_for_corpus(
    project: &crate::features::configuration::models::Project,
    corpus: &Corpus,
    cache: Option<&CacheSession>,
) -> (Option<String>, Option<String>) {
    let Some(cache) = cache else {
        return (None, None);
    };
    let mut stubs = Vec::new();
    for source in corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|s| s.path.ends_with(".gd"))
    {
        let Some(stub_hash) = cache
            .files
            .get(&source.path)
            .and_then(|row| row.summary.source.as_ref())
            .and_then(|(payload, _)| payload.stub_sha256.as_deref())
        else {
            return (None, None);
        };
        stubs.push((
            source.path.as_str(),
            source.class_name.as_deref(),
            stub_hash,
        ));
    }
    stubs.sort_by_key(|&(path, _, _)| path);
    let autoloads: Vec<_> = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .find(|s| s.path == "project.godot")
        .into_iter()
        .flat_map(|s| {
            s.references
                .iter()
                .filter(|r| r.item.starts_with("autoload:"))
                .map(|r| (r.item.as_str(), r.target.as_str()))
        })
        .collect();
    let (stub_sig, vis_sig) = compute_global_stub_sig(project, &corpus.uids, autoloads, stubs);
    (Some(stub_sig), Some(vis_sig))
}

type LiteralPatch = (String, String, String, Vec<Diagnostic>);

fn check_resources_and_literals(
    corpus: &Corpus,
    trees: &super::sources::ScriptTrees,
    cache: Option<&CacheSession>,
    literals_sig: Option<&str>,
) -> Outcome<(Vec<Diagnostic>, Vec<LiteralPatch>)> {
    let engine = &super::roles::engine_classes()?.role_bases;
    let gd_sources: Vec<_> = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|source| source.path.ends_with(".gd"))
        .collect();
    let parsed = gd_sources
        .par_iter()
        .map(|source| {
            if let Some(cached) = cache
                .and_then(|session| session.files.get(&source.path))
                .and_then(|row| row.summary.source.as_ref())
                .and_then(|(payload, _)| payload.identifier_script.as_ref())
            {
                return Ok((*source, script_from_cached(cached)));
            }
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            Ok((*source, metadata(source, tree.root_node())))
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut scripts = Scripts {
        scripts: BTreeMap::new(),
        classes: corpus.uids.clone(),
        sources: BTreeMap::new(),
        engine,
    };
    for (source, script) in parsed {
        if let Some(class) = &source.class_name {
            scripts.classes.insert(class.clone(), source.path.clone());
        }
        scripts.sources.insert(source.path.clone(), source);
        scripts.scripts.insert(source.path.clone(), script);
    }
    let per_source = corpus
        .sources
        .par_iter()
        .filter(|source| source.path.ends_with(".gd"))
        .map(|source| {
            let mut local = Vec::new();
            resources::check_declaration(source, &scripts, &mut local);
            if let (Some(session), Some(sig)) = (cache, literals_sig)
                && let Some(file_row) = session.files.get(&source.path)
                && let Some(effect) = session.script_effects.get(&source.path)
                && effect.sha256 == file_row.sha256
                && effect.literals_sig == sig
            {
                local.extend(effect.literals_diagnostics.clone());
                return Ok((local, None));
            }
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            let mut lit_diags = Vec::new();
            literals::check(source, tree, &scripts, &mut lit_diags);
            let patch = if let (Some(session), Some(sig)) = (cache, literals_sig)
                && let Some(file_row) = session.files.get(&source.path)
            {
                Some((
                    source.path.clone(),
                    file_row.sha256.clone(),
                    sig.to_owned(),
                    lit_diags.clone(),
                ))
            } else {
                None
            };
            local.extend(lit_diags);
            Ok((local, patch))
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut diagnostics = Vec::new();
    let mut patches = Vec::new();
    for (items, patch) in per_source {
        diagnostics.extend(items);
        if let Some(patch) = patch {
            patches.push(patch);
        }
    }
    resources::check(corpus, &scripts, &mut diagnostics);
    Ok((diagnostics, patches))
}

pub(crate) fn tree(text: &str) -> Outcome<Tree> {
    use crate::features::parsing::parsers::{parse_tree, script_parser};
    parse_tree(&mut script_parser()?, text)
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

struct NamedChildren<'a> {
    cursor: tree_sitter::TreeCursor<'a>,
    done: bool,
}

impl<'a> Iterator for NamedChildren<'a> {
    type Item = Node<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.done {
            let node = self.cursor.node();
            self.done = !self.cursor.goto_next_sibling();
            if node.is_named() {
                return Some(node);
            }
        }
        None
    }
}

fn children<'a>(node: Node<'a>) -> NamedChildren<'a> {
    let mut cursor = node.walk();
    let done = !cursor.goto_first_child();
    NamedChildren { cursor, done }
}

fn metadata(source: &Source, root: Node<'_>) -> Script {
    let mut script = Script {
        base: source.base.clone().unwrap_or_default(),
        ..Script::default()
    };
    for node in children(root) {
        if matches!(node.kind(), "variable_statement" | "const_statement") {
            if let Some(name) = node.child_by_field_name("name") {
                script.fields.insert(
                    text(name, &source.text).into(),
                    Field {
                        ty: field_type(node, &source.text),
                        value: node
                            .child_by_field_name("value")
                            .map_or("", |value| text(value, &source.text))
                            .into(),
                        exported: text(node, &source.text).contains("@export"),
                        line: node.start_position().row + 1,
                        column: node.start_position().column + 1,
                    },
                );
            }
        } else if node.kind() == "function_definition"
            && let Some(name) = node.child_by_field_name("name")
        {
            script.methods.insert(
                text(name, &source.text).into(),
                Method {
                    parameters: parameter_types(node, &source.text),
                    output: node
                        .child_by_field_name("return_type")
                        .map_or("", |ty| text(ty, &source.text))
                        .into(),
                },
            );
        }
    }
    script
}

impl Scripts<'_> {
    fn path<'a>(&'a self, name: &'a str) -> &'a str {
        self.classes.get(name).map_or(name, String::as_str)
    }

    fn ancestry(&self, name: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = self.path(name).to_owned();
        while seen.insert(current.clone()) {
            result.push(current.clone());
            if !self.scripts.contains_key(&current) {
                current = self.engine.get(&current).cloned().unwrap_or_default();
                continue;
            }
            let Some(script) = self.scripts.get(&current) else {
                break;
            };
            let base = script.base.trim_matches('"');
            current = if base.ends_with(".gd") && !base.starts_with("res://") {
                let parent = current.rsplit_once('/').map_or("", |(parent, _)| parent);
                format!("{parent}/{base}")
            } else {
                self.path(base.trim_start_matches("res://")).to_owned()
            };
        }
        result
    }

    fn field(&self, class: &str, name: &str) -> Option<&Field> {
        self.ancestry(class)
            .iter()
            .find_map(|path| self.scripts.get(path)?.fields.get(name))
    }

    fn method(&self, class: &str, name: &str) -> Option<&Method> {
        self.ancestry(class)
            .iter()
            .find_map(|path| self.scripts.get(path)?.methods.get(name))
    }
}

fn parameter_types(node: Node<'_>, source: &str) -> Vec<String> {
    node.child_by_field_name("parameters")
        .map_or_else(Vec::new, |parameters| {
            children(parameters)
                .map(|parameter| {
                    parameter
                        .child_by_field_name("type")
                        .map_or("", |ty| text(ty, source))
                        .into()
                })
                .collect()
        })
}

pub(super) fn comments(source: &Source, tree: &Tree) -> Vec<(usize, String)> {
    let mut result = Vec::new();
    collect_comments(tree.root_node(), &source.text, &mut result);
    result
}

fn collect_comments(node: Node<'_>, source: &str, result: &mut Vec<(usize, String)>) {
    if node.kind() == "comment" {
        result.push((
            node.start_position().row,
            text(node, source).trim_start_matches('#').trim().into(),
        ));
        return;
    }
    for child in children(node) {
        collect_comments(child, source, result);
    }
}

fn field_type(node: Node<'_>, source: &str) -> String {
    let annotation = node
        .child_by_field_name("type")
        .map_or("", |ty| text(ty, source));
    if !annotation.is_empty() && annotation != ":=" {
        return annotation.into();
    }
    let value = node
        .child_by_field_name("value")
        .map_or("", |value| text(value, source));
    if value.starts_with("&\"") {
        return "StringName".into();
    }
    if value.starts_with('"') {
        return "String".into();
    }
    if value.parse::<i64>().is_ok() {
        return "int".into();
    }
    if value.parse::<f64>().is_ok() {
        return "float".into();
    }
    String::new()
}
