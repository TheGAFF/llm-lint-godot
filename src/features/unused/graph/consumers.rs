use super::{Graph, Kind, inputs, is_resource};
use crate::{
    features::{
        architecture::helpers::ScriptTrees,
        configuration::{helpers::inside, models::Project},
    },
    shared::{
        helpers::issue,
        models::{AssetCoverageGap, Corpus, Diagnostic, Outcome},
    },
};
use std::collections::{BTreeSet, VecDeque};

/// Only Godot consumers contribute edges here. The standalone advisory also traces authoring inputs.
pub(crate) fn unused_assets(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<(BTreeSet<String>, Vec<AssetCoverageGap>)> {
    let mut graph = Graph::index(project, corpus, trees);
    let mut roots = BTreeSet::new();
    if let Some(settings) = graph.sources.get("project.godot") {
        let mut runtime = BTreeSet::new();
        graph.project_roots(&settings.text, &mut roots, &mut runtime, engine_setting);
        roots.extend(runtime);
    }
    if graph.files.contains("export_presets.cfg") {
        export_roots(&mut graph, &mut roots)?;
    }
    for entry in &project.settings.entrypoints {
        if let Some(&path) = graph.files.get(entry.path.as_str())
            && godot_consumer(path)
        {
            roots.insert(path);
        }
    }
    roots.extend(
        graph
            .sources
            .keys()
            .copied()
            .filter(|path| graph.is_test(path)),
    );
    let mut pending: VecDeque<_> = roots.into_iter().collect();
    while let Some(path) = pending.pop_front() {
        if !graph.reachable.insert(path) || !godot_consumer(path) {
            continue;
        }
        if let Some(&source) = graph.sources.get(path) {
            let mut edges = BTreeSet::new();
            graph.source_edges(source, inputs::extension(path), &mut edges)?;
            pending.extend(edges);
        }
    }
    let mut unused = BTreeSet::new();
    for &path in graph.files.difference(&graph.reachable) {
        let owned = project
            .settings
            .source_roots
            .iter()
            .chain(&project.settings.plugin_roots)
            .any(|root| inside(path, root));
        if !owned || graph.excluded(path) || graph.classification(path) != Some(Kind::Asset) {
            continue;
        }
        let finding = graph.file_finding(path, Kind::Asset)?;
        let mut fix =
            "Delete the unused asset or deliberately move it to the project archive".to_owned();
        if !finding.companions.is_empty() {
            fix.push_str(&format!(" together with {}", finding.companions.join(", ")));
        }
        diagnostics.push(issue(
            path,
            1,
            1,
            "architecture/unused-asset",
            "<asset>",
            "No reachable Godot consumer",
            &fix,
        ));
        unused.insert(path.to_owned());
    }
    let mut gaps: Vec<_> = graph
        .gaps
        .into_iter()
        .map(|gap| AssetCoverageGap {
            path: gap.path,
            line: gap.line,
            message: gap.message,
        })
        .collect();
    gaps.sort();
    gaps.dedup();
    Ok((unused, gaps))
}

fn godot_consumer(path: &str) -> bool {
    matches!(inputs::extension(path), "gd" | "tscn" | "tres")
        || path.rsplit('/').next() == Some("plugin.cfg")
}

fn export_roots<'a>(graph: &mut Graph<'a>, roots: &mut BTreeSet<&'a str>) -> Outcome<()> {
    let text = inputs::read(&graph.project.root, "export_presets.cfg")?;
    let options = inputs::settings(&text)
        .filter(|(_, section, key, _)| section.ends_with(".options") && export_asset(key));
    for (line, _, _, value) in options {
        for target in inputs::strings(value).filter(|value| is_resource(value)) {
            graph.extend_reference(roots, "export_presets.cfg", line, target, "", true);
        }
    }
    Ok(())
}

fn engine_setting(section: &str, key: &str) -> bool {
    let key = key.split('.').next().unwrap_or(key);
    match section {
        "autoload" => true,
        "application" => matches!(
            key,
            "run/main_scene"
                | "run/main_loop_type"
                | "boot_splash/image"
                | "config/icon"
                | "config/macos_native_icon"
                | "config/windows_native_icon"
        ),
        "editor_plugins" => key == "enabled",
        "internationalization" => {
            key == "locale/translations" || key.starts_with("locale/translation_remaps")
        }
        "gui" => matches!(key, "theme/custom" | "theme/custom_font"),
        "display" => key == "mouse_cursor/custom_image",
        "audio" => key == "buses/default_bus_layout",
        "rendering" => {
            key == "environment/defaults/default_environment" || key.starts_with("textures/decals/")
        }
        "shader_globals" | "input" => true,
        _ => false,
    }
}

fn export_asset(key: &str) -> bool {
    key.starts_with("launcher_icons/")
        || key.starts_with("icons/")
        || matches!(
            key,
            "application/icon"
                | "application/console_wrapper_icon"
                | "application/icon_1024x1024"
                | "graphics/icon"
                | "textures/canvas_texture"
        )
}
