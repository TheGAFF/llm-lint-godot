#![cfg(test)]
mod support;
use std::{fs, path::Path, process::Command};
use support::{project, write};

fn run_cli(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_godot-llm-lint"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} {:?}",
        String::from_utf8_lossy(&output.stderr),
        args
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn compact_default_detailed_and_ndjson_formats_are_unified_and_clean() {
    let root = tempfile::tempdir().unwrap();
    project(
        root.path(),
        "[rules]\n'architecture/class-name'='warn'\n'architecture/role-base'='error'\n",
    );
    let path = "src/shared/queries/value_query.gd";
    write(
        root.path(),
        path,
        "class_name Wrong\nextends RefCounted\nvar state: int = 0\nstatic func get_value() -> int:\n\treturn 1\n",
    );
    let empty = "src/shared/fixtures";
    fs::create_dir_all(root.path().join(empty)).unwrap();

    let compact = run_cli(root.path(), &["architecture"]);
    assert_eq!(compact.status.code(), Some(1));
    assert!(
        compact.stderr.is_empty(),
        "Unexpected stderr: {}",
        String::from_utf8_lossy(&compact.stderr)
    );
    let stdout = String::from_utf8(compact.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines.iter().any(|line| {
            line.starts_with("src/shared/queries/value_query.gd:1:architecture/utility-state [E]")
        }),
        "{stdout}"
    );
    assert!(
        lines.iter().any(|line| {
            line.starts_with("src/shared/queries/value_query.gd:1:architecture/class-name [W]")
                && !line.contains("[Wrong]")
        }),
        "{stdout}"
    );
    assert!(
        lines.iter().any(|line| {
            line.starts_with("src/shared/fixtures:1:architecture/empty-directory [E]")
                && line.contains("hint: remove dir or add [[exceptions]]")
        }),
        "{stdout}"
    );
    let last = lines.last().copied().unwrap_or("");
    assert!(last.starts_with("FAIL:"), "{stdout}");
    assert!(last.contains("2 errors, 1 warning"), "{stdout}");

    // Errors appear before warnings in sorted output.
    let err_pos = lines.iter().position(|line| line.contains("[E]")).unwrap();
    let warn_pos = lines.iter().position(|line| line.contains("[W]")).unwrap();
    assert!(err_pos < warn_pos, "{stdout}");

    let detailed = run_cli(root.path(), &["architecture", "--format", "detailed"]);
    assert_eq!(detailed.status.code(), Some(1));
    let detailed_out = String::from_utf8(detailed.stdout).unwrap();
    assert!(
        detailed_out
            .contains("src/shared/queries/value_query.gd:1:1 error architecture/utility-state"),
        "{detailed_out}"
    );
    assert!(
        detailed_out.contains("hint: remove dir or add [[exceptions]]"),
        "{detailed_out}"
    );

    let ndjson = run_cli(root.path(), &["architecture", "--format", "ndjson"]);
    assert_eq!(ndjson.status.code(), Some(1));
    assert!(ndjson.stderr.is_empty());
    let ndjson_out = String::from_utf8(ndjson.stdout).unwrap();
    let parsed: Vec<serde_json::Value> = ndjson_out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed[0]["type"], "finding");
    assert_eq!(parsed[0]["severity"], "error");
    assert_eq!(parsed[3]["type"], "summary");
    assert_eq!(parsed[3]["ok"], false);
    assert_eq!(parsed[3]["errors"], 2);
    assert_eq!(parsed[3]["warnings"], 1);

    let fatal_ndjson = run_cli(
        root.path(),
        &["architecture", "missing", "--format", "ndjson"],
    );
    assert_eq!(fatal_ndjson.status.code(), Some(2));
    let fatal: serde_json::Value = serde_json::from_slice(&fatal_ndjson.stdout).unwrap();
    assert_eq!(fatal["type"], "fatal");
    assert!(fatal["fatal"].is_string());
}

fn write_many_violations(root: &Path) {
    project(root, "[rules]\n'architecture/class-name'='warn'\n");
    for index in 0..8 {
        let path = format!("src/shared/queries/sample_{index}_query.gd");
        write(
            root,
            &path,
            &format!(
                "class_name Wrong{index}\nextends RefCounted\nvar state: int = 0\nstatic func validate_{index}() -> bool:\n\treturn true\n"
            ),
        );
    }
}

#[test]
fn flood_control_caps_and_filters_preserve_rule_diversity() {
    let root = tempfile::tempdir().unwrap();
    write_many_violations(root.path());

    // --limit 4 with 2 error rules (8 hits each) must spread 2 per rule via round-robin.
    let capped = run_cli(
        root.path(),
        &["architecture", "--errors-only", "--limit", "4"],
    );
    assert_eq!(capped.status.code(), Some(1));
    let capped_out = String::from_utf8(capped.stdout).unwrap();
    let finding_lines: Vec<&str> = capped_out
        .lines()
        .filter(|line| line.contains("[E]") || line.contains("[W]"))
        .collect();
    assert_eq!(finding_lines.len(), 4, "{capped_out}");
    assert!(finding_lines.iter().all(|line| line.contains("[E]")));
    assert!(
        finding_lines
            .iter()
            .any(|line| line.contains("architecture/utility-state")),
        "{capped_out}"
    );
    assert!(
        finding_lines
            .iter()
            .any(|line| line.contains("architecture/function-role")),
        "{capped_out}"
    );
    assert!(capped_out.contains("... +12 omitted"), "{capped_out}");
    assert!(capped_out.contains("hidden by filters"), "{capped_out}");

    // --max-per-rule 2 + --limit 0 caps each rule individually without total cap.
    let per_rule = run_cli(
        root.path(),
        &["architecture", "--max-per-rule", "2", "--limit", "0"],
    );
    let per_rule_out = String::from_utf8(per_rule.stdout).unwrap();
    let shown: Vec<&str> = per_rule_out
        .lines()
        .filter(|line| line.contains("[E]") || line.contains("[W]"))
        .collect();
    assert_eq!(shown.len(), 6, "{per_rule_out}");
    assert!(per_rule_out.contains("... +18 omitted"), "{per_rule_out}");

    // --rule filters by short name or full ID.
    let by_rule = run_cli(
        root.path(),
        &["architecture", "--rule", "function-role", "--limit", "0"],
    );
    let by_rule_out = String::from_utf8(by_rule.stdout).unwrap();
    let filtered_lines: Vec<&str> = by_rule_out
        .lines()
        .filter(|line| line.contains("[E]") || line.contains("[W]"))
        .collect();
    assert_eq!(filtered_lines.len(), 8, "{by_rule_out}");
    assert!(
        filtered_lines
            .iter()
            .all(|line| line.contains("architecture/function-role"))
    );
}

#[test]
fn summary_and_grouping_views_render_expected_layouts() {
    let root = tempfile::tempdir().unwrap();
    write_many_violations(root.path());

    // --summary prints rule counts table only.
    let summary = run_cli(root.path(), &["architecture", "--summary"]);
    let summary_out = String::from_utf8(summary.stdout).unwrap();
    assert!(
        summary_out.contains("8 E architecture/function-role (8 files)"),
        "{summary_out}"
    );
    assert!(
        summary_out.contains("8 E architecture/utility-state (8 files)"),
        "{summary_out}"
    );
    assert!(
        summary_out.contains("8 W architecture/class-name (8 files)"),
        "{summary_out}"
    );
    assert!(!summary_out.contains("sample_0_query.gd"), "{summary_out}");

    // --group-by file and --group-by rule.
    let by_file = run_cli(
        root.path(),
        &["architecture", "--group-by", "file", "--limit", "3"],
    );
    let by_file_out = String::from_utf8(by_file.stdout).unwrap();
    assert!(
        by_file_out.contains("src/shared/queries/sample_0_query.gd ("),
        "{by_file_out}"
    );
    assert!(
        by_file_out.contains("  :1:architecture/utility-state [E]"),
        "{by_file_out}"
    );

    let grouped_rule = run_cli(
        root.path(),
        &["architecture", "--group-by", "rule", "--limit", "4"],
    );
    let grouped_rule_out = String::from_utf8(grouped_rule.stdout).unwrap();
    assert!(
        grouped_rule_out.contains("architecture/utility-state (2)"),
        "{grouped_rule_out}"
    );
    assert!(
        grouped_rule_out.contains("architecture/function-role (2)"),
        "{grouped_rule_out}"
    );
}

#[test]
fn git_changed_and_since_handle_modified_untracked_deleted_and_clean_trees() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "--quiet"]);
    let game = repo.path().join("game");
    fs::create_dir(&game).unwrap();
    project(&game, "");
    let good = "src/shared/queries/good_query.gd";
    let victim = "src/shared/queries/victim_query.gd";
    let clean_code = "extends RefCounted\nstatic func get_value() -> int:\n\treturn 1\n";
    write(&game, good, clean_code);
    write(&game, victim, clean_code);
    git(repo.path(), &["add", "--all"]);
    git(
        repo.path(),
        &[
            "-c",
            "user.name=Lint Test",
            "-c",
            "user.email=lint-test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "initial",
        ],
    );

    // Clean tree short-circuits cleanly.
    let clean = run_cli(&game, &["architecture", "--changed"]);
    assert!(clean.status.success());
    assert!(
        String::from_utf8_lossy(&clean.stdout).contains("OK: 0 changed files"),
        "{}",
        String::from_utf8_lossy(&clean.stdout)
    );

    // Introduce an untracked bad file; --changed catches it.
    let bad = "src/shared/models/bad_model.gd";
    write(&game, bad, "extends Node\n");
    let dirty = run_cli(&game, &["architecture", "--changed"]);
    assert_eq!(dirty.status.code(), Some(1));
    let dirty_out = String::from_utf8(dirty.stdout).unwrap();
    assert!(
        dirty_out.contains("src/shared/models/bad_model.gd:1:architecture/role-base [E]"),
        "{dirty_out}"
    );

    // Delete a tracked file referenced by good_query.gd; parent fallback catches the broken reference.
    write(
        &game,
        good,
        "extends RefCounted\nconst V = preload(\"res://src/shared/queries/victim_query.gd\")\nstatic func get_value() -> int:\n\treturn 1\n",
    );
    fs::remove_file(game.join(bad)).unwrap();
    git(repo.path(), &["add", "--all"]);
    git(
        repo.path(),
        &[
            "-c",
            "user.name=Lint Test",
            "-c",
            "user.email=lint-test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "reference victim",
        ],
    );
    fs::remove_file(game.join(victim)).unwrap();
    let deleted = run_cli(&game, &["architecture", "--changed"]);
    assert_eq!(deleted.status.code(), Some(1));
    let deleted_out = String::from_utf8(deleted.stdout).unwrap();
    assert!(
        deleted_out.contains("src/shared/queries/good_query.gd:2:architecture/reference [E]"),
        "{deleted_out}"
    );

    // --since HEAD~1 covers the committed and uncommitted delta.
    let since = run_cli(&game, &["architecture", "--since", "HEAD~1"]);
    assert_eq!(since.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&since.stdout).contains("architecture/reference"),
        "{}",
        String::from_utf8_lossy(&since.stdout)
    );

    let bad_ref = run_cli(&game, &["architecture", "--since", "nonexistent-ref"]);
    assert_eq!(bad_ref.status.code(), Some(2));
}

#[test]
fn rules_query_and_explain_provide_metadata_suppression_and_examples() {
    let root = tempfile::tempdir().unwrap();

    let explained = run_cli(root.path(), &["explain", "class-name"]);
    assert!(explained.status.success());
    let text = String::from_utf8(explained.stdout).unwrap();
    assert!(text.contains("architecture/class-name"), "{text}");
    assert!(text.contains("Suppression:"), "{text}");
    assert!(text.contains("llm-lint-ignore"), "{text}");
    assert!(text.contains("Failing ("), "{text}");
    assert!(text.contains("Passing ("), "{text}");

    let explained_json = run_cli(
        root.path(),
        &["explain", "architecture/class-name", "--json"],
    );
    assert!(explained_json.status.success());
    let card: serde_json::Value = serde_json::from_slice(&explained_json.stdout).unwrap();
    assert_eq!(card["id"], "architecture/class-name");
    assert!(
        card["suppression"]
            .as_str()
            .unwrap()
            .contains("llm-lint-ignore")
    );
    assert!(
        card["example"]["failing"]["code"]
            .as_str()
            .unwrap()
            .contains("Wrong")
    );
    assert!(
        card["example"]["passing"]["code"]
            .as_str()
            .unwrap()
            .contains("ReadRunQuery")
    );

    let prefix = run_cli(root.path(), &["rules", "architecture/document"]);
    assert!(prefix.status.success());
    let prefix_out = String::from_utf8(prefix.stdout).unwrap();
    assert!(
        prefix_out.contains("architecture/document-role"),
        "{prefix_out}"
    );
    assert!(
        prefix_out.contains("architecture/document-stale"),
        "{prefix_out}"
    );

    let ambiguous = run_cli(root.path(), &["explain", "document"]);
    assert_eq!(ambiguous.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&ambiguous.stderr).contains("Ambiguous rule"),
        "{}",
        String::from_utf8_lossy(&ambiguous.stderr)
    );

    let unknown = run_cli(root.path(), &["explain", "does-not-exist"]);
    assert_eq!(unknown.status.code(), Some(2));
}
