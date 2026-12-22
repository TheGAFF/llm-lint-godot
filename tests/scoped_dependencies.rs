#![cfg(test)]
mod support;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    process::{Command, Output},
};
use support::{project, write};

fn run_cli(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_godot-llm-lint"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

fn run_json(cwd: &Path, args: &[&str]) -> (i32, Value) {
    let mut full_args = args.to_vec();
    full_args.push("--json");
    let output = run_cli(cwd, &full_args);
    let code = output.status.code().unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "Invalid JSON ({err}): stdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (code, value)
}

fn git(cwd: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

fn git_commit(cwd: &Path, message: &str) {
    git(cwd, &["add", "--all"]);
    git(
        cwd,
        &[
            "-c",
            "user.name=Lint Test",
            "-c",
            "user.email=lint-test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            message,
        ],
    );
}

fn diagnostic_tuples(report: &Value) -> BTreeSet<(String, String, String)> {
    report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["path"].as_str().unwrap().to_owned(),
                d["rule"].as_str().unwrap().to_owned(),
                d["actual"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn cross_owner_deleted_resources_and_uids_report_consumer_breaks_on_changed_and_since() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    git(root, &["init", "--quiet"]);
    project(root, "");
    write(
        root,
        "project.godot",
        "config_version=5\n[application]\nrun/main_scene=\"res://src/app/scenes/main_scene.tscn\"\n",
    );
    write(
        root,
        "src/app/scenes/main_scene.tscn",
        "[gd_scene load_steps=3 format=3]\n[ext_resource type=\"Script\" path=\"res://src/features/combat/nodes/combat_node.gd\" id=\"1\"]\n[ext_resource type=\"PackedScene\" path=\"res://src/features/combat/scenes/hud_scene.tscn\" id=\"2\"]\n[node name=\"Main\" type=\"Node\"]\nscript = ExtResource(\"1\")\n[node name=\"Hud\" parent=\".\" instance=ExtResource(\"2\")]\n",
    );
    write(
        root,
        "src/features/inventory/resources/sword_resource.tres",
        "[gd_resource type=\"Resource\" format=3 uid=\"uid://inventory_sword\"]\n",
    );
    write(
        root,
        "src/features/inventory/assets/icons/shield_icon.svg",
        "<svg/>",
    );
    write(
        root,
        "src/features/inventory/assets/icons/shield_icon.svg.import",
        "[remap]\nuid=\"uid://inventory_shield\"\n",
    );
    // Intentionally omit `class_name` on combat_node.gd so it has an unrelated local warning
    // (`architecture/class-name`) that must NOT leak when checking inventory deletions.
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        "extends Node\nconst SWORD = preload(\"res://src/features/inventory/resources/sword_resource.tres\")\n",
    );
    write(
        root,
        "src/features/combat/scenes/hud_scene.tscn",
        "[gd_scene load_steps=2 format=3]\n[ext_resource type=\"Texture2D\" uid=\"uid://inventory_shield\" id=\"1\"]\n[node name=\"Hud\" type=\"Control\"]\n",
    );
    git_commit(root, "initial");

    // Delete both Inventory resources while leaving Combat untouched.
    fs::remove_file(root.join("src/features/inventory/resources/sword_resource.tres")).unwrap();
    fs::remove_file(root.join("src/features/inventory/assets/icons/shield_icon.svg")).unwrap();
    fs::remove_file(root.join("src/features/inventory/assets/icons/shield_icon.svg.import"))
        .unwrap();

    // Cold (--no-cache) and warm (--changed) must both catch both Combat broken references
    // without leaking Combat's unrelated architecture/class-name warning.
    for extra in [&["--changed", "--no-cache"][..], &["--changed"][..]] {
        let mut args = vec!["architecture"];
        args.extend_from_slice(extra);
        let (code, report) = run_json(root, &args);
        assert_eq!(code, 1, "{report}");
        let found = diagnostic_tuples(&report);
        assert!(
            found.contains(&(
                "src/features/combat/nodes/combat_node.gd".into(),
                "architecture/reference".into(),
                "res://src/features/inventory/resources/sword_resource.tres".into(),
            )),
            "Missing res:// broken reference in {found:?}"
        );
        assert!(
            found.contains(&(
                "src/features/combat/scenes/hud_scene.tscn".into(),
                "architecture/reference".into(),
                "uid://inventory_shield".into(),
            )),
            "Missing uid:// broken reference in {found:?}"
        );
        assert!(
            !found
                .iter()
                .any(|(_, rule, _)| rule == "architecture/class-name"),
            "Unrelated file-local warning leaked into scoped run: {found:?}"
        );
    }

    // Commit deletion and verify --since HEAD~1 on a cold cache also catches both breaks.
    git_commit(root, "delete inventory assets");
    let (since_code, since_report) =
        run_json(root, &["architecture", "--since", "HEAD~1", "--no-cache"]);
    assert_eq!(since_code, 1, "{since_report}");
    let since_found = diagnostic_tuples(&since_report);
    assert!(
        since_found.contains(&(
            "src/features/combat/scenes/hud_scene.tscn".into(),
            "architecture/reference".into(),
            "uid://inventory_shield".into(),
        )),
        "Missing uid:// broken reference on --since: {since_found:?}"
    );
}

#[test]
fn cross_owner_signature_break_and_reverse_orphan_detection_work_in_scoped_runs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root, "");
    write(
        root,
        "project.godot",
        "config_version=5\n[application]\nrun/main_scene=\"res://src/app/scenes/main_scene.tscn\"\n",
    );
    write(
        root,
        "src/app/scenes/main_scene.tscn",
        "[gd_scene load_steps=3 format=3]\n[ext_resource type=\"Script\" path=\"res://src/features/combat/nodes/combat_node.gd\" id=\"1\"]\n[ext_resource type=\"Script\" path=\"res://src/features/inventory/calculators/stash_calculator.gd\" id=\"2\"]\n[node name=\"Main\" type=\"Node\"]\nscript = ExtResource(\"1\")\n",
    );
    write(
        root,
        "src/features/inventory/assets/icons/gem_icon.svg",
        "<svg/>",
    );
    write(
        root,
        "src/features/inventory/resources/gem_resource.tres",
        "[gd_resource type=\"Resource\" format=3]\n",
    );
    write(
        root,
        "src/features/inventory/calculators/stash_calculator.gd",
        "class_name StashCalculator\nextends RefCounted\n\nstatic func compute_stash() -> int:\n\treturn compute_step()\n\nstatic func compute_step() -> int:\n\treturn 1\n",
    );
    let combat_connected = "class_name CombatNode\nextends Node\n\nconst GEM_ICON = preload(\"res://src/features/inventory/assets/icons/gem_icon.svg\")\nconst GEM_DATA = preload(\"res://src/features/inventory/resources/gem_resource.tres\")\n\nfunc _ready() -> void:\n\tStashCalculator.compute_stash()\n\tStashCalculator.compute_step()\n";
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        combat_connected,
    );

    let (base_code, base_report) = run_json(root, &["architecture"]);
    assert_eq!(base_code, 0, "{base_report}");
    assert_eq!(base_report["warnings"], 0, "{base_report}");

    // 1. Forward visibility break: privatizing StashCalculator._compute_step while scoping to inventory
    // must report the broken call site on CombatNode.
    write(
        root,
        "src/features/inventory/calculators/stash_calculator.gd",
        "class_name StashCalculator\nextends RefCounted\n\nstatic func compute_stash() -> int:\n\treturn _compute_step()\n\nstatic func _compute_step() -> int:\n\treturn 1\n",
    );
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        &combat_connected.replace("compute_step", "_compute_step"),
    );
    let (vis_code, vis_report) = run_json(root, &["architecture", "src/features/inventory"]);
    assert_eq!(vis_code, 1, "{vis_report}");
    let vis_found = diagnostic_tuples(&vis_report);
    assert!(
        vis_found.iter().any(
            |(path, rule, _)| path == "src/features/combat/nodes/combat_node.gd"
                && rule == "architecture/private-member-access"
        ),
        "Expected cross-owner private-member-access in {vis_found:?}"
    );

    // Restore clean baseline and warm the cache.
    write(
        root,
        "src/features/inventory/calculators/stash_calculator.gd",
        "class_name StashCalculator\nextends RefCounted\n\nstatic func compute_stash() -> int:\n\treturn compute_step()\n\nstatic func compute_step() -> int:\n\treturn 1\n",
    );
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        combat_connected,
    );
    assert_eq!(run_json(root, &["architecture"]).0, 0);

    // 2. Reverse orphan detection: Combat drops its references to Inventory's helper, asset, and
    // resource, then checks only src/features/combat.
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        "class_name CombatNode\nextends Node\n",
    );
    let (rev_code, rev_report) = run_json(root, &["architecture", "src/features/combat"]);
    assert_eq!(rev_code, 1, "{rev_report}");
    let rev_found = diagnostic_tuples(&rev_report);
    assert!(
        rev_found.iter().any(|(path, rule, _)| {
            path == "src/features/inventory/calculators/stash_calculator.gd"
                && rule == "architecture/member-underscore-required"
        }),
        "Expected reverse member-underscore-required on inventory in {rev_found:?}"
    );
    assert!(
        rev_found.iter().any(|(path, rule, _)| {
            path == "src/features/inventory/assets/icons/gem_icon.svg"
                && rule == "architecture/unused-asset"
        }),
        "Expected newly orphaned inventory asset in {rev_found:?}"
    );
    assert!(
        rev_found.iter().any(|(path, rule, _)| {
            path == "src/features/inventory/resources/gem_resource.tres"
                && rule == "architecture/unused-file"
        }),
        "Expected newly orphaned inventory resource file in {rev_found:?}"
    );
}

#[test]
fn unused_file_distinguishes_dead_and_test_only_production_files_and_honors_keep() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "src/features/ui/scenes/kept_scene.tscn",
        "[gd_scene format=3]\n[node name=\"Kept\" type=\"Control\"]\n",
    );
    project(
        root,
        "[[unused.keep]]\npath = \"src/features/ui/scenes/kept_scene.tscn\"\nreason = \"In-progress screen owned by sibling task\"\n",
    );
    write(
        root,
        "project.godot",
        "config_version=5\n[application]\nrun/main_scene=\"res://src/app/scenes/main_scene.tscn\"\n",
    );
    write(
        root,
        "src/app/scenes/main_scene.tscn",
        "[gd_scene load_steps=2 format=3]\n[ext_resource type=\"Shader\" path=\"res://src/features/ui/shaders/live.gdshader\" id=\"1\"]\n[node name=\"Main\" type=\"Node\"]\n",
    );
    write(
        root,
        "src/features/ui/shaders/live.gdshader",
        "#include \"shared.gdshaderinc\"\nshader_type canvas_item;\n",
    );
    write(
        root,
        "src/features/ui/shaders/shared.gdshaderinc",
        "// Shared shader helper\n",
    );
    write(
        root,
        "src/features/ui/scenes/retired_modal_scene.tscn",
        "[gd_scene format=3]\n[node name=\"Retired\" type=\"Control\"]\n",
    );
    write(
        root,
        "src/features/ui/scenes/harness_only_scene.tscn",
        "[gd_scene format=3]\n[node name=\"HarnessOnly\" type=\"Control\"]\n",
    );
    write(
        root,
        "src/features/ui/testing/modal_capture_test_harness.gd",
        "extends SceneTree\nconst TARGET = preload(\"res://src/features/ui/scenes/harness_only_scene.tscn\")\n",
    );

    let (code, report) = run_json(root, &["architecture"]);
    assert_eq!(code, 0, "unused-file defaults to warning: {report}");
    assert_eq!(report["errors"], 0, "{report}");
    let unused_files: BTreeSet<(String, String, String)> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["rule"] == "architecture/unused-file")
        .map(|d| {
            (
                d["path"].as_str().unwrap().to_owned(),
                d["severity"].as_str().unwrap().to_owned(),
                d["actual"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        unused_files,
        BTreeSet::from([
            (
                "src/features/ui/scenes/harness_only_scene.tscn".into(),
                "warning".into(),
                "Only reachable from test or capture scripts".into(),
            ),
            (
                "src/features/ui/scenes/retired_modal_scene.tscn".into(),
                "warning".into(),
                "No reachable Godot consumer".into(),
            ),
        ])
    );
}
