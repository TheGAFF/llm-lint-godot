use super::{
    helpers::{
        explicit_config, history_report, print_help, render_empty_changed, render_fatal,
        render_report, review_documents, run_explain, run_rules, unified_report,
    },
    models::{AnalysisOptions, CheckResult, GitTargetMode, OutputFormat},
    parsers::{parse_analysis_options, parse_fatal_format},
    resolvers::resolve_targets,
    timings::Timings,
};
use crate::{
    features::{
        architecture::helpers::{
            analyze_parsed_corpus, document_content::GitBaseline, parsed_corpus_cached,
        },
        cache::models::CacheSession,
        configuration::{
            commands::sync_project,
            helpers::{discover_project, inside, target_paths},
            models::Project,
        },
        duplicates::helpers::analyze_duplicate_corpus,
        execution::{helpers::native_checks_with, models::OwnedNativeFinding},
        history::models::{Capture, RecordOptions, Stage},
    },
    shared::models::{Outcome, TargetScope},
};

pub fn handle_cli(args: Vec<String>) -> i32 {
    let fatal_format = parse_fatal_format(&args);
    match cli(args) {
        Ok(status) => status,
        Err(error) => {
            render_fatal(fatal_format, &error.to_string());
            2
        }
    }
}

fn cli(mut args: Vec<String>) -> Outcome<i32> {
    if args == ["--version"] {
        println!("godot-llm-lint {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if args.is_empty() || ["help", "--help", "-h"].contains(&args[0].as_str()) {
        print_help();
        return Ok(0);
    }
    let command = args.remove(0);
    match command.as_str() {
        "init" => {
            crate::features::configuration::initialize::sync_initialization(
                &std::env::current_dir()?,
                &args,
            )?;
            println!("Initialized Godot lint configuration. Run godot-llm-lint check.");
            Ok(0)
        }
        "rules" => run_rules(&args),
        "explain" => run_explain(&args),
        "docs" => review_documents(args),
        "history" => history_report(args),
        "unused" => {
            let explicit = explicit_config(&mut args)?;
            crate::features::unused::run(&args, explicit.as_deref())
        }
        "references" => {
            let explicit = explicit_config(&mut args)?;
            crate::features::references::run(&args, explicit.as_deref())
        }
        _ => analysis_command(&command, args),
    }
}

fn analysis_command(command: &str, mut args: Vec<String>) -> Outcome<i32> {
    if !["sync", "lint", "check", "architecture", "duplicates"].contains(&command) {
        return Err("Unknown command; run godot-llm-lint --help".into());
    }
    let explicit = explicit_config(&mut args)?;
    let options = parse_analysis_options(command, &mut args)?;
    let mut timings = Timings::new(options.timings);
    let recording = if command == "check" {
        RecordOptions::parse(&mut args)?
    } else {
        None
    };
    if recording.is_some() && options.git_targets != GitTargetMode::None {
        return Err(
            "History recording requires a full-project check without --changed or --since".into(),
        );
    }
    let sync_check = command == "sync" && args == ["--check"];
    if command == "sync" && !args.is_empty() && !sync_check {
        return Err("Usage: sync [--check]".into());
    }
    if !sync_check && args.iter().any(|argument| argument.starts_with('-')) {
        return Err("Unsupported option; checks never accept write flags".into());
    }
    let project = timings.measure("discovery", || {
        discover_project(&std::env::current_dir()?, explicit.as_deref())
    })?;
    if command == "sync" {
        sync_project(&project, sync_check)?;
        let message = if sync_check {
            "Configuration is fresh."
        } else {
            "Synchronized gdstyle.toml."
        };
        println!("{message}");
        return Ok(0);
    }
    let mut doc_baseline = options
        .doc_baseline
        .as_deref()
        .map(|reference| GitBaseline::resolve(&project, reference))
        .transpose()?;
    if let Some(record_options) = recording {
        return recorded_check(
            &project,
            record_options,
            &options,
            &mut timings,
            doc_baseline.as_mut(),
        );
    }
    let Some(target_scope) = resolve_targets(&project, &args, &options.git_targets)? else {
        timings.measure("configuration", || sync_project(&project, true))?;
        render_empty_changed(options.report.format)?;
        return Ok(0);
    };
    run_analysis(
        command,
        &project,
        &target_scope,
        &options,
        &mut timings,
        doc_baseline.as_mut(),
    )
}

fn run_analysis(
    command: &str,
    project: &Project,
    target_scope: &TargetScope,
    options: &AnalysisOptions,
    timings: &mut Timings,
    doc_baseline: Option<&mut GitBaseline>,
) -> Outcome<i32> {
    if matches!(command, "lint" | "check") {
        return check_project(
            project,
            target_scope,
            command == "check",
            options,
            None,
            timings,
            doc_baseline,
        )?
        .finish();
    }
    timings.measure("configuration", || sync_project(project, true))?;
    if command == "duplicates" {
        if !project.settings.duplicates.enabled {
            return Err("Duplicate detection is disabled".into());
        }
        let mut cache = CacheSession::open(project, options.no_cache, true);
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        let (corpus, _) = timings.measure("corpus", || {
            parsed_corpus_cached(project, cache_opt, false, true, false)
        })?;
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        let report = timings.measure("duplicates", || {
            analyze_duplicate_corpus(project, &corpus, &target_scope.paths, cache_opt)
        })?;
        if !options.no_cache {
            timings.record_cache(&cache.stats);
            cache.flush();
        }
        if options.report.format == OutputFormat::Json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            let unified =
                unified_report(None, &[], Some(&report), options.report.duplicate_warnings);
            render_report(&unified, &options.report)?;
        }
        return Ok(i32::from(report.summary.errors > 0));
    }
    let mut cache = CacheSession::open(project, options.no_cache, false);
    let allow_snap = doc_baseline.is_none();
    let (corpus, trees) = timings.measure("corpus", || {
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        parsed_corpus_cached(project, cache_opt, true, false, allow_snap)
    })?;
    let report = timings.measure("architecture", || {
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        analyze_parsed_corpus(
            project,
            &corpus,
            &trees,
            target_scope,
            doc_baseline,
            cache_opt,
        )
    })?;
    if !options.no_cache {
        timings.record_cache(&cache.stats);
        cache.flush();
    }
    if options.report.format == OutputFormat::Json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let unified = unified_report(Some(&report), &[], None, None);
        render_report(&unified, &options.report)?;
    }
    Ok(i32::from(report.errors > 0))
}

fn recorded_check(
    project: &Project,
    record_options: RecordOptions,
    options: &AnalysisOptions,
    timings: &mut Timings,
    doc_baseline: Option<&mut GitBaseline>,
) -> Outcome<i32> {
    let mut capture = Capture::begin(project, record_options)?;
    let empty_scope = TargetScope::default();
    let result = check_project(
        project,
        &empty_scope,
        true,
        options,
        Some(&mut capture),
        timings,
        doc_baseline,
    );
    let exit_code = result.as_ref().map_or(2, |check| check.status);
    let id = capture.save(exit_code).map_err(|error| match &result {
        Ok(_) => format!("Could not record lint history: {error}"),
        Err(lint_error) => format!("{lint_error}. Could not record lint history: {error}"),
    })?;
    eprintln!("Recorded lint run {id}.");
    result?.finish()
}

fn check_project(
    project: &Project,
    target_scope: &TargetScope,
    formatting: bool,
    options: &AnalysisOptions,
    mut history: Option<&mut Capture>,
    timings: &mut Timings,
    doc_baseline: Option<&mut GitBaseline>,
) -> Outcome<CheckResult> {
    let targets = &target_scope.paths;
    let output = &options.report;
    let native_override = options.native.as_ref();
    timings.measure("configuration", || sync_project(project, true))?;
    if let Some(capture) = history.as_deref_mut() {
        capture.stage = Stage::Architecture;
    }
    let include_dups = project.settings.duplicates.enabled;
    let mut cache = CacheSession::open(project, options.no_cache, include_dups);
    let allow_snap = doc_baseline.is_none();
    let (corpus, trees) = timings.measure("corpus", || {
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        parsed_corpus_cached(project, cache_opt, true, include_dups, allow_snap)
    })?;
    let report = timings.measure("architecture", || {
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        analyze_parsed_corpus(
            project,
            &corpus,
            &trees,
            target_scope,
            doc_baseline,
            cache_opt,
        )
    })?;
    drop(trees);
    let mut status = i32::from(report.errors > 0);
    if let Some(capture) = history.as_deref_mut() {
        capture.architecture(&report);
        capture.stage = Stage::Native;
    }
    let selected = target_paths(project, targets)?;
    let files: Vec<String> = corpus
        .sources
        .iter()
        .filter(|source| {
            source.path.ends_with(".gd")
                && (selected.is_empty()
                    || selected.iter().any(|target| inside(&source.path, target)))
        })
        .map(|source| source.path.clone())
        .collect();
    let mut native_findings = Vec::new();
    let native_status = timings.measure("native", || {
        let cache_opt = (!options.no_cache).then_some(&mut cache);
        native_checks_with(
            project,
            &files,
            formatting,
            native_override,
            cache_opt,
            &mut |finding| {
                if let Some(capture) = history.as_deref_mut() {
                    capture.native(finding);
                }
                native_findings.push(OwnedNativeFinding::from_borrowed(finding));
            },
        )
    })?;
    status = status.max(native_status);
    let duplicates = if include_dups {
        if let Some(capture) = history.as_deref_mut() {
            capture.stage = Stage::Duplicates;
        }
        let dup_report = timings.measure("duplicates", || {
            let cache_opt = (!options.no_cache).then_some(&mut cache);
            analyze_duplicate_corpus(project, &corpus, targets, cache_opt)
        })?;
        if let Some(capture) = history {
            capture.duplicates(&dup_report);
        }
        status = status.max(i32::from(dup_report.summary.errors > 0));
        Some(dup_report)
    } else {
        None
    };
    if !options.no_cache {
        timings.record_cache(&cache.stats);
        cache.flush();
    }
    finish_check_result(
        status,
        &report,
        &native_findings,
        duplicates.as_ref(),
        output,
    )
}

fn finish_check_result(
    status: i32,
    report: &crate::shared::models::ArchitectureReport,
    native_findings: &[OwnedNativeFinding],
    duplicates: Option<&crate::features::duplicates::models::DuplicateReport>,
    output: &crate::app::models::ReportOptions,
) -> Outcome<CheckResult> {
    if output.format == OutputFormat::Json {
        let native_json: Vec<serde_json::Value> = native_findings
            .iter()
            .map(OwnedNativeFinding::to_json_v1)
            .collect();
        return Ok(CheckResult {
            status,
            json: Some(serde_json::json!({
                "version": 1,
                "architecture": report,
                "native": native_json,
                "duplicates": duplicates,
            })),
        });
    }
    let unified = unified_report(
        Some(report),
        native_findings,
        duplicates,
        output.duplicate_warnings,
    );
    render_report(&unified, output)?;
    Ok(CheckResult { status, json: None })
}
