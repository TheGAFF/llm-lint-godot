use crate::{
    features::configuration::{
        helpers::{
            feature_contracts::{FEATURE_CONTRACT, requires_manifest},
            inside,
            rules::matches,
        },
        models::Project,
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use toml_edit::{Array, Document, Item, Value};

const MANIFEST_SUFFIX: &str = ".feature.toml";

pub(super) struct DeclaredDependency {
    pub raw: String,
    pub line: usize,
}

pub(super) struct FeatureContract {
    pub owner: String,
    pub name: String,
    pub expected_manifest_path: String,
    pub has_manifest: bool,
    pub declared_depends_on: BTreeMap<String, DeclaredDependency>,
    pub public_patterns: Vec<String>,
}

impl FeatureContract {
    pub(super) fn allows_public(&self, target_path: &str) -> bool {
        let Some(relative) = target_path
            .strip_prefix(&self.owner)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            return false;
        };
        self.public_patterns
            .iter()
            .any(|pattern| matches(pattern, relative))
    }

    pub(super) fn diagnostic_path(&self) -> &str {
        if self.has_manifest {
            &self.expected_manifest_path
        } else {
            &self.owner
        }
    }
}

pub(super) struct FeatureCatalog {
    pub features: BTreeMap<String, FeatureContract>,
    name_to_owners: BTreeMap<String, Vec<String>>,
}

impl FeatureCatalog {
    pub(super) fn display_name<'a>(&'a self, owner: &'a str) -> &'a str {
        let Some(feature) = self.features.get(owner) else {
            return owner;
        };
        if self
            .name_to_owners
            .get(&feature.name)
            .is_some_and(|owners| owners.len() == 1)
        {
            &feature.name
        } else {
            owner
        }
    }
}

pub(super) fn is_manifest_candidate(project: &Project, path: &str) -> bool {
    let filename = path.rsplit('/').next().unwrap_or(path);
    if !(filename.ends_with(MANIFEST_SUFFIX) || filename == "feature.toml") {
        return false;
    }
    let in_authored = project
        .settings
        .source_roots
        .iter()
        .chain(&project.settings.plugin_roots)
        .chain(&project.settings.tooling_roots)
        .any(|root| inside(path, root));
    let excluded = project
        .settings
        .excluded
        .iter()
        .any(|entry| inside(path, &entry.path));
    in_authored && !excluded
}

pub(super) fn manifest_owner(project: &Project, path: &str) -> Option<String> {
    let filename = path.rsplit('/').next().unwrap_or(path);
    if !(filename.ends_with(MANIFEST_SUFFIX) || filename == "feature.toml") {
        return None;
    }
    for root in &project.settings.source_roots {
        let Some(local) = path.strip_prefix(&format!("{root}/features/")) else {
            continue;
        };
        if let Some((name, _)) = local.split_once('/')
            && !name.is_empty()
        {
            return Some(format!("{root}/features/{name}"));
        }
    }
    None
}

pub(super) fn load_catalog(
    project: &Project,
    corpus: &Corpus,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<FeatureCatalog> {
    let mut features = discover_features(project, corpus);
    let mut name_to_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (owner, feature) in &features {
        name_to_owners
            .entry(feature.name.clone())
            .or_default()
            .push(owner.clone());
    }
    let valid_manifests = collect_and_check_manifest_paths(project, corpus, &features, diagnostics);
    let feature_files = collect_feature_files(corpus, &features);
    for (owner, manifest_path) in valid_manifests {
        let text = fs::read_to_string(project.root.join(&manifest_path))?;
        let Some(contract) = features.get_mut(&owner) else {
            continue;
        };
        contract.has_manifest = true;
        parse_and_validate_manifest(
            contract,
            &text,
            &name_to_owners,
            feature_files.get(&owner),
            diagnostics,
        );
    }
    for feature in features.values() {
        if !feature.has_manifest
            && requires_manifest(
                &project.settings.rules,
                &project.settings.overrides,
                &feature.expected_manifest_path,
            )
        {
            diagnostics.push(issue(
                &feature.owner,
                1,
                1,
                FEATURE_CONTRACT,
                "<feature>",
                "Missing feature contract manifest",
                &format!("Create {}", feature.expected_manifest_path),
            ));
        }
    }
    Ok(FeatureCatalog {
        features,
        name_to_owners,
    })
}

fn discover_features(project: &Project, corpus: &Corpus) -> BTreeMap<String, FeatureContract> {
    let mut features = BTreeMap::new();
    for root in &project.settings.source_roots {
        let prefix = format!("{root}/features/");
        for path in corpus
            .paths
            .range(prefix.clone()..)
            .take_while(|path| path.starts_with(&prefix))
        {
            let rest = &path[prefix.len()..];
            if rest.is_empty() || rest.contains('/') || corpus.files.contains(path) {
                continue;
            }
            if project
                .settings
                .excluded
                .iter()
                .any(|entry| inside(path, &entry.path))
            {
                continue;
            }
            let owner = path.clone();
            let expected_manifest_path = format!("{owner}/{rest}{MANIFEST_SUFFIX}");
            features.insert(
                owner.clone(),
                FeatureContract {
                    owner,
                    name: rest.to_owned(),
                    expected_manifest_path,
                    has_manifest: false,
                    declared_depends_on: BTreeMap::new(),
                    public_patterns: Vec::new(),
                },
            );
        }
    }
    features
}

fn collect_and_check_manifest_paths(
    project: &Project,
    corpus: &Corpus,
    features: &BTreeMap<String, FeatureContract>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<(String, String)> {
    let mut valid = Vec::new();
    for path in &corpus.files {
        if !is_manifest_candidate(project, path) {
            continue;
        }
        let matched_owner = features
            .values()
            .find(|feature| feature.expected_manifest_path == *path)
            .map(|feature| feature.owner.clone());
        if let Some(owner) = matched_owner {
            valid.push((owner, path.clone()));
            continue;
        }
        let expected = manifest_owner(project, path)
            .and_then(|owner| features.get(&owner))
            .map_or_else(
                || "<source_root>/features/<name>/<name>.feature.toml".to_owned(),
                |feature| feature.expected_manifest_path.clone(),
            );
        diagnostics.push(issue(
            path,
            1,
            1,
            FEATURE_CONTRACT,
            "<manifest>",
            path,
            &format!("Place and name feature contract as {expected}"),
        ));
    }
    valid
}

fn collect_feature_files(
    corpus: &Corpus,
    features: &BTreeMap<String, FeatureContract>,
) -> BTreeMap<String, Vec<String>> {
    let mut by_feature: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (owner, feature) in features {
        let prefix = format!("{owner}/");
        let files = corpus
            .files
            .range(prefix.clone()..)
            .take_while(|path| path.starts_with(&prefix))
            .filter_map(|path| {
                if *path == feature.expected_manifest_path || is_ignored_public_candidate(path) {
                    return None;
                }
                let rel = &path[prefix.len()..];
                if rel.split('/').any(|seg| seg == "testing") {
                    return None;
                }
                Some(rel.to_owned())
            })
            .collect();
        by_feature.insert(owner.clone(), files);
    }
    by_feature
}

fn is_ignored_public_candidate(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("");
    matches!(ext, "uid" | "import" | "md")
        || path.ends_with(MANIFEST_SUFFIX)
        || path.ends_with("/feature.toml")
}

fn parse_and_validate_manifest(
    contract: &mut FeatureContract,
    text: &str,
    name_to_owners: &BTreeMap<String, Vec<String>>,
    feature_files: Option<&Vec<String>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let doc = match Document::parse(text) {
        Ok(doc) => doc,
        Err(error) => {
            let line = error
                .span()
                .map_or(1, |span| line_at_offset(text, span.start));
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                "<manifest>",
                error.message(),
                "Valid TOML with optional depends_on and public string arrays",
            ));
            return;
        }
    };
    for (key, item) in doc.as_table().iter() {
        let key_line = doc
            .as_table()
            .key(key)
            .and_then(toml_edit::Key::span)
            .map_or(1, |span| line_at_offset(text, span.start));
        match key {
            "depends_on" => {
                validate_depends_on(contract, text, key_line, item, name_to_owners, diagnostics);
            }
            "public" => validate_public(contract, text, key_line, item, feature_files, diagnostics),
            unknown => diagnostics.push(issue(
                &contract.expected_manifest_path,
                key_line,
                1,
                FEATURE_CONTRACT,
                unknown,
                &format!("Unknown field \"{unknown}\""),
                "Only depends_on and public are supported in <feature>.feature.toml",
            )),
        }
    }
}

fn validate_depends_on(
    contract: &mut FeatureContract,
    text: &str,
    key_line: usize,
    item: &Item,
    name_to_owners: &BTreeMap<String, Vec<String>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(array) = item.as_value().and_then(Value::as_array) else {
        diagnostics.push(issue(
            &contract.expected_manifest_path,
            key_line,
            1,
            FEATURE_CONTRACT,
            "depends_on",
            "Expected array of feature names",
            "depends_on = [\"other_feature\"]",
        ));
        return;
    };
    let mut seen_raw = BTreeSet::new();
    for (raw, line) in string_array_entries(
        array,
        text,
        key_line,
        "depends_on",
        &contract.expected_manifest_path,
        diagnostics,
    ) {
        if !seen_raw.insert(raw.clone()) {
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                &raw,
                &format!("Duplicate dependency \"{raw}\""),
                "List each feature dependency once",
            ));
            continue;
        }
        resolve_dependency_entry(contract, &raw, line, name_to_owners, diagnostics);
    }
}

fn resolve_dependency_entry(
    contract: &mut FeatureContract,
    raw: &str,
    line: usize,
    name_to_owners: &BTreeMap<String, Vec<String>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if raw == "shared" || raw == "app" {
        diagnostics.push(issue(
            &contract.expected_manifest_path,
            line,
            1,
            FEATURE_CONTRACT,
            raw,
            &format!("\"{raw}\" cannot be listed in depends_on"),
            "shared is implicitly available and features cannot depend on app",
        ));
        return;
    }
    let resolved = if raw.contains('/') {
        let matches_known = name_to_owners
            .values()
            .flatten()
            .find(|owner| owner.as_str() == raw)
            .cloned();
        matches_known.ok_or_else(|| format!("Unknown feature \"{raw}\""))
    } else {
        match name_to_owners.get(raw).map(Vec::as_slice) {
            Some([single]) => Ok(single.clone()),
            Some(many) if many.len() > 1 => Err(format!(
                "Ambiguous feature name \"{raw}\"; use an exact owner path such as {}",
                many.join(" or ")
            )),
            _ => Err(format!("Unknown feature \"{raw}\"")),
        }
    };
    let target_owner = match resolved {
        Ok(owner) => owner,
        Err(message) => {
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                raw,
                &message,
                "Reference an existing sibling feature under <source_root>/features/<name>",
            ));
            return;
        }
    };
    if target_owner == contract.owner {
        diagnostics.push(issue(
            &contract.expected_manifest_path,
            line,
            1,
            FEATURE_CONTRACT,
            raw,
            &format!("Self-dependency \"{raw}\""),
            "Remove self-reference from depends_on",
        ));
        return;
    }
    if contract.declared_depends_on.contains_key(&target_owner) {
        diagnostics.push(issue(
            &contract.expected_manifest_path,
            line,
            1,
            FEATURE_CONTRACT,
            raw,
            &format!("Duplicate dependency \"{raw}\""),
            "List each feature dependency once",
        ));
        return;
    }
    contract.declared_depends_on.insert(
        target_owner,
        DeclaredDependency {
            raw: raw.to_owned(),
            line,
        },
    );
}

fn validate_public(
    contract: &mut FeatureContract,
    text: &str,
    key_line: usize,
    item: &Item,
    feature_files: Option<&Vec<String>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(array) = item.as_value().and_then(Value::as_array) else {
        diagnostics.push(issue(
            &contract.expected_manifest_path,
            key_line,
            1,
            FEATURE_CONTRACT,
            "public",
            "Expected array of relative file paths or narrow globs",
            "public = [\"services/example_service.gd\"]",
        ));
        return;
    };
    let mut seen = BTreeSet::new();
    for (pattern, line) in string_array_entries(
        array,
        text,
        key_line,
        "public",
        &contract.expected_manifest_path,
        diagnostics,
    ) {
        if !seen.insert(pattern.clone()) {
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                &pattern,
                &format!("Duplicate public entry \"{pattern}\""),
                "List each public path or pattern once",
            ));
            continue;
        }
        if let Some(error) = validate_public_pattern(&pattern) {
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                &pattern,
                error,
                "Use a feature-relative slash path or narrow single-segment glob without ** or testing/",
            ));
            continue;
        }
        let matched =
            feature_files.is_some_and(|files| files.iter().any(|file| matches(&pattern, file)));
        if !matched {
            diagnostics.push(issue(
                &contract.expected_manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                &pattern,
                &format!(
                    "Public entry \"{pattern}\" matches no runtime files in {}",
                    contract.owner
                ),
                "Reference an existing non-testing file or narrow glob inside this feature",
            ));
            continue;
        }
        contract.public_patterns.push(pattern);
    }
}

fn validate_public_pattern(pattern: &str) -> Option<&'static str> {
    if pattern.is_empty()
        || pattern.starts_with('/')
        || pattern.ends_with('/')
        || pattern.contains(['\\', ':'])
    {
        return Some("Invalid feature-relative public path");
    }
    if pattern.contains("**") {
        return Some("Recursive ** wildcards are disallowed in public contracts");
    }
    if pattern
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Some("Public paths cannot contain empty, '.', or '..' segments");
    }
    if pattern.split('/').any(|seg| seg == "testing") {
        return Some("Testing files cannot be exported in public contracts");
    }
    None
}

fn string_array_entries(
    array: &Array,
    text: &str,
    fallback_line: usize,
    field: &str,
    manifest_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<(String, usize)> {
    let mut entries = Vec::new();
    for value in array.iter() {
        let line = value
            .span()
            .map_or(fallback_line, |span| line_at_offset(text, span.start));
        let Some(entry) = value.as_str() else {
            diagnostics.push(issue(
                manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                field,
                "Expected string entry",
                "Use non-empty string values",
            ));
            continue;
        };
        if entry.trim().is_empty() {
            diagnostics.push(issue(
                manifest_path,
                line,
                1,
                FEATURE_CONTRACT,
                field,
                "Empty string entry",
                "Use non-empty string values",
            ));
            continue;
        }
        entries.push((entry.to_owned(), line));
    }
    entries
}

fn line_at_offset(text: &str, offset: usize) -> usize {
    let clamped = offset.min(text.len());
    text[..clamped].bytes().filter(|&b| b == b'\n').count() + 1
}
