use super::{
    dependencies::check_dependencies,
    dependency_graph::ImpactedScope,
    document_content::GitBaseline,
    roles::check_roles_all,
    sources::{ScriptTrees, parse_corpus_scripts, parsed_corpus_for},
};
use crate::{
    features::{
        cache::{
            helpers::policy::compute_architecture_digest,
            models::{CacheSession, CachedArchitectureSnapshot, EffectPatches},
        },
        configuration::{
            helpers::{inside, target_paths},
            models::Project,
        },
    },
    shared::{
        helpers::issue,
        models::{ArchitectureReport, AssetCoverageGap, Corpus, Diagnostic, Outcome, TargetScope},
    },
};
use std::collections::{BTreeMap, BTreeSet};

const EMPTY_DIRECTORY_RULE: &str = "architecture/empty-directory";

pub fn analyze_project(project: &Project, targets: &[String]) -> Outcome<ArchitectureReport> {
    let (corpus, trees) = parsed_corpus_for(project, false)?;
    let scope = TargetScope::from_paths(targets);
    analyze_parsed_corpus(project, &corpus, &trees, &scope, None, None)
}

pub fn analyze_corpus(
    project: &Project,
    corpus: &Corpus,
    targets: &[String],
) -> Outcome<ArchitectureReport> {
    let trees = parse_corpus_scripts(corpus)?;
    let scope = TargetScope::from_paths(targets);
    analyze_parsed_corpus(project, corpus, &trees, &scope, None, None)
}

pub(crate) fn analyze_parsed_corpus(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    target_scope: &TargetScope,
    doc_baseline: Option<&mut GitBaseline>,
    mut cache: Option<&mut CacheSession>,
) -> Outcome<ArchitectureReport> {
    let targets = target_paths(project, &target_scope.paths)?;
    let arch_digest = if doc_baseline.is_none() {
        cache.as_deref().and_then(|session| {
            compute_architecture_digest(project, &corpus.files, &corpus.empty_directories, session)
        })
    } else {
        None
    };
    if let (Some(session), Some(digest)) = (cache.as_deref_mut(), arch_digest.as_deref())
        && let Some(snapshot) = session.architecture_snapshot(digest)
    {
        session.stats.snapshot_hit = true;
        return replay_snapshot(project, corpus, &targets, target_scope, session, snapshot);
    }
    let cache_ref: Option<&CacheSession> = cache.as_deref();
    let ((roles_diags, docs_and_unused), (deps_and_bundles, contracts_and_ids)) = rayon::join(
        || {
            rayon::join(
                || check_roles_and_collisions(project, corpus),
                || {
                    check_docs_and_unused(
                        project,
                        corpus,
                        &targets,
                        &target_scope.deleted_paths,
                        cache_ref,
                    )
                },
            )
        },
        || {
            rayon::join(
                || check_deps_and_bundles(project, corpus),
                || check_contracts_and_identifiers(project, corpus, trees, cache_ref),
            )
        },
    );
    let mut diagnostics = roles_diags?;
    let (document_checks, mut asset_coverage_gaps, unused, broken_doc_targets, doc_diags) =
        docs_and_unused?;
    diagnostics.extend(doc_diags);
    diagnostics.extend(deps_and_bundles?);
    let (contract_id_diags, patches) = contracts_and_ids?;
    diagnostics.extend(contract_id_diags);
    if let Some(session) = cache.as_deref_mut() {
        session.apply_effect_patches(patches);
    }
    super::suppressions::check(project, corpus, trees, &mut diagnostics)?;
    super::bundles::apply_exclusions(project, &mut diagnostics);
    exceptions(project, &mut diagnostics);
    let dependent_documents = document_checks.dependents.clone();
    if doc_baseline.is_none() {
        document_checks.explain(&mut diagnostics, None);
        if let (Some(session), Some(digest)) = (cache.as_deref_mut(), arch_digest) {
            let snapshot = CachedArchitectureSnapshot {
                diagnostics: diagnostics.clone(),
                asset_coverage_gaps: asset_coverage_gaps.clone(),
                unused_assets: unused,
                doc_declarations: super::document_content::declarations_by_living_doc(corpus),
                doc_broken_targets: broken_doc_targets,
            };
            session.store_architecture_snapshot(digest, &snapshot);
        }
        filter_and_finalize(
            project,
            corpus,
            &targets,
            target_scope,
            &dependent_documents,
            cache.as_deref().map(|s| &s.prior),
            diagnostics,
            &mut asset_coverage_gaps,
        )
    } else {
        if !targets.is_empty() || !target_scope.deleted_paths.is_empty() {
            let impacted = ImpactedScope::build(
                project,
                corpus,
                &targets,
                target_scope,
                &dependent_documents,
                cache.as_deref().map(|s| &s.prior),
            );
            diagnostics.retain(|diagnostic| impacted.retains(diagnostic));
        }
        asset_coverage_gaps.retain(|gap| {
            targets.is_empty() || targets.iter().any(|target| inside(&gap.path, target))
        });
        sort_and_dedup(&mut diagnostics);
        apply_levels(project, &mut diagnostics)?;
        document_checks.explain(&mut diagnostics, doc_baseline);
        Ok(build_report(corpus, diagnostics, asset_coverage_gaps))
    }
}

fn replay_snapshot(
    project: &Project,
    corpus: &Corpus,
    targets: &[String],
    target_scope: &TargetScope,
    session: &CacheSession,
    mut snapshot: CachedArchitectureSnapshot,
) -> Outcome<ArchitectureReport> {
    let dependent_documents = super::document_content::matching_dependent_docs(
        project,
        &snapshot.doc_declarations,
        &snapshot.doc_broken_targets,
        targets,
        &target_scope.deleted_paths,
    );
    filter_and_finalize(
        project,
        corpus,
        targets,
        target_scope,
        &dependent_documents,
        Some(&session.prior),
        snapshot.diagnostics,
        &mut snapshot.asset_coverage_gaps,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal report finalizer applies target scoping, rule levels, and gap filtering together"
)]
fn filter_and_finalize(
    project: &Project,
    corpus: &Corpus,
    targets: &[String],
    target_scope: &TargetScope,
    dependent_documents: &BTreeSet<String>,
    prior: Option<&crate::features::cache::models::PriorState>,
    mut diagnostics: Vec<Diagnostic>,
    asset_coverage_gaps: &mut Vec<AssetCoverageGap>,
) -> Outcome<ArchitectureReport> {
    if !targets.is_empty() || !target_scope.deleted_paths.is_empty() {
        let impacted = ImpactedScope::build(
            project,
            corpus,
            targets,
            target_scope,
            dependent_documents,
            prior,
        );
        diagnostics.retain(|diagnostic| impacted.retains(diagnostic));
    }
    asset_coverage_gaps
        .retain(|gap| targets.is_empty() || targets.iter().any(|target| inside(&gap.path, target)));
    sort_and_dedup(&mut diagnostics);
    apply_levels(project, &mut diagnostics)?;
    Ok(build_report(
        corpus,
        diagnostics,
        std::mem::take(asset_coverage_gaps),
    ))
}

fn sort_and_dedup(diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.sort_by(|left, right| {
        (&left.path, left.line, left.column, &left.rule, &left.item).cmp(&(
            &right.path,
            right.line,
            right.column,
            &right.rule,
            &right.item,
        ))
    });
    diagnostics.dedup_by(|right, left| {
        left.path == right.path
            && left.line == right.line
            && left.column == right.column
            && left.rule == right.rule
            && left.item == right.item
            && left.actual == right.actual
    });
}

fn build_report(
    corpus: &Corpus,
    diagnostics: Vec<Diagnostic>,
    asset_coverage_gaps: Vec<AssetCoverageGap>,
) -> ArchitectureReport {
    let mut counts = BTreeMap::new();
    for diagnostic in &diagnostics {
        *counts.entry(diagnostic.rule.clone()).or_insert(0) += 1;
    }
    ArchitectureReport {
        version: 1,
        mode: "complete",
        scanned_files: corpus.sources.len() + corpus.documents.len(),
        violating_files: diagnostics
            .iter()
            .map(|diagnostic| &diagnostic.path)
            .collect::<BTreeSet<_>>()
            .len(),
        errors: diagnostics
            .iter()
            .filter(|item| item.severity == "error")
            .count(),
        warnings: diagnostics
            .iter()
            .filter(|item| item.severity == "warning")
            .count(),
        counts,
        diagnostics,
        asset_coverage_gaps,
    }
}

fn check_roles_and_collisions(project: &Project, corpus: &Corpus) -> Outcome<Vec<Diagnostic>> {
    let mut diagnostics = check_roles_all(project, corpus)?;
    super::file_roles::check_collisions(corpus, &mut diagnostics);
    Ok(diagnostics)
}

type DocsAndUnused<'a> = (
    super::document_content::DocChecks<'a>,
    Vec<AssetCoverageGap>,
    BTreeSet<String>,
    Vec<(String, String)>,
    Vec<Diagnostic>,
);

fn check_docs_and_unused<'a>(
    project: &'a Project,
    corpus: &'a Corpus,
    targets: &[String],
    deleted_paths: &BTreeSet<String>,
    cache: Option<&CacheSession>,
) -> Outcome<DocsAndUnused<'a>> {
    let (docs_result, unused_result) = rayon::join(
        || -> Outcome<_> {
            let mut diagnostics = Vec::new();
            super::documents::check(corpus, &mut diagnostics)?;
            let checks = super::document_content::check(
                project,
                corpus,
                targets,
                deleted_paths,
                cache,
                &mut diagnostics,
            )?;
            Ok((checks, diagnostics))
        },
        || -> Outcome<_> {
            let mut diagnostics = Vec::new();
            let (unused, gaps) =
                crate::features::unused::unused_assets(project, corpus, cache, &mut diagnostics)?;
            Ok((unused, gaps, diagnostics))
        },
    );
    let (mut document_checks, mut diagnostics) = docs_result?;
    let (unused, asset_coverage_gaps, unused_diags) = unused_result?;
    diagnostics.extend(unused_diags);
    let broken_targets = super::document_content::references::check(
        project,
        corpus,
        &unused,
        targets,
        deleted_paths,
        &mut document_checks.dependents,
        &mut diagnostics,
    )?;
    Ok((
        document_checks,
        asset_coverage_gaps,
        unused,
        broken_targets,
        diagnostics,
    ))
}

fn check_deps_and_bundles(project: &Project, corpus: &Corpus) -> Outcome<Vec<Diagnostic>> {
    let (dep_diags, bundle_diags) = rayon::join(
        || -> Outcome<Vec<Diagnostic>> {
            let mut diagnostics = Vec::new();
            let edges = check_dependencies(project, corpus, &mut diagnostics);
            super::feature_contracts::check(project, corpus, &edges, &mut diagnostics)?;
            Ok(diagnostics)
        },
        || -> Outcome<Vec<Diagnostic>> {
            let mut diagnostics = Vec::new();
            conflicts(project, corpus, &mut diagnostics)?;
            super::bundles::check(project, corpus, &mut diagnostics)?;
            check_empty_directories(project, corpus, &mut diagnostics);
            Ok(diagnostics)
        },
    );
    let mut diagnostics = dep_diags?;
    diagnostics.extend(bundle_diags?);
    Ok(diagnostics)
}

fn check_contracts_and_identifiers(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cache: Option<&CacheSession>,
) -> Outcome<(Vec<Diagnostic>, EffectPatches)> {
    let cached_files = cache.map(|session| &session.files);
    let (contract_diags, identifier_res) = rayon::join(
        || -> Outcome<Vec<Diagnostic>> {
            let mut diagnostics = Vec::new();
            super::contracts::check_contracts(
                project,
                corpus,
                trees,
                cached_files,
                &mut diagnostics,
            )?;
            Ok(diagnostics)
        },
        || -> Outcome<(Vec<Diagnostic>, EffectPatches)> {
            let mut diagnostics = Vec::new();
            let patches =
                super::identifiers::check(project, corpus, trees, cache, &mut diagnostics)?;
            Ok((diagnostics, patches))
        },
    );
    let mut diagnostics = contract_diags?;
    let (id_diags, mut patches) = identifier_res?;
    diagnostics.extend(id_diags);
    let (stub_sig, _) = super::identifiers::signatures_for_corpus(project, corpus, cache);
    patches.accessibility = super::accessibility::check(
        project,
        corpus,
        trees,
        cache,
        stub_sig.as_deref(),
        &mut diagnostics,
    )?;
    super::accessibility::contrast::check(project, corpus, trees, cache, &mut diagnostics)?;
    super::accessibility::focus_and_touch::check(project, corpus, trees, cache, &mut diagnostics)?;
    super::ui::check(project, corpus, trees, cache, &mut diagnostics)?;
    Ok((diagnostics, patches))
}

fn apply_levels(project: &Project, diagnostics: &mut Vec<Diagnostic>) -> Outcome<()> {
    for diagnostic in diagnostics.iter() {
        if crate::features::configuration::rules::lookup(&diagnostic.rule)?.is_none() {
            return Err(format!("Unregistered diagnostic rule: {}", diagnostic.rule).into());
        }
    }
    diagnostics.retain_mut(|diagnostic| {
        let default = crate::features::configuration::rules::lookup(&diagnostic.rule)
            .ok()
            .flatten()
            .map_or("error", |definition| definition.default.as_str());
        let level = crate::features::configuration::rules::level(
            &project.settings.rules,
            &project.settings.overrides,
            &diagnostic.rule,
            &diagnostic.path,
            default,
        );
        diagnostic.severity = if level == "warn" { "warning" } else { "error" }.into();
        level != "off"
    });
    Ok(())
}

fn check_empty_directories(project: &Project, corpus: &Corpus, diagnostics: &mut Vec<Diagnostic>) {
    let settings = &project.settings;
    for path in &corpus.empty_directories {
        if settings
            .source_roots
            .iter()
            .chain(&settings.plugin_roots)
            .chain(&settings.tooling_roots)
            .any(|root| inside(path, root))
            && !settings
                .excluded
                .iter()
                .any(|entry| inside(path, &entry.path))
        {
            diagnostics.push(issue(
                path,
                1,
                1,
                EMPTY_DIRECTORY_RULE,
                "<directory>",
                "Empty directory",
                "Remove this empty directory, or add an exact exception explaining its planned use.",
            ));
        }
    }
}

fn conflicts(project: &Project, corpus: &Corpus, diagnostics: &mut Vec<Diagnostic>) -> Outcome<()> {
    let roles = crate::shared::helpers::registry()?;
    for source in &corpus.sources {
        if super::bundles::enabled(project, source) {
            continue;
        }
        let Some(stem) = source.path.strip_suffix(".gd") else {
            continue;
        };
        for plural in roles
            .iter()
            .map(|role| role.1.as_str())
            .chain(std::iter::once("helpers"))
        {
            if !stem.ends_with(&format!("_{plural}"))
                || source.testing
                || !stem
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| parent == source.owner)
            {
                continue;
            }
            let directory = format!("{}/{plural}", source.owner);
            if corpus.paths.contains(&directory) {
                diagnostics.push(issue(
                    &source.path,
                    1,
                    1,
                    "architecture/role-layout-conflict",
                    "<script>",
                    &directory,
                    "Collection file XOR role directory",
                ));
            }
        }
    }
    Ok(())
}

fn exceptions(project: &Project, diagnostics: &mut Vec<Diagnostic>) {
    for exception in &project.settings.exceptions {
        let count = diagnostics.len();
        diagnostics.retain(|diagnostic| {
            !(diagnostic.path == exception.path
                && diagnostic.rule == exception.rule
                && diagnostic.item == exception.item)
        });
        if count == diagnostics.len() {
            diagnostics.push(issue(
                &exception.path,
                1,
                1,
                "architecture/exception-stale",
                &exception.item,
                &exception.rule,
                "Remove unused exact exception",
            ));
        }
    }
}
