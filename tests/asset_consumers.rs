#![cfg(test)]
mod support;
use godot_llm_lint::features::architecture::helpers::analyze_project;
use std::collections::BTreeSet;
use support::{project, write};

#[test]
fn only_reachable_godot_consumers_keep_owned_assets() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "export_presets.cfg",
        "[preset.0]\ninclude_filter=\"*.png\"\n[preset.0.options]\nlauncher_icons/main_192x192=\"res://src/launcher.png\"\n",
    );
    write(
        root,
        "src/main.tscn",
        "[gd_scene format=3]\n[ext_resource type=\"Texture2D\" uid=\"uid://sprout\" id=\"1\"]\n",
    );
    write(
        root,
        "src/live.svg.import",
        "[remap]\nuid=\"uid://sprout\"\n",
    );
    write(
        root,
        "src/testing/test_portraits.gd",
        "extends Node\nfunc pick(id: String):\n\treturn load(\"res://src/portraits/%s.svg\" % id)\n",
    );
    write(
        root,
        "addons/editor/plugin.cfg",
        "[plugin]\nscript=\"plugin.gd\"\n",
    );
    write(
        root,
        "addons/editor/plugin.gd",
        "extends EditorPlugin\nconst ICON = preload(\"res://addons/editor/used.svg\")\n",
    );
    write(
        root,
        "src/dead.tres",
        "[gd_resource format=3]\n[ext_resource path=\"dead2.tres\" id=\"1\"]\n[ext_resource path=\"orphan.png\" id=\"2\"]\n",
    );
    write(
        root,
        "src/dead2.tres",
        "[gd_resource format=3]\n[ext_resource path=\"dead.tres\" id=\"1\"]\n",
    );
    write(root, "guide.html", "<img src=\"src/live.png\">");
    write(root, "tools/author.py", "texture = 'src/orphan.png'\n");
    for path in [
        "src/live.svg",
        "src/live.png",
        "src/launcher.png",
        "src/splash.png",
        "src/orphan.png",
        "src/portraits/leaf.svg",
        "src/portraits/dead.png",
        "addons/editor/used.svg",
        "tools/source.png",
    ] {
        write(root, path, "asset");
    }
    let game = project(
        root,
        r#"
plugin_roots = ["addons/editor"]
tooling_roots = ["tools"]
[[dynamic_loads]]
path = "src/testing/test_portraits.gd"
item = "pick"
roots = ["res://src/portraits"]
extensions = ["svg"]
reason = "Select a portrait by ID"
[unused]
reference_files = ["guide.html"]
"#,
    );
    write(
        root,
        "project.godot",
        "[application]\nrun/main_scene=\"res://src/main.tscn\"\nboot_splash/image=\"res://src/splash.png\"\n[editor_plugins]\nenabled=PackedStringArray(\"res://addons/editor/plugin.cfg\")\n",
    );
    let report = analyze_project(&game, &[]).unwrap();
    let unused: BTreeSet<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/unused-asset")
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(
        unused,
        BTreeSet::from(["src/live.png", "src/orphan.png", "src/portraits/dead.png"])
    );
}

#[test]
fn asset_removal_repairs_cross_owner_document_references() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = project(root, "");
    let png = "src/features/art/leaf_icon.png";
    let svg = "src/features/art/leaf_icon.svg";
    let doc = "src/features/ui/docs/references/art_reference.md";
    write(root, svg, "svg");
    write(root, png, "png");
    write(root, &format!("{png}.import"), "[remap]\n");
    write(
        root,
        "project.godot",
        &format!("[application]\nconfig/icon=\"res://{svg}\"\n"),
    );
    write(root, doc, &format!("# Portraits\n\n![Leaf](res://{png})\n"));
    let run = |scope: &[String]| analyze_project(&game, scope).unwrap().diagnostics;
    for scope in [vec![], vec![png.into()], vec!["src/features/art".into()]] {
        let ds = run(&scope);
        assert!(ds.iter().any(|d| d.path == png
            && d.rule == "architecture/unused-asset"
            && d.expected.contains(".png.import")));
        assert!(
            ds.iter()
                .any(|d| d.path == doc && d.line == 3 && d.actual.contains("no reachable"))
        );
    }
    std::fs::remove_file(root.join(png)).unwrap();
    let ds = run(&["src/features/art".into()]);
    assert!(
        ds.iter()
            .any(|d| d.path == doc && d.actual.contains("missing"))
    );
    write(root, doc, &format!("# Portraits\n\n![Leaf](res://{svg})\n"));
    write(
        root,
        "README.md",
        "[ok](src/features/ui/docs/references/art_reference.md#portraits)\n[bad heading](src/features/ui/docs/references/art_reference.md#lost)\n\n[unused-definition]: src/features/art/LEAF_icon.svg\n\nHistorical local report .tools/run.xml. Asset src/features/art/leaf_icon.svg: loaded.\n",
    );
    write(
        root,
        "AGENTS.md",
        "[capture](.tools/scratch.png)\n\n```\n[example](missing.md)\n```\n",
    );
    let ds = run(&[]);
    let refs: BTreeSet<_> = ds
        .iter()
        .filter(|d| d.rule == "architecture/document-reference")
        .map(|d| (d.path.as_str(), d.line))
        .collect();
    assert_eq!(
        refs,
        BTreeSet::from([("README.md", 2), ("README.md", 4), ("AGENTS.md", 1)])
    );
}

#[test]
fn ignored_local_output_cannot_satisfy_a_clean_checkout_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = project(root, "");
    assert!(
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    write(root, ".gitignore", "/captures/\n");
    write(root, "captures/old.png", "local capture");
    write(root, "docs/portrait image.png", "checked in evidence");
    write(
        root,
        "docs/untracked.png",
        "local capture outside ignore patterns",
    );
    assert!(
        std::process::Command::new("git")
            .args(["add", "--", "docs/portrait image.png"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    write(
        root,
        "README.md",
        "![old](captures/old.png)\n\n![good](docs/portrait%20image.png)\n![new](docs/untracked.png)\n",
    );
    let report = analyze_project(&game, &[]).unwrap();
    let docs: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/document-reference")
        .collect();
    assert_eq!(docs.len(), 2);
    assert_eq!(
        (docs[1].line, docs[1].item.as_str()),
        (4, "docs/untracked.png")
    );
    assert_eq!(
        (docs[0].line, docs[0].item.as_str()),
        (1, "captures/old.png")
    );
}

#[test]
fn full_and_scoped_checks_use_cross_feature_scripts_and_engine_translations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let texture = "src/features/art/leaf.svg";
    let translation = "src/features/art/es.translation";
    let release_only = "src/features/art/retired.png";
    let actor = "src/features/play/actor.gd";
    for path in [texture, translation, release_only] {
        write(root, path, "asset");
    }
    write(
        root,
        actor,
        &format!(
            "extends Node\nconst ICON = preload(\"res://{texture}\")\nfunc select(user_input):\n\treturn load(user_input)\n"
        ),
    );
    write(
        root,
        "tools/release.json",
        &format!(r#"{{"asset_exclusions":[{{"path":"{release_only}","reason":"prior build"}}]}}"#),
    );
    let game = project(
        root,
        "[unused]\nrelease_exclusion_files = [\"tools/release.json\"]\n",
    );
    write(
        root,
        "project.godot",
        &format!(
            "[autoload]\nActor=\"*res://{actor}\"\n[internationalization]\nlocale/translations=PackedStringArray(\"res://{translation}\")\n"
        ),
    );

    for scope in [vec![], vec!["src/features/art".into()]] {
        let report = analyze_project(&game, &scope).unwrap();
        let unused: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.rule == "architecture/unused-asset")
            .map(|d| d.path.as_str())
            .collect();
        assert_eq!(unused, [release_only]);
        if scope.is_empty() {
            assert!(
                report
                    .asset_coverage_gaps
                    .iter()
                    .any(|g| g.path == actor && g.line == 4)
            );
        }
    }
}
