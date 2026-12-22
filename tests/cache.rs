#![cfg(test)]
mod support;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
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

fn assert_cold_warm_equivalent(cwd: &Path, base_args: &[&str]) -> String {
    let mut warm_args = base_args.to_vec();
    warm_args.extend_from_slice(&["--json", "--timings"]);
    let warm = run_cli(cwd, &warm_args);

    let mut cold_args = base_args.to_vec();
    cold_args.extend_from_slice(&["--no-cache", "--json"]);
    let cold = run_cli(cwd, &cold_args);

    assert_eq!(
        warm.status.code(),
        cold.status.code(),
        "Exit status mismatch for {base_args:?}\nwarm stderr: {}\ncold stderr: {}",
        String::from_utf8_lossy(&warm.stderr),
        String::from_utf8_lossy(&cold.stderr)
    );
    let warm_json: Value = serde_json::from_slice(&warm.stdout).unwrap();
    let cold_json: Value = serde_json::from_slice(&cold.stdout).unwrap();
    assert_eq!(
        warm_json, cold_json,
        "JSON output mismatch for {base_args:?}"
    );
    String::from_utf8_lossy(&warm.stderr).into_owned()
}

fn seed_cached_project(root: &Path) -> bool {
    let mut config = String::new();
    let has_native = if let Some(binary) = std::env::var_os("GDSTYLE_TEST_BINARY") {
        let bytes = fs::read(binary).unwrap();
        let hash = format!("{:x}", Sha256::digest(&bytes));
        config.push_str(&format!(
            "[gdstyle]\nexecutable='gdstyle.exe'\nversion='0.8.0'\nsha256='{hash}'\n"
        ));
        true
    } else {
        false
    };
    project(root, &config);
    write(
        root,
        "project.godot",
        "config_version=5\n[application]\nrun/main_scene=\"res://src/app/scenes/main_scene.tscn\"\n",
    );
    write(
        root,
        "src/app/scenes/main_scene.tscn",
        "[gd_scene load_steps=2 format=3]\n[ext_resource type=\"Script\" path=\"res://src/features/combat/nodes/combat_node.gd\" id=\"1\"]\n[node name=\"Main\" type=\"Node\"]\nscript = ExtResource(\"1\")\n",
    );
    write(
        root,
        "src/features/inventory/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\n\n\nstatic func compute_bonus(level: int) -> int:\n\tvar base := level * 2\n\tvar bonus := base + 1\n\treturn bonus\n",
    );
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        "class_name CombatNode\nextends Node\n\n\nfunc _ready() -> void:\n\tvar _value := LootService.compute_bonus(1)\n",
    );
    write(
        root,
        "src/features/combat/docs/guides/combat_guide.md",
        "+++\nreviewed = \"2026-01-01\"\n+++\n# Combat guide\n\n## Summary\n\nExplains combat bonus wiring.\n\n## Key Files\n\n| Path | Purpose |\n| --- | --- |\n| `src/features/combat/nodes/combat_node.gd` | Entry combat node. |\n\n## Procedure\n\n1. Run combat checks.\n\n## Verification\n\n- Run architecture checks.\n\n## Related Documents\n\n- [Summary](#summary).\n",
    );
    has_native
}

#[test]
fn warm_and_cold_runs_produce_identical_json_across_mutations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let has_native = seed_cached_project(root);

    // 1. Initial populate + immediate warm repeat (verifies SQLite creation & snapshot hit).
    assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(root.join(".tools/godot-llm-lint/cache.sqlite3").is_file());
    let warm_timings = assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(
        warm_timings.contains("snapshot=1"),
        "Expected snapshot=1 on unchanged warm run: {warm_timings}"
    );
    assert_cold_warm_equivalent(root, &["duplicates"]);
    if has_native {
        assert_cold_warm_equivalent(root, &["check"]);
        let native_timings = assert_cold_warm_equivalent(root, &["check"]);
        assert!(
            native_timings.contains("native_hits=2"),
            "Expected native_hits=2 on warm check run: {native_timings}"
        );
    }

    // 2. Rewrite identical bytes (touch mtime without content change -> hash hit).
    let loot_path = root.join("src/features/inventory/services/loot_service.gd");
    let loot_bytes = fs::read(&loot_path).unwrap();
    fs::write(&loot_path, &loot_bytes).unwrap();
    assert_cold_warm_equivalent(root, &["architecture"]);

    // 3. Body-only edit introducing a magic literal and duplicate body without changing stub signature.
    write(
        root,
        "src/features/inventory/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\n\n\nstatic func compute_bonus(level: int) -> int:\n\tvar step_a := level + 42\n\tvar step_b := step_a * 3\n\tvar step_c := step_b - 7\n\tvar step_d := step_c + 11\n\treturn step_d\n",
    );
    write(
        root,
        "src/features/combat/services/mirror_service.gd",
        "class_name MirrorService\nextends RefCounted\n\n\nstatic func compute_other(level: int) -> int:\n\tvar step_a := level + 42\n\tvar step_b := step_a * 3\n\tvar step_c := step_b - 7\n\tvar step_d := step_c + 11\n\treturn step_d\n",
    );
    assert_cold_warm_equivalent(root, &["architecture"]);
    assert_cold_warm_equivalent(root, &["duplicates"]);
    if has_native {
        assert_cold_warm_equivalent(root, &["check"]);
    }

    // 4. Public signature edit breaking cross-file caller visibility + scoped check.
    write(
        root,
        "src/features/inventory/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\n\n\nstatic func _compute_bonus(level: int) -> int:\n\treturn level\n",
    );
    assert_cold_warm_equivalent(root, &["architecture"]);
    assert_cold_warm_equivalent(root, &["architecture", "src/features/inventory"]);

    // 5. Edit Key File declared by living doc + delete mirror_service.gd.
    fs::remove_file(root.join("src/features/combat/services/mirror_service.gd")).unwrap();
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        "class_name CombatNode\nextends Node\n\n\nfunc _ready() -> void:\n\tpass\n",
    );
    assert_cold_warm_equivalent(root, &["architecture"]);
    assert_cold_warm_equivalent(root, &["duplicates"]);

    // 6. Policy configuration change invalidates policy fingerprint cleanly.
    write(
        root,
        "llm-lint.godot.toml",
        "version = 1\n[rules]\n\"architecture/unused-file\" = \"off\"\n",
    );
    assert_cold_warm_equivalent(root, &["architecture"]);
}

#[test]
fn uncreatable_cache_file_degrades_gracefully_without_failing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    seed_cached_project(root);
    // Placing a directory at the SQLite file path prevents opening/creating the DB on all OSes
    // (including root inside Linux containers) while remaining a valid non-symlink directory.
    fs::create_dir_all(root.join(".tools/godot-llm-lint/cache.sqlite3")).unwrap();

    assert_cold_warm_equivalent(root, &["architecture"]);
    assert_cold_warm_equivalent(root, &["duplicates"]);
}

fn stale_doc_baseline(cwd: &Path, doc_path: &str) -> String {
    let output = run_cli(cwd, &["architecture", "--json"]);
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|diag| {
            diag["path"].as_str() == Some(doc_path)
                && diag["rule"].as_str() == Some("architecture/document-stale")
        })
        .expect("Expected stale document diagnostic")["document_sources"]["baseline"]
        .as_str()
        .expect("Expected document_sources.baseline")
        .to_owned()
}

#[test]
fn modifying_doc_review_record_invalidates_architecture_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    seed_cached_project(root);
    let guide = "src/features/combat/docs/guides/combat_guide.md";
    write(
        root,
        guide,
        "+++\nreviewed = \"2026-01-01\"\n+++\n# Combat guide\n\n## Summary\n\nExplains combat bonus wiring.\n\n## Key Files\n\n| Path | Purpose |\n| --- | --- |\n| `src/features/combat/nodes/combat_node.gd` | Entry combat node. |\n\n## Prerequisites\n\n- A configured project.\n\n## Steps\n\n1. Open the combat node.\n\n## Validation\n\n- Run architecture checks.\n\n## Related Documents\n\n- [Summary](#summary).\n",
    );

    let review = run_cli(root, &["docs", "review", guide, "--reviewed", "2026-01-01"]);
    assert!(
        review.status.success(),
        "docs review failed: {} {}",
        String::from_utf8_lossy(&review.stdout),
        String::from_utf8_lossy(&review.stderr)
    );
    let record_path = root.join(format!(".llm-lint/doc-reviews/{guide}.json"));
    assert!(record_path.is_file(), "Expected review companion record");

    // Mutate the declared Key File so the guide becomes stale and explains via the companion record.
    write(
        root,
        "src/features/combat/nodes/combat_node.gd",
        "class_name CombatNode\nextends Node\n\n\nfunc _ready() -> void:\n\tvar _value := LootService.compute_bonus(2)\n",
    );

    // Populate the architecture snapshot and confirm a warm repeat hits it.
    assert_cold_warm_equivalent(root, &["architecture"]);
    let warm_timings = assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(
        warm_timings.contains("snapshot=1"),
        "Expected snapshot=1 on unchanged warm run: {warm_timings}"
    );
    assert_eq!(stale_doc_baseline(root, guide), "review_record");

    // Corrupting the review companion must invalidate the architecture snapshot.
    let original_record = fs::read(&record_path).unwrap();
    fs::write(&record_path, b"{").unwrap();
    let corrupted_timings = assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(
        corrupted_timings.contains("snapshot=0"),
        "Expected snapshot=0 after modifying review companion: {corrupted_timings}"
    );
    assert_eq!(stale_doc_baseline(root, guide), "unavailable");

    // Restoring the valid review companion must invalidate the snapshot again.
    fs::write(&record_path, &original_record).unwrap();
    let restored_timings = assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(
        restored_timings.contains("snapshot=0"),
        "Expected snapshot=0 after restoring review companion: {restored_timings}"
    );
    assert_eq!(stale_doc_baseline(root, guide), "review_record");

    // Removing the review companion must also invalidate the snapshot.
    fs::remove_file(&record_path).unwrap();
    let removed_timings = assert_cold_warm_equivalent(root, &["architecture"]);
    assert!(
        removed_timings.contains("snapshot=0"),
        "Expected snapshot=0 after removing review companion: {removed_timings}"
    );
    assert_eq!(stale_doc_baseline(root, guide), "unavailable");
}
