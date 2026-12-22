use super::super::predicates::{is_asset, is_classified, is_document};
use crate::{
    features::{
        cache::{
            helpers::{
                codec::{decode_functions, encode_functions},
                policy::{compute_architecture_digest, sha256_hex},
                stub::{declaration_stub, font_call_metadata, has_ui_api},
            },
            models::{
                CacheSession, CachedDocumentPayload, CachedFileRow, CachedFileSummary,
                CachedFunctionSummary, CachedSourcePayload, FileStat,
            },
        },
        configuration::{helpers::inside, models::Project},
        parsing::{
            helpers::resource_paths::{parent, resolve},
            parsers::{parse_text, parse_tree, script_parser, source_from_tree},
        },
    },
    shared::{
        models::{Corpus, Function, Outcome, Source},
        paths::is_link,
    },
};
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tree_sitter::{Parser, Tree};

pub(crate) type ScriptTrees = BTreeMap<String, Tree>;
pub(crate) const PRUNED_NAMES: &[&str] = &[
    ".git",
    ".godot",
    ".tools",
    ".build",
    "node_modules",
    "target",
    "export_templates",
];

pub fn corpus(project: &Project) -> Outcome<Corpus> {
    collect_corpus(project, false, true).map(|(corpus, _)| corpus)
}

pub(crate) fn parsed_corpus_for(
    project: &Project,
    include_duplicates: bool,
) -> Outcome<(Corpus, ScriptTrees)> {
    collect_corpus(project, true, include_duplicates)
}

pub(crate) fn parsed_corpus_cached(
    project: &Project,
    cache: Option<&mut CacheSession>,
    retain_trees: bool,
    include_duplicates: bool,
    allow_snapshot_skip: bool,
) -> Outcome<(Corpus, ScriptTrees)> {
    let Some(session) = cache else {
        return collect_corpus(project, retain_trees, include_duplicates);
    };
    collect_cached_corpus(
        project,
        session,
        retain_trees,
        include_duplicates,
        allow_snapshot_skip,
    )
}

pub(super) fn parse_corpus_scripts(corpus: &Corpus) -> Outcome<ScriptTrees> {
    let scripts: Vec<_> = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|source| source.path.ends_with(".gd"))
        .collect();
    scripts
        .par_iter()
        .map_init(script_parser, |parser, source| {
            let parser =
                parser
                    .as_mut()
                    .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> {
                        error.to_string().into()
                    })?;
            Ok((source.path.clone(), parse_tree(parser, &source.text)?))
        })
        .collect()
}

struct Discovery {
    paths: BTreeSet<String>,
    files: BTreeSet<String>,
    file_stats: BTreeMap<String, FileStat>,
    empty_directories: BTreeSet<String>,
}

struct CollectContext<'a> {
    project: &'a Project,
    paths: &'a BTreeSet<String>,
    file_roles: &'static [super::file_roles::FileRole],
    retain_trees: bool,
    include_duplicates: bool,
}

#[derive(Default)]
struct CollectedFile {
    document: Option<Source>,
    source: Option<(Source, bool)>,
    tree: Option<(String, Tree)>,
    uids: Vec<(String, String)>,
}

enum CacheAction {
    StatHit,
    HashHit(String, FileStat),
    Miss(String, Box<CachedFileRow>, Option<(String, Tree)>),
}

fn collect_cached_corpus(
    project: &Project,
    session: &mut CacheSession,
    retain_trees: bool,
    include_duplicates: bool,
    allow_snapshot_skip: bool,
) -> Outcome<(Corpus, ScriptTrees)> {
    let discovery = discover_paths(project)?;
    session.present_paths = Some(discovery.files.clone());
    let file_roles = super::file_roles::catalog()?;
    let file_paths: Vec<&String> = discovery.files.iter().collect();
    let existing = &session.files;
    let actions = file_paths
        .par_iter()
        .map_init(script_parser, |parser, path| {
            let stat = discovery.file_stats.get(*path).copied().unwrap_or_default();
            evaluate_cached_file(
                project,
                path,
                stat,
                existing,
                file_roles,
                include_duplicates,
                parser,
            )
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut fresh_trees = BTreeMap::new();
    for action in actions {
        match action {
            CacheAction::StatHit => session.stats.stat_hits += 1,
            CacheAction::HashHit(path, stat) => {
                session.stats.hash_hits += 1;
                if let Some(row) = session.files.get_mut(&path) {
                    row.stat = stat;
                }
                session.stat_touches.push((path, stat));
            }
            CacheAction::Miss(path, row, full_tree) => {
                let row = *row;
                session.stats.misses += 1;
                if let Some(pair) = full_tree {
                    fresh_trees.insert(path.clone(), pair);
                }
                session.files.insert(path.clone(), row.clone());
                session.file_upserts.push((path, row));
            }
        }
    }
    let mut corpus = assemble_corpus_from_cache(project, &discovery, session, include_duplicates)?;
    if !retain_trees {
        return Ok((corpus, ScriptTrees::new()));
    }
    if allow_snapshot_skip
        && let Some(digest) =
            compute_architecture_digest(project, &corpus.files, &corpus.empty_directories, session)
        && session.architecture_snapshot(&digest).is_some()
    {
        return Ok((corpus, ScriptTrees::new()));
    }
    let trees = materialize_trees(project, &mut corpus, session, &mut fresh_trees)?;
    Ok((corpus, trees))
}

fn evaluate_cached_file(
    project: &Project,
    path: &str,
    stat: FileStat,
    existing: &BTreeMap<String, CachedFileRow>,
    file_roles: &'static [super::file_roles::FileRole],
    include_duplicates: bool,
    parser: &mut Outcome<Parser>,
) -> Outcome<CacheAction> {
    let needs_dup = include_duplicates && path.ends_with(".gd");
    if let Some(row) = existing.get(path)
        && row.stat == stat
        && (!needs_dup || row.duplicates_blob.is_some())
    {
        return Ok(CacheAction::StatHit);
    }
    let bytes = fs::read(project.root.join(path))?;
    let sha256 = sha256_hex(&bytes);
    if let Some(row) = existing.get(path)
        && row.sha256 == sha256
        && (!needs_dup || row.duplicates_blob.is_some())
    {
        return Ok(CacheAction::HashHit(path.to_owned(), stat));
    }
    let (row, full_tree) =
        build_cached_row(project, path, stat, sha256, &bytes, file_roles, parser)?;
    Ok(CacheAction::Miss(path.to_owned(), Box::new(row), full_tree))
}

fn build_cached_row(
    project: &Project,
    path: &str,
    stat: FileStat,
    sha256: String,
    bytes: &[u8],
    file_roles: &'static [super::file_roles::FileRole],
    parser: &mut Outcome<Parser>,
) -> Outcome<(CachedFileRow, Option<(String, Tree)>)> {
    let doc_hash = super::document_content::normalized_doc_hash(bytes, path);
    let unused_extra = crate::features::unused::extract_unused_extra(project, path, bytes);
    let mut summary = CachedFileSummary {
        unused_extra,
        ..CachedFileSummary::default()
    };
    let excluded = project
        .settings
        .excluded
        .iter()
        .any(|entry| inside(path, &entry.path));
    if is_document(path) {
        if !excluded && !super::documents::exempt(project, path) {
            let text = String::from_utf8(bytes.to_vec())?;
            let mut document = parse_text(path, text);
            identity(project, &mut document);
            summary.document = Some(CachedDocumentPayload {
                text: document.text,
                owner: document.owner,
                layer: document.layer,
                testing: document.testing,
            });
        }
        return Ok((
            CachedFileRow {
                stat,
                sha256,
                doc_hash,
                summary,
                duplicates_blob: None,
            },
            None,
        ));
    }
    extract_sidecar_uids(path, bytes, &mut summary.uids)?;
    let extension = path.rsplit('.').next().unwrap_or("");
    if !should_collect(project, path, extension, file_roles) {
        return Ok((
            CachedFileRow {
                stat,
                sha256,
                doc_hash,
                summary,
                duplicates_blob: None,
            },
            None,
        ));
    }
    build_source_row(
        project, path, extension, excluded, stat, sha256, doc_hash, bytes, summary, parser,
    )
}

#[derive(Default)]
struct GdSourceExtras {
    duplicates_blob: Option<Vec<u8>>,
    full_tree_pair: Option<(String, Tree)>,
    stub_text: Option<String>,
    stub_sha256: Option<String>,
    contracts: Option<crate::features::cache::models::CachedContractScript>,
    identifier_script: Option<crate::features::cache::models::CachedIdentifierScript>,
    magic_diagnostics: Vec<crate::shared::models::Diagnostic>,
    const_entries: Vec<crate::features::cache::models::CachedConstEntry>,
    has_direct_font_api: bool,
    has_ui_api: bool,
    called_methods: Vec<String>,
}

fn parse_gd_source_extras(
    project: &Project,
    path: &str,
    excluded: bool,
    text: String,
    parser: &mut Outcome<Parser>,
) -> Outcome<(Source, GdSourceExtras)> {
    let parser = parser
        .as_mut()
        .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> {
            error.to_string().into()
        })?;
    let tree = parse_tree(parser, &text)?;
    let mut src = source_from_tree(path, text.clone(), &tree, true);
    identity(project, &mut src);
    let duplicates_blob = encode_functions(&src.functions);
    let stub = declaration_stub(&text, &tree);
    let stub_hash = sha256_hex(stub.as_bytes());
    let contracts = super::contracts::extract_contract_script(tree.root_node(), &text);
    let id_script = super::identifiers::extract_identifier_script(&src, tree.root_node());
    let (magic_diags, consts) = if excluded {
        (Vec::new(), Vec::new())
    } else {
        super::identifiers::extract_magic_and_consts(project, &src, &tree)
    };
    let (has_font, called) = font_call_metadata(&text, &tree);
    let has_ui = has_ui_api(&text);
    src.native_suppressions = filter_imprecise_native_suppressions(&text, &src.native_suppressions);
    let extras = GdSourceExtras {
        duplicates_blob: Some(duplicates_blob),
        full_tree_pair: Some((text, tree)),
        stub_text: Some(stub),
        stub_sha256: Some(stub_hash),
        contracts: Some(contracts),
        identifier_script: Some(id_script),
        magic_diagnostics: magic_diags,
        const_entries: consts,
        has_direct_font_api: has_font,
        has_ui_api: has_ui,
        called_methods: called,
    };
    Ok((src, extras))
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal builder consumes already-computed file fingerprint metadata in a single pass"
)]
fn build_source_row(
    project: &Project,
    path: &str,
    extension: &str,
    excluded: bool,
    stat: FileStat,
    sha256: String,
    doc_hash: String,
    bytes: &[u8],
    mut summary: CachedFileSummary,
    parser: &mut Outcome<Parser>,
) -> Outcome<(CachedFileRow, Option<(String, Tree)>)> {
    let text = if ["gd", "tscn", "tres", "godot", "cfg"].contains(&extension) {
        String::from_utf8(bytes.to_vec())?
    } else {
        String::new()
    };
    let mut extras = GdSourceExtras::default();
    let mut source = if extension == "gd" {
        let (src, gd_extras) = parse_gd_source_extras(project, path, excluded, text, parser)?;
        extras = gd_extras;
        src
    } else {
        let mut src = parse_text(path, text);
        identity(project, &mut src);
        src
    };
    extract_header_uids(path, &source.text, &mut summary.uids);
    summary.outgoing_hints = collect_outgoing_hints(&source);
    let retained_text = match extension {
        "tscn" | "tres" => Some(compact_serialized_text(&std::mem::take(&mut source.text))),
        "godot" | "cfg" => Some(std::mem::take(&mut source.text)),
        _ => None,
    };
    let fn_summaries = source
        .functions
        .iter()
        .map(CachedFunctionSummary::from_function)
        .collect();
    summary.source = Some((
        CachedSourcePayload {
            owner: source.owner,
            layer: source.layer,
            testing: source.testing,
            class_name: source.class_name,
            base: source.base,
            code_lines: source.code_lines,
            instance_state: source.instance_state,
            first_content_line: source.first_content_line,
            references: source.references,
            class_uses: source.class_uses,
            diagnostics: source.diagnostics,
            native_suppressions: source.native_suppressions,
            lint_suppressions: source.lint_suppressions,
            functions: fn_summaries,
            io_references: source.io_references,
            ext_resources: source.ext_resources,
            retained_text,
            stub_text: extras.stub_text,
            stub_sha256: extras.stub_sha256,
            contracts: extras.contracts,
            identifier_script: extras.identifier_script,
            magic_diagnostics: extras.magic_diagnostics,
            const_entries: extras.const_entries,
            has_direct_font_api: extras.has_direct_font_api,
            has_ui_api: extras.has_ui_api,
            called_methods: extras.called_methods,
        },
        excluded,
    ));
    Ok((
        CachedFileRow {
            stat,
            sha256,
            doc_hash,
            summary,
            duplicates_blob: extras.duplicates_blob,
        },
        extras.full_tree_pair,
    ))
}

const PACKED_ARRAY_PREFIXES: &[&str] = &[
    "PackedByteArray(",
    "PackedFloat32Array(",
    "PackedFloat64Array(",
    "PackedInt32Array(",
    "PackedInt64Array(",
    "PackedVector2Array(",
    "PackedVector3Array(",
    "PackedVector4Array(",
    "PackedColorArray(",
];

fn compact_serialized_text(text: &str) -> String {
    if text.len() <= 1024 || !text.contains("Packed") {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len().min(65536));
    for chunk in text.split_inclusive('\n') {
        let (line, ending) = chunk
            .strip_suffix('\n')
            .map_or((chunk, ""), |body| (body, "\n"));
        compact_packed_line(line, &mut output);
        output.push_str(ending);
    }
    output
}

fn compact_packed_line(line: &str, output: &mut String) {
    if line.len() <= 128 || !line.contains("Packed") {
        output.push_str(line);
        return;
    }
    let mut rest = line;
    while let Some((offset, prefix)) = PACKED_ARRAY_PREFIXES
        .iter()
        .filter_map(|prefix| rest.find(prefix).map(|pos| (pos, *prefix)))
        .min_by_key(|&(pos, _)| pos)
    {
        let after_open = offset + prefix.len();
        output.push_str(&rest[..after_open]);
        let tail = &rest[after_open..];
        if let Some(close_idx) = find_flat_close_paren(tail) {
            if close_idx <= 64 {
                output.push_str(&tail[..close_idx]);
            }
            output.push(')');
            rest = &tail[close_idx + 1..];
        } else {
            output.push_str(tail);
            return;
        }
    }
    output.push_str(rest);
}

fn find_flat_close_paren(tail: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (idx, byte) in tail.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if byte == b'\\' && quoted {
            escaped = true;
            continue;
        }
        if byte == b'"' {
            quoted = !quoted;
            continue;
        }
        if !quoted {
            if byte == b'(' {
                return None;
            }
            if byte == b')' {
                return Some(idx);
            }
        }
    }
    None
}

fn filter_imprecise_native_suppressions(
    text: &str,
    suppressions: &[(usize, String)],
) -> Vec<(usize, String)> {
    let lines: Vec<_> = text.lines().collect();
    suppressions
        .iter()
        .filter(|(line_number, line)| {
            !line
                .split_once("gdstyle:ignore=")
                .and_then(|(_, rest)| {
                    rest.split_once(" # reason:").or_else(|| {
                        let index = line_number.saturating_sub(1);
                        [index.checked_sub(1), index.checked_add(1)]
                            .into_iter()
                            .flatten()
                            .filter_map(|adj| lines.get(adj))
                            .filter_map(|adj| adj.trim().strip_prefix("# reason:"))
                            .find(|reason| !reason.trim().is_empty())
                            .map(|reason| (rest, reason))
                    })
                })
                .is_some_and(|(rule, reason)| {
                    !rule.trim().is_empty()
                        && rule.contains('/')
                        && !rule.contains([',', '*', ' '])
                        && !reason.trim().is_empty()
                })
        })
        .cloned()
        .collect()
}

fn collect_outgoing_hints(source: &Source) -> Vec<String> {
    let empty_uids = BTreeMap::new();
    let base_dir = parent(&source.path);
    let mut hints = BTreeSet::new();
    for reference in &source.references {
        if reference.target.starts_with("uid://") {
            hints.insert(reference.target.clone());
        } else if let Some(resolved) = resolve(&empty_uids, base_dir, &reference.target) {
            hints.insert(resolved);
        }
    }
    for (_, raw) in &source.io_references {
        if raw.starts_with("uid://") {
            hints.insert(raw.clone());
        } else if let Some(resolved) = resolve(&empty_uids, base_dir, raw) {
            hints.insert(resolved);
        }
    }
    for (_, uid, saved) in &source.ext_resources {
        if let Some(uid) = uid {
            hints.insert(uid.clone());
        }
        if let Some(saved) = saved
            && let Some(resolved) = resolve(&empty_uids, base_dir, saved)
        {
            hints.insert(resolved);
        }
    }
    for (class_use, _, _) in &source.class_uses {
        hints.insert(class_use.clone());
    }
    if let Some(base) = &source.base {
        let trimmed = base.trim_matches(['\'', '"']);
        if let Some(resolved) = resolve(&empty_uids, base_dir, trimmed) {
            hints.insert(resolved);
        } else {
            hints.insert(trimmed.to_owned());
        }
    }
    hints.into_iter().collect()
}

fn extract_sidecar_uids(path: &str, bytes: &[u8], uids: &mut Vec<(String, String)>) -> Outcome<()> {
    if path.ends_with(".uid") {
        let uid = String::from_utf8(bytes.to_vec())?.trim().to_owned();
        let script = path.trim_end_matches(".uid").to_owned();
        if uid.starts_with("uid://") {
            uids.push((uid, script));
        }
    } else if path.ends_with(".import") {
        let asset = path.trim_end_matches(".import");
        for line in String::from_utf8(bytes.to_vec())?.lines() {
            if let Some(uid) = line
                .trim()
                .strip_prefix("uid=\"")
                .and_then(|tail| tail.strip_suffix('"'))
                && uid.starts_with("uid://")
            {
                uids.push((uid.to_owned(), asset.to_owned()));
            }
        }
    }
    Ok(())
}

fn extract_header_uids(path: &str, text: &str, uids: &mut Vec<(String, String)>) {
    for line in text.lines().filter(|line| line.starts_with("[gd_")) {
        if let Some((_, tail)) = line.split_once("uid=\"")
            && let Some((uid, _)) = tail.split_once('"')
        {
            uids.push((uid.to_owned(), path.to_owned()));
        }
    }
}

fn assemble_corpus_from_cache(
    _project: &Project,
    discovery: &Discovery,
    session: &CacheSession,
    include_duplicates: bool,
) -> Outcome<Corpus> {
    let decoded_dups: BTreeMap<&str, Vec<Function>> = if include_duplicates {
        discovery
            .files
            .par_iter()
            .filter(|path| path.ends_with(".gd"))
            .filter_map(|path| {
                let blob = session.files.get(path)?.duplicates_blob.as_deref()?;
                Some((path.as_str(), decode_functions(blob)?))
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let mut sources = Vec::new();
    let mut documents = Vec::new();
    let mut excluded_sources = Vec::new();
    let mut uids = BTreeMap::new();
    for path in &discovery.files {
        let Some(row) = session.files.get(path) else {
            continue;
        };
        for (uid, target) in &row.summary.uids {
            if discovery.paths.contains(target) {
                insert_uid(&mut uids, uid, target)?;
            }
        }
        if let Some(doc) = &row.summary.document {
            documents.push(source_from_cached_document(path, doc));
        }
        if let Some((payload, excluded)) = &row.summary.source {
            let full_fns = if include_duplicates {
                decoded_dups.get(path.as_str()).cloned()
            } else {
                None
            };
            let source = source_from_cached_payload(path, payload, full_fns);
            if *excluded {
                excluded_sources.push(source);
            } else {
                sources.push(source);
            }
        }
    }
    Ok(Corpus {
        sources,
        documents,
        excluded_sources,
        paths: discovery.paths.clone(),
        files: discovery.files.clone(),
        empty_directories: discovery.empty_directories.clone(),
        uids,
    })
}

fn source_from_cached_document(path: &str, doc: &CachedDocumentPayload) -> Source {
    Source {
        path: path.to_owned(),
        text: doc.text.clone(),
        owner: doc.owner.clone(),
        layer: doc.layer.clone(),
        testing: doc.testing,
        class_name: None,
        base: None,
        functions: Vec::new(),
        references: Vec::new(),
        class_uses: Vec::new(),
        diagnostics: Vec::new(),
        code_lines: 0,
        instance_state: false,
        native_suppressions: Vec::new(),
        first_content_line: 1,
        lint_suppressions: Vec::new(),
        io_references: Vec::new(),
        ext_resources: Vec::new(),
    }
}

fn source_from_cached_payload(
    path: &str,
    payload: &CachedSourcePayload,
    full_fns: Option<Vec<Function>>,
) -> Source {
    let functions = full_fns.unwrap_or_else(|| {
        payload
            .functions
            .iter()
            .cloned()
            .map(CachedFunctionSummary::into_summary_function)
            .collect()
    });
    let text = payload
        .retained_text
        .clone()
        .or_else(|| payload.stub_text.clone())
        .unwrap_or_default();
    Source {
        path: path.to_owned(),
        text,
        owner: payload.owner.clone(),
        layer: payload.layer.clone(),
        testing: payload.testing,
        class_name: payload.class_name.clone(),
        base: payload.base.clone(),
        functions,
        references: payload.references.clone(),
        class_uses: payload.class_uses.clone(),
        diagnostics: payload.diagnostics.clone(),
        code_lines: payload.code_lines,
        instance_state: payload.instance_state,
        native_suppressions: payload.native_suppressions.clone(),
        first_content_line: payload.first_content_line,
        lint_suppressions: payload.lint_suppressions.clone(),
        io_references: payload.io_references.clone(),
        ext_resources: payload.ext_resources.clone(),
    }
}

fn materialize_trees(
    project: &Project,
    corpus: &mut Corpus,
    session: &CacheSession,
    fresh_trees: &mut BTreeMap<String, (String, Tree)>,
) -> Outcome<ScriptTrees> {
    let (stub_sig, vis_sig) =
        super::identifiers::signatures_for_corpus(project, corpus, Some(session));
    let mut to_parse = Vec::new();
    let mut trees = ScriptTrees::new();
    for source in corpus
        .sources
        .iter_mut()
        .chain(&mut corpus.excluded_sources)
        .filter(|s| s.path.ends_with(".gd"))
    {
        if let Some((full_text, full_tree)) = fresh_trees.remove(&source.path) {
            source.text = full_text;
            trees.insert(source.path.clone(), full_tree);
            continue;
        }
        let effects_ready = match (&stub_sig, &vis_sig, session.files.get(&source.path)) {
            (Some(s_sig), Some(v_sig), Some(file_row)) => {
                session.script_effects.get(&source.path).is_some_and(|eff| {
                    eff.sha256 == file_row.sha256
                        && eff.literals_sig == *s_sig
                        && eff.visibility_sig == *v_sig
                        && eff.visibility.is_some()
                })
            }
            _ => false,
        };
        to_parse.push((source, !effects_ready));
    }
    let parsed = to_parse
        .into_par_iter()
        .map_init(script_parser, |parser, (source, need_full)| {
            let parser =
                parser
                    .as_mut()
                    .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> {
                        error.to_string().into()
                    })?;
            if need_full {
                source.text = fs::read_to_string(project.root.join(&source.path))?;
            }
            let tree = parse_tree(parser, &source.text)?;
            Ok((source.path.clone(), tree))
        })
        .collect::<Outcome<Vec<_>>>()?;
    for (path, tree) in parsed {
        trees.insert(path, tree);
    }
    Ok(trees)
}

fn collect_corpus(
    project: &Project,
    retain_trees: bool,
    include_duplicates: bool,
) -> Outcome<(Corpus, ScriptTrees)> {
    let discovery = discover_paths(project)?;
    let file_roles = super::file_roles::catalog()?;
    let context = CollectContext {
        project,
        paths: &discovery.paths,
        file_roles,
        retain_trees,
        include_duplicates,
    };
    let file_paths: Vec<&String> = discovery.files.iter().collect();
    let collected = file_paths
        .par_iter()
        .map_init(script_parser, |parser, path| {
            collect_file(&context, path, parser)
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut sources = Vec::new();
    let mut documents = Vec::new();
    let mut excluded_sources = Vec::new();
    let mut uids = BTreeMap::new();
    let mut trees = ScriptTrees::new();
    for item in collected {
        if let Some(document) = item.document {
            documents.push(document);
        }
        for (uid, target) in item.uids {
            insert_uid(&mut uids, &uid, &target)?;
        }
        if let Some((path, tree)) = item.tree {
            trees.insert(path, tree);
        }
        if let Some((source, excluded)) = item.source {
            if excluded {
                excluded_sources.push(source);
            } else {
                sources.push(source);
            }
        }
    }
    Ok((
        Corpus {
            sources,
            documents,
            excluded_sources,
            paths: discovery.paths,
            files: discovery.files,
            empty_directories: discovery.empty_directories,
            uids,
        },
        trees,
    ))
}

fn collect_file(
    context: &CollectContext<'_>,
    path: &str,
    parser: &mut Outcome<Parser>,
) -> Outcome<CollectedFile> {
    let project = context.project;
    let excluded = project
        .settings
        .excluded
        .iter()
        .any(|entry| inside(path, &entry.path));
    if is_document(path) {
        if !excluded && !super::documents::exempt(project, path) {
            let mut document = parse_text(path, String::new());
            document.text = fs::read_to_string(project.root.join(path))?;
            identity(project, &mut document);
            return Ok(CollectedFile {
                document: Some(document),
                ..CollectedFile::default()
            });
        }
        return Ok(CollectedFile::default());
    }
    let mut item = CollectedFile::default();
    if path.ends_with(".uid") {
        let uid = fs::read_to_string(project.root.join(path))?
            .trim()
            .to_owned();
        let script = path.trim_end_matches(".uid").to_owned();
        if uid.starts_with("uid://") && context.paths.contains(&script) {
            item.uids.push((uid, script));
        }
    }
    if path.ends_with(".import") {
        asset_uids(project, path, context.paths, &mut item.uids)?;
    }
    let extension = path.rsplit('.').next().unwrap_or("");
    if !should_collect(project, path, extension, context.file_roles) {
        return Ok(item);
    }
    let text = if ["gd", "tscn", "tres", "godot", "cfg"].contains(&extension) {
        fs::read_to_string(project.root.join(path))?
    } else {
        String::new()
    };
    let mut source = if extension == "gd" {
        let parser =
            parser
                .as_mut()
                .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> {
                    error.to_string().into()
                })?;
        let tree = parse_tree(parser, &text)?;
        let source = source_from_tree(path, text, &tree, context.include_duplicates);
        if context.retain_trees {
            item.tree = Some((path.to_owned(), tree));
        }
        source
    } else {
        parse_text(path, text)
    };
    identity(project, &mut source);
    extract_header_uids(path, &source.text, &mut item.uids);
    item.source = Some((source, excluded));
    Ok(item)
}

fn should_collect(
    project: &Project,
    path: &str,
    extension: &str,
    file_roles: &[super::file_roles::FileRole],
) -> bool {
    if ["uid", "import", "md", "in"].contains(&extension)
        || (extension == "txt" && !path.split('/').any(|part| part == "testing"))
        || (extension == "cfg" && !path.ends_with("plugin.cfg"))
    {
        return false;
    }
    let asset = is_asset(path, file_roles) || is_classified(project, path);
    let bundle_asset = super::bundles::extra_asset(path)
        && project
            .settings
            .bundles
            .owners
            .iter()
            .any(|owner| inside(path, owner));
    let tool_script = super::script_roles::is_script(path)
        && project
            .settings
            .tooling_roots
            .iter()
            .any(|root| inside(path, root));
    asset
        || bundle_asset
        || tool_script
        || ["gd", "tscn", "tres", "godot", "cfg"].contains(&extension)
}

fn discover_paths(project: &Project) -> Outcome<Discovery> {
    let skipped = project
        .settings
        .excluded
        .iter()
        .filter(|entry| entry.skip_discovery)
        .map(|entry| entry.path.as_str())
        .collect();
    let mut discovery = Discovery {
        paths: BTreeSet::new(),
        files: BTreeSet::new(),
        file_stats: BTreeMap::new(),
        empty_directories: BTreeSet::new(),
    };
    walk(&project.root, &project.root, &skipped, &mut discovery)?;
    Ok(discovery)
}

fn asset_uids(
    project: &Project,
    path: &str,
    paths: &BTreeSet<String>,
    uids: &mut Vec<(String, String)>,
) -> Outcome<()> {
    let asset = path.trim_end_matches(".import");
    for line in fs::read_to_string(project.root.join(path))?.lines() {
        if let Some(uid) = line
            .trim()
            .strip_prefix("uid=\"")
            .and_then(|tail| tail.strip_suffix('"'))
            && paths.contains(asset)
        {
            uids.push((uid.to_owned(), asset.to_owned()));
        }
    }
    Ok(())
}

fn insert_uid(uids: &mut BTreeMap<String, String>, uid: &str, path: &str) -> Outcome<()> {
    if let Some(previous) = uids.insert(uid.into(), path.into())
        && previous != path
    {
        return Err(format!("Duplicate UID {uid}: {previous} and {path}").into());
    }
    Ok(())
}

fn walk(
    root: &Path,
    directory: &Path,
    skipped: &BTreeSet<&str>,
    discovery: &mut Discovery,
) -> Outcome<bool> {
    let mut empty = true;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if PRUNED_NAMES.contains(&name.as_str()) {
            empty = false;
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        let metadata = fs::symlink_metadata(&path)?;
        empty &= metadata.is_file() && [".gitkeep", ".keep"].contains(&name.as_str());
        if relative == super::document_content::RECORD_DIRECTORY
            || skipped.contains(relative.as_str())
        {
            continue;
        }
        if is_link(&metadata) {
            return Err(format!("Symlink inside project corpus: {}", path.display()).into());
        }
        if !metadata.is_file() && !metadata.is_dir() {
            return Err(format!("Expected a regular project file: {}", path.display()).into());
        }
        if metadata.is_file() {
            discovery
                .file_stats
                .insert(relative.clone(), FileStat::from_metadata(&metadata));
            discovery.files.insert(relative.clone());
        } else if walk(root, &path, skipped, discovery)? {
            discovery.empty_directories.insert(relative.clone());
        }
        discovery.paths.insert(relative);
    }
    Ok(empty)
}

pub fn identity(project: &Project, source: &mut Source) {
    let path = &source.path;
    if path == "project.godot" {
        source.owner = "project".into();
        source.layer = "app".into();
        return;
    }
    for root in &project.settings.source_roots {
        let Some(local) = path.strip_prefix(&format!("{root}/")) else {
            continue;
        };
        let parts: Vec<_> = local.split('/').collect();
        match parts.as_slice() {
            ["features", name, ..] => {
                source.owner = format!("{root}/features/{name}");
                source.layer = "feature".into();
            }
            [layer @ ("shared" | "app"), ..] => {
                source.owner = format!("{root}/{layer}");
                source.layer = (*layer).into();
            }
            _ => {
                source.owner = root.clone();
                source.layer = "unregistered".into();
            }
        }
        return;
    }
    for root in &project.settings.plugin_roots {
        if inside(path, root) {
            source.owner = root.clone();
            source.layer = "editor".into();
            return;
        }
    }
    for root in &project.settings.tooling_roots {
        if inside(path, root) {
            source.owner = root.clone();
            source.layer = "tooling".into();
            return;
        }
    }
    source.layer = "unregistered".into();
}
