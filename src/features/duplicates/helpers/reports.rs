use super::{
    super::mutators::apply_duplicate_exceptions,
    matches::{candidates, code_lines},
};
use crate::{
    features::{
        architecture::helpers::corpus,
        cache::{
            helpers::policy::sha256_hex,
            models::{CacheSession, CachedDuplicateMatch, CachedDuplicateSnapshot},
        },
        configuration::{
            helpers::{inside, target_paths},
            models::{DuplicateSettings, Project},
        },
        duplicates::models::{
            Category, DuplicateReport, Finding, Guidance, Match, Occurrence, Position, Summary,
            SuppressedFinding, WarningCounts,
        },
    },
    shared::models::{Corpus, Function, Outcome, Source, Token},
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub fn analyze_duplicates(project: &Project, targets: &[String]) -> Outcome<DuplicateReport> {
    if !project.settings.duplicates.enabled {
        return Err("Duplicate detection is disabled".into());
    }
    let corpus = corpus(project)?;
    analyze_duplicate_corpus(project, &corpus, targets, None)
}

pub(crate) fn analyze_duplicate_corpus(
    project: &Project,
    corpus: &Corpus,
    targets: &[String],
    cache: Option<&mut CacheSession>,
) -> Outcome<DuplicateReport> {
    if corpus
        .sources
        .iter()
        .any(|source| !source.diagnostics.is_empty())
    {
        return Err("Cannot analyze duplicates in malformed or unsupported GDScript".into());
    }
    let targets = target_paths(project, targets)?;
    let mut unit_lookup = HashMap::<(&str, usize), usize>::new();
    let mut unit_coords = Vec::<(&str, usize)>::new();
    let mut units = Vec::new();
    for source in &corpus.sources {
        for (fn_idx, function) in source.functions.iter().enumerate() {
            let unit_idx = units.len();
            unit_lookup.insert((source.path.as_str(), fn_idx), unit_idx);
            unit_coords.push((source.path.as_str(), fn_idx));
            units.push((source, function));
        }
    }
    let settings = &project.settings.duplicates;
    let raw_matches = resolve_matches(
        project,
        corpus,
        &units,
        &unit_lookup,
        &unit_coords,
        &targets,
        cache,
    )?;
    let mut findings = Vec::new();
    for candidate in raw_matches {
        let (left, right) = (units[candidate.left], units[candidate.right]);
        let (left_tokens, right_tokens) = if candidate.kind == "similar" {
            (left.1.tokens.as_slice(), right.1.tokens.as_slice())
        } else {
            (
                &left.1.tokens[candidate.left_start..candidate.left_start + candidate.length],
                &right.1.tokens[candidate.right_start..candidate.right_start + candidate.length],
            )
        };
        let occurrences = vec![
            occurrence(left, left_tokens)?,
            occurrence(right, right_tokens)?,
        ];
        let error = candidate.kind == "exact"
            && occurrences.iter().all(|occurrence| {
                occurrence.tokens >= settings.error_tokens
                    && occurrence.code_lines >= settings.error_lines
            });
        findings.push(Finding {
            category: occurrences[0].category.min(occurrences[1].category),
            rule: format!("duplicates/{}", candidate.kind),
            kind: candidate.kind.into(),
            severity: if error { "error" } else { "warning" }.into(),
            similarity: candidate.similarity,
            occurrences,
            guidance: guidance(left, right),
        });
    }
    findings.sort_by(|a, b| {
        (
            &a.occurrences[0].path,
            a.occurrences[0].start.offset,
            &a.occurrences[1].path,
            a.occurrences[1].start.offset,
            &a.kind,
        )
            .cmp(&(
                &b.occurrences[0].path,
                b.occurrences[0].start.offset,
                &b.occurrences[1].path,
                b.occurrences[1].start.offset,
                &b.kind,
            ))
    });
    apply_levels(project, &mut findings);
    findings = redundant(findings);
    // Validate exceptions against the full corpus, even for targeted invocations.
    let mut suppressed = apply_duplicate_exceptions(project, &units, &mut findings)?;
    findings.retain(|finding| selected(finding, &targets));
    suppressed.retain(|entry| selected(&entry.finding, &targets));
    Ok(report(corpus, settings, units.len(), findings, suppressed))
}

fn report(
    corpus: &Corpus,
    settings: &DuplicateSettings,
    units: usize,
    findings: Vec<Finding>,
    suppressed: Vec<SuppressedFinding>,
) -> DuplicateReport {
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == "error")
        .count();
    let warnings = findings.len() - errors;
    let mut warnings_by_category = WarningCounts::default();
    for finding in findings
        .iter()
        .filter(|finding| finding.severity == "warning")
    {
        warnings_by_category.add(finding.category);
    }
    DuplicateReport {
        version: 1,
        engine: "gdscript-tree-sitter-6.1.0",
        thresholds: settings.clone(),
        summary: Summary {
            scanned_files: corpus
                .sources
                .iter()
                .filter(|source| source.path.ends_with(".gd"))
                .count(),
            analyzed_units: units,
            errors,
            warnings,
            warnings_by_category,
            suppressed: suppressed.len(),
        },
        diagnostics: findings,
        suppressed,
    }
}

fn occurrence(unit: (&Source, &Function), tokens: &[Token]) -> Outcome<Occurrence> {
    let first = tokens.first().ok_or("Empty duplicate occurrence")?;
    let last = tokens.last().ok_or("Empty duplicate occurrence")?;
    let end_column = if let Some((_, tail)) = last.text.rsplit_once('\n') {
        tail.chars().count() + 1
    } else {
        last.column + last.text.chars().count()
    };
    Ok(Occurrence {
        category: Category::from_path(&unit.0.path),
        fingerprint: unit.1.fingerprint.clone(),
        path: unit.0.path.clone(),
        item: unit.1.name.clone(),
        start: Position {
            line: first.line,
            column: first.column,
            offset: first.start,
        },
        end: Position {
            line: last.end_line,
            column: end_column,
            offset: last.end,
        },
        tokens: tokens.len(),
        code_lines: code_lines(tokens),
    })
}

fn resolve_matches(
    project: &Project,
    corpus: &Corpus,
    units: &[(&Source, &Function)],
    unit_lookup: &HashMap<(&str, usize), usize>,
    unit_coords: &[(&str, usize)],
    targets: &[String],
    cache: Option<&mut CacheSession>,
) -> Outcome<Vec<Match>> {
    let settings = &project.settings.duplicates;
    let Some(session) = cache else {
        return Ok(candidates(
            units,
            settings,
            targets,
            &project.settings.duplicate_exceptions,
        ));
    };
    let settings_hash = sha256_hex(&serde_json::to_vec(settings)?);
    let mut current_hashes = BTreeMap::new();
    for source in corpus.sources.iter().filter(|s| s.path.ends_with(".gd")) {
        if let Some(row) = session.files.get(&source.path) {
            current_hashes.insert(source.path.clone(), row.sha256.clone());
        } else {
            return Ok(candidates(
                units,
                settings,
                targets,
                &project.settings.duplicate_exceptions,
            ));
        }
    }
    if let Some(snapshot) = session.duplicate_snapshot(&settings_hash) {
        let changed: BTreeSet<String> = current_hashes
            .iter()
            .filter(|(path, sha)| snapshot.file_hashes.get(*path) != Some(*sha))
            .map(|(path, _)| path.clone())
            .collect();
        if changed.is_empty() && snapshot.file_hashes.len() == current_hashes.len() {
            return Ok(decode_snapshot_matches(&snapshot.matches, unit_lookup));
        }
        if targets.is_empty() && changed.len() * 2 < current_hashes.len() {
            let mut combined = retain_unchanged_matches(&snapshot.matches, &changed, unit_lookup);
            let changed_vec: Vec<String> = changed.into_iter().collect();
            combined.extend(candidates(units, settings, &changed_vec, &[]));
            save_duplicate_snapshot(
                session,
                settings_hash,
                current_hashes,
                &combined,
                unit_coords,
            );
            return Ok(combined);
        }
    }
    if !targets.is_empty() {
        return Ok(candidates(
            units,
            settings,
            targets,
            &project.settings.duplicate_exceptions,
        ));
    }
    let full = candidates(units, settings, &[], &[]);
    save_duplicate_snapshot(session, settings_hash, current_hashes, &full, unit_coords);
    Ok(full)
}

fn decode_snapshot_matches(
    saved: &[CachedDuplicateMatch],
    unit_lookup: &HashMap<(&str, usize), usize>,
) -> Vec<Match> {
    saved
        .iter()
        .filter_map(|item| to_runtime_match(item, unit_lookup))
        .collect()
}

fn retain_unchanged_matches(
    saved: &[CachedDuplicateMatch],
    changed: &BTreeSet<String>,
    unit_lookup: &HashMap<(&str, usize), usize>,
) -> Vec<Match> {
    saved
        .iter()
        .filter(|item| !changed.contains(&item.left_path) && !changed.contains(&item.right_path))
        .filter_map(|item| to_runtime_match(item, unit_lookup))
        .collect()
}

fn to_runtime_match(
    item: &CachedDuplicateMatch,
    unit_lookup: &HashMap<(&str, usize), usize>,
) -> Option<Match> {
    let &left = unit_lookup.get(&(item.left_path.as_str(), item.left_fn))?;
    let &right = unit_lookup.get(&(item.right_path.as_str(), item.right_fn))?;
    let kind = match item.kind.as_str() {
        "exact" => "exact",
        "renamed" => "renamed",
        "similar" => "similar",
        _ => return None,
    };
    Some(Match {
        left,
        right,
        left_start: item.left_start,
        right_start: item.right_start,
        length: item.length,
        kind,
        similarity: item.similarity_bits.map(f64::from_bits),
    })
}

fn save_duplicate_snapshot(
    session: &mut CacheSession,
    settings_hash: String,
    file_hashes: BTreeMap<String, String>,
    matches: &[Match],
    unit_coords: &[(&str, usize)],
) {
    let encoded = matches
        .iter()
        .map(|found| {
            let (left_path, left_fn) = unit_coords[found.left];
            let (right_path, right_fn) = unit_coords[found.right];
            CachedDuplicateMatch {
                left_path: left_path.to_owned(),
                left_fn,
                right_path: right_path.to_owned(),
                right_fn,
                left_start: found.left_start,
                right_start: found.right_start,
                length: found.length,
                kind: found.kind.to_owned(),
                similarity_bits: found.similarity.map(f64::to_bits),
            }
        })
        .collect();
    let snapshot = CachedDuplicateSnapshot {
        settings_hash: settings_hash.clone(),
        file_hashes,
        matches: encoded,
    };
    session.store_duplicate_snapshot(settings_hash, &snapshot);
}

fn selected(finding: &Finding, targets: &[String]) -> bool {
    targets.is_empty()
        || finding
            .occurrences
            .iter()
            .any(|o| targets.iter().any(|target| inside(&o.path, target)))
}

fn guidance(left: (&Source, &Function), right: (&Source, &Function)) -> Guidance {
    let blockers: BTreeSet<_> = left
        .1
        .blockers
        .iter()
        .chain(&right.1.blockers)
        .cloned()
        .collect();
    let (kind, destination, message) = if !blockers.is_empty() {
        (
            "review",
            None,
            "Inspect state, captures and runtime dependencies before extracting",
        )
    } else if left.0.path == right.0.path {
        (
            "private",
            Some(left.0.path.clone()),
            "Prefer a private helper in this script",
        )
    } else if left.0.owner == right.0.owner {
        (
            "owner",
            Some(left.0.owner.clone()),
            "Keep reusable domain logic within this owner",
        )
    } else {
        (
            "shared",
            None,
            "Use shared only for neutral logic; otherwise retain the domain owner",
        )
    };
    Guidance {
        kind: kind.into(),
        destination,
        message: message.into(),
        blockers: blockers.into_iter().collect(),
    }
}

fn redundant(findings: Vec<Finding>) -> Vec<Finding> {
    let mut pairs = HashMap::<(&str, &str), Vec<usize>>::new();
    for (index, finding) in findings.iter().enumerate() {
        pairs.entry(file_pair(finding)).or_default().push(index);
    }
    let keep = findings
        .iter()
        .enumerate()
        .map(|(index, finding)| {
            !pairs[&file_pair(finding)]
                .iter()
                .any(|&other| index != other && subsumes(&findings[other], finding, other < index))
        })
        .collect::<Vec<_>>();
    findings
        .into_iter()
        .zip(keep)
        .filter_map(|(finding, keep)| keep.then_some(finding))
        .collect()
}

fn file_pair(finding: &Finding) -> (&str, &str) {
    (&finding.occurrences[0].path, &finding.occurrences[1].path)
}

fn subsumes(outer: &Finding, inner: &Finding, earlier: bool) -> bool {
    if inner.severity == "error" && outer.severity != "error" {
        return false;
    }
    let mut strict = false;
    for (a, b) in outer.occurrences.iter().zip(&inner.occurrences) {
        if a.start.offset > b.start.offset || a.end.offset < b.end.offset {
            return false;
        }
        strict |= a.start.offset < b.start.offset || a.end.offset > b.end.offset;
    }
    strict
        || (outer.kind == "exact" && inner.kind != "exact")
        || (outer.kind == inner.kind && earlier)
}

fn apply_levels(project: &Project, findings: &mut Vec<Finding>) {
    findings.retain_mut(|finding| {
        let default = if finding.severity == "error" {
            "error"
        } else {
            "warn"
        };
        finding.occurrences.retain(|item| {
            crate::features::configuration::rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                &finding.rule,
                &item.path,
                default,
            ) != "off"
        });
        let error = finding.occurrences.iter().any(|item| {
            crate::features::configuration::rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                &finding.rule,
                &item.path,
                default,
            ) == "error"
        });
        finding.severity = if error { "error" } else { "warning" }.into();
        finding.occurrences.len() > 1
    });
}
