use super::super::models::{
    FilterOptions, FilteredReport, OmittedRule, OutputFormat, RuleTally, Severity, UnifiedFinding,
    UnifiedReport,
};
use crate::features::configuration::rules;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn filtered_report<'a>(
    report: &'a UnifiedReport,
    options: &FilterOptions,
    format: OutputFormat,
) -> FilteredReport<'a> {
    let total_errors = count_severity(&report.findings, Severity::Error);
    let total_warnings = report.findings.len() - total_errors;
    let matched: Vec<UnifiedFinding> = report
        .findings
        .iter()
        .filter(|finding| matches_filters(finding, options))
        .cloned()
        .collect();
    let filtered_out = report.findings.len() - matched.len();
    let matched_errors = count_severity(&matched, Severity::Error);
    let matched_warnings = matched.len() - matched_errors;
    let tallies = build_tallies(&matched);
    let (findings, omitted_total, omitted_by_rule) = cap_findings(
        matched,
        options.effective_max_per_rule(format),
        options.effective_limit(format),
    );
    FilteredReport {
        report,
        total_errors,
        total_warnings,
        matched_errors,
        matched_warnings,
        filtered_out,
        findings,
        tallies,
        omitted_total,
        omitted_by_rule,
    }
}

fn count_severity(findings: &[UnifiedFinding], severity: Severity) -> usize {
    findings
        .iter()
        .filter(|finding| finding.severity == severity)
        .count()
}

fn matches_filters(finding: &UnifiedFinding, options: &FilterOptions) -> bool {
    if options.errors_only && finding.severity != Severity::Error {
        return false;
    }
    options.rules.is_empty()
        || options
            .rules
            .iter()
            .any(|pattern| rules::matches_filter(&finding.rule, pattern))
}

fn build_tallies(findings: &[UnifiedFinding]) -> Vec<RuleTally> {
    let mut grouped: BTreeMap<&str, (Severity, usize, BTreeSet<&str>)> = BTreeMap::new();
    for finding in findings {
        let entry = grouped
            .entry(&finding.rule)
            .or_insert_with(|| (finding.severity, 0, BTreeSet::new()));
        if finding.severity < entry.0 {
            entry.0 = finding.severity;
        }
        entry.1 += 1;
        entry.2.insert(&finding.path);
    }
    let mut tallies: Vec<RuleTally> = grouped
        .into_iter()
        .map(|(rule, (severity, count, files))| RuleTally {
            rule: rule.to_owned(),
            severity,
            count,
            files: files.len(),
        })
        .collect();
    tallies.sort_by(|left, right| {
        (left.severity, std::cmp::Reverse(left.count), &left.rule).cmp(&(
            right.severity,
            std::cmp::Reverse(right.count),
            &right.rule,
        ))
    });
    tallies
}

fn cap_findings(
    matched: Vec<UnifiedFinding>,
    max_per_rule: Option<usize>,
    limit: Option<usize>,
) -> (Vec<UnifiedFinding>, usize, BTreeMap<String, OmittedRule>) {
    let mut buckets: BTreeMap<String, Vec<UnifiedFinding>> = BTreeMap::new();
    for finding in matched {
        buckets
            .entry(finding.rule.clone())
            .or_default()
            .push(finding);
    }
    let mut omitted: Vec<UnifiedFinding> = Vec::new();
    let mut per_rule: Vec<Vec<UnifiedFinding>> = Vec::new();
    for mut items in buckets.into_values() {
        items.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
        if let Some(cap) = max_per_rule
            && items.len() > cap
        {
            omitted.extend(items.drain(cap..));
        }
        if !items.is_empty() {
            per_rule.push(items);
        }
    }
    let mut kept = select_round_robin(per_rule, limit, &mut omitted);
    kept.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
    let omitted_total = omitted.len();
    let omitted_by_rule = summarize_omitted(&omitted);
    (kept, omitted_total, omitted_by_rule)
}

fn select_round_robin(
    mut buckets: Vec<Vec<UnifiedFinding>>,
    limit: Option<usize>,
    omitted: &mut Vec<UnifiedFinding>,
) -> Vec<UnifiedFinding> {
    let Some(cap) = limit else {
        return buckets.into_iter().flatten().collect();
    };
    let total: usize = buckets.iter().map(Vec::len).sum();
    if total <= cap {
        return buckets.into_iter().flatten().collect();
    }
    buckets.sort_by(|left, right| bucket_sort_key(left).cmp(&bucket_sort_key(right)));
    let mut kept = Vec::with_capacity(cap);
    for target in [Severity::Error, Severity::Warning] {
        pick_round_robin_severity(&mut buckets, target, cap, &mut kept);
    }
    for bucket in buckets {
        omitted.extend(bucket);
    }
    kept
}

fn bucket_sort_key(items: &[UnifiedFinding]) -> (Severity, &str) {
    let sev = items.first().map_or(Severity::Warning, |f| f.severity);
    let rule = items.first().map_or("", |f| f.rule.as_str());
    (sev, rule)
}

fn pick_round_robin_severity(
    buckets: &mut [Vec<UnifiedFinding>],
    target: Severity,
    cap: usize,
    kept: &mut Vec<UnifiedFinding>,
) {
    loop {
        if kept.len() >= cap {
            break;
        }
        let mut progressed = false;
        for bucket in buckets.iter_mut() {
            if kept.len() >= cap {
                break;
            }
            if bucket
                .first()
                .is_some_and(|finding| finding.severity == target)
            {
                kept.push(bucket.remove(0));
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
}

fn summarize_omitted(omitted: &[UnifiedFinding]) -> BTreeMap<String, OmittedRule> {
    let mut map: BTreeMap<String, (usize, BTreeSet<&str>)> = BTreeMap::new();
    for finding in omitted {
        let entry = map
            .entry(finding.rule.clone())
            .or_insert_with(|| (0, BTreeSet::new()));
        entry.0 += 1;
        entry.1.insert(&finding.path);
    }
    map.into_iter()
        .map(|(rule, (count, files))| {
            (
                rule,
                OmittedRule {
                    count,
                    files: files.len(),
                },
            )
        })
        .collect()
}
