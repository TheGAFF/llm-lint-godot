pub(in crate::features::architecture::helpers) mod checks;
mod containment;
mod controls;
mod controls_rules;
mod draw_mutations;
pub(in crate::features::architecture::helpers) mod eval_colors;
pub(in crate::features::architecture::helpers) mod hierarchy;
pub mod oklch;
mod panels;
pub(in crate::features::architecture::helpers) mod scenes;
mod scripts;
pub(in crate::features::architecture::helpers) mod scripts_style;
mod typography;
pub(in crate::features::architecture::helpers) mod wrappers;

use super::{accessibility::eval::ConstTable, sources::ScriptTrees};
use crate::{
    features::{
        cache::models::CacheSession,
        configuration::{
            helpers::ui::{
                BUTTON_COLOR, is_any_ui_rule_enabled, is_rule_enabled_anywhere,
                resolve_button_oklch,
            },
            models::Project,
        },
        parsing::parsers::{parse_tree, script_parser},
    },
    shared::models::{Corpus, Diagnostic, Outcome, Source},
};
use checks::FileUiPolicy;
use eval_colors::ColorTable;
use hierarchy::ClassHierarchy;
use oklch::{RecordedButtonFill, check_button_palette_cardinality};
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tree_sitter::Tree;
use wrappers::SizeWrapperIndex;

pub(super) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cache: Option<&CacheSession>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    if !is_any_ui_rule_enabled(&project.settings.rules, &project.settings.overrides) {
        return Ok(());
    }
    let full_overrides = load_full_ui_candidates(&project.root, project, corpus, cache);
    let consts = ConstTable::build(corpus, trees);
    let colors = ColorTable::build(corpus, trees, &full_overrides, &consts);
    let hierarchy = ClassHierarchy::build(corpus);
    let size_wrappers = SizeWrapperIndex::build(corpus, trees, &full_overrides, &hierarchy);

    let per_source = corpus
        .sources
        .par_iter()
        .map(|source| {
            check_source(
                project,
                source,
                trees,
                &full_overrides,
                &consts,
                &colors,
                &hierarchy,
                &size_wrappers,
            )
        })
        .collect::<Outcome<Vec<_>>>()?;

    let mut all_fills: Vec<RecordedButtonFill> = Vec::new();
    for (source_diags, fills) in per_source {
        diagnostics.extend(source_diags);
        all_fills.extend(fills);
    }

    if !all_fills.is_empty()
        && is_rule_enabled_anywhere(
            &project.settings.rules,
            &project.settings.overrides,
            BUTTON_COLOR,
        )
    {
        let global_oklch = resolve_button_oklch(&project.settings, "");
        check_button_palette_cardinality(all_fills, &global_oklch, diagnostics);
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "Parallel UI source worker borrows shared read-only indexes without cloning"
)]
fn check_source(
    project: &Project,
    source: &Source,
    trees: &ScriptTrees,
    full_overrides: &BTreeMap<String, (String, Tree)>,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    size_wrappers: &SizeWrapperIndex,
) -> Outcome<(Vec<Diagnostic>, Vec<RecordedButtonFill>)> {
    let policy = FileUiPolicy::for_path(&project.settings, &source.path);
    if !policy.any_active() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut diagnostics = Vec::new();
    let mut recorded_fills = Vec::new();
    if source.path.ends_with(".tscn") || source.path.ends_with(".tres") {
        if policy.any_button_or_palette_active() {
            scenes::check_source(
                source,
                &policy,
                hierarchy,
                &mut recorded_fills,
                &mut diagnostics,
            );
        }
        if policy.any_control_rule_active() || policy.check_containment {
            let parsed = scenes::parse_scene(&source.text);
            controls::check_scene(source, &parsed, &policy, hierarchy, &mut diagnostics);
            containment::check_scene(source, &parsed, &policy, hierarchy, &mut diagnostics);
        }
        typography::check_scene(source, &policy, &mut diagnostics);
        return Ok((diagnostics, recorded_fills));
    }
    if !source.path.ends_with(".gd") {
        return Ok((diagnostics, recorded_fills));
    }
    let owned_source;
    let (active_source, tree) =
        if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
            owned_source = clone_with_text(source, full_text.clone());
            (&owned_source, full_tree)
        } else {
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            (source, tree)
        };
    if policy.any_button_or_palette_active() {
        scripts::check_source(
            active_source,
            tree,
            &policy,
            consts,
            colors,
            hierarchy,
            size_wrappers,
            &mut recorded_fills,
            &mut diagnostics,
        );
    }
    controls::check_script(
        active_source,
        tree,
        &policy,
        consts,
        colors,
        hierarchy,
        size_wrappers,
        &mut diagnostics,
    );
    containment::check_script(
        active_source,
        tree,
        &policy,
        consts,
        hierarchy,
        size_wrappers,
        &mut diagnostics,
    );
    typography::check_script(active_source, tree, &policy, consts, &mut diagnostics);
    Ok((diagnostics, recorded_fills))
}

pub(in crate::features::architecture::helpers) fn load_full_ui_candidates(
    root: &Path,
    project: &Project,
    corpus: &Corpus,
    cache: Option<&CacheSession>,
) -> BTreeMap<String, (String, Tree)> {
    let Some(session) = cache else {
        return BTreeMap::new();
    };
    let Ok(mut parser) = script_parser() else {
        return BTreeMap::new();
    };
    let mut custom_tokens: BTreeSet<&str> = BTreeSet::new();
    for custom in &project.settings.ui.buttons.custom_types {
        for cls in &custom.stylebox_classes {
            custom_tokens.insert(cls.as_str());
        }
        for cls in &custom.button_classes {
            custom_tokens.insert(cls.as_str());
        }
    }
    for factory in &project.settings.ui.buttons.reusable.allowed_factories {
        if let Some((_, method)) = factory.split_once('.') {
            custom_tokens.insert(method);
        } else {
            custom_tokens.insert(factory.as_str());
        }
    }
    for token in project
        .settings
        .ui
        .panels
        .allowed_helpers
        .iter()
        .chain(&project.settings.ui.containment.allowed_card_components)
        .chain(&project.settings.ui.inputs.allowed_components)
        .chain(&project.settings.ui.inputs.required_child_helpers)
        .chain(&project.settings.ui.sliders.allowed_components)
        .chain(&project.settings.ui.sliders.required_child_helpers)
        .chain(&project.settings.ui.separators.allowed_components)
        .chain(&project.settings.ui.progress_bars.allowed_components)
        .chain(&project.settings.ui.badges.allowed_components)
        .chain(&project.settings.ui.toggles.allowed_components)
    {
        if !token.contains('/') {
            custom_tokens.insert(token.as_str());
        }
    }
    let mut loaded = BTreeMap::new();
    for source in corpus
        .sources
        .iter()
        .chain(&corpus.excluded_sources)
        .filter(|s| s.path.ends_with(".gd"))
    {
        let needs_hydration = session
            .files
            .get(&source.path)
            .and_then(|row| row.summary.source.as_ref())
            .is_some_and(|(payload, _)| {
                payload.has_ui_api
                    || payload
                        .called_methods
                        .iter()
                        .any(|m| custom_tokens.contains(m.as_str()))
                    || payload
                        .class_uses
                        .iter()
                        .any(|(cls, _, _)| custom_tokens.contains(cls.as_str()))
            });
        if !needs_hydration {
            continue;
        }
        let is_stubbed = session
            .files
            .get(&source.path)
            .and_then(|row| row.summary.source.as_ref())
            .and_then(|(payload, _)| payload.stub_text.as_ref())
            .is_some_and(|stub| stub == &source.text);
        if is_stubbed
            && let Ok(full_text) = fs::read_to_string(root.join(&source.path))
            && let Ok(tree) = parse_tree(&mut parser, &full_text)
        {
            loaded.insert(source.path.clone(), (full_text, tree));
        }
    }
    loaded
}

fn clone_with_text(source: &Source, text: String) -> Source {
    Source {
        path: source.path.clone(),
        text,
        owner: source.owner.clone(),
        layer: source.layer.clone(),
        testing: source.testing,
        class_name: source.class_name.clone(),
        base: source.base.clone(),
        functions: Vec::new(),
        references: Vec::new(),
        class_uses: Vec::new(),
        diagnostics: Vec::new(),
        code_lines: source.code_lines,
        instance_state: source.instance_state,
        native_suppressions: Vec::new(),
        first_content_line: source.first_content_line,
        lint_suppressions: Vec::new(),
        io_references: Vec::new(),
        ext_resources: Vec::new(),
    }
}
