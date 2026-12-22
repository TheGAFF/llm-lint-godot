mod audit;
mod dictionary_contract;
mod index;
mod scenes;
mod symbols;
mod visit;
pub(crate) use audit::audit_symbols;
pub(crate) use symbols::reference_symbols;

use super::{children, text};
use crate::{
    features::{
        cache::models::{CacheSession, CachedVisibilityEffect},
        parsing::helpers::column,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome, Source},
    },
};
use dictionary_contract::{Origin, Shape};
use index::{ClassId, Index, Kind, MemberId, Value};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use tree_sitter::Node;

const REQUIRED: &str = "architecture/member-underscore-required";
const ACCESS: &str = "architecture/private-member-access";
const LOCAL: &str = "architecture/local-variable-snake-case";

type VisibilityPatch = (String, String, String, CachedVisibilityEffect);

pub(super) fn check(
    project: &crate::features::configuration::models::Project,
    corpus: &Corpus,
    trees: &crate::features::architecture::helpers::sources::ScriptTrees,
    cache: Option<&CacheSession>,
    visibility_sig: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<Vec<VisibilityPatch>> {
    let scenes = scenes::Scenes::new(corpus);
    let mut index = Index::build(corpus, trees, &scenes)?;
    index.dictionary_contract = corpus.sources.iter().any(|source| {
        crate::features::configuration::rules::level(
            &project.settings.rules,
            &project.settings.overrides,
            dictionary_contract::RULE,
            &source.path,
            "off",
        ) != "off"
    });
    let mut usage = Usage::default();
    let patches = evaluate_scripts(&index, cache, visibility_sig, &mut usage, diagnostics);
    for id in 0..index.classes.len() {
        index.expose_overrides(id, &mut usage.external);
    }
    scenes.expose(&index, &mut usage);
    if index.dictionary_contract {
        dictionary_contract::check(&index, &usage.external, &usage.dictionaries, diagnostics);
    }
    for id in usage.internal.difference(&usage.external) {
        let class = &index.classes[id.0];
        let member = &class.members[id.1];
        if !class.lint || class.body.has_error() || member.exposed || id.1.starts_with('_') {
            continue;
        }
        if usage.possibly_external(class.source.path.as_str(), id.1, member.kind) {
            continue;
        }
        diagnostics.push(at(
            class.source,
            member.name,
            REQUIRED,
            id.1,
            id.1,
            &format!("Same-file member should be named _{}", id.1),
        ));
    }
    Ok(patches)
}

struct ClassTables<'a> {
    class_to_key: Vec<(&'a str, usize)>,
    key_to_class: BTreeMap<(&'a str, usize), ClassId>,
    by_file: Vec<(&'a str, Vec<ClassId>)>,
    known_members: HashMap<&'a str, &'a str>,
}

impl<'a> ClassTables<'a> {
    fn build(index: &Index<'a>) -> Self {
        let mut class_to_key = Vec::with_capacity(index.classes.len());
        let mut key_to_class = BTreeMap::new();
        let mut grouped: BTreeMap<&'a str, Vec<ClassId>> = BTreeMap::new();
        let mut known_members = HashMap::new();
        for (id, class) in index.classes.iter().enumerate() {
            let path = class.source.path.as_str();
            let list = grouped.entry(path).or_default();
            let ordinal = list.len();
            list.push(id);
            class_to_key.push((path, ordinal));
            key_to_class.insert((path, ordinal), id);
            for &member_name in class.members.keys() {
                known_members.entry(member_name).or_insert(member_name);
            }
        }
        Self {
            class_to_key,
            key_to_class,
            by_file: grouped.into_iter().collect(),
            known_members,
        }
    }
}

fn evaluate_scripts<'a>(
    index: &Index<'a>,
    cache: Option<&CacheSession>,
    visibility_sig: Option<&str>,
    usage: &mut Usage<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<VisibilityPatch> {
    let tables = ClassTables::build(index);
    let results: Vec<_> = tables
        .by_file
        .par_iter()
        .map(|(file_path, class_ids)| {
            if let (Some(session), Some(sig)) = (cache, visibility_sig)
                && let Some(file_row) = session.files.get(*file_path)
                && let Some(effect) = session.script_effects.get(*file_path)
                && effect.sha256 == file_row.sha256
                && effect.visibility_sig == sig
                && let Some(cached_vis) = &effect.visibility
            {
                return (None, Some((*file_path, cached_vis.clone())), None);
            }
            let mut local_usage = Usage::default();
            let mut local_diags = Vec::new();
            for &id in class_ids {
                visit::script(
                    index,
                    &mut local_usage,
                    &mut local_diags,
                    id,
                    &index.classes[id],
                );
            }
            let patch = if let (Some(session), Some(sig)) = (cache, visibility_sig)
                && let Some(file_row) = session.files.get(*file_path)
            {
                let serialized = encode_effect(&tables, &local_usage, &local_diags);
                Some((
                    (*file_path).to_owned(),
                    file_row.sha256.clone(),
                    sig.to_owned(),
                    serialized,
                ))
            } else {
                None
            };
            (Some((local_usage, local_diags)), None, patch)
        })
        .collect();
    let mut patches = Vec::new();
    for (fresh, cached, patch) in results {
        if let Some((local_usage, local_diags)) = fresh {
            merge_usage(usage, local_usage);
            diagnostics.extend(local_diags);
        }
        if let Some((file_path, cached_vis)) = cached {
            replay_effect(index, &tables, file_path, &cached_vis, usage, diagnostics);
        }
        if let Some(patch) = patch {
            patches.push(patch);
        }
    }
    patches
}

fn merge_usage<'a>(target: &mut Usage<'a>, source: Usage<'a>) {
    target.internal.extend(source.internal);
    target.external.extend(source.external);
    for (name, entries) in source.uncertain {
        target.uncertain.entry(name).or_default().extend(entries);
    }
    target
        .dictionaries
        .fields
        .extend(source.dictionaries.fields);
    target
        .dictionaries
        .returns
        .extend(source.dictionaries.returns);
    target
        .dictionaries
        .record_maps
        .extend(source.dictionaries.record_maps);
}

fn encode_effect(
    tables: &ClassTables<'_>,
    usage: &Usage<'_>,
    diagnostics: &[Diagnostic],
) -> CachedVisibilityEffect {
    let map_member = |&(cid, name): &MemberId<'_>| {
        let (path, ord) = tables.class_to_key[cid];
        (path.to_owned(), ord, name.to_owned())
    };
    CachedVisibilityEffect {
        diagnostics: diagnostics.to_vec(),
        internal: usage.internal.iter().map(map_member).collect(),
        external: usage.external.iter().map(map_member).collect(),
        uncertain: usage
            .uncertain
            .iter()
            .flat_map(|(&name, uses)| {
                uses.iter()
                    .map(move |&(_, access)| (name.to_owned(), encode_access(access)))
            })
            .collect(),
        dict_fields: usage
            .dictionaries
            .fields
            .iter()
            .map(|(&(cid, name), &shape)| {
                (
                    tables.class_to_key[cid].1,
                    name.to_owned(),
                    encode_shape(shape),
                )
            })
            .collect(),
        dict_returns: usage
            .dictionaries
            .returns
            .iter()
            .map(|(&(cid, name), &shape)| {
                (
                    tables.class_to_key[cid].1,
                    name.to_owned(),
                    encode_shape(shape),
                )
            })
            .collect(),
        dict_record_maps: usage
            .dictionaries
            .record_maps
            .iter()
            .map(|&Origin(cid, row, col)| {
                let (path, ord) = tables.class_to_key[cid];
                (path.to_owned(), ord, row, col)
            })
            .collect(),
    }
}

fn replay_effect<'a>(
    index: &Index<'a>,
    tables: &ClassTables<'a>,
    file_path: &'a str,
    cached: &CachedVisibilityEffect,
    usage: &mut Usage<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    diagnostics.extend(cached.diagnostics.iter().cloned());
    let resolve_member = |owner: &str, ord: usize, name: &str| -> Option<MemberId<'a>> {
        let &cid = tables.key_to_class.get(&(owner, ord))?;
        let (&member_name, _) = index.classes[cid].members.get_key_value(name)?;
        Some((cid, member_name))
    };
    for (owner, ord, name) in &cached.internal {
        if let Some(id) = resolve_member(owner, *ord, name) {
            usage.internal.insert(id);
        }
    }
    for (owner, ord, name) in &cached.external {
        if let Some(id) = resolve_member(owner, *ord, name) {
            usage.external.insert(id);
        }
    }
    for (name, code) in &cached.uncertain {
        if let Some(&member_name) = tables.known_members.get(name.as_str()) {
            usage
                .uncertain
                .entry(member_name)
                .or_default()
                .insert((file_path, decode_access(*code)));
        }
    }
    for &(ord, ref name, code) in &cached.dict_fields {
        if let Some(id) = resolve_member(file_path, ord, name) {
            usage.dictionaries.fields.insert(id, decode_shape(code));
        }
    }
    for &(ord, ref name, code) in &cached.dict_returns {
        if let Some(id) = resolve_member(file_path, ord, name) {
            usage.dictionaries.returns.insert(id, decode_shape(code));
        }
    }
    for (owner, ord, row, col) in &cached.dict_record_maps {
        if let Some(&cid) = tables.key_to_class.get(&(owner.as_str(), *ord)) {
            usage
                .dictionaries
                .record_maps
                .insert(Origin(cid, *row, *col));
        }
    }
}

const fn encode_access(access: Access) -> u8 {
    match access {
        Access::Any => 0,
        Access::Call => 1,
        Access::Method => 2,
        Access::MethodCall => 3,
        Access::Variable => 4,
    }
}

const fn decode_access(code: u8) -> Access {
    match code {
        1 => Access::Call,
        2 => Access::Method,
        3 => Access::MethodCall,
        4 => Access::Variable,
        _ => Access::Any,
    }
}

const fn encode_shape(shape: Shape) -> u8 {
    match shape {
        Shape::Unknown => 0,
        Shape::Other => 1,
        Shape::UntypedDictionary => 2,
        Shape::TypedDictionary => 3,
        Shape::DictionaryArray => 4,
    }
}

const fn decode_shape(code: u8) -> Shape {
    match code {
        1 => Shape::Other,
        2 => Shape::UntypedDictionary,
        3 => Shape::TypedDictionary,
        4 => Shape::DictionaryArray,
        _ => Shape::Unknown,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Access {
    Any,
    Call,
    Method,
    MethodCall,
    Variable,
}

impl Access {
    fn matches(self, kind: Kind) -> bool {
        match self {
            Self::Any => kind.is_checked(),
            Self::Call => matches!(kind, Kind::Method | Kind::Variable),
            Self::Method | Self::MethodCall => kind == Kind::Method,
            Self::Variable => kind == Kind::Variable,
        }
    }

    fn audit_matches(self, kind: Kind) -> bool {
        self.matches(kind) || (kind == Kind::Constant && matches!(self, Self::Any | Self::Variable))
    }
}

#[derive(Default)]
struct Usage<'a> {
    internal: BTreeSet<MemberId<'a>>,
    external: BTreeSet<MemberId<'a>>,
    uncertain: BTreeMap<&'a str, BTreeSet<(&'a str, Access)>>,
    dictionaries: dictionary_contract::Evidence<'a>,
    symbols: Option<symbols::Symbols<'a>>,
    audit: Option<audit::Audit<'a>>,
}

impl<'a> Usage<'a> {
    fn uncertain(&mut self, file: &'a str, name: &'a str, access: Access) {
        if let Some(audit) = &mut self.audit {
            audit.named(name, access);
        }
        if !name.starts_with('_') {
            self.uncertain
                .entry(name)
                .or_default()
                .insert((file, access));
        }
    }

    fn possibly_external(&self, file: &str, name: &str, kind: Kind) -> bool {
        self.uncertain.get(name).is_some_and(|uses| {
            uses.iter()
                .any(|(path, access)| *path != file && access.matches(kind))
        })
    }
}

fn at(
    source: &Source,
    node: Node<'_>,
    rule: &str,
    item: &str,
    actual: &str,
    expected: &str,
) -> Diagnostic {
    issue(
        &source.path,
        node.start_position().row + 1,
        column(node.start_byte(), &source.text),
        rule,
        item,
        actual,
        expected,
    )
}

fn quoted(raw: &str) -> Option<&str> {
    let raw = raw.strip_prefix('&').unwrap_or(raw);
    let quote = raw.chars().next().filter(|ch| matches!(ch, '"' | '\''))?;
    let value = raw.strip_prefix(quote)?.strip_suffix(quote)?;
    (!value.contains(['\\', quote, '\r', '\n'])).then_some(value)
}

fn variable(kind: &str) -> bool {
    matches!(
        kind,
        "variable_statement" | "export_variable_statement" | "onready_variable_statement"
    )
}
