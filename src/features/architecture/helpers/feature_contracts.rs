mod cycles;
mod fan_out;
mod manifest;

use super::dependencies::DependencyEdge;
use crate::{
    features::configuration::{
        helpers::feature_contracts::{
            DEPENDENCY_STALE, FEATURE_DEPENDENCY, FEATURE_PRIVATE_ACCESS, any_feature_rule_enabled,
        },
        models::Project,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome},
    },
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type RuntimeFeatureGraph = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

pub(super) fn check(
    project: &Project,
    corpus: &Corpus,
    edges: &[DependencyEdge<'_>],
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    let any_manifest = corpus
        .files
        .iter()
        .any(|path| manifest::is_manifest_candidate(project, path));
    let any_enabled =
        any_feature_rule_enabled(&project.settings.rules, &project.settings.overrides);
    if !any_manifest && !any_enabled {
        return Ok(());
    }
    let catalog = manifest::load_catalog(project, corpus, diagnostics)?;
    let runtime_graph = build_runtime_graph(&catalog, edges);
    check_edges(&catalog, edges, diagnostics);
    check_stale_dependencies(&catalog, &runtime_graph, diagnostics);
    cycles::check_cycles(&catalog, &runtime_graph, diagnostics);
    fan_out::check_fan_out(project, &catalog, &runtime_graph, diagnostics);
    Ok(())
}

pub(crate) fn manifest_owner(project: &Project, path: &str) -> Option<String> {
    manifest::manifest_owner(project, path)
}

fn build_runtime_graph(
    catalog: &manifest::FeatureCatalog,
    edges: &[DependencyEdge<'_>],
) -> RuntimeFeatureGraph {
    let mut graph: RuntimeFeatureGraph = BTreeMap::new();
    for owner in catalog.features.keys() {
        graph.entry(owner.clone()).or_default();
    }
    for edge in edges {
        if edge.source.testing
            || edge.target_testing
            || edge.source.layer != "feature"
            || edge.target_layer != "feature"
            || edge.source.owner == edge.target_owner
        {
            continue;
        }
        if !catalog.features.contains_key(&edge.source.owner)
            || !catalog.features.contains_key(&edge.target_owner)
        {
            continue;
        }
        graph
            .entry(edge.source.owner.clone())
            .or_default()
            .entry(edge.target_owner.clone())
            .or_default()
            .insert(edge.target_path.clone());
    }
    graph
}

fn check_edges(
    catalog: &manifest::FeatureCatalog,
    edges: &[DependencyEdge<'_>],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for edge in edges {
        if edge.source.testing || edge.target_testing || edge.target_layer != "feature" {
            continue;
        }
        if edge.source.owner == edge.target_owner {
            continue;
        }
        let Some(target_feature) = catalog.features.get(&edge.target_owner) else {
            continue;
        };
        if edge.source.layer == "feature"
            && let Some(source_feature) = catalog.features.get(&edge.source.owner)
            && !source_feature
                .declared_depends_on
                .contains_key(&edge.target_owner)
        {
            let target_label = catalog.display_name(&edge.target_owner);
            diagnostics.push(issue(
                &edge.source.path,
                edge.line,
                edge.column,
                FEATURE_DEPENDENCY,
                &edge.item,
                &edge.target_path,
                &format!(
                    "Declare \"{target_label}\" in depends_on inside {} or remove this cross-feature reference",
                    source_feature.expected_manifest_path
                ),
            ));
        }
        if matches!(edge.source.layer.as_str(), "feature" | "app")
            && !target_feature.allows_public(&edge.target_path)
        {
            diagnostics.push(issue(
                &edge.source.path,
                edge.line,
                edge.column,
                FEATURE_PRIVATE_ACCESS,
                &edge.item,
                &edge.target_path,
                &format!(
                    "Use a public entrypoint declared in {} instead of accessing private feature internals",
                    target_feature.expected_manifest_path
                ),
            ));
        }
    }
}

fn check_stale_dependencies(
    catalog: &manifest::FeatureCatalog,
    runtime_graph: &RuntimeFeatureGraph,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (owner, feature) in &catalog.features {
        if !feature.has_manifest {
            continue;
        }
        let actual_deps = runtime_graph.get(owner);
        for (target_owner, entry) in &feature.declared_depends_on {
            let used = actual_deps.is_some_and(|deps| deps.contains_key(target_owner));
            if !used {
                diagnostics.push(issue(
                    &feature.expected_manifest_path,
                    entry.line,
                    1,
                    DEPENDENCY_STALE,
                    &entry.raw,
                    &format!("Unused feature dependency \"{}\"", entry.raw),
                    "Remove unused feature name from depends_on",
                ));
            }
        }
    }
}
