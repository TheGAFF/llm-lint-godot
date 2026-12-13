use super::super::models::{
    DuplicateOverview, DuplicateWarnings, Phase, Severity, UnifiedFinding, UnifiedReport,
};
use crate::{
    features::{
        duplicates::models::{DuplicateReport, Finding, WarningCounts},
        execution::models::OwnedNativeFinding,
    },
    shared::models::{ArchitectureReport, AssetCoverageGap, Diagnostic, DocumentSources},
};

const PLACEHOLDER_ITEMS: &[&str] = &[
    "<script>",
    "<directory>",
    "<document>",
    "<asset>",
    "<comment>",
    "<file>",
];

pub(in crate::app) fn unified_report(
    architecture: Option<&ArchitectureReport>,
    native: &[OwnedNativeFinding],
    duplicates: Option<&DuplicateReport>,
    duplicate_warnings: Option<DuplicateWarnings>,
) -> UnifiedReport {
    let mut findings = Vec::new();
    let mut coverage_gaps = Vec::new();
    let mut scanned_files = 0;
    if let Some(report) = architecture {
        scanned_files = report.scanned_files;
        coverage_gaps.extend(
            report
                .asset_coverage_gaps
                .iter()
                .map(|gap| AssetCoverageGap {
                    path: gap.path.clone(),
                    line: gap.line,
                    message: gap.message.clone(),
                }),
        );
        findings.extend(report.diagnostics.iter().map(from_architecture));
    }
    findings.extend(native.iter().map(from_native));
    let duplicate_overview = duplicates.map(|report| {
        if scanned_files == 0 {
            scanned_files = report.summary.scanned_files;
        }
        append_duplicates(report, duplicate_warnings, &mut findings);
        DuplicateOverview {
            warnings: report.summary.warnings,
            warnings_by_category: WarningCounts {
                production: report.summary.warnings_by_category.production,
                test: report.summary.warnings_by_category.test,
                capture: report.summary.warnings_by_category.capture,
            },
        }
    });
    findings.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
    UnifiedReport {
        scanned_files,
        findings,
        coverage_gaps,
        duplicate_overview,
    }
}

fn append_duplicates(
    report: &DuplicateReport,
    duplicate_warnings: Option<DuplicateWarnings>,
    findings: &mut Vec<UnifiedFinding>,
) {
    for finding in &report.diagnostics {
        let include = finding.severity == "error"
            || duplicate_warnings.is_some_and(|selected| selected.includes(finding.category));
        if include {
            findings.push(from_duplicate(finding, finding.severity != "error"));
        }
    }
}

fn from_architecture(diagnostic: &Diagnostic) -> UnifiedFinding {
    let severity = if diagnostic.severity == "warning" {
        Severity::Warning
    } else {
        Severity::Error
    };
    let line = (diagnostic.line > 0).then_some(diagnostic.line);
    let column = (diagnostic.line > 0 && diagnostic.column > 0).then_some(diagnostic.column);
    let item = meaningful_item(&diagnostic.item, &diagnostic.actual);
    let message = architecture_message(diagnostic, item.as_deref());
    let hint = architecture_hint(diagnostic);
    UnifiedFinding {
        severity,
        phase: Phase::Architecture,
        rule: diagnostic.rule.clone(),
        path: diagnostic.path.clone(),
        line,
        column,
        end_line: None,
        item,
        message,
        hint,
        related: Vec::new(),
        document_sources: diagnostic.document_sources.clone(),
    }
}

fn meaningful_item(item: &str, actual: &str) -> Option<String> {
    if item.is_empty() || PLACEHOLDER_ITEMS.contains(&item) {
        return None;
    }
    if actual == item || actual.starts_with(&format!("{item} ")) {
        return None;
    }
    Some(item.to_owned())
}

fn architecture_message(diagnostic: &Diagnostic, item: Option<&str>) -> String {
    if diagnostic.rule == "architecture/document-stale"
        && let Some(details) = &diagnostic.document_sources
    {
        return compact_doc_sources(details);
    }
    let body = if diagnostic.expected.is_empty() {
        diagnostic.actual.clone()
    } else if diagnostic.actual.is_empty() {
        diagnostic.expected.clone()
    } else {
        format!("{} -> {}", diagnostic.actual, diagnostic.expected)
    };
    match item {
        Some(name) => format!("[{name}] {body}"),
        None => body,
    }
}

fn compact_doc_sources(details: &DocumentSources) -> String {
    let changes = match details {
        DocumentSources::ReviewRecord { changes } | DocumentSources::Git { changes, .. } => changes,
        DocumentSources::Unavailable { reason } => {
            return format!("stale sources ({reason})");
        }
    };
    let mut parts = Vec::new();
    if changes.declarations_changed {
        parts.push("Key Files changed".into());
    }
    for (label, paths) in [
        ("modified", &changes.modified),
        ("added", &changes.added),
        ("removed", &changes.removed),
    ] {
        if paths.is_empty() {
            continue;
        }
        let shown: Vec<_> = paths.iter().take(3).cloned().collect();
        let extra = paths.len().saturating_sub(3);
        if extra > 0 {
            parts.push(format!("{label}: {} (+{extra})", shown.join(", ")));
        } else {
            parts.push(format!("{label}: {}", shown.join(", ")));
        }
    }
    if parts.is_empty() {
        "sources changed since last review".into()
    } else {
        parts.join("; ")
    }
}

fn architecture_hint(diagnostic: &Diagnostic) -> Option<String> {
    match diagnostic.rule.as_str() {
        "architecture/document-stale" => Some(format!(
            "godot-llm-lint docs review {} --reviewed YYYY-MM-DD",
            diagnostic.path
        )),
        "architecture/empty-directory" => Some("remove dir or add [[exceptions]]".into()),
        "architecture/unused-asset" => Some("remove asset + sidecars or wire consumer".into()),
        "architecture/exception-stale" | "architecture/dynamic-load-stale" => {
            Some("remove stale entry from llm-lint.godot.toml".into())
        }
        _ => None,
    }
}

fn from_native(finding: &OwnedNativeFinding) -> UnifiedFinding {
    let severity = if finding.level == "warn" {
        Severity::Warning
    } else {
        Severity::Error
    };
    let phase = if finding.rule == "formatting/check" {
        Phase::Formatting
    } else {
        Phase::Native
    };
    let line = finding
        .line
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value > 0);
    let column = finding
        .column
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value > 0);
    let message = finding.message.clone().unwrap_or_else(|| {
        if phase == Phase::Formatting {
            "Needs formatting".into()
        } else {
            "Native diagnostic".into()
        }
    });
    UnifiedFinding {
        severity,
        phase,
        rule: finding.rule.clone(),
        path: finding.path.clone(),
        line,
        column,
        end_line: None,
        item: None,
        message,
        hint: None,
        related: Vec::new(),
        document_sources: None,
    }
}

fn from_duplicate(finding: &Finding, include_category: bool) -> UnifiedFinding {
    let severity = if finding.severity == "error" {
        Severity::Error
    } else {
        Severity::Warning
    };
    let first = finding.occurrences.first();
    let path = first.map_or_else(String::new, |item| item.path.clone());
    let line = first.map(|item| item.start.line);
    let column = first.map(|item| item.start.column);
    let end_line = first.map(|item| item.end.line);
    let item = first.map(|item| item.item.clone());
    let related: Vec<String> = finding
        .occurrences
        .iter()
        .skip(1)
        .map(|occurrence| {
            let span = format!(
                "{}:{}-{}",
                occurrence.path, occurrence.start.line, occurrence.end.line
            );
            if include_category {
                format!("{span} [{}]", occurrence.category.label())
            } else {
                span
            }
        })
        .collect();
    let mut details = Vec::new();
    if let Some(name) = &item {
        details.push(name.clone());
    }
    if let Some(similarity) = finding.similarity {
        details.push(format!("{:.0}%", similarity * 100.0));
    }
    if include_category {
        details.push(finding.category.label().into());
    }
    let partner = related.join(" <-> ");
    let message = if details.is_empty() {
        format!("<-> {partner}")
    } else {
        format!("<-> {partner} ({})", details.join(", "))
    };
    let hint = Some(duplicate_hint(finding));
    UnifiedFinding {
        severity,
        phase: Phase::Duplicates,
        rule: finding.rule.clone(),
        path,
        line,
        column,
        end_line,
        item,
        message,
        hint,
        related,
        document_sources: None,
    }
}

fn duplicate_hint(finding: &Finding) -> String {
    let guidance = &finding.guidance;
    if !guidance.blockers.is_empty() {
        return format!("review blockers: {}", guidance.blockers.join(", "));
    }
    match (guidance.kind.as_str(), guidance.destination.as_deref()) {
        ("private", _) => "extract private helper in this script".into(),
        ("owner", Some(owner)) => format!("extract helper within {owner}"),
        _ => guidance.message.clone(),
    }
}
