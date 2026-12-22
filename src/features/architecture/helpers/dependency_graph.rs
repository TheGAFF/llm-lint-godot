use super::{roles::BaseIndex, sources::identity};
use crate::{
    features::{
        cache::models::PriorState,
        configuration::{helpers::inside, models::Project},
        parsing::{
            helpers::resource_paths::{parent, resolve},
            parsers::parse_text,
        },
    },
    shared::{
        helpers::pascal_case,
        models::{Corpus, Diagnostic, Source, TargetScope},
    },
};
use std::collections::BTreeSet;

const EMPTY_DIRECTORY_RULE: &str = "architecture/empty-directory";

pub(super) struct ImpactedScope<'a> {
    project: &'a Project,
    corpus: &'a Corpus,
    targets: &'a [String],
    owners: BTreeSet<String>,
    directory_owners: BTreeSet<String>,
    local_sources: BTreeSet<&'a str>,
    incoming_dependents: BTreeSet<&'a str>,
    former_outgoing: BTreeSet<String>,
    dependent_documents: &'a BTreeSet<String>,
    deleted_paths: &'a BTreeSet<String>,
    removed_uids: BTreeSet<String>,
    targeted_classes: BTreeSet<String>,
}

impl<'a> ImpactedScope<'a> {
    pub(super) fn build(
        project: &'a Project,
        corpus: &'a Corpus,
        normalized_targets: &'a [String],
        scope: &'a TargetScope,
        dependent_documents: &'a BTreeSet<String>,
        prior: Option<&PriorState>,
    ) -> Self {
        let mut owners: BTreeSet<String> = corpus
            .sources
            .iter()
            .chain(&corpus.documents)
            .filter(|source| {
                normalized_targets
                    .iter()
                    .any(|target| inside(&source.path, target))
            })
            .map(|source| source.owner.clone())
            .collect();
        for target in normalized_targets {
            if let Some(owner) = super::feature_contracts::manifest_owner(project, target) {
                owners.insert(owner);
            }
        }
        for deleted in &scope.deleted_paths {
            let parent_dir = parent(deleted);
            if !parent_dir.is_empty() {
                owners.insert(directory_owner(project, parent_dir));
            }
        }
        let directory_owners: BTreeSet<String> = normalized_targets
            .iter()
            .filter(|target| project.root.join(target).is_dir())
            .map(|target| directory_owner(project, target))
            .collect();
        let local_sources: BTreeSet<&'a str> = corpus
            .sources
            .iter()
            .chain(&corpus.documents)
            .filter(|source| {
                owners.contains(&source.owner)
                    || dependent_documents.contains(&source.path)
                    || normalized_targets
                        .iter()
                        .any(|target| inside(&source.path, target))
            })
            .map(|source| source.path.as_str())
            .collect();
        let removed_uids = collect_removed_uids(corpus, normalized_targets, scope, prior);
        let targeted_classes =
            collect_targeted_classes(corpus, normalized_targets, &scope.deleted_paths);
        let incoming_dependents = collect_incoming_dependents(
            project,
            corpus,
            normalized_targets,
            &scope.deleted_paths,
            &removed_uids,
            &targeted_classes,
        );
        let former_outgoing = collect_former_outgoing(corpus, normalized_targets, scope, prior);
        Self {
            project,
            corpus,
            targets: normalized_targets,
            owners,
            directory_owners,
            local_sources,
            incoming_dependents,
            former_outgoing,
            dependent_documents,
            deleted_paths: &scope.deleted_paths,
            removed_uids,
            targeted_classes,
        }
    }

    pub(super) fn retains(&self, diagnostic: &Diagnostic) -> bool {
        let rule = diagnostic.rule.as_str();
        if rule == "architecture/document-reference" {
            return self.dependent_documents.contains(&diagnostic.path)
                || self.in_targets(&diagnostic.path);
        }
        if matches!(
            rule,
            "architecture/document-stale" | "architecture/document-sources"
        ) {
            return self.dependent_documents.contains(&diagnostic.path)
                || self.local_sources.contains(diagnostic.path.as_str())
                || self.in_targets(&diagnostic.path);
        }
        if matches!(
            rule,
            "architecture/unused-asset" | "architecture/unused-file"
        ) {
            return self.in_targets(&diagnostic.path)
                || self
                    .owners
                    .contains(&directory_owner(self.project, &diagnostic.path))
                || self.former_outgoing.contains(&diagnostic.path);
        }
        if rule == EMPTY_DIRECTORY_RULE
            || (rule == "architecture/exception-stale" && diagnostic.actual == EMPTY_DIRECTORY_RULE)
        {
            let owner = directory_owner(self.project, &diagnostic.path);
            return self.owners.contains(&owner)
                || self.directory_owners.contains(&owner)
                || self.in_targets(&diagnostic.path);
        }
        if rule == "architecture/reference" && self.broken_reference_matches(diagnostic) {
            return true;
        }
        if rule == "architecture/dependency-direction"
            && self.targeted_classes.contains(&diagnostic.item)
        {
            return true;
        }
        if crate::features::configuration::helpers::feature_contracts::is_feature_rule(rule)
            && self.feature_diagnostic_matches(diagnostic)
        {
            return true;
        }
        if rule == "architecture/class-unique"
            && (self.targeted_classes.contains(&diagnostic.item)
                || self.in_targets(&diagnostic.actual))
        {
            return true;
        }
        if is_reverse_relational_rule(rule) && self.former_outgoing.contains(&diagnostic.path) {
            return true;
        }
        if is_relational_rule(rule) && self.incoming_dependents.contains(diagnostic.path.as_str()) {
            return true;
        }
        let owner_refs: BTreeSet<&str> = self.owners.iter().map(String::as_str).collect();
        super::bundles::include_target(self.project, diagnostic, &owner_refs, self.targets)
            || self.local_sources.contains(diagnostic.path.as_str())
    }

    fn in_targets(&self, path: &str) -> bool {
        self.targets.iter().any(|target| inside(path, target))
    }

    fn feature_diagnostic_matches(&self, diagnostic: &Diagnostic) -> bool {
        let diag_owner = path_owner(self.project, &diagnostic.path);
        if self.owners.contains(&diag_owner)
            || self.directory_owners.contains(&diag_owner)
            || self.in_targets(&diagnostic.path)
        {
            return true;
        }
        if diagnostic.rule
            == crate::features::configuration::helpers::feature_contracts::FEATURE_PRIVATE_ACCESS
        {
            let target_owner = path_owner(self.project, &diagnostic.actual);
            return self.owners.contains(&target_owner)
                || self.directory_owners.contains(&target_owner)
                || self.incoming_dependents.contains(diagnostic.path.as_str());
        }
        if diagnostic.rule
            == crate::features::configuration::helpers::feature_contracts::FEATURE_FAN_OUT
            && diagnostic.item == "transitive"
        {
            return !self.owners.is_empty() || !self.directory_owners.is_empty();
        }
        false
    }

    fn broken_reference_matches(&self, diagnostic: &Diagnostic) -> bool {
        let actual = diagnostic.actual.as_str();
        if actual.starts_with("uid://") {
            return self.removed_uids.contains(actual)
                || (!self.deleted_paths.is_empty() && !self.corpus.uids.contains_key(actual));
        }
        if let Some(raw) = actual.strip_prefix("res://") {
            let clean = raw.split("::").next().unwrap_or(raw).trim_end_matches('/');
            return self.deleted_paths.contains(clean)
                || self
                    .deleted_paths
                    .iter()
                    .any(|deleted| inside(deleted, clean) || inside(clean, deleted))
                || self.in_targets(clean);
        }
        false
    }
}

fn is_relational_rule(rule: &str) -> bool {
    if rule.starts_with("ui/") {
        return true;
    }
    matches!(
        rule,
        "architecture/role-base"
            | "architecture/mapper-return-type"
            | "architecture/mapper-output-declaration"
            | "architecture/resource-id-name"
            | "architecture/resource-id-type"
            | "architecture/stringname-literal"
            | "architecture/private-member-access"
            | "architecture/dictionary-contract"
            | "architecture/dynamic-load-stale"
            | "architecture/bundle-companion"
            | "accessibility/min-font-size"
            | "accessibility/min-contrast"
            | "accessibility/focus-indicator"
            | "accessibility/min-touch-target"
    )
}

fn is_reverse_relational_rule(rule: &str) -> bool {
    matches!(
        rule,
        "architecture/member-underscore-required" | "architecture/bundle-companion"
    )
}

fn directory_owner(project: &Project, path: &str) -> String {
    let mut source = parse_text(&format!("{path}/directory.gd"), String::new());
    identity(project, &mut source);
    source.owner
}

fn path_owner(project: &Project, path: &str) -> String {
    let mut source = parse_text(path, String::new());
    identity(project, &mut source);
    if !source.owner.is_empty() && source.layer != "unregistered" {
        return source.owner;
    }
    directory_owner(project, path)
}

fn collect_removed_uids(
    corpus: &Corpus,
    normalized_targets: &[String],
    scope: &TargetScope,
    prior: Option<&PriorState>,
) -> BTreeSet<String> {
    let mut removed = scope.deleted_uids.clone();
    let Some(prior) = prior else {
        return removed;
    };
    for (uid, old_path) in &prior.uids {
        if !corpus.uids.contains_key(uid)
            && (scope.deleted_paths.contains(old_path)
                || normalized_targets
                    .iter()
                    .any(|target| inside(old_path, target)))
        {
            removed.insert(uid.clone());
        }
    }
    removed
}

fn collect_targeted_classes(
    corpus: &Corpus,
    normalized_targets: &[String],
    deleted_paths: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut classes = BTreeSet::new();
    for source in corpus.sources.iter().chain(&corpus.excluded_sources) {
        let targeted = normalized_targets
            .iter()
            .any(|target| inside(&source.path, target));
        if targeted && let Some(name) = &source.class_name {
            classes.insert(name.clone());
        }
        if source.path == "project.godot" {
            collect_autoload_classes(source, normalized_targets, deleted_paths, &mut classes);
        }
    }
    for deleted in deleted_paths {
        if let Some(stem) = deleted
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".gd"))
        {
            classes.insert(pascal_case(stem));
        }
    }
    classes
}

fn collect_autoload_classes(
    source: &Source,
    normalized_targets: &[String],
    deleted_paths: &BTreeSet<String>,
    classes: &mut BTreeSet<String>,
) {
    for reference in &source.references {
        let Some(name) = reference.item.strip_prefix("autoload:") else {
            continue;
        };
        let Some(path) = reference.target.strip_prefix("res://") else {
            continue;
        };
        if deleted_paths.contains(path)
            || normalized_targets.iter().any(|target| inside(path, target))
        {
            classes.insert(name.to_owned());
        }
    }
}

fn collect_incoming_dependents<'a>(
    project: &Project,
    corpus: &'a Corpus,
    normalized_targets: &[String],
    deleted_paths: &BTreeSet<String>,
    removed_uids: &BTreeSet<String>,
    targeted_classes: &BTreeSet<String>,
) -> BTreeSet<&'a str> {
    let bases = BaseIndex::build(corpus);
    let matches_target = |candidate: &str| {
        deleted_paths.contains(candidate)
            || normalized_targets
                .iter()
                .any(|target| inside(candidate, target) || inside(target, candidate))
    };
    let mut dependents = BTreeSet::new();
    for source in &corpus.sources {
        if source_depends_on(
            project,
            corpus,
            source,
            &bases,
            removed_uids,
            targeted_classes,
            &matches_target,
        ) {
            dependents.insert(source.path.as_str());
        }
    }
    dependents
}

fn source_depends_on(
    project: &Project,
    corpus: &Corpus,
    source: &Source,
    bases: &BaseIndex<'_>,
    removed_uids: &BTreeSet<String>,
    targeted_classes: &BTreeSet<String>,
    matches_target: &impl Fn(&str) -> bool,
) -> bool {
    let base_dir = parent(&source.path);
    for reference in &source.references {
        if reference_hits(
            project,
            corpus,
            source,
            &reference.target,
            &reference.item,
            reference.dynamic,
            removed_uids,
            matches_target,
        ) {
            return true;
        }
    }
    for (_, raw) in &source.io_references {
        if raw_target_hits(corpus, base_dir, raw, removed_uids, matches_target) {
            return true;
        }
    }
    for (_, uid, saved) in &source.ext_resources {
        if uid
            .as_deref()
            .is_some_and(|id| raw_target_hits(corpus, base_dir, id, removed_uids, matches_target))
            || saved.as_deref().is_some_and(|path| {
                raw_target_hits(corpus, base_dir, path, removed_uids, matches_target)
            })
        {
            return true;
        }
    }
    if source
        .class_uses
        .iter()
        .any(|(name, _, _)| targeted_classes.contains(name))
    {
        return true;
    }
    ancestry_hits(
        corpus,
        source,
        bases,
        removed_uids,
        targeted_classes,
        matches_target,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal graph predicate threads resolved corpus tables without allocating an intermediate struct"
)]
fn reference_hits(
    project: &Project,
    corpus: &Corpus,
    source: &Source,
    raw: &str,
    item: &str,
    dynamic: bool,
    removed_uids: &BTreeSet<String>,
    matches_target: &impl Fn(&str) -> bool,
) -> bool {
    if dynamic {
        return project
            .settings
            .dynamic_loads
            .iter()
            .find(|entry| entry.path == source.path && entry.item == item)
            .is_some_and(|decl| {
                decl.roots
                    .iter()
                    .filter_map(|root| root.strip_prefix("res://"))
                    .any(|root| matches_target(root.trim_end_matches('/')))
            });
    }
    raw_target_hits(
        corpus,
        parent(&source.path),
        raw,
        removed_uids,
        matches_target,
    )
}

fn raw_target_hits(
    corpus: &Corpus,
    base_dir: &str,
    raw: &str,
    removed_uids: &BTreeSet<String>,
    matches_target: &impl Fn(&str) -> bool,
) -> bool {
    if raw.starts_with("uid://") && removed_uids.contains(raw) {
        return true;
    }
    if let Some(resolved) = resolve(&corpus.uids, base_dir, raw) {
        return matches_target(resolved.trim_end_matches('/'));
    }
    if let Some(stripped) = raw.strip_prefix("res://") {
        let clean = stripped
            .split("::")
            .next()
            .unwrap_or(stripped)
            .trim_end_matches('/');
        return matches_target(clean);
    }
    false
}

fn ancestry_hits(
    corpus: &Corpus,
    source: &Source,
    bases: &BaseIndex<'_>,
    removed_uids: &BTreeSet<String>,
    targeted_classes: &BTreeSet<String>,
    matches_target: &impl Fn(&str) -> bool,
) -> bool {
    let mut current = source.base.as_deref().unwrap_or("").to_owned();
    let mut visited = BTreeSet::new();
    while !current.is_empty() && visited.insert(current.clone()) {
        let trimmed = current.trim_matches(['\'', '"']);
        if targeted_classes.contains(trimmed)
            || raw_target_hits(
                corpus,
                parent(&source.path),
                trimmed,
                removed_uids,
                matches_target,
            )
        {
            return true;
        }
        let Some(next) = bases.parent(&current) else {
            break;
        };
        current = next.to_owned();
    }
    false
}

fn collect_former_outgoing(
    corpus: &Corpus,
    normalized_targets: &[String],
    scope: &TargetScope,
    prior: Option<&PriorState>,
) -> BTreeSet<String> {
    let mut former = BTreeSet::new();
    let Some(prior) = prior else {
        return former;
    };
    let mut classes = std::collections::BTreeMap::new();
    for source in corpus.sources.iter().chain(&corpus.excluded_sources) {
        if let Some(name) = &source.class_name {
            classes.insert(name.as_str(), source.path.as_str());
        }
        if source.path == "project.godot" {
            insert_autoload_paths(source, &mut classes);
        }
    }
    for (old_source, targets) in &prior.outgoing_paths {
        let in_scope = scope.deleted_paths.contains(old_source)
            || normalized_targets
                .iter()
                .any(|target| inside(old_source, target));
        if !in_scope {
            continue;
        }
        for hint in targets {
            if let Some(&class_path) = classes.get(hint.as_str()) {
                former.insert(class_path.to_owned());
            } else {
                former.insert(hint.clone());
            }
        }
    }
    former
}

fn insert_autoload_paths<'a>(
    source: &'a Source,
    classes: &mut std::collections::BTreeMap<&'a str, &'a str>,
) {
    for reference in &source.references {
        if let Some(name) = reference.item.strip_prefix("autoload:")
            && let Some(path) = reference.target.strip_prefix("res://")
        {
            classes.insert(name, path);
        }
    }
}
