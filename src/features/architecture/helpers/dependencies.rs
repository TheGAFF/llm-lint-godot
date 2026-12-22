use crate::{
    features::configuration::{
        helpers::{inside, safe_path},
        models::Project,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Reference, Source},
    },
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct DependencyEdge<'a> {
    pub source: &'a Source,
    pub target_path: String,
    pub target_owner: String,
    pub target_layer: String,
    pub target_testing: bool,
    pub line: usize,
    pub column: usize,
    pub item: String,
}

struct EdgeCollector<'a> {
    edges: Vec<DependencyEdge<'a>>,
    seen: BTreeSet<(&'a str, usize, String)>,
}

impl<'a> EdgeCollector<'a> {
    fn new() -> Self {
        Self {
            edges: Vec::new(),
            seen: BTreeSet::new(),
        }
    }

    fn record(
        &mut self,
        source: &'a Source,
        target: &Source,
        line: usize,
        column: usize,
        item: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        check_direction(source, target, line, column, item, diagnostics);
        if source.path == target.path {
            return;
        }
        if self
            .seen
            .insert((source.path.as_str(), line, target.path.clone()))
        {
            self.edges.push(DependencyEdge {
                source,
                target_path: target.path.clone(),
                target_owner: target.owner.clone(),
                target_layer: target.layer.clone(),
                target_testing: target.testing,
                line,
                column,
                item: item.to_owned(),
            });
        }
    }
}

pub(super) fn check_dependencies<'a>(
    project: &Project,
    corpus: &'a Corpus,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<DependencyEdge<'a>> {
    let sources: BTreeMap<_, _> = corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .map(|source| (source.path.as_str(), source))
        .collect();
    let classes = collect_classes(corpus, &sources, diagnostics);
    let mut used = BTreeSet::new();
    let mut collector = EdgeCollector::new();
    for source in &corpus.sources {
        for reference in &source.references {
            if reference.dynamic {
                check_dynamic(
                    project,
                    corpus,
                    source,
                    reference,
                    &sources,
                    &mut collector,
                    diagnostics,
                    &mut used,
                );
            } else {
                check_reference(
                    project,
                    corpus,
                    source,
                    reference,
                    &sources,
                    &mut collector,
                    diagnostics,
                );
            }
        }
        for (name, line, column) in &source.class_uses {
            if let Some(target) = classes.get(name.as_str()) {
                collector.record(source, target, *line, *column, name, diagnostics);
            }
        }
    }
    report_stale_dynamic_loads(project, &used, diagnostics);
    collector.edges
}

fn collect_classes<'a>(
    corpus: &'a Corpus,
    sources: &BTreeMap<&'a str, &'a Source>,
    diagnostics: &mut Vec<Diagnostic>,
) -> BTreeMap<&'a str, &'a Source> {
    let mut classes: BTreeMap<&'a str, &'a Source> = BTreeMap::new();
    for source in corpus.sources.iter().chain(&corpus.excluded_sources) {
        if let Some(name) = &source.class_name
            && let Some(previous) = classes.insert(name, source)
        {
            diagnostics.push(issue(
                &source.path,
                1,
                1,
                "architecture/class-unique",
                name,
                &previous.path,
                "One globally unique class_name",
            ));
        }
    }
    if let Some(project_source) = sources.get("project.godot") {
        for reference in &project_source.references {
            if let Some(name) = reference.item.strip_prefix("autoload:")
                && let Some(path) = reference.target.strip_prefix("res://")
                && let Some(target) = sources.get(path)
                && classes.insert(name, target).is_some()
            {
                diagnostics.push(issue(
                    "project.godot",
                    reference.line,
                    reference.column,
                    "architecture/class-unique",
                    name,
                    name,
                    "Autoload and class_name symbols must be unique",
                ));
            }
        }
    }
    classes
}

fn report_stale_dynamic_loads(
    project: &Project,
    used: &BTreeSet<usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (index, entry) in project.settings.dynamic_loads.iter().enumerate() {
        if !used.contains(&index) {
            diagnostics.push(issue(
                &entry.path,
                1,
                1,
                "architecture/dynamic-load-stale",
                &entry.item,
                "Unused dynamic load declaration",
                "Remove stale declaration",
            ));
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal dynamic-load checker threads resolved corpus tables and edge collector"
)]
fn check_dynamic<'a>(
    project: &Project,
    corpus: &'a Corpus,
    source: &'a Source,
    reference: &Reference,
    sources: &BTreeMap<&'a str, &'a Source>,
    collector: &mut EdgeCollector<'a>,
    diagnostics: &mut Vec<Diagnostic>,
    used: &mut BTreeSet<usize>,
) {
    let declaration = project
        .settings
        .dynamic_loads
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.path == source.path && entry.item == reference.item);
    let Some((index, declaration)) = declaration else {
        diagnostics.push(issue(
            &source.path,
            reference.line,
            reference.column,
            "architecture/dynamic-load",
            &reference.item,
            &reference.target,
            "Literal targets or a reasoned function-to-resource-root declaration",
        ));
        return;
    };
    used.insert(index);
    let concrete = reference.target.starts_with("user://");
    if concrete
        && (!declaration
            .roots
            .iter()
            .any(|root| inside(&reference.target, root))
            || (!reference.directory && !declaration.matches_extension(&reference.target)))
    {
        diagnostics.push(issue(
            &source.path,
            reference.line,
            reference.column,
            "architecture/dynamic-load-bound",
            &reference.item,
            &reference.target,
            "Load target within declared runtime roots and extension filter",
        ));
    }
    for root in &declaration.roots {
        let Some(root) = root.strip_prefix("res://") else {
            continue;
        };
        for path in corpus
            .paths
            .range(root.to_owned()..)
            .take_while(|path| path.starts_with(root))
        {
            if inside(path, root)
                && declaration.matches_extension(path)
                && let Some(target) = sources.get(path.as_str())
            {
                collector.record(
                    source,
                    target,
                    reference.line,
                    reference.column,
                    &reference.item,
                    diagnostics,
                );
            }
        }
    }
}

fn check_reference<'a>(
    project: &Project,
    corpus: &'a Corpus,
    source: &'a Source,
    reference: &Reference,
    sources: &BTreeMap<&'a str, &'a Source>,
    collector: &mut EdgeCollector<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let target = if let Some(path) = reference.target.strip_prefix("res://") {
        path.split("::")
            .next()
            .unwrap_or(path)
            .trim_end_matches('/')
            .to_owned()
    } else if reference.target.starts_with("uid://") {
        if reference.item.starts_with("[gd_") {
            return;
        }
        corpus
            .uids
            .get(&reference.target)
            .cloned()
            .unwrap_or_default()
    } else {
        return;
    };
    if safe_path(&target).is_err() || !corpus.paths.contains(&target) {
        if !reference.required {
            return;
        }
        diagnostics.push(issue(
            &source.path,
            reference.line,
            reference.column,
            "architecture/reference",
            &reference.item,
            &reference.target,
            "Existing project-relative reference with exact path casing",
        ));
        return;
    }
    if reference.directory {
        for (path, target_source) in sources
            .range(target.as_str()..)
            .take_while(|(path, _)| path.starts_with(target.as_str()))
        {
            if inside(path, &target) {
                collector.record(
                    source,
                    target_source,
                    reference.line,
                    reference.column,
                    &reference.item,
                    diagnostics,
                );
            }
        }
    } else if let Some(target) = sources.get(target.as_str()) {
        collector.record(
            source,
            target,
            reference.line,
            reference.column,
            &reference.item,
            diagnostics,
        );
    } else {
        let mut target_source =
            crate::features::parsing::parsers::parse_text(&target, String::new());
        super::sources::identity(project, &mut target_source);
        collector.record(
            source,
            &target_source,
            reference.line,
            reference.column,
            &reference.item,
            diagnostics,
        );
    }
}

fn check_direction(
    source: &Source,
    target: &Source,
    line: usize,
    column: usize,
    item: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if source.path == "project.godot" && item == "[editor_plugins]" {
        return;
    }
    let forbidden = (source.layer == "shared"
        && ["feature", "app"].contains(&target.layer.as_str()))
        || (["feature", "editor"].contains(&source.layer.as_str()) && target.layer == "app")
        || (!source.testing && target.testing)
        || (!source.testing
            && !["editor", "tooling"].contains(&source.layer.as_str())
            && ["editor", "tooling"].contains(&target.layer.as_str()));
    if forbidden {
        diagnostics.push(issue(
            &source.path,
            line,
            column,
            "architecture/dependency-direction",
            item,
            &target.path,
            "shared -> shared; features -> shared/features; runtime cannot load testing/editor/tooling",
        ));
    }
}
