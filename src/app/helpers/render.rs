use super::{
    super::models::{
        FilteredReport, GroupBy, OutputFormat, ReportOptions, UnifiedFinding, UnifiedReport,
    },
    filter::filtered_report,
};
use crate::shared::models::{DocumentSources, Outcome};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

pub(in crate::app) fn render_report(
    report: &UnifiedReport,
    options: &ReportOptions,
) -> Outcome<()> {
    let filtered = filtered_report(report, &options.filter, options.format);
    let mut out = io::stdout().lock();
    match options.format {
        OutputFormat::Ndjson => render_ndjson(&mut out, &filtered, options)?,
        OutputFormat::Detailed => render_detailed(&mut out, &filtered, options)?,
        OutputFormat::Compact => render_compact(&mut out, &filtered, options)?,
        OutputFormat::Json => {}
    }
    out.flush()?;
    Ok(())
}

pub(in crate::app) fn render_empty_changed(format: OutputFormat) -> Outcome<()> {
    let mut out = io::stdout().lock();
    match format {
        OutputFormat::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "version": 1,
                    "changed_files": 0,
                    "architecture": null,
                    "native": [],
                    "duplicates": null,
                }))?
            )?;
        }
        OutputFormat::Ndjson => {
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "type": "summary",
                    "ok": true,
                    "scanned_files": 0,
                    "errors": 0,
                    "warnings": 0,
                    "omitted": 0,
                    "by_rule": {},
                })
            )?;
        }
        OutputFormat::Compact | OutputFormat::Detailed => {
            writeln!(out, "OK: 0 changed files, 0 errors, 0 warnings")?;
        }
    }
    out.flush()?;
    Ok(())
}

pub(in crate::app) fn render_fatal(format: OutputFormat, error: &str) {
    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::json!({"version": 1, "fatal": error}));
        }
        OutputFormat::Ndjson => {
            println!(
                "{}",
                serde_json::json!({"type": "fatal", "version": 1, "fatal": error})
            );
        }
        OutputFormat::Compact | OutputFormat::Detailed => {
            eprintln!("godot-llm-lint failed: {error}");
        }
    }
}

fn render_compact(
    out: &mut impl Write,
    filtered: &FilteredReport<'_>,
    options: &ReportOptions,
) -> Outcome<()> {
    if options.filter.summary_only {
        render_summary_table(out, filtered)?;
        render_footer(out, filtered, false, true)?;
        return Ok(());
    }
    let show_gaps = filtered
        .findings
        .iter()
        .any(|finding| finding.rule == "architecture/unused-asset");
    if show_gaps {
        for gap in &filtered.report.coverage_gaps {
            writeln!(
                out,
                "{}:{}:architecture/asset-coverage-gap [I] {}",
                gap.path, gap.line, gap.message
            )?;
        }
    }
    match options.filter.group_by {
        GroupBy::Flat => {
            for finding in &filtered.findings {
                writeln!(out, "{}", format_compact_line(finding))?;
            }
        }
        GroupBy::File => render_grouped_by_file(out, &filtered.findings)?,
        GroupBy::Rule => render_grouped_by_rule(out, &filtered.findings)?,
    }
    render_omission_notice(out, filtered)?;
    render_footer(out, filtered, true, !show_gaps)?;
    Ok(())
}

fn render_detailed(
    out: &mut impl Write,
    filtered: &FilteredReport<'_>,
    options: &ReportOptions,
) -> Outcome<()> {
    if options.filter.summary_only {
        render_summary_table(out, filtered)?;
        render_footer(out, filtered, false, true)?;
        return Ok(());
    }
    for gap in &filtered.report.coverage_gaps {
        writeln!(
            out,
            "{}:{} asset coverage: {}",
            gap.path, gap.line, gap.message
        )?;
    }
    match options.filter.group_by {
        GroupBy::Flat => {
            for finding in &filtered.findings {
                render_detailed_finding(out, finding)?;
            }
        }
        GroupBy::File => render_grouped_by_file(out, &filtered.findings)?,
        GroupBy::Rule => render_grouped_by_rule(out, &filtered.findings)?,
    }
    render_omission_notice(out, filtered)?;
    render_footer(out, filtered, true, false)?;
    Ok(())
}

fn render_detailed_finding(out: &mut impl Write, finding: &UnifiedFinding) -> Outcome<()> {
    let item = finding
        .item
        .as_deref()
        .map_or_else(String::new, |name| format!(" [{name}]"));
    writeln!(
        out,
        "{} {} {}{}: {}",
        finding.detailed_location(),
        finding.severity.label(),
        finding.rule,
        item,
        finding.message
    )?;
    if let Some(hint) = &finding.hint {
        writeln!(out, "  hint: {hint}")?;
    }
    if let Some(details) = &finding.document_sources {
        render_doc_sources(out, details)?;
    }
    Ok(())
}

fn render_doc_sources(out: &mut impl Write, details: &DocumentSources) -> Outcome<()> {
    let changes = match details {
        DocumentSources::ReviewRecord { changes } => {
            writeln!(out, "  Compared with the verified review companion.")?;
            changes
        }
        DocumentSources::Git { commit, changes } => {
            writeln!(out, "  Compared with verified Git commit {commit}.")?;
            changes
        }
        DocumentSources::Unavailable { reason } => {
            writeln!(out, "  Source attribution unavailable. {reason}")?;
            return Ok(());
        }
    };
    if changes.declarations_changed {
        writeln!(out, "  Key Files declarations changed.")?;
    }
    for (label, paths) in [
        ("Modified", &changes.modified),
        ("Newly included", &changes.added),
        ("No longer included", &changes.removed),
    ] {
        for path in paths {
            writeln!(out, "  {label}: {path}")?;
        }
    }
    Ok(())
}

fn render_grouped_by_file(out: &mut impl Write, findings: &[UnifiedFinding]) -> Outcome<()> {
    let mut by_file: BTreeMap<&str, Vec<&UnifiedFinding>> = BTreeMap::new();
    for finding in findings {
        by_file.entry(&finding.path).or_default().push(finding);
    }
    for (path, items) in by_file {
        writeln!(out, "{path} ({})", items.len())?;
        for finding in items {
            let hint = finding
                .hint
                .as_deref()
                .map_or_else(String::new, |text| format!(" | hint: {text}"));
            writeln!(
                out,
                "  {} [{}] {}{hint}",
                finding.relative_location(),
                finding.severity.tag(),
                finding.message
            )?;
        }
    }
    Ok(())
}

fn render_grouped_by_rule(out: &mut impl Write, findings: &[UnifiedFinding]) -> Outcome<()> {
    let mut by_rule: BTreeMap<&str, Vec<&UnifiedFinding>> = BTreeMap::new();
    for finding in findings {
        by_rule.entry(&finding.rule).or_default().push(finding);
    }
    for (rule, items) in by_rule {
        writeln!(out, "{rule} ({})", items.len())?;
        for finding in items {
            let site = match (finding.line, finding.end_line) {
                (Some(start), Some(end)) if end > start => {
                    format!("{}:{start}-{end}", finding.path)
                }
                (Some(line), _) => format!("{}:{line}", finding.path),
                (None, _) => finding.path.clone(),
            };
            let hint = finding
                .hint
                .as_deref()
                .map_or_else(String::new, |text| format!(" | hint: {text}"));
            writeln!(
                out,
                "  {site} [{}] {}{hint}",
                finding.severity.tag(),
                finding.message
            )?;
        }
    }
    Ok(())
}

fn format_compact_line(finding: &UnifiedFinding) -> String {
    let hint = finding
        .hint
        .as_deref()
        .map_or_else(String::new, |text| format!(" | hint: {text}"));
    format!(
        "{} [{}] {}{hint}",
        finding.compact_location(),
        finding.severity.tag(),
        finding.message
    )
}

fn render_summary_table(out: &mut impl Write, filtered: &FilteredReport<'_>) -> Outcome<()> {
    for tally in &filtered.tallies {
        let noun = if tally.files == 1 { "file" } else { "files" };
        writeln!(
            out,
            "{:>4} {} {} ({} {noun})",
            tally.count,
            tally.severity.tag(),
            tally.rule,
            tally.files
        )?;
    }
    Ok(())
}

fn render_omission_notice(out: &mut impl Write, filtered: &FilteredReport<'_>) -> Outcome<()> {
    if filtered.omitted_total == 0 {
        return Ok(());
    }
    let parts: Vec<String> = filtered
        .omitted_by_rule
        .iter()
        .take(5)
        .map(|(rule, stats)| {
            let noun = if stats.files == 1 { "file" } else { "files" };
            format!("{rule}: +{} across {} {noun}", stats.count, stats.files)
        })
        .collect();
    let extra = filtered.omitted_by_rule.len().saturating_sub(5);
    let suffix = if extra > 0 {
        format!(", +{extra} more rules")
    } else {
        String::new()
    };
    writeln!(
        out,
        "... +{} omitted ({}{suffix}); rerun with --limit 0 or --max-per-rule 0",
        filtered.omitted_total,
        parts.join(", ")
    )?;
    Ok(())
}

fn render_footer(
    out: &mut impl Write,
    filtered: &FilteredReport<'_>,
    include_rule_breakdown: bool,
    summarize_coverage_gaps: bool,
) -> Outcome<()> {
    let status = if filtered.total_errors > 0 {
        "FAIL"
    } else {
        "OK"
    };
    let mut extras = Vec::new();
    if filtered.filtered_out > 0 {
        extras.push(format!(
            "shown: {}, {}; {} hidden by filters",
            plural(filtered.matched_errors, "error", "errors"),
            plural(filtered.matched_warnings, "warning", "warnings"),
            filtered.filtered_out
        ));
    }
    if include_rule_breakdown && !filtered.tallies.is_empty() {
        let top: Vec<String> = filtered
            .tallies
            .iter()
            .take(5)
            .map(|tally| format!("{}: {}", tally.rule, tally.count))
            .collect();
        let more = filtered.tallies.len().saturating_sub(5);
        if more > 0 {
            extras.push(format!("{}, +{more} more", top.join(", ")));
        } else {
            extras.push(top.join(", "));
        }
    }
    if let Some(dup) = &filtered.report.duplicate_overview
        && dup.warnings > 0
    {
        let counts = &dup.warnings_by_category;
        extras.push(format!(
            "dup-warn: {} production, {} test, {} capture",
            counts.production, counts.test, counts.capture
        ));
    }
    if summarize_coverage_gaps && !filtered.report.coverage_gaps.is_empty() {
        extras.push(format!(
            "{} (--format detailed)",
            plural(
                filtered.report.coverage_gaps.len(),
                "asset-coverage-gap",
                "asset-coverage-gaps",
            )
        ));
    }
    let detail = if extras.is_empty() {
        String::new()
    } else {
        format!(" ({})", extras.join("; "))
    };
    writeln!(
        out,
        "{status}: {}, {}, {}{detail}",
        plural(filtered.report.scanned_files, "file", "files"),
        plural(filtered.total_errors, "error", "errors"),
        plural(filtered.total_warnings, "warning", "warnings"),
    )?;
    Ok(())
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    let noun = if count == 1 { singular } else { plural };
    format!("{count} {noun}")
}

fn render_ndjson(
    out: &mut impl Write,
    filtered: &FilteredReport<'_>,
    options: &ReportOptions,
) -> Outcome<()> {
    if !options.filter.summary_only {
        for gap in &filtered.report.coverage_gaps {
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "type": "coverage_gap",
                    "path": gap.path,
                    "line": gap.line,
                    "message": gap.message,
                })
            )?;
        }
        for finding in &filtered.findings {
            let mut value = serde_json::to_value(finding)?;
            if let Some(map) = value.as_object_mut() {
                map.insert("type".into(), serde_json::json!("finding"));
            }
            writeln!(out, "{value}")?;
        }
    }
    let by_rule: BTreeMap<&str, usize> = filtered
        .tallies
        .iter()
        .map(|tally| (tally.rule.as_str(), tally.count))
        .collect();
    let mut summary = serde_json::json!({
        "type": "summary",
        "ok": filtered.total_errors == 0,
        "scanned_files": filtered.report.scanned_files,
        "errors": filtered.total_errors,
        "warnings": filtered.total_warnings,
        "omitted": filtered.omitted_total,
        "by_rule": by_rule,
    });
    if let Some(dup) = &filtered.report.duplicate_overview
        && let Some(map) = summary.as_object_mut()
    {
        map.insert(
            "duplicate_warnings".into(),
            serde_json::to_value(&dup.warnings_by_category)?,
        );
    }
    writeln!(out, "{summary}")?;
    Ok(())
}
