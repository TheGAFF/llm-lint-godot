use crate::{
    features::{
        configuration::helpers::{discover_project, project_config},
        history::models::{Report, ReportOptions},
    },
    shared::models::Outcome,
};

pub(in crate::app) fn history_report(mut args: Vec<String>) -> Outcome<i32> {
    let explicit = explicit_config(&mut args)?;
    let options = ReportOptions::parse(args)?;
    let (root, _) = project_config(&std::env::current_dir()?, explicit.as_deref())?;
    let report = Report::load(&root, &options)?;
    if let Some(path) = options.html {
        report.export(&path)?;
        println!("Wrote lint history to {}", path.display());
    } else {
        report.print()?;
    }
    Ok(0)
}

pub(in crate::app) fn explicit_config(
    args: &mut Vec<String>,
) -> Outcome<Option<std::path::PathBuf>> {
    let explicit = if let Some(index) = args.iter().position(|argument| argument == "--config") {
        if index + 1 >= args.len() {
            return Err("--config requires a filename".into());
        }
        let filename = args.remove(index + 1);
        args.remove(index);
        Some(std::path::PathBuf::from(filename))
    } else {
        None
    };
    Ok(explicit)
}

pub(in crate::app) fn print_help() {
    println!(
        "godot-llm-lint init [--source-root DIR] [--gdstyle-archive FILE]\n  godot-llm-lint sync [--check] | lint [paths...] | check [paths...] | architecture [paths...] | duplicates [paths...]\n  godot-llm-lint rules [query] [--json] | explain <rule> [--json] | docs review <explicit-md-paths...> --reviewed YYYY-MM-DD\n  godot-llm-lint {}\n  godot-llm-lint {}\n  check --record --model LABEL [--baseline-run ID]\n  history report [--model LABEL] [--since YYYY-MM-DD] [--run ID] [--html FILE]\nGlobal option: --config llm-lint.godot.toml. Targets resolve from its directory.",
        crate::features::unused::USAGE,
        crate::features::references::USAGE
    );
    println!(
        "Output: --format compact|detailed|json|ndjson (--json alias), --summary, --group-by file|rule."
    );
    println!(
        "Filters: --errors-only, --rule <id-or-prefix> (repeatable), --limit N, --max-per-rule N (0 = unlimited)."
    );
    println!(
        "Targets: --changed (working tree/untracked) or --since <git-ref> (deleted paths map to nearest existing parent)."
    );
    println!(
        "Diagnostics: --timings (stderr), --no-cache, --doc-baseline <ref>, --duplicate-warnings production|test|capture|all."
    );
    println!(
        "Trusted local override for init, check, and lint: --gdstyle-executable PATH [--gdstyle-sha256 DIGEST]"
    );
}

pub(in crate::app) fn review_documents(mut args: Vec<String>) -> Outcome<i32> {
    let explicit = explicit_config(&mut args)?;
    let usage = "Usage: docs review <explicit-md-paths...> --reviewed YYYY-MM-DD";
    if args.first().map(String::as_str) != Some("review")
        || args
            .iter()
            .filter(|argument| *argument == "--reviewed")
            .count()
            != 1
    {
        return Err(usage.into());
    }
    args.remove(0);
    let index = args
        .iter()
        .position(|argument| argument == "--reviewed")
        .ok_or(usage)?;
    if index + 1 >= args.len() {
        return Err(usage.into());
    }
    let reviewed = args.remove(index + 1);
    args.remove(index);
    if args.is_empty() || args.iter().any(|argument| argument.starts_with('-')) {
        return Err(usage.into());
    }
    let project = discover_project(&std::env::current_dir()?, explicit.as_deref())?;
    let count = crate::features::architecture::helpers::document_content::review(
        &project, &args, &reviewed,
    )?;
    println!("Reviewed {count} documents; body text is unchanged.");
    Ok(0)
}
