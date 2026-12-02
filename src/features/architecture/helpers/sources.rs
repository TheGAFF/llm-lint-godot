use super::super::predicates::{is_asset, is_classified, is_document};
use crate::{
    features::{
        configuration::{helpers::inside, models::Project},
        parsing::parsers::{parse_text, parse_tree, script_parser, source_from_tree},
    },
    shared::{
        models::{Corpus, Outcome, Source},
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
pub(super) const PRUNED_NAMES: &[&str] = &[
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
    for line in source.text.lines().filter(|line| line.starts_with("[gd_")) {
        if let Some((_, tail)) = line.split_once("uid=\"")
            && let Some((uid, _)) = tail.split_once('"')
        {
            item.uids.push((uid.to_owned(), path.to_owned()));
        }
    }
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
