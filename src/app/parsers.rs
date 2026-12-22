use super::models::{
    AnalysisOptions, DuplicateWarnings, FilterOptions, GitTargetMode, GroupBy, OutputFormat,
    ReportOptions,
};
use crate::{
    features::configuration::{helpers::native::NativeOverride, rules},
    shared::models::Outcome,
};

pub(super) fn parse_fatal_format(args: &[String]) -> OutputFormat {
    if args.iter().any(|arg| arg == "--json") {
        return OutputFormat::Json;
    }
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--format"
            && let Some(value) = iter.next()
        {
            if value == "json" {
                return OutputFormat::Json;
            }
            if value == "ndjson" {
                return OutputFormat::Ndjson;
            }
        }
    }
    OutputFormat::Compact
}

pub(super) fn parse_analysis_options(
    command: &str,
    args: &mut Vec<String>,
) -> Outcome<AnalysisOptions> {
    let doc_baseline = take_value(args, "--doc-baseline")?;
    if doc_baseline.is_some() && !matches!(command, "architecture" | "check" | "lint") {
        return Err("--doc-baseline requires architecture, check, or lint".into());
    }
    let format = parse_format(command, args)?;
    let native = parse_native_override(command, args)?;
    let duplicate_warnings = parse_duplicate_warnings(command, format, args)?;
    let filter = parse_filters(command, format, args)?;
    let timings = take_flag(args, "--timings", command != "sync")?;
    let no_cache = take_flag(args, "--no-cache", command != "sync")?;
    let git_targets = parse_git_targets(command, args)?;
    Ok(AnalysisOptions {
        doc_baseline,
        native,
        report: ReportOptions {
            format,
            filter,
            duplicate_warnings,
        },
        timings,
        no_cache,
        git_targets,
    })
}

fn parse_format(command: &str, args: &mut Vec<String>) -> Outcome<OutputFormat> {
    let has_json = take_flag(
        args,
        "--json",
        matches!(command, "architecture" | "check" | "lint" | "duplicates"),
    )?;
    let explicit = take_value(args, "--format")?;
    if explicit.is_some() && command == "sync" {
        return Err("--format is not supported with sync".into());
    }
    if has_json && explicit.is_some() {
        return Err("Cannot combine --json and --format".into());
    }
    if let Some(value) = explicit {
        return OutputFormat::parse(&value);
    }
    Ok(if has_json {
        OutputFormat::Json
    } else {
        OutputFormat::Compact
    })
}

fn parse_native_override(command: &str, args: &mut Vec<String>) -> Outcome<Option<NativeOverride>> {
    let executable = take_value(args, "--gdstyle-executable")?;
    let digest = take_value(args, "--gdstyle-sha256")?;
    if (executable.is_some() || digest.is_some()) && !matches!(command, "check" | "lint") {
        return Err("Native executable overrides require init, check, or lint".into());
    }
    NativeOverride::from_arguments(&std::env::current_dir()?, executable, digest)
}

fn parse_duplicate_warnings(
    command: &str,
    format: OutputFormat,
    args: &mut Vec<String>,
) -> Outcome<Option<DuplicateWarnings>> {
    let value = take_value(args, "--duplicate-warnings")?
        .as_deref()
        .map(DuplicateWarnings::parse)
        .transpose()?;
    if value.is_some() && (format.is_json() || !matches!(command, "duplicates" | "check" | "lint"))
    {
        return Err(
            "--duplicate-warnings requires non-JSON output from duplicates, check, or lint".into(),
        );
    }
    Ok(value)
}

fn parse_filters(
    command: &str,
    format: OutputFormat,
    args: &mut Vec<String>,
) -> Outcome<FilterOptions> {
    let analysis = command != "sync";
    let errors_only = take_flag(args, "--errors-only", analysis)?;
    let summary_only = take_flag(args, "--summary", analysis)?;
    let rule_filters = take_repeated_values(args, "--rule")?;
    let limit = parse_usize_option(args, "--limit")?;
    let max_per_rule = parse_usize_option(args, "--max-per-rule")?;
    let group_by_raw = take_value(args, "--group-by")?;
    if !analysis
        && (!rule_filters.is_empty()
            || limit.is_some()
            || max_per_rule.is_some()
            || group_by_raw.is_some())
    {
        return Err("Display filter options are not supported with sync".into());
    }
    let group_by = group_by_raw
        .as_deref()
        .map(GroupBy::parse)
        .transpose()?
        .unwrap_or(GroupBy::Flat);
    if format.is_json()
        && (errors_only
            || summary_only
            || !rule_filters.is_empty()
            || limit.is_some()
            || max_per_rule.is_some()
            || group_by != GroupBy::Flat)
    {
        return Err(
            "Display filter flags cannot be combined with --json; use --format compact, detailed, or ndjson"
                .into(),
        );
    }
    if (format == OutputFormat::Ndjson || summary_only) && group_by != GroupBy::Flat {
        return Err("--group-by cannot be combined with --summary or --format ndjson".into());
    }
    rules::filters_validity(&rule_filters)?;
    Ok(FilterOptions {
        errors_only,
        rules: rule_filters,
        limit,
        max_per_rule,
        summary_only,
        group_by,
    })
}

fn parse_git_targets(command: &str, args: &mut Vec<String>) -> Outcome<GitTargetMode> {
    let analysis = command != "sync";
    let changed = take_flag(args, "--changed", analysis)?;
    let since = take_value(args, "--since")?;
    if !analysis && since.is_some() {
        return Err("--since is not supported with sync".into());
    }
    if changed && since.is_some() {
        return Err("Cannot combine --changed and --since".into());
    }
    if changed {
        Ok(GitTargetMode::Changed)
    } else if let Some(reference) = since {
        Ok(GitTargetMode::Since(reference))
    } else {
        Ok(GitTargetMode::None)
    }
}

fn take_flag(args: &mut Vec<String>, name: &str, allowed: bool) -> Outcome<bool> {
    let count = args.iter().filter(|arg| arg.as_str() == name).count();
    if count == 0 {
        return Ok(false);
    }
    if !allowed {
        return Err(format!("Unsupported option: {name}").into());
    }
    if count > 1 {
        return Err(format!("Repeated {name}").into());
    }
    args.retain(|arg| arg != name);
    Ok(true)
}

fn take_value(args: &mut Vec<String>, name: &str) -> Outcome<Option<String>> {
    let mut matches = args
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.as_str() == name);
    let Some((index, _)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(format!("Repeated {name}").into());
    }
    if args
        .get(index + 1)
        .is_none_or(|value| value.is_empty() || value.starts_with('-'))
    {
        return Err(format!("{name} requires a value").into());
    }
    args.remove(index);
    Ok(Some(args.remove(index)))
}

fn take_repeated_values(args: &mut Vec<String>, name: &str) -> Outcome<Vec<String>> {
    let mut values = Vec::new();
    while let Some(index) = args.iter().position(|arg| arg == name) {
        if args
            .get(index + 1)
            .is_none_or(|value| value.is_empty() || value.starts_with('-'))
        {
            return Err(format!("{name} requires a value").into());
        }
        args.remove(index);
        values.push(args.remove(index));
    }
    Ok(values)
}

fn parse_usize_option(args: &mut Vec<String>, name: &str) -> Outcome<Option<usize>> {
    take_value(args, name)?
        .map(|raw| {
            raw.parse::<usize>()
                .map_err(|_| format!("{name} requires a non-negative integer").into())
        })
        .transpose()
}
