#![cfg(test)]
mod support;
use godot_llm_lint::features::{
    architecture::helpers::analyze_project, configuration::helpers::discover_project,
};
use serde_json::Value;
use std::{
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

#[test]
fn backward_compatibility_without_manifests_or_enabled_rules_emits_zero_findings() {
    let root = tempfile::tempdir().unwrap();
    let proj = project(root.path(), "");
    write(
        root.path(),
        "src/features/combat/queries/read_combat_query.gd",
        "class_name ReadCombatQuery\nextends RefCounted\nstatic func get_combat() -> int:\n\treturn ReadInventoryQuery.get_slots()\n",
    );
    write(
        root.path(),
        "src/features/inventory/queries/read_inventory_query.gd",
        "class_name ReadInventoryQuery\nextends RefCounted\nstatic func get_slots() -> int:\n\treturn ReadCombatQuery.get_combat()\n",
    );
    let report = analyze_project(&proj, &[]).unwrap();
    assert_eq!(report.errors, 0, "{:?}", report.diagnostics);
    assert_eq!(report.warnings, 0, "{:?}", report.diagnostics);
}

#[test]
fn manifest_validation_enforces_unique_filename_placement_schema_and_patterns() {
    let root = tempfile::tempdir().unwrap();
    let proj = project(
        root.path(),
        "[rules]\n\"architecture/feature-dependency\" = \"error\"\n",
    );
    write(
        root.path(),
        "src/features/combat/feature.toml",
        "depends_on = []\n",
    );
    write(
        root.path(),
        "src/features/combat/services/combat_service.gd",
        "class_name CombatService\nextends RefCounted\n",
    );
    write(
        root.path(),
        "src/features/inventory/wrong.feature.toml",
        "depends_on = []\n",
    );
    write(
        root.path(),
        "src/features/inventory/services/inventory_service.gd",
        "class_name InventoryService\nextends RefCounted\n",
    );
    write(
        root.path(),
        "src/features/loot/loot.feature.toml",
        concat!(
            "extra_key = true\n",
            "depends_on = [\"loot\", \"shared\", \"app\", \"ghost\", \"combat\", \"combat\"]\n",
            "public = [\"services/**\", \"testing/test_loot.gd\", \"services/missing.gd\"]\n",
        ),
    );
    write(
        root.path(),
        "src/features/loot/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\n",
    );
    write(
        root.path(),
        "src/features/loot/testing/test_loot.gd",
        "extends RefCounted\n",
    );
    let report = analyze_project(&proj, &[]).unwrap();
    let contract_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/feature-contract")
        .collect();
    // Misplaced/misnamed manifests
    assert!(contract_diags.iter().any(|d| {
        d.path == "src/features/combat/feature.toml"
            && d.expected
                .contains("src/features/combat/combat.feature.toml")
    }));
    assert!(contract_diags.iter().any(|d| {
        d.path == "src/features/inventory/wrong.feature.toml"
            && d.expected
                .contains("src/features/inventory/inventory.feature.toml")
    }));
    // Missing manifests when feature-dependency is enabled
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/combat" && d.actual.contains("Missing"))
    );
    // Schema & pattern errors inside loot.feature.toml
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "extra_key")
    );
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "loot")
    );
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "shared")
    );
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "app")
    );
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "ghost")
    );
    assert!(
        contract_diags
            .iter()
            .any(|d| d.path == "src/features/loot/loot.feature.toml" && d.item == "services/**")
    );
    assert!(contract_diags.iter().any(
        |d| d.path == "src/features/loot/loot.feature.toml" && d.item == "testing/test_loot.gd"
    ));
    assert!(contract_diags.iter().any(
        |d| d.path == "src/features/loot/loot.feature.toml" && d.item == "services/missing.gd"
    ));
}

#[test]
fn feature_dependency_checks_class_preload_scene_uid_and_dynamic_load_while_exempting_shared_app_and_tests()
 {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/combat/combat.feature.toml",
        "depends_on = []\npublic = [\"services/combat_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/combat/services/combat_service.gd",
        concat!(
            "class_name CombatService\n",
            "extends RefCounted\n",
            "const ICON = preload(\"uid://inv_sword\")\n",
            "static func run(path: String) -> int:\n",
            "\tvar _shared := SharedMathHelpers.one()\n",
            "\tvar _dyn = load(path)\n",
            "\treturn InventoryService.max_slots() + _shared\n",
        ),
    );
    write(
        root.path(),
        "src/features/combat/testing/test_combat.gd",
        "extends RefCounted\nstatic func check() -> int:\n\treturn LootService.bonus()\n",
    );
    write(
        root.path(),
        "src/features/inventory/inventory.feature.toml",
        "depends_on = []\npublic = [\"services/inventory_service.gd\", \"resources/*_resource.tres\"]\n",
    );
    write(
        root.path(),
        "src/features/inventory/services/inventory_service.gd",
        "class_name InventoryService\nextends RefCounted\nstatic func max_slots() -> int:\n\treturn 8\n",
    );
    write(
        root.path(),
        "src/features/inventory/resources/sword_resource.tres",
        "[gd_resource type=\"Resource\" format=3 uid=\"uid://inv_sword\"]\n",
    );
    write(
        root.path(),
        "src/features/loot/loot.feature.toml",
        "depends_on = []\npublic = [\"services/loot_service.gd\", \"resources/*_resource.tres\"]\n",
    );
    write(
        root.path(),
        "src/features/loot/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\nstatic func bonus() -> int:\n\treturn 2\n",
    );
    write(
        root.path(),
        "src/features/loot/resources/gem_resource.tres",
        "[gd_resource type=\"Resource\" format=3]\n",
    );
    write(
        root.path(),
        "src/shared/helpers/shared_math_helpers.gd",
        "class_name SharedMathHelpers\nextends RefCounted\nstatic func one() -> int:\n\treturn 1\n",
    );
    write(
        root.path(),
        "src/app/services/app_service.gd",
        "class_name AppService\nextends RefCounted\nstatic func go() -> int:\n\treturn LootService.bonus()\n",
    );
    let proj = project(
        root.path(),
        concat!(
            "[rules]\n",
            "\"architecture/feature-dependency\" = \"error\"\n",
            "[[dynamic_loads]]\n",
            "path = \"src/features/combat/services/combat_service.gd\"\n",
            "item = \"run\"\n",
            "roots = [\"res://src/features/loot/resources\"]\n",
            "extensions = [\"tres\"]\n",
            "reason = \"Load loot resource dynamically\"\n",
        ),
    );
    let report = analyze_project(&proj, &[]).unwrap();
    let dep_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/feature-dependency")
        .collect();
    // Expect findings for uid://inv_sword, InventoryService, and dynamic load into loot
    assert!(
        dep_diags
            .iter()
            .any(|d| d.actual == "src/features/inventory/resources/sword_resource.tres")
    );
    assert!(
        dep_diags
            .iter()
            .any(|d| d.actual == "src/features/inventory/services/inventory_service.gd")
    );
    assert!(
        dep_diags
            .iter()
            .any(|d| d.actual == "src/features/loot/resources/gem_resource.tres")
    );
    // shared, app, and testing must NOT trigger feature-dependency
    assert!(
        !dep_diags
            .iter()
            .any(|d| d.actual.starts_with("src/shared/"))
    );
    assert!(
        !dep_diags
            .iter()
            .any(|d| d.path == "src/app/services/app_service.gd")
    );
    assert!(
        !dep_diags
            .iter()
            .any(|d| d.path == "src/features/combat/testing/test_combat.gd")
    );
}

#[test]
fn feature_private_access_enforces_exact_and_narrow_globs_for_features_and_app() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/combat/combat.feature.toml",
        "depends_on = [\"inventory\"]\npublic = [\"services/combat_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/combat/services/combat_service.gd",
        concat!(
            "class_name CombatService\n",
            "extends RefCounted\n",
            "const SWORD = preload(\"res://src/features/inventory/resources/sword_resource.tres\")\n",
            "static func run() -> int:\n",
            "\treturn InventoryService.max_slots() + InventoryInternalHelpers.secret()\n",
        ),
    );
    write(
        root.path(),
        "src/features/inventory/inventory.feature.toml",
        "depends_on = []\npublic = [\"services/inventory_service.gd\", \"resources/*_resource.tres\"]\n",
    );
    write(
        root.path(),
        "src/features/inventory/services/inventory_service.gd",
        "class_name InventoryService\nextends RefCounted\nstatic func max_slots() -> int:\n\treturn InventoryInternalHelpers.secret()\n",
    );
    write(
        root.path(),
        "src/features/inventory/helpers/inventory_internal_helpers.gd",
        "class_name InventoryInternalHelpers\nextends RefCounted\nstatic func secret() -> int:\n\treturn 8\n",
    );
    write(
        root.path(),
        "src/features/inventory/resources/sword_resource.tres",
        "[gd_resource type=\"Resource\" format=3]\n",
    );
    write(
        root.path(),
        "src/features/inventory/testing/test_inventory.gd",
        "extends RefCounted\nstatic func check() -> int:\n\treturn InventoryInternalHelpers.secret()\n",
    );
    write(
        root.path(),
        "src/app/services/app_service.gd",
        "class_name AppService\nextends RefCounted\nstatic func run() -> int:\n\treturn InventoryService.max_slots() + InventoryInternalHelpers.secret()\n",
    );
    let proj = project(
        root.path(),
        "[rules]\n\"architecture/feature-private-access\" = \"error\"\n",
    );
    let report = analyze_project(&proj, &[]).unwrap();
    let priv_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/feature-private-access")
        .collect();
    assert_eq!(priv_diags.len(), 2, "{priv_diags:?}");
    assert!(priv_diags.iter().any(
        |d| d.path == "src/features/combat/services/combat_service.gd"
            && d.actual == "src/features/inventory/helpers/inventory_internal_helpers.gd"
    ));
    assert!(
        priv_diags
            .iter()
            .any(|d| d.path == "src/app/services/app_service.gd"
                && d.actual == "src/features/inventory/helpers/inventory_internal_helpers.gd")
    );
}

#[test]
fn dependency_cycle_detects_cycles_and_allows_acyclic_diamonds() {
    // 1) Acyclic diamond: a -> b, a -> c, b -> d, c -> d (must pass with 0 cycle findings)
    let diamond_root = tempfile::tempdir().unwrap();
    write(
        diamond_root.path(),
        "src/features/alpha/services/alpha_service.gd",
        "class_name AlphaService\nextends RefCounted\nstatic func f() -> int:\n\treturn BetaService.f() + GammaService.f()\n",
    );
    write(
        diamond_root.path(),
        "src/features/beta/services/beta_service.gd",
        "class_name BetaService\nextends RefCounted\nstatic func f() -> int:\n\treturn DeltaService.f()\n",
    );
    write(
        diamond_root.path(),
        "src/features/gamma/services/gamma_service.gd",
        "class_name GammaService\nextends RefCounted\nstatic func f() -> int:\n\treturn DeltaService.f()\n",
    );
    write(
        diamond_root.path(),
        "src/features/delta/services/delta_service.gd",
        "class_name DeltaService\nextends RefCounted\nstatic func f() -> int:\n\treturn 1\n",
    );
    let diamond_proj = project(
        diamond_root.path(),
        "[rules]\n\"architecture/dependency-cycle\" = \"error\"\n",
    );
    let diamond_report = analyze_project(&diamond_proj, &[]).unwrap();
    assert!(
        !diamond_report
            .counts
            .contains_key("architecture/dependency-cycle"),
        "{:?}",
        diamond_report.diagnostics
    );

    // 2) 3-cycle without manifests (runtime code only: alpha -> beta -> gamma -> alpha)
    let cycle_root = tempfile::tempdir().unwrap();
    write(
        cycle_root.path(),
        "src/features/alpha/services/alpha_service.gd",
        "class_name AlphaService\nextends RefCounted\nstatic func f() -> int:\n\treturn BetaService.f()\n",
    );
    write(
        cycle_root.path(),
        "src/features/beta/services/beta_service.gd",
        "class_name BetaService\nextends RefCounted\nstatic func f() -> int:\n\treturn GammaService.f()\n",
    );
    write(
        cycle_root.path(),
        "src/features/gamma/services/gamma_service.gd",
        "class_name GammaService\nextends RefCounted\nstatic func f() -> int:\n\treturn AlphaService.f()\n",
    );
    let cycle_proj = project(
        cycle_root.path(),
        "[rules]\n\"architecture/dependency-cycle\" = \"error\"\n",
    );
    let cycle_report = analyze_project(&cycle_proj, &[]).unwrap();
    let cycle_diags: Vec<_> = cycle_report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/dependency-cycle")
        .collect();
    assert_eq!(cycle_diags.len(), 3, "{cycle_diags:?}");
    assert!(
        cycle_diags.iter().any(
            |d| d.path == "src/features/alpha" && d.actual == "alpha -> beta -> gamma -> alpha"
        )
    );

    // 3) Declared-only cycle (no runtime code imports yet)
    let decl_root = tempfile::tempdir().unwrap();
    write(
        decl_root.path(),
        "src/features/alpha/alpha.feature.toml",
        "depends_on = [\"beta\"]\npublic = []\n",
    );
    write(
        decl_root.path(),
        "src/features/beta/beta.feature.toml",
        "depends_on = [\"alpha\"]\npublic = []\n",
    );
    let decl_proj = project(
        decl_root.path(),
        "[rules]\n\"architecture/dependency-cycle\" = \"error\"\n",
    );
    let decl_report = analyze_project(&decl_proj, &[]).unwrap();
    let decl_diags: Vec<_> = decl_report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/dependency-cycle")
        .collect();
    assert_eq!(decl_diags.len(), 2, "{decl_diags:?}");
    assert!(
        decl_diags
            .iter()
            .any(|d| d.path == "src/features/alpha/alpha.feature.toml"
                && d.actual == "alpha -> beta -> alpha")
    );
}

#[test]
fn dependency_stale_reports_exact_line_and_clears_when_used() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/combat/combat.feature.toml",
        "depends_on = [\n\t\"inventory\",\n\t\"loot\",\n]\npublic = [\"services/combat_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/combat/services/combat_service.gd",
        "class_name CombatService\nextends RefCounted\nstatic func run() -> int:\n\treturn InventoryService.max_slots()\n",
    );
    write(
        root.path(),
        "src/features/inventory/inventory.feature.toml",
        "depends_on = []\npublic = [\"services/inventory_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/inventory/services/inventory_service.gd",
        "class_name InventoryService\nextends RefCounted\nstatic func max_slots() -> int:\n\treturn 8\n",
    );
    write(
        root.path(),
        "src/features/loot/loot.feature.toml",
        "depends_on = []\npublic = [\"services/loot_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/loot/services/loot_service.gd",
        "class_name LootService\nextends RefCounted\nstatic func bonus() -> int:\n\treturn 2\n",
    );
    let proj = project(
        root.path(),
        "[rules]\n\"architecture/dependency-stale\" = \"error\"\n",
    );
    let report = analyze_project(&proj, &[]).unwrap();
    let stale: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/dependency-stale")
        .collect();
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert_eq!(stale[0].path, "src/features/combat/combat.feature.toml");
    assert_eq!(stale[0].line, 3);
    assert_eq!(stale[0].item, "loot");
}

#[test]
fn feature_fan_out_enforces_direct_leaf_zero_external_files_and_transitive_limits() {
    let root = tempfile::tempdir().unwrap();
    // alpha -> beta (2 files), alpha -> gamma (1 file); beta -> delta; gamma -> delta
    // Direct fan-out of alpha = 2; external files = 3; transitive closure = {beta, gamma, delta} = 3 (diamond deduplicated!)
    // Direct fan-out of delta = 0; direct fan-out of beta = 1 (violates leaf override max = 0!)
    write(
        root.path(),
        "src/features/alpha/alpha.feature.toml",
        "depends_on = [\"beta\", \"gamma\"]\npublic = []\n",
    );
    write(
        root.path(),
        "src/features/alpha/services/alpha_service.gd",
        "class_name AlphaService\nextends RefCounted\nstatic func f() -> int:\n\treturn BetaService.f() + BetaExtraHelpers.g() + GammaService.f()\n",
    );
    write(
        root.path(),
        "src/features/beta/beta.feature.toml",
        "depends_on = [\"delta\"]\npublic = [\"services/beta_service.gd\", \"helpers/beta_extra_helpers.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/beta/services/beta_service.gd",
        "class_name BetaService\nextends RefCounted\nstatic func f() -> int:\n\treturn DeltaService.f()\n",
    );
    write(
        root.path(),
        "src/features/beta/helpers/beta_extra_helpers.gd",
        "class_name BetaExtraHelpers\nextends RefCounted\nstatic func g() -> int:\n\treturn 1\n",
    );
    write(
        root.path(),
        "src/features/gamma/gamma.feature.toml",
        "depends_on = [\"delta\"]\npublic = [\"services/gamma_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/gamma/services/gamma_service.gd",
        "class_name GammaService\nextends RefCounted\nstatic func f() -> int:\n\treturn DeltaService.f()\n",
    );
    write(
        root.path(),
        "src/features/delta/delta.feature.toml",
        "depends_on = []\npublic = [\"services/delta_service.gd\"]\n",
    );
    write(
        root.path(),
        "src/features/delta/services/delta_service.gd",
        "class_name DeltaService\nextends RefCounted\nstatic func f() -> int:\n\treturn 1\n",
    );
    let proj = project(
        root.path(),
        concat!(
            "[rules.\"architecture/feature-fan-out\"]\n",
            "level = \"error\"\n",
            "options = { max = 1, max_external_files = 2, max_transitive = 2 }\n",
            "[[overrides]]\n",
            "includes = [\"src/features/beta/**\", \"src/features/delta/**\"]\n",
            "[overrides.rules.\"architecture/feature-fan-out\"]\n",
            "level = \"error\"\n",
            "options = { max = 0 }\n",
        ),
    );
    let report = analyze_project(&proj, &[]).unwrap();
    let fan_out: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/feature-fan-out")
        .collect();
    // alpha breaches direct (2 > 1), external_files (3 > 2), and transitive (3 > 2)
    assert!(
        fan_out
            .iter()
            .any(|d| d.path == "src/features/alpha/alpha.feature.toml"
                && d.item == "direct"
                && d.actual.contains("beta: 2 files")
                && d.actual.contains("gamma: 1 file"))
    );
    assert!(
        fan_out
            .iter()
            .any(|d| d.path == "src/features/alpha/alpha.feature.toml"
                && d.item == "external_files"
                && d.actual.starts_with("3 external feature files"))
    );
    assert!(
        fan_out
            .iter()
            .any(|d| d.path == "src/features/alpha/alpha.feature.toml"
                && d.item == "transitive"
                && d.actual.starts_with("3 transitive features"))
    );
    // beta breaches leaf max = 0, while delta (0 deps) passes!
    assert!(
        fan_out
            .iter()
            .any(|d| d.path == "src/features/beta/beta.feature.toml" && d.item == "direct")
    );
    assert!(
        !fan_out
            .iter()
            .any(|d| d.path == "src/features/delta/delta.feature.toml")
    );

    // Invalid option type fails project discovery
    let bad_root = tempfile::tempdir().unwrap();
    write(bad_root.path(), "project.godot", "config_version=5\n");
    std::fs::create_dir_all(bad_root.path().join("src")).unwrap();
    write(
        bad_root.path(),
        "llm-lint.godot.toml",
        "version = 1\n[rules.\"architecture/feature-fan-out\"]\nlevel = \"error\"\noptions = { unknown = 1 }\n",
    );
    assert!(discover_project(bad_root.path(), None).is_err());
}

#[test]
fn scoped_changed_and_cache_surface_manifest_edit_breakages() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    git(root, &["init", "--quiet"]);
    project(
        root,
        concat!(
            "[rules]\n",
            "\"architecture/feature-dependency\" = \"error\"\n",
            "\"architecture/feature-private-access\" = \"error\"\n",
            "\"architecture/dependency-stale\" = \"error\"\n",
        ),
    );
    write(
        root,
        "src/features/combat/combat.feature.toml",
        "depends_on = [\"inventory\"]\npublic = [\"queries/read_combat_query.gd\"]\n",
    );
    write(
        root,
        "src/features/combat/queries/read_combat_query.gd",
        "class_name ReadCombatQuery\nextends RefCounted\nstatic func get_combat() -> int:\n\treturn ReadInventoryQuery.get_slots()\n",
    );
    write(
        root,
        "src/features/inventory/inventory.feature.toml",
        "depends_on = []\npublic = [\"queries/read_inventory_query.gd\"]\n",
    );
    write(
        root,
        "src/features/inventory/queries/read_inventory_query.gd",
        "class_name ReadInventoryQuery\nextends RefCounted\nstatic func get_slots() -> int:\n\treturn 2\n",
    );
    git_commit(root, "initial");

    // Warm the cache on clean baseline
    let (code, initial) = run_json(root, &["architecture"]);
    assert_eq!(code, 0, "{initial}");

    // Now un-export ReadInventoryQuery in inventory.feature.toml only
    write(
        root,
        "src/features/inventory/inventory.feature.toml",
        "depends_on = []\npublic = []\n",
    );
    // Scoped --changed check (only inventory.feature.toml changed) must invalidate cache and catch combat's broken access!
    let (code, changed) = run_json(root, &["architecture", "--changed"]);
    assert_eq!(code, 1, "{changed}");
    let diags = changed["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["rule"] == "architecture/feature-private-access"
                && d["path"] == "src/features/combat/queries/read_combat_query.gd"),
        "{diags:?}"
    );
}
