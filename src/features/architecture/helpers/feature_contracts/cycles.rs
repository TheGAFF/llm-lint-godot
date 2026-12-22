use super::{RuntimeFeatureGraph, manifest::FeatureCatalog};
use crate::{
    features::configuration::helpers::feature_contracts::DEPENDENCY_CYCLE,
    shared::{helpers::issue, models::Diagnostic},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) fn check_cycles(
    catalog: &FeatureCatalog,
    runtime_graph: &RuntimeFeatureGraph,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let combined = combined_adjacency(catalog, runtime_graph);
    let sccs = tarjan_scc(&combined);
    for component in sccs {
        if component.len() < 2 {
            continue;
        }
        let members: BTreeSet<&str> = component.iter().map(String::as_str).collect();
        for owner in &component {
            let Some(feature) = catalog.features.get(owner) else {
                continue;
            };
            let cycle_path = shortest_cycle_path(owner, &combined, &members)
                .into_iter()
                .map(|node| catalog.display_name(&node).to_owned())
                .collect::<Vec<_>>()
                .join(" -> ");
            diagnostics.push(issue(
                feature.diagnostic_path(),
                1,
                1,
                DEPENDENCY_CYCLE,
                catalog.display_name(owner),
                &cycle_path,
                "Acyclic feature dependency graph",
            ));
        }
    }
}

fn combined_adjacency(
    catalog: &FeatureCatalog,
    runtime_graph: &RuntimeFeatureGraph,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (owner, feature) in &catalog.features {
        let entry = adj.entry(owner.clone()).or_default();
        entry.extend(
            feature
                .declared_depends_on
                .keys()
                .filter(|dep| *dep != owner)
                .cloned(),
        );
        if let Some(runtime_deps) = runtime_graph.get(owner) {
            entry.extend(runtime_deps.keys().filter(|dep| *dep != owner).cloned());
        }
    }
    adj
}

struct TarjanState<'a> {
    adj: &'a BTreeMap<String, BTreeSet<String>>,
    index: usize,
    indices: BTreeMap<&'a str, usize>,
    lowlink: BTreeMap<&'a str, usize>,
    stack: Vec<&'a str>,
    on_stack: BTreeSet<&'a str>,
    components: Vec<Vec<String>>,
}

impl<'a> TarjanState<'a> {
    fn visit(&mut self, node: &'a str) {
        self.indices.insert(node, self.index);
        self.lowlink.insert(node, self.index);
        self.index += 1;
        self.stack.push(node);
        self.on_stack.insert(node);

        if let Some(neighbors) = self.adj.get(node) {
            for next in neighbors {
                self.visit_edge(node, next.as_str());
            }
        }

        if self.lowlink.get(node) == self.indices.get(node) {
            self.pop_component(node);
        }
    }

    fn visit_edge(&mut self, node: &'a str, next: &'a str) {
        if !self.indices.contains_key(next) {
            self.visit(next);
            let next_low = self.lowlink.get(next).copied().unwrap_or(usize::MAX);
            let cur_low = self.lowlink.get(node).copied().unwrap_or(usize::MAX);
            self.lowlink.insert(node, cur_low.min(next_low));
        } else if self.on_stack.contains(next) {
            let next_idx = self.indices.get(next).copied().unwrap_or(usize::MAX);
            let cur_low = self.lowlink.get(node).copied().unwrap_or(usize::MAX);
            self.lowlink.insert(node, cur_low.min(next_idx));
        }
    }

    fn pop_component(&mut self, root: &'a str) {
        let mut component = Vec::new();
        while let Some(member) = self.stack.pop() {
            self.on_stack.remove(member);
            component.push(member.to_owned());
            if member == root {
                break;
            }
        }
        component.sort();
        self.components.push(component);
    }
}

fn tarjan_scc(adj: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut state = TarjanState {
        adj,
        index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        components: Vec::new(),
    };
    for node in adj.keys() {
        if !state.indices.contains_key(node.as_str()) {
            state.visit(node.as_str());
        }
    }
    state.components.sort();
    state.components
}

fn shortest_cycle_path(
    start: &str,
    adj: &BTreeMap<String, BTreeSet<String>>,
    members: &BTreeSet<&str>,
) -> Vec<String> {
    let mut queue = VecDeque::new();
    let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
    let Some(initial) = adj.get(start) else {
        return vec![start.to_owned()];
    };
    for next in initial {
        let next = next.as_str();
        if !members.contains(next) {
            continue;
        }
        if next == start {
            return vec![start.to_owned(), start.to_owned()];
        }
        parent.insert(next, start);
        queue.push_back(next);
    }
    while let Some(current) = queue.pop_front() {
        let Some(neighbors) = adj.get(current) else {
            continue;
        };
        for next in neighbors {
            let next = next.as_str();
            if !members.contains(next) {
                continue;
            }
            if next == start {
                return reconstruct_cycle(start, current, &parent);
            }
            if !parent.contains_key(next) {
                parent.insert(next, current);
                queue.push_back(next);
            }
        }
    }
    vec![start.to_owned(), start.to_owned()]
}

fn reconstruct_cycle(start: &str, last: &str, parent: &BTreeMap<&str, &str>) -> Vec<String> {
    let mut chain = vec![start.to_owned(), last.to_owned()];
    let mut cursor = last;
    while let Some(&prev) = parent.get(cursor) {
        chain.push(prev.to_owned());
        if prev == start {
            break;
        }
        cursor = prev;
    }
    chain.reverse();
    chain
}
