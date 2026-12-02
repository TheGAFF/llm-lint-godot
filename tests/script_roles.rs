#![cfg(test)]
mod support;

use godot_llm_lint::features::architecture::helpers::analyze_project;
use support::{project, write};

#[test]
fn tooling_scripts_accept_all_script_roles_and_languages_in_subfolders() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("tools")).unwrap();
    let configured = project(root.path(), "tooling_roots = ['tools']\n");
    write(
        root.path(),
        "src/shared/helpers/value_helpers.gd",
        "extends RefCounted\n",
    );
    for path in [
        "tools/enemies/honey_tank/honey_tank_verifier.py",
        "tools/enemies/honey_tank/honey_tank_rig.py",
        "tools/enemies/honey_tank/honey_tank_motion.py",
        "tools/enemies/honey_tank/honey_tank_geometry.py",
        "tools/enemies/honey_tank/honey_tank_rig_test.py",
        "tools/localization/amber_anchor/amber_anchor_localization.py",
        "tools/captures/big_bomb_capture.py",
        "tools/release/package_builder.py",
        "tools/art/art_policy_helper.py",
        "tools/art/enemy_art_checker.py",
        "tools/ci/workspace_cleanup_runner.py",
        "tools/ci/bootstrap_runner.ps1",
        "tools/ci/check_style_checker.ps1",
        "tools/custom_levels/identity_verifier.mjs",
        "tools/ci/publish_runner.sh",
    ] {
        write(root.path(), path, "");
    }
    write(
        root.path(),
        "tools/README.md",
        "# Tools\n\nSee [runner](ci/bootstrap_runner.ps1).\n",
    );
    let report = analyze_project(&configured, &[]).unwrap();
    assert_eq!(report.errors, 0, "{:?}", report.diagnostics);
}

#[test]
fn root_tooling_scripts_and_missing_script_suffixes_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "tools/root_runner.py", "");
    let configured = project(
        root.path(),
        "tooling_roots = ['tools']\n[[entrypoints]]\npath = 'tools/root_runner.py'\nreason = 'Attempted root exemption'\n",
    );
    for path in [
        "tools/ci/bootstrap.ps1",
        "tools/enemies/verify_honey_tank.py",
        "tools/enemies/boss_cast_rigs.py",
        "tools/custom_levels/verify_identity.mjs",
        "tools/ci/CamelCase_runner.py",
    ] {
        write(root.path(), path, "");
    }
    let report = analyze_project(&configured, &[]).unwrap();
    assert_eq!(report.counts["architecture/role-placement"], 1);
    assert_eq!(report.counts["architecture/role-filename"], 5);
    assert_eq!(report.counts["architecture/file-name"], 1);
    assert!(report.diagnostics.iter().any(|item| {
        item.rule == "architecture/role-placement"
            && item.path == "tools/root_runner.py"
            && item.expected == "tools/<subfolder>/root_runner.py"
    }));
    assert!(report.diagnostics.iter().any(|item| {
        item.rule == "architecture/role-filename"
            && item.path == "tools/enemies/verify_honey_tank.py"
            && item.expected == "tools/enemies/honey_tank_verifier.py"
    }));
    assert!(report.diagnostics.iter().any(|item| {
        item.rule == "architecture/role-filename"
            && item.path == "tools/enemies/boss_cast_rigs.py"
            && item.expected == "tools/enemies/boss_cast_rig.py"
    }));
}

#[test]
fn bundle_enabled_tooling_roots_enforce_subfolders_and_readme_links() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("tools")).unwrap();
    let configured = project(
        root.path(),
        "tooling_roots = ['tools']\n[bundles]\nowners = ['tools']\nmax_files = 2\n",
    );
    write(root.path(), "tools/root_runner.py", "");
    write(root.path(), "tools/ci/one_runner.py", "");
    write(root.path(), "tools/ci/two_runner.py", "");
    write(root.path(), "tools/ci/three_runner.py", "");
    write(
        root.path(),
        "tools/README.md",
        "[missing](ci/missing_runner.py)\n",
    );
    let report = analyze_project(&configured, &[]).unwrap();
    assert_eq!(report.counts["architecture/bundle-placement"], 1);
    assert_eq!(report.counts["architecture/bundle-size"], 1);
    assert_eq!(report.counts["architecture/document-reference"], 1);
    assert!(!report.counts.contains_key("architecture/document-role"));
}
