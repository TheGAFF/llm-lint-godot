use super::{
    contrast_helpers::ContrastHelperIndex, contrast_scenes, contrast_scripts, eval::ConstTable,
};
use crate::{
    features::{
        architecture::helpers::{
            sources::ScriptTrees,
            ui::{
                eval_colors::ColorTable,
                hierarchy::ClassHierarchy,
                load_full_ui_candidates,
                oklch::{Rgba, parse_hex_color, wcag_contrast_ratio},
            },
        },
        cache::models::CacheSession,
        configuration::{
            helpers::accessibility::{
                MIN_CONTRAST, MinContrastOptions, is_min_contrast_enabled_anywhere,
                min_contrast_options,
            },
            models::Project,
            rules,
        },
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome, Source},
    },
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Tree;

pub(super) const INTERACTIVE_STATES: [&str; 5] =
    ["normal", "hover", "pressed", "hover_pressed", "disabled"];

#[derive(Clone, Debug)]
pub(super) struct ResolvedContrastPolicy {
    pub min_ratio: f64,
    pub large_text_min_ratio: f64,
    pub large_text_font_size: usize,
    pub check_disabled: bool,
    pub disabled_min_ratio: f64,
    pub default_foreground: Option<Rgba>,
    pub default_background: Option<Rgba>,
}

impl ResolvedContrastPolicy {
    pub(super) fn from_options(options: &MinContrastOptions) -> Self {
        Self {
            min_ratio: options.min_ratio,
            large_text_min_ratio: options.large_text_min_ratio,
            large_text_font_size: options.large_text_font_size,
            check_disabled: options.check_disabled,
            disabled_min_ratio: options.disabled_min_ratio,
            default_foreground: options
                .default_foreground
                .as_deref()
                .and_then(parse_hex_color),
            default_background: options
                .default_background
                .as_deref()
                .and_then(parse_hex_color),
        }
    }

    pub(super) fn threshold(
        &self,
        state: Option<&str>,
        font_size: Option<f64>,
    ) -> (f64, &'static str) {
        if state == Some("disabled") {
            return (self.disabled_min_ratio, " (disabled)");
        }
        if font_size.is_some_and(|size| size >= self.large_text_font_size as f64) {
            return (self.large_text_min_ratio, " (large text)");
        }
        (self.min_ratio, "")
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ContrastCheck<'a> {
    pub path: &'a str,
    pub line: usize,
    pub column: usize,
    pub item: &'a str,
    pub state: Option<&'a str>,
    pub fg: Rgba,
    pub bg: Rgba,
    pub backdrop: Option<Rgba>,
    pub font_size: Option<f64>,
}

pub(super) fn check_pair(
    policy: &ResolvedContrastPolicy,
    input: ContrastCheck<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if input.state == Some("disabled") && !policy.check_disabled {
        return;
    }
    if input.fg.a <= 1e-4 || input.bg.a <= 1e-4 {
        return;
    }
    let Some(effective_bg) = resolve_opaque_bg(input.bg, input.backdrop, policy.default_background)
    else {
        return;
    };
    let ratio = wcag_contrast_ratio(input.fg, effective_bg);
    let (min_ratio, label) = policy.threshold(input.state, input.font_size);
    if ratio + 1e-4 >= min_ratio {
        return;
    }
    let fg_hex = input.fg.to_hex();
    let bg_hex = effective_bg.to_hex();
    let state_prefix = match input.state {
        Some(name) if !name.is_empty() => format!("{name} "),
        _ => String::new(),
    };
    let actual = format!(
        "Contrast ratio {ratio:.2}:1 (fg {fg_hex} on {state_prefix}bg {bg_hex}) is below minimum {min_ratio:.1}:1{label}"
    );
    let expected = format!("at least {min_ratio:.1}:1{label}");
    diagnostics.push(issue(
        input.path,
        input.line,
        input.column,
        MIN_CONTRAST,
        input.item,
        &actual,
        &expected,
    ));
}

pub(super) fn resolve_opaque_bg(
    bg: Rgba,
    backdrop: Option<Rgba>,
    default_bg: Option<Rgba>,
) -> Option<Rgba> {
    if bg.a <= 1e-4 {
        return None;
    }
    if bg.a >= 1.0 - 1e-4 {
        return Some(bg);
    }
    if let Some(outer) = backdrop.or(default_bg)
        && outer.a >= 1.0 - 1e-4
    {
        return Some(bg.over(outer));
    }
    None
}

pub(super) fn font_color_key_for_state(state: &str) -> &'static str {
    match state {
        "hover" => "font_hover_color",
        "pressed" => "font_pressed_color",
        "hover_pressed" => "font_hover_pressed_color",
        "disabled" => "font_disabled_color",
        _ => "font_color",
    }
}

pub(super) fn resolve_button_fg(
    state: &str,
    fg_colors: &BTreeMap<String, (Rgba, usize, usize)>,
    default_fg: Option<Rgba>,
    allow_default: bool,
) -> Option<(Rgba, Option<(usize, usize)>)> {
    let candidates: &[&str] = match state {
        "hover" => &["font_hover_color", "font_color"],
        "pressed" => &["font_pressed_color", "font_color"],
        "hover_pressed" => &[
            "font_hover_pressed_color",
            "font_pressed_color",
            "font_color",
        ],
        "disabled" => &["font_disabled_color", "font_color"],
        _ => &["font_color"],
    };
    for &key in candidates {
        if let Some(&(color, line, col)) = fg_colors.get(key) {
            return Some((color, Some((line, col))));
        }
    }
    if allow_default {
        return default_fg.map(|color| (color, None));
    }
    None
}

pub(super) fn is_interactive_style_state(name: &str) -> bool {
    INTERACTIVE_STATES.contains(&name)
}

pub(super) fn is_font_color_key(key: &str) -> bool {
    matches!(
        key,
        "font_color"
            | "font_hover_color"
            | "font_pressed_color"
            | "font_hover_pressed_color"
            | "font_disabled_color"
            | "font_focus_color"
            | "default_color"
    )
}

pub(in crate::features::architecture::helpers) fn check(
    project: &Project,
    corpus: &Corpus,
    trees: &ScriptTrees,
    cache: Option<&CacheSession>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    if !is_min_contrast_enabled_anywhere(&project.settings.rules, &project.settings.overrides) {
        return Ok(());
    }
    let full_overrides = load_full_ui_candidates(&project.root, project, corpus, cache);
    let consts = ConstTable::build(corpus, trees);
    let colors = ColorTable::build(corpus, trees, &full_overrides, &consts);
    let hierarchy = ClassHierarchy::build(corpus);
    let helpers =
        ContrastHelperIndex::build(corpus, trees, &full_overrides, &consts, &colors, &hierarchy);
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
                &helpers,
            )
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    for source_diags in per_source {
        for diag in source_diags {
            let key = (
                diag.path.clone(),
                diag.line,
                diag.column,
                diag.item.clone(),
                diag.actual.clone(),
            );
            if seen.insert(key) {
                diagnostics.push(diag);
            }
        }
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "Parallel contrast worker borrows shared read-only indexes without cloning"
)]
fn check_source(
    project: &Project,
    source: &Source,
    trees: &ScriptTrees,
    full_overrides: &BTreeMap<String, (String, Tree)>,
    consts: &ConstTable,
    colors: &ColorTable,
    hierarchy: &ClassHierarchy,
    helpers: &ContrastHelperIndex,
) -> Outcome<Vec<Diagnostic>> {
    let level = rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        MIN_CONTRAST,
        &source.path,
        "off",
    );
    if level == "off" {
        return Ok(Vec::new());
    }
    let options = min_contrast_options(
        &project.settings.rules,
        &project.settings.overrides,
        &source.path,
    );
    let policy = ResolvedContrastPolicy::from_options(&options);
    let mut diagnostics = Vec::new();
    if source.path.ends_with(".tscn") || source.path.ends_with(".tres") {
        contrast_scenes::check_source(source, &policy, hierarchy, &mut diagnostics);
        return Ok(diagnostics);
    }
    if !source.path.ends_with(".gd") {
        return Ok(diagnostics);
    }
    let owned_source;
    let (active_source, tree) =
        if let Some((full_text, full_tree)) = full_overrides.get(&source.path) {
            owned_source = super::clone_with_text(source, full_text.clone());
            (&owned_source, full_tree)
        } else {
            let tree = trees
                .get(&source.path)
                .ok_or("Missing GDScript syntax tree")?;
            (source, tree)
        };
    contrast_scripts::check_source(
        active_source,
        tree,
        &policy,
        consts,
        colors,
        hierarchy,
        helpers,
        &mut diagnostics,
    );
    Ok(diagnostics)
}
