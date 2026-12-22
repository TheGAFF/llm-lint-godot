use super::classify::{decode_string, is_numeric_unary, is_trivial_string};
use crate::{
    features::{
        architecture::helpers::{
            identifiers::{children, text},
            sources::ScriptTrees,
        },
        cache::models::{CachedConstEntry, CachedConstKey, CachedFileRow},
        configuration::{
            helpers::magic_literals::{
                DEFAULT_ALLOWED_NUMBERS, DUPLICATE_CONSTANT, duplicate_constant_options,
                normalize_number,
            },
            models::Project,
            rules,
        },
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Source},
    },
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ConstKey {
    String(String),
    Number { name: String, value: String },
}

struct ConstEntry<'a> {
    source: &'a Source,
    name: String,
    raw_value: String,
    line: usize,
    column: usize,
}

pub(super) fn extract_cached_consts(
    project: &Project,
    source: &Source,
    tree: &tree_sitter::Tree,
) -> Vec<CachedConstEntry> {
    if rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        DUPLICATE_CONSTANT,
        &source.path,
        "error",
    ) == "off"
    {
        return Vec::new();
    }
    let trivial_numbers: BTreeSet<String> = DEFAULT_ALLOWED_NUMBERS
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let options = duplicate_constant_options(
        &project.settings.rules,
        &project.settings.overrides,
        &source.path,
    );
    let mut entries = Vec::new();
    collect_consts(
        tree.root_node(),
        source,
        &trivial_numbers,
        &options.allowed_strings,
        &mut entries,
    );
    entries
        .into_iter()
        .map(|(key, entry)| CachedConstEntry {
            key: match key {
                ConstKey::String(val) => CachedConstKey::String(val),
                ConstKey::Number { name, value } => CachedConstKey::Number { name, value },
            },
            name: entry.name,
            raw_value: entry.raw_value,
            line: entry.line,
            column: entry.column,
        })
        .collect()
}

pub(super) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cached_files: Option<&BTreeMap<String, CachedFileRow>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let trivial_numbers: BTreeSet<String> = DEFAULT_ALLOWED_NUMBERS
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let per_source: Vec<Vec<(ConstKey, ConstEntry<'_>)>> = corpus
        .sources
        .par_iter()
        .filter(|source| source.path.ends_with(".gd"))
        .map(|source| {
            if let Some(cached) = cached_files
                .and_then(|files| files.get(&source.path))
                .and_then(|row| row.summary.source.as_ref())
                .map(|(payload, _)| &payload.const_entries)
            {
                return cached
                    .iter()
                    .map(|item| {
                        let key = match &item.key {
                            CachedConstKey::String(val) => ConstKey::String(val.clone()),
                            CachedConstKey::Number { name, value } => ConstKey::Number {
                                name: name.clone(),
                                value: value.clone(),
                            },
                        };
                        (
                            key,
                            ConstEntry {
                                source,
                                name: item.name.clone(),
                                raw_value: item.raw_value.clone(),
                                line: item.line,
                                column: item.column,
                            },
                        )
                    })
                    .collect();
            }
            source_consts(project, source, trees, &trivial_numbers)
        })
        .collect();
    let mut groups: BTreeMap<ConstKey, Vec<ConstEntry<'_>>> = BTreeMap::new();
    for entries in per_source {
        for (key, entry) in entries {
            groups.entry(key).or_default().push(entry);
        }
    }
    emit_duplicates(project, &groups, diagnostics);
}

fn source_consts<'a>(
    project: &Project,
    source: &'a Source,
    trees: &ScriptTrees,
    trivial_numbers: &BTreeSet<String>,
) -> Vec<(ConstKey, ConstEntry<'a>)> {
    if rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        DUPLICATE_CONSTANT,
        &source.path,
        "error",
    ) == "off"
    {
        return Vec::new();
    }
    let Some(tree) = trees.get(&source.path) else {
        return Vec::new();
    };
    let options = duplicate_constant_options(
        &project.settings.rules,
        &project.settings.overrides,
        &source.path,
    );
    let mut entries = Vec::new();
    collect_consts(
        tree.root_node(),
        source,
        trivial_numbers,
        &options.allowed_strings,
        &mut entries,
    );
    entries
}

fn collect_consts<'a>(
    node: Node<'_>,
    source: &'a Source,
    trivial_numbers: &BTreeSet<String>,
    allowed_strings: &BTreeSet<String>,
    entries: &mut Vec<(ConstKey, ConstEntry<'a>)>,
) {
    if matches!(node.kind(), "const_statement" | "constant_statement") {
        record_const(node, source, trivial_numbers, allowed_strings, entries);
        return;
    }
    for child in children(node) {
        collect_consts(child, source, trivial_numbers, allowed_strings, entries);
    }
}

fn record_const<'a>(
    node: Node<'_>,
    source: &'a Source,
    trivial_numbers: &BTreeSet<String>,
    allowed_strings: &BTreeSet<String>,
    entries: &mut Vec<(ConstKey, ConstEntry<'a>)>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let Some(value_node) = node.child_by_field_name("value") else {
        return;
    };
    let name = text(name_node, &source.text).to_owned();
    let raw_value = text(value_node, &source.text).to_owned();
    let key = match value_node.kind() {
        "string" | "string_name" => {
            let Some(decoded) = decode_string(&raw_value) else {
                return;
            };
            if is_trivial_string(&decoded) || allowed_strings.contains(&decoded) {
                return;
            }
            ConstKey::String(decoded)
        }
        "integer" | "float" => {
            let normalized = normalize_number(&raw_value);
            if trivial_numbers.contains(&normalized) {
                return;
            }
            ConstKey::Number {
                name: name.trim_start_matches('_').to_owned(),
                value: normalized,
            }
        }
        "unary_operator" if is_numeric_unary(value_node, &source.text) => {
            let normalized = normalize_number(&raw_value);
            if trivial_numbers.contains(&normalized) {
                return;
            }
            ConstKey::Number {
                name: name.trim_start_matches('_').to_owned(),
                value: normalized,
            }
        }
        _ => return,
    };
    entries.push((
        key,
        ConstEntry {
            source,
            name,
            raw_value,
            line: name_node.start_position().row + 1,
            column: column(name_node.start_byte(), &source.text),
        },
    ));
}

fn emit_duplicates(
    project: &Project,
    groups: &BTreeMap<ConstKey, Vec<ConstEntry<'_>>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for entries in groups.values() {
        let distinct_files: BTreeSet<&str> = entries
            .iter()
            .map(|entry| entry.source.path.as_str())
            .collect();
        if distinct_files.len() < 2 {
            continue;
        }
        for entry in entries {
            let options = duplicate_constant_options(
                &project.settings.rules,
                &project.settings.overrides,
                &entry.source.path,
            );
            if distinct_files.len() < options.min_files {
                continue;
            }
            let other = distinct_files
                .iter()
                .find(|path| **path != entry.source.path.as_str())
                .copied()
                .unwrap_or("");
            let actual = format!(
                "{} (duplicated across {} files, e.g. {other})",
                entry.raw_value,
                distinct_files.len()
            );
            diagnostics.push(issue(
                &entry.source.path,
                entry.line,
                entry.column,
                DUPLICATE_CONSTANT,
                &entry.name,
                &actual,
                "Promote to one shared *_constants.gd module or enum and reuse it across files",
            ));
        }
    }
}
