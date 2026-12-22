use super::{Graph, Kind, inputs, is_resource};
use crate::{
    features::{
        cache::models::CacheSession,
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
    cache: Option<&CacheSession>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<(BTreeSet<String>, Vec<AssetCoverageGap>)> {
    let mut graph = Graph::index(project, corpus, cache);
    let mut engine_roots = BTreeSet::new();
    if let Some(settings) = graph.sources.get("project.godot") {
        let mut runtime = BTreeSet::new();
        graph.project_roots(
            &settings.text,
            &mut engine_roots,
            &mut runtime,
            engine_setting,
        );
        engine_roots.extend(runtime);
    }
    if graph.files.contains("export_presets.cfg") {
        export_roots(&mut graph, &mut engine_roots)?;
    }
    for entry in &project.settings.entrypoints {
        if let Some(&path) = graph.files.get(entry.path.as_str())
            && godot_consumer(path)
        {
            engine_roots.insert(path);
        }
    }
    let test_roots: BTreeSet<&str> = graph
        .sources
        .keys()
        .copied()
        .filter(|path| graph.is_test(path))
        .collect();
    let mut pending: VecDeque<_> = engine_roots.iter().chain(&test_roots).copied().collect();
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
        if !is_owned_non_excluded(&graph, path) || graph.classification(path) != Some(Kind::Asset) {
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
    let mut gaps: Vec<_> = std::mem::take(&mut graph.gaps)
        .into_iter()
        .map(|gap| AssetCoverageGap {
            path: gap.path,
            line: gap.line,
            message: gap.message,
        })
        .collect();
    gaps.sort();
    gaps.dedup();
    if engine_roots.iter().copied().any(godot_consumer) {
        check_unused_files(&mut graph, &engine_roots, &test_roots, diagnostics)?;
    }
    Ok((unused, gaps))
}

fn is_owned_non_excluded(graph: &Graph<'_>, path: &str) -> bool {
    let owned = graph
        .project
        .settings
        .source_roots
        .iter()
        .chain(&graph.project.settings.plugin_roots)
        .any(|root| inside(path, root));
    owned && !graph.excluded(path)
}

fn check_unused_files<'a>(
    graph: &mut Graph<'a>,
    engine_roots: &BTreeSet<&'a str>,
    test_roots: &BTreeSet<&'a str>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    let tier1_roots = collect_tier1_file_roots(graph, engine_roots)?;
    let mut runtime_reachable = BTreeSet::new();
    walk_file_consumers(
        graph,
        tier1_roots.into_iter().collect(),
        &mut runtime_reachable,
    )?;
    let mut all_reachable = runtime_reachable.clone();
    walk_file_consumers(
        graph,
        test_roots.iter().copied().collect(),
        &mut all_reachable,
    )?;
    let files: Vec<&str> = graph.files.iter().copied().collect();
    for path in files {
        if runtime_reachable.contains(path) || !is_checked_production_file(graph, path) {
            continue;
        }
        let finding = graph.file_finding(path, Kind::File)?;
        let actual = if all_reachable.contains(path) {
            "Only reachable from test or capture scripts"
        } else {
            "No reachable Godot consumer"
        };
        let mut fix = "Wire into a reachable runtime/entrypoint consumer, register an unused.keep reason, or remove retired dead code (verify no concurrent work owns this file)".to_owned();
        if !finding.companions.is_empty() {
            fix.push_str(&format!(" together with {}", finding.companions.join(", ")));
        }
        diagnostics.push(issue(
            path,
            1,
            1,
            "architecture/unused-file",
            "<file>",
            actual,
            &fix,
        ));
    }
    Ok(())
}

fn collect_tier1_file_roots<'a>(
    graph: &Graph<'a>,
    engine_roots: &BTreeSet<&'a str>,
) -> Outcome<BTreeSet<&'a str>> {
    let mut roots = engine_roots.clone();
    for entry in &graph.project.settings.entrypoints {
        graph.expand(&entry.path, &mut roots);
    }
    for entry in &graph.project.settings.unused.keep {
        if entry.item.is_none() {
            graph.expand(&entry.path, &mut roots);
        }
    }
    let presets = graph
        .files
        .contains("export_presets.cfg")
        .then(|| inputs::read(&graph.project.root, "export_presets.cfg"))
        .transpose()?;
    let presets = presets.as_deref().map_or_else(Vec::new, inputs::presets);
    for &path in &graph.files {
        if inputs::ancillary(path) {
            continue;
        }
        if matches!(inputs::extension(path), "gdextension" | "csproj")
            || (graph.classification(path) == Some(Kind::File)
                && presets.iter().any(|preset| preset.includes(path)))
        {
            roots.insert(path);
        }
    }
    Ok(roots)
}

fn walk_file_consumers<'a>(
    graph: &mut Graph<'a>,
    mut pending: VecDeque<&'a str>,
    visited: &mut BTreeSet<&'a str>,
) -> Outcome<()> {
    while let Some(path) = pending.pop_front() {
        if !visited.insert(path) {
            continue;
        }
        let mut edges = BTreeSet::new();
        let ext = inputs::extension(path);
        if godot_consumer(path)
            && let Some(&source) = graph.sources.get(path)
        {
            graph.source_edges(source, ext, &mut edges)?;
        }
        if matches!(ext, "gdshader" | "gdshaderinc" | "escn")
            && (ext != "escn" || !graph.sources.contains_key(path))
        {
            graph.text_edges(path, ext, &mut edges)?;
        }
        if graph.files.contains(format!("{path}.import").as_str()) {
            graph.import_edges(path, &mut edges)?;
        }
        pending.extend(edges);
    }
    Ok(())
}

fn is_checked_production_file(graph: &Graph<'_>, path: &str) -> bool {
    is_owned_non_excluded(graph, path)
        && graph.classification(path) == Some(Kind::File)
        && !graph.is_test(path)
        && !graph.sources.get(path).is_some_and(|source| source.testing)
        && !path
            .split('/')
            .any(|part| matches!(part, "testing" | "test" | "tests"))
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
