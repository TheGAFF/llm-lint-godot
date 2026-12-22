use super::{RuntimeFeatureGraph, manifest::FeatureCatalog};
use crate::{
    features::configuration::{
        helpers::feature_contracts::{FEATURE_FAN_OUT, fan_out_options},
        models::Project,
    },
    shared::{helpers::issue, models::Diagnostic},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) fn check_fan_out(
    project: &Project,
    catalog: &FeatureCatalog,
    runtime_graph: &RuntimeFeatureGraph,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let empty: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (owner, feature) in &catalog.features {
        let diag_path = feature.diagnostic_path();
        let opts = fan_out_options(
            &project.settings.rules,
            &project.settings.overrides,
            diag_path,
        );
        let direct = runtime_graph.get(owner).unwrap_or(&empty);
        let breakdown = format_direct_breakdown(catalog, direct);
        if direct.len() > opts.max {
            diagnostics.push(issue(
                diag_path,
                1,
                1,
                FEATURE_FAN_OUT,
                "direct",
                &format!("{} features ({breakdown})", direct.len()),
                &format!("At most {} outgoing feature dependencies", opts.max),
            ));
        }
        if let Some(max_files) = opts.max_external_files {
            let total_files: usize = direct.values().map(BTreeSet::len).sum();
            if total_files > max_files {
                diagnostics.push(issue(
                    diag_path,
                    1,
                    1,
                    FEATURE_FAN_OUT,
                    "external_files",
                    &format!("{total_files} external feature files ({breakdown})"),
                    &format!("At most {max_files} distinct external feature files"),
                ));
            }
        }
        if let Some(max_transitive) = opts.max_transitive {
            let closure = transitive_closure(owner, runtime_graph);
            if closure.len() > max_transitive {
                let names = closure
                    .iter()
                    .map(|dep| catalog.display_name(dep))
                    .collect::<Vec<_>>()
                    .join(", ");
                diagnostics.push(issue(
                    diag_path,
                    1,
                    1,
                    FEATURE_FAN_OUT,
                    "transitive",
                    &format!("{} transitive features ({names})", closure.len()),
                    &format!("At most {max_transitive} transitive feature dependencies"),
                ));
            }
        }
    }
}

fn format_direct_breakdown(
    catalog: &FeatureCatalog,
    direct: &BTreeMap<String, BTreeSet<String>>,
) -> String {
    let mut ranked: Vec<(&str, usize)> = direct
        .iter()
        .map(|(dep, files)| (catalog.display_name(dep), files.len()))
        .collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    ranked
        .into_iter()
        .map(|(name, count)| {
            let unit = if count == 1 { "file" } else { "files" };
            format!("{name}: {count} {unit}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn transitive_closure(start: &str, runtime_graph: &RuntimeFeatureGraph) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    if let Some(direct) = runtime_graph.get(start) {
        for dep in direct.keys() {
            if dep != start && visited.insert(dep.clone()) {
                queue.push_back(dep.as_str());
            }
        }
    }
    while let Some(current) = queue.pop_front() {
        let Some(neighbors) = runtime_graph.get(current) else {
            continue;
        };
        for next in neighbors.keys() {
            if next != start && visited.insert(next.clone()) {
                queue.push_back(next.as_str());
            }
        }
    }
    visited
}
