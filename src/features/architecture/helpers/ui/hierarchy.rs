use crate::{
    features::configuration::helpers::{rules, ui::ResolvedButtonReusable},
    shared::models::{Corpus, Source},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const BUILTIN_BUTTON_CLASSES: [&str; 8] = [
    "BaseButton",
    "Button",
    "CheckButton",
    "CheckBox",
    "TextureButton",
    "OptionButton",
    "LinkButton",
    "MenuButton",
];

pub(super) const BUILTIN_STYLEBOX_CLASSES: [&str; 5] = [
    "StyleBox",
    "StyleBoxFlat",
    "StyleBoxTexture",
    "StyleBoxEmpty",
    "StyleBoxLine",
];

pub(super) const BUILTIN_SEPARATION_CONTAINERS: [&str; 7] = [
    "BoxContainer",
    "HBoxContainer",
    "VBoxContainer",
    "GridContainer",
    "FlowContainer",
    "HFlowContainer",
    "VFlowContainer",
];

pub(in crate::features::architecture::helpers) const BUILTIN_PANEL_CLASSES: [&str; 2] =
    ["Panel", "PanelContainer"];

pub(in crate::features::architecture::helpers) const BUILTIN_INPUT_CLASSES: [&str; 3] =
    ["LineEdit", "TextEdit", "SpinBox"];

pub(in crate::features::architecture::helpers) const BUILTIN_SLIDER_CLASSES: [&str; 3] =
    ["Slider", "HSlider", "VSlider"];

pub(in crate::features::architecture::helpers) const BUILTIN_SEPARATOR_CLASSES: [&str; 3] =
    ["Separator", "HSeparator", "VSeparator"];

pub(in crate::features::architecture::helpers) const BUILTIN_SCROLLBAR_CLASSES: [&str; 3] =
    ["ScrollBar", "HScrollBar", "VScrollBar"];

pub(in crate::features::architecture::helpers) const BUILTIN_SCROLL_CONTAINER_CLASSES: [&str; 1] =
    ["ScrollContainer"];

pub(in crate::features::architecture::helpers) const BUILTIN_PROGRESS_CLASSES: [&str; 2] =
    ["ProgressBar", "TextureProgressBar"];

pub(in crate::features::architecture::helpers) const BUILTIN_CHECK_CLASSES: [&str; 2] =
    ["CheckButton", "CheckBox"];

pub(in crate::features::architecture::helpers) const BUILTIN_TAB_CLASSES: [&str; 2] =
    ["TabBar", "TabContainer"];

pub(in crate::features::architecture::helpers) const BUILTIN_LAYOUT_CHILD_CLASSES: [&str; 7] = [
    "MarginContainer",
    "VBoxContainer",
    "HBoxContainer",
    "CenterContainer",
    "GridContainer",
    "Label",
    "RichTextLabel",
];

pub(in crate::features::architecture::helpers) const BUILTIN_LABEL_CLASSES: [&str; 2] =
    ["Label", "RichTextLabel"];

pub(in crate::features::architecture::helpers) const BUILTIN_INTERACTIVE_CLASSES: [&str; 15] = [
    "BaseButton",
    "Button",
    "CheckButton",
    "CheckBox",
    "TextureButton",
    "OptionButton",
    "LinkButton",
    "MenuButton",
    "Slider",
    "HSlider",
    "VSlider",
    "LineEdit",
    "TextEdit",
    "SpinBox",
    "TabBar",
];

#[derive(Default)]
pub(in crate::features::architecture::helpers) struct ClassHierarchy {
    pub class_to_base: BTreeMap<String, String>,
    pub path_to_base: BTreeMap<String, String>,
    pub path_to_class: BTreeMap<String, String>,
}

impl ClassHierarchy {
    pub(in crate::features::architecture::helpers) fn build(corpus: &Corpus) -> Self {
        let mut hierarchy = Self::default();
        for source in corpus
            .sources
            .iter()
            .chain(&corpus.excluded_sources)
            .filter(|s| s.path.ends_with(".gd"))
        {
            hierarchy.record_source(source);
        }
        hierarchy
    }

    fn record_source(&mut self, source: &Source) {
        if let Some(base) = &source.base {
            let clean = base.trim_matches(['"', '\'']).to_owned();
            self.path_to_base.insert(source.path.clone(), clean.clone());
            if let Some(class_name) = &source.class_name {
                self.class_to_base.insert(class_name.clone(), clean);
            }
        }
        if let Some(class_name) = &source.class_name {
            self.path_to_class
                .insert(source.path.clone(), class_name.clone());
        }
    }

    pub(in crate::features::architecture::helpers) fn is_builtin_button(name: &str) -> bool {
        BUILTIN_BUTTON_CLASSES.contains(&name)
    }

    pub(in crate::features::architecture::helpers) fn is_button_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_BUTTON_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_button_file(&self, path: &str) -> bool {
        self.path_to_base
            .get(path)
            .is_some_and(|base| self.is_button_class(base))
    }

    pub(in crate::features::architecture::helpers) fn is_stylebox_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_STYLEBOX_CLASSES)
    }

    pub(super) fn is_separation_container(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_SEPARATION_CONTAINERS)
    }

    pub(super) fn is_margin_container(&self, name: &str) -> bool {
        self.inherits_any(name, &["MarginContainer"])
    }

    pub(in crate::features::architecture::helpers) fn is_panel_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_PANEL_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_input_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_INPUT_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_slider_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_SLIDER_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_separator_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &BUILTIN_SEPARATOR_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_scrollbar_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &BUILTIN_SCROLLBAR_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_scroll_container_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &BUILTIN_SCROLL_CONTAINER_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_progress_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_PROGRESS_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_layout_child_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &BUILTIN_LAYOUT_CHILD_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_label_class(&self, name: &str) -> bool {
        self.inherits_any(name, &BUILTIN_LABEL_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn is_color_rect_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &["ColorRect"])
    }

    pub(in crate::features::architecture::helpers) fn is_interactive_control_class(
        &self,
        name: &str,
    ) -> bool {
        self.inherits_any(name, &BUILTIN_INTERACTIVE_CLASSES)
    }

    pub(in crate::features::architecture::helpers) fn inherits_any_owned(
        &self,
        start: &str,
        targets: &[String],
    ) -> bool {
        if targets.is_empty() {
            return false;
        }
        let refs: Vec<&str> = targets.iter().map(String::as_str).collect();
        self.inherits_any(start, &refs)
    }

    pub(in crate::features::architecture::helpers) fn class_for_res_path(
        &self,
        res_path: &str,
    ) -> Option<&str> {
        let rel = res_path.strip_prefix("res://").unwrap_or(res_path);
        self.path_to_class.get(rel).map(String::as_str)
    }

    pub(super) fn is_reusable_script_owner(
        &self,
        source: &Source,
        policy: &ResolvedButtonReusable,
    ) -> bool {
        if policy
            .component_paths
            .iter()
            .chain(&policy.theme_owner_paths)
            .any(|pattern| rules::matches(pattern, &source.path))
        {
            return true;
        }
        policy.allow_button_subclass_files
            && source.class_name.is_some()
            && self.is_button_file(&source.path)
    }

    pub(super) fn is_reusable_scene_path(path: &str, policy: &ResolvedButtonReusable) -> bool {
        policy
            .component_paths
            .iter()
            .chain(&policy.theme_owner_paths)
            .any(|pattern| rules::matches(pattern, path))
    }

    pub(in crate::features::architecture::helpers) fn inherits_any(
        &self,
        start: &str,
        targets: &[&str],
    ) -> bool {
        let mut current = start;
        let mut visited = BTreeSet::new();
        while visited.insert(current) {
            if targets.contains(&current) {
                return true;
            }
            if let Some(next) = self.class_to_base.get(current) {
                current = next.as_str();
                continue;
            }
            let rel = current.strip_prefix("res://").unwrap_or(current);
            if let Some(next) = self.path_to_base.get(rel) {
                current = next.as_str();
                continue;
            }
            break;
        }
        false
    }
}
