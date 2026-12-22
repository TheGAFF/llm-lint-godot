#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{
        architecture::helpers::analyze_project,
        configuration::{helpers::discover_project, models::Project},
    },
    shared::models::Diagnostic,
};
use std::process::Command;
use support::{project, write};

const ALL_NEW_RULES: [&str; 12] = [
    "ui/panel-style",
    "ui/control-containment",
    "ui/input-style",
    "ui/slider-style",
    "ui/separator-style",
    "ui/scrollbar-style",
    "ui/progress-style",
    "ui/badge-style",
    "ui/toggle-reusable",
    "ui/font-scale",
    "accessibility/focus-indicator",
    "accessibility/min-touch-target",
];

fn findings(configured: &Project, rule: &str) -> Vec<Diagnostic> {
    let report = analyze_project(configured, &[]).unwrap();
    let syntax: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "architecture/syntax")
        .collect();
    assert!(syntax.is_empty(), "{syntax:?}");
    report
        .diagnostics
        .into_iter()
        .filter(|diagnostic| diagnostic.rule == rule)
        .collect()
}

#[test]
fn all_twelve_rules_are_off_by_default_and_fire_with_builtin_defaults() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/kitchen_sink_node.gd",
        r##"class_name KitchenSinkNode
extends Control

func _ready() -> void:
	var panel := PanelContainer.new()
	var psb := StyleBoxFlat.new()
	psb.set_corner_radius_all(24)
	panel.add_theme_stylebox_override("panel", psb)
	add_child(panel)

	var btn := Button.new()
	var margin := MarginContainer.new()
	btn.add_child(margin)
	add_child(btn)

	var edit := LineEdit.new()
	edit.custom_minimum_size = Vector2(180, 32)
	var empty_focus := StyleBoxEmpty.new()
	edit.add_theme_stylebox_override("focus", empty_focus)
	add_child(edit)

	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 30)
	add_child(slider)

	var hairline := ColorRect.new()
	hairline.custom_minimum_size = Vector2(0, 2)
	add_child(hairline)

	var scroll := ScrollContainer.new()
	add_child(scroll)

	var bar := ProgressBar.new()
	var bsb := StyleBoxFlat.new()
	bsb.set_corner_radius_all(22)
	bar.add_theme_stylebox_override("fill", bsb)
	add_child(bar)

	var badge := Label.new()
	var badge_sb := StyleBoxFlat.new()
	badge_sb.set_corner_radius_all(20)
	badge.add_theme_stylebox_override("normal", badge_sb)
	badge.add_theme_font_size_override("font_size", 27)
	add_child(badge)

	var toggle := CheckButton.new()
	add_child(toggle)
"##,
    );

    let default_cfg = project(root.path(), "");
    for rule in ALL_NEW_RULES {
        assert!(
            findings(&default_cfg, rule).is_empty(),
            "{rule} must be off by default"
        );
    }

    let enabled = project(
        root.path(),
        r#"
[rules]
"ui/panel-style" = "error"
"ui/control-containment" = "error"
"ui/input-style" = "error"
"ui/slider-style" = "error"
"ui/separator-style" = "error"
"ui/scrollbar-style" = "error"
"ui/progress-style" = "error"
"ui/badge-style" = "error"
"ui/toggle-reusable" = "error"
"ui/font-scale" = "error"
"accessibility/focus-indicator" = "error"
"accessibility/min-touch-target" = "error"
"#,
    );
    for rule in ALL_NEW_RULES {
        assert!(
            !findings(&enabled, rule).is_empty(),
            "Expected built-in default finding for {rule}"
        );
    }
}

#[test]
fn panel_style_checks_constants_borders_radii_paddings_shadows_helpers_and_scenes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/theme/panel_style_helpers.gd",
        r#"class_name PanelStyleHelpers
extends RefCounted

const CARD_RADIUS := 12
const PILL_RADIUS := 24

static func make_good_panel() -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(CARD_RADIUS)
	sb.corner_detail = 1
	sb.content_margin_left = 16
	sb.content_margin_right = 16
	sb.content_margin_top = 12
	sb.content_margin_bottom = 12
	sb.shadow_size = 2
	sb.shadow_offset = Vector2(0, 3)
	return sb

static func make_bad_panel() -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.border_width_top = 1
	sb.border_width_bottom = 3
	sb.set_corner_radius_all(PILL_RADIUS)
	sb.corner_detail = 8
	sb.set_content_margin_all(5)
	sb.shadow_size = 6
	return sb
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/inline_panel_node.gd",
        r#"class_name InlinePanelNode
extends PanelContainer

func _ready() -> void:
	add_theme_stylebox_override("panel", PanelStyleHelpers.make_good_panel())
	var raw := StyleBoxFlat.new()
	raw.set_border_width_all(2)
	raw.set_corner_radius_all(8)
	add_theme_stylebox_override("panel", raw)
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/panel_card.tscn",
        r#"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_bad"]
border_width_left = 2
border_width_right = 2
border_width_top = 2
border_width_bottom = 4
corner_radius_top_left = 18

[node name="Root" type="PanelContainer"]
theme_override_styles/panel = SubResource("sb_bad")
"#,
    );

    let cfg = project(
        root.path(),
        r#"
[ui.panels]
uniform_border = true
allowed_border_widths = [0, 2]
max_corner_radius = 12
pill_radius_threshold = 20
allowed_corner_details = [1, 4]
allowed_paddings = [{ x = 16, y = 12 }]
allowed_shadow_sizes = [0, 2, 4]
forbid_inline_stylebox_override = true
allowed_helpers = ["src/features/ui/theme/**", "PanelStyleHelpers"]

[rules]
"ui/panel-style" = "error"
"#,
    );
    let diags = findings(&cfg, "ui/panel-style");
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("panel_style_helpers.gd") && d.actual.contains("pill-style")),
        "{diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("panel_style_helpers.gd") && d.actual.contains("shadow_size")),
        "{diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("inline_panel_node.gd") && d.line == 9),
        "{diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.path.ends_with("inline_panel_node.gd") && d.line == 5),
        "Allowed helper call should not be flagged: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("panel_card.tscn") && d.actual.contains("asymmetric")),
        "{diags:?}"
    );
}

#[test]
fn control_containment_flags_unsized_button_children_and_static_size_snapshots() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/controls/card_button_node.gd",
        r#"class_name CardButtonNode
extends Button

var _content: MarginContainer

func _ready() -> void:
	_content = MarginContainer.new()
	_content.minimum_size_changed.connect(_sync_min_size)
	add_child(_content)

func _sync_min_size() -> void:
	custom_minimum_size.y = maxf(64.0, _content.get_combined_minimum_size().y)
"#,
    );
    write(
        root.path(),
        "src/features/ui/helpers/license_factory_helpers.gd",
        r#"class_name LicenseFactoryHelpers
extends RefCounted

static func populate_bad_shelf() -> Button:
	var btn := Button.new()
	var margin := MarginContainer.new()
	btn.add_child(margin)
	btn.custom_minimum_size.y = maxf(96.0, margin.get_combined_minimum_size().y)
	return btn

static func populate_good_card() -> CardButtonNode:
	var card := CardButtonNode.new()
	var vbox := VBoxContainer.new()
	card.add_child(vbox)
	return card
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/bad_card.tscn",
        r#"[gd_scene format=3]

[node name="Card" type="Button"]

[node name="Body" type="MarginContainer" parent="."]
"#,
    );

    let cfg = project(
        root.path(),
        r#"
[ui.containment]
allowed_card_components = ["CardButtonNode"]

[rules]
"ui/control-containment" = "error"
"#,
    );
    let diags = findings(&cfg, "ui/control-containment");
    assert!(
        !diags
            .iter()
            .any(|d| d.path.ends_with("card_button_node.gd")),
        "Auto-sizing CardButtonNode must not be flagged: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("license_factory_helpers.gd") && d.line == 7),
        "Expected unsized button child diagnostic at line 7: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("license_factory_helpers.gd") && d.line == 8),
        "Expected pre-mount snapshot diagnostic at line 8: {diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.path.ends_with("license_factory_helpers.gd") && d.line == 14),
        "Whitelisted CardButtonNode must be allowed: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| d.path.ends_with("bad_card.tscn")),
        "Expected scene containment diagnostic: {diags:?}"
    );
}

#[test]
fn control_containment_flags_layout_or_theme_mutations_in_draw_callbacks() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/controls/bad_caption_node.gd",
        r#"class_name BadCaptionNode
extends Control

var _button: Button

func _ready() -> void:
	_button = get_parent() as Button
	_button.draw.connect(sync)

func sync() -> void:
	_layout()

func _layout() -> void:
	_button.add_theme_font_override("font", ThemeDB.fallback_font)
"#,
    );
    write(
        root.path(),
        "src/features/ui/controls/bad_bound_draw_helpers.gd",
        r#"class_name BadBoundDrawHelpers
extends RefCounted

static func attach(btn: Button) -> void:
	btn.draw.connect(_sync_row.bind(btn))

static func _sync_row(btn: Button) -> void:
	btn.custom_minimum_size.y = 64.0
"#,
    );
    write(
        root.path(),
        "src/features/ui/controls/good_draw_node.gd",
        r#"class_name GoodDrawNode
extends Control

var _button: Button

func _ready() -> void:
	_button = get_parent() as Button
	_button.draw.connect(_sync_visuals)
	_button.draw.connect(_deferred_size.call_deferred)

func _sync_visuals() -> void:
	_button.add_theme_color_override("font_color", Color.WHITE)
	_apply_font.call_deferred()

func _apply_font() -> void:
	_button.add_theme_font_override("font", ThemeDB.fallback_font)

func _deferred_size() -> void:
	_button.custom_minimum_size.y = 64.0
"#,
    );

    let cfg = project(
        root.path(),
        r#"
[rules]
"ui/control-containment" = "error"
"#,
    );
    let diags = findings(&cfg, "ui/control-containment");
    assert!(
        diags.iter().any(|d| {
            d.path.ends_with("bad_caption_node.gd")
                && d.line == 14
                && d.actual.contains("add_theme_font_override")
        }),
        "Expected transitive draw font override finding: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| {
            d.path.ends_with("bad_bound_draw_helpers.gd")
                && d.line == 8
                && d.actual.contains("custom_minimum_size")
        }),
        "Expected bound draw custom_minimum_size finding: {diags:?}"
    );
    assert!(
        !diags.iter().any(|d| d.path.ends_with("good_draw_node.gd")),
        "Deferred and color-only draw callbacks must pass: {diags:?}"
    );

    let disabled = project(
        root.path(),
        r#"
[ui.containment]
forbid_layout_mutation_in_draw = false

[rules]
"ui/control-containment" = "error"
"#,
    );
    let disabled_diags = findings(&disabled, "ui/control-containment");
    assert!(
        disabled_diags.is_empty(),
        "Disabling forbid_layout_mutation_in_draw must suppress findings: {disabled_diags:?}"
    );
}

fn assert_warm_cold_cache_equivalent(root: &std::path::Path) {
    let bin = env!("CARGO_BIN_EXE_godot-llm-lint");
    let first = Command::new(bin)
        .current_dir(root)
        .args(["architecture", "--json"])
        .output()
        .unwrap();
    let warm = Command::new(bin)
        .current_dir(root)
        .args(["architecture", "--json"])
        .output()
        .unwrap();
    let cold = Command::new(bin)
        .current_dir(root)
        .args(["architecture", "--no-cache", "--json"])
        .output()
        .unwrap();
    assert_eq!(first.stdout, warm.stdout);
    assert_eq!(warm.stdout, cold.stdout);
}

#[test]
fn input_and_slider_style_validate_heights_focus_caret_helpers_and_themes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/form_node.gd",
        r##"class_name FormNode
extends Control

func _build_bad_input() -> void:
	var edit := LineEdit.new()
	edit.custom_minimum_size = Vector2(200, 50)
	var normal := StyleBoxFlat.new()
	normal.set_border_width_all(2)
	normal.set_corner_radius_all(8)
	edit.add_theme_stylebox_override("normal", normal)
	add_child(edit)

func _build_good_input() -> void:
	var edit := LineEdit.new()
	edit.custom_minimum_size = Vector2(200, 56)
	var normal := StyleBoxFlat.new()
	normal.set_border_width_all(2)
	normal.set_corner_radius_all(8)
	var focus := StyleBoxFlat.new()
	focus.set_border_width_all(4)
	focus.border_color = Color("#0088ff")
	edit.add_theme_stylebox_override("normal", normal)
	edit.add_theme_stylebox_override("focus", focus)
	edit.add_theme_color_override("caret_color", Color("#162039"))
	var touch := TouchTextInputNode.new()
	edit.add_child(touch)
	add_child(edit)

func _build_bad_slider() -> void:
	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 108)
	var track := StyleBoxFlat.new()
	track.set_corner_radius_all(18)
	slider.add_theme_stylebox_override("slider", track)
	add_child(slider)
"##,
    );
    write(
        root.path(),
        "src/features/ui/theme/broken_theme.tres",
        "[gd_resource type=\"Theme\" format=3]\n\n[sub_resource type=\"StyleBoxFlat\" id=\"in_norm\"]\ncorner_radius_top_left = 8\n\n[resource]\nLineEdit/styles/normal = SubResource(\"in_norm\")\n",
    );

    let cfg = project(
        root.path(),
        r#"
[ui.inputs]
require_caret_color = true
required_child_helpers = ["TouchTextInputNode"]
[ui.sliders]
required_child_helpers = ["TouchSliderInputNode"]
[rules]
"ui/input-style" = "error"
"ui/slider-style" = "error"
"#,
    );
    let in_diags = findings(&cfg, "ui/input-style");
    assert!(
        in_diags.iter().any(|d| d.actual.contains("50px")),
        "{in_diags:?}"
    );
    assert!(
        in_diags.iter().any(|d| d.actual.contains("caret_color")),
        "{in_diags:?}"
    );
    assert!(
        in_diags
            .iter()
            .any(|d| d.actual.contains("required child helper")),
        "{in_diags:?}"
    );
    assert!(
        in_diags
            .iter()
            .any(|d| d.path.ends_with("broken_theme.tres")),
        "{in_diags:?}"
    );

    let sl_diags = findings(&cfg, "ui/slider-style");
    assert!(
        sl_diags.iter().any(|d| d.actual.contains("108px")),
        "{sl_diags:?}"
    );
    assert!(
        sl_diags.iter().any(|d| d.actual.contains("18px")),
        "{sl_diags:?}"
    );
    assert!(
        sl_diags.iter().any(|d| d.actual.contains("focus")),
        "{sl_diags:?}"
    );
}

#[test]
fn separator_scrollbar_progress_badge_toggle_and_font_scale_work_across_gd_and_scenes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/theme/shared_theme_helpers.gd",
        r#"class_name SharedThemeHelpers
extends RefCounted

static func install_scrollbars(theme: Theme) -> void:
	var grabber := StyleBoxFlat.new()
	grabber.set_corner_radius_all(6)
	grabber.content_margin_left = 7
	grabber.content_margin_right = 7
	theme.set_stylebox("grabber", "VScrollBar", grabber)

	var too_wide := StyleBoxFlat.new()
	too_wide.set_corner_radius_all(12)
	too_wide.content_margin_left = 16
	too_wide.content_margin_right = 16
	theme.set_stylebox("scroll", "VScrollBar", too_wide)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/misc_controls_node.gd",
        r#"class_name MiscControlsNode
extends Control

const TITLE_SIZE := 29
const HERO_SIZE := 64

func _ready() -> void:
	var sep := HSeparator.new()
	add_child(sep)

	var scroll := ScrollContainer.new()
	scroll.follow_focus = true
	var bar_sb := StyleBoxFlat.new()
	scroll.get_v_scroll_bar().add_theme_stylebox_override("grabber", bar_sb)
	add_child(scroll)

	var prog := ProgressBar.new()
	prog.custom_minimum_size = Vector2(120, 14)
	add_child(prog)

	var badge := Label.new()
	var bsb := StyleBoxFlat.new()
	bsb.set_corner_radius_all(8)
	badge.add_theme_stylebox_override("normal", bsb)
	badge.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	badge.add_theme_font_size_override("font_size", TITLE_SIZE)
	add_child(badge)

	var hero := Label.new()
	hero.add_theme_font_size_override("font_size", HERO_SIZE)
	add_child(hero)

	var tabs := TabBar.new()
	add_child(tabs)
"#,
    );

    let cfg = project(
        root.path(),
        r#"
[ui.scrollbars]
allowed_theme_files = ["src/features/ui/theme/**"]

[ui.progress_bars]
allowed_heights = [10, 16, 28]

[ui.toggles]
allowed_components = ["JellySwitchNode", "CelTabBarNode"]

[rules]
"ui/separator-style" = "error"
"ui/scrollbar-style" = "error"
"ui/progress-style" = "error"
"ui/badge-style" = "error"
"ui/toggle-reusable" = "error"
"ui/font-scale" = "error"
"#,
    );
    let sep_diags = findings(&cfg, "ui/separator-style");
    assert_eq!(sep_diags.len(), 1, "{sep_diags:?}");

    let sb_diags = findings(&cfg, "ui/scrollbar-style");
    assert!(
        sb_diags
            .iter()
            .any(|d| d.path.ends_with("shared_theme_helpers.gd") && d.actual.contains("32px")),
        "{sb_diags:?}"
    );
    assert!(
        sb_diags
            .iter()
            .any(|d| d.path.ends_with("misc_controls_node.gd") && d.line == 14),
        "{sb_diags:?}"
    );

    let prog_diags = findings(&cfg, "ui/progress-style");
    assert_eq!(prog_diags.len(), 1, "{prog_diags:?}");

    let badge_diags = findings(&cfg, "ui/badge-style");
    assert_eq!(badge_diags.len(), 1, "{badge_diags:?}");
    assert!(badge_diags[0].actual.contains("autowrap_mode"));

    let toggle_diags = findings(&cfg, "ui/toggle-reusable");
    assert_eq!(toggle_diags.len(), 1, "{toggle_diags:?}");

    let font_diags = findings(&cfg, "ui/font-scale");
    assert_eq!(font_diags.len(), 1, "{font_diags:?}");
    assert!(font_diags[0].actual.contains("29px"));
}

#[test]
fn focus_indicator_and_min_touch_target_support_options_overrides_suppressions_and_cache() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "project.godot", "config_version=5\n");
    write(
        root.path(),
        "src/features/ui/nodes/accessible_node.gd",
        r##"class_name AccessibleNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	var focus := StyleBoxFlat.new()
	focus.draw_center = false
	focus.set_border_width_all(2)
	focus.border_color = Color("#162039")
	edit.add_theme_stylebox_override("focus", focus)
	# llm-lint-ignore accessibility/min-touch-target: intentionally compact debug chip
	edit.custom_minimum_size = Vector2(120, 32)
	add_child(edit)

	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 36)
	add_child(slider)
"##,
    );
    write(
        root.path(),
        "src/features/ui/nodes/exempt_node.gd",
        "class_name ExemptNode\nextends Control\n\nfunc _ready() -> void:\n\tvar btn := Button.new()\n\tbtn.custom_minimum_size = Vector2(24, 24)\n\tadd_child(btn)\n",
    );
    write(
        root.path(),
        "src/features/ui/scenes/focus_scene.tscn",
        "[gd_scene format=3]\n\n[sub_resource type=\"StyleBoxEmpty\" id=\"sb_empty\"]\n\n[node name=\"Input\" type=\"LineEdit\"]\ncustom_minimum_size = Vector2(160, 40)\ntheme_override_styles/focus = SubResource(\"sb_empty\")\n",
    );
    write(
        root.path(),
        "llm-lint.godot.toml",
        r##"version = 1

[rules."accessibility/focus-indicator"]
level = "error"
options = { forbidEmptyFocus = true, requiredColor = "#0088ff", allowedBorderWidths = [4] }

[rules."accessibility/min-touch-target"]
level = "error"
options = { minSize = 48 }

[[overrides]]
includes = ["src/features/ui/nodes/exempt_node.gd"]
[overrides.rules]
"accessibility/min-touch-target" = "off"
"##,
    );

    let cfg = discover_project(root.path(), None).unwrap();
    let focus_diags = findings(&cfg, "accessibility/focus-indicator");
    assert!(
        focus_diags.iter().any(|d| d.actual.contains("2px")),
        "{focus_diags:?}"
    );
    assert!(
        focus_diags.iter().any(|d| d.actual.contains("#162039")),
        "{focus_diags:?}"
    );
    assert!(
        focus_diags
            .iter()
            .any(|d| d.path.ends_with("focus_scene.tscn")),
        "{focus_diags:?}"
    );

    let touch_diags = findings(&cfg, "accessibility/min-touch-target");
    assert!(
        !touch_diags
            .iter()
            .any(|d| d.path.ends_with("accessible_node.gd") && d.line == 12),
        "{touch_diags:?}"
    );
    assert!(
        touch_diags
            .iter()
            .any(|d| d.path.ends_with("accessible_node.gd") && d.line == 16),
        "{touch_diags:?}"
    );
    assert!(
        !touch_diags
            .iter()
            .any(|d| d.path.ends_with("exempt_node.gd")),
        "{touch_diags:?}"
    );
    assert!(
        touch_diags
            .iter()
            .any(|d| d.path.ends_with("focus_scene.tscn")),
        "{touch_diags:?}"
    );

    assert_warm_cold_cache_equivalent(root.path());
}

#[test]
fn precision_guards_avoid_false_positives_on_helpers_subclasses_text_edits_and_live_layouts() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/theme/style_factory_helpers.gd",
        r##"class_name StyleFactoryHelpers
extends RefCounted

const STYLE_FOCUS := "focus"

static func focus_ring() -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.draw_center = false
	sb.set_border_width_all(4)
	sb.border_color = Color("#0088ff")
	return sb
"##,
    );
    write(
        root.path(),
        "src/features/ui/nodes/custom_scroll_node.gd",
        "class_name CustomScrollNode\nextends ScrollContainer\n\nfunc _ready() -> void:\n\tfollow_focus = true\n",
    );
    write(
        root.path(),
        "src/features/ui/nodes/precision_demo_node.gd",
        r#"class_name PrecisionDemoNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	var focus: StyleBoxFlat = StyleFactoryHelpers.focus_ring()
	edit.add_theme_stylebox_override(StyleFactoryHelpers.STYLE_FOCUS, focus)
	add_child(edit)

	var doc := TextEdit.new()
	doc.custom_minimum_size = Vector2(200, 160)
	add_child(doc)

	var page := CustomScrollNode.new()
	add_child(page)

func _layout(scroll: ScrollContainer, content: VBoxContainer) -> void:
	scroll.custom_minimum_size.y = minf(content.get_combined_minimum_size().y, 320.0)
"#,
    );

    let cfg = project(
        root.path(),
        r##"
[rules]
"ui/input-style" = "error"
"ui/scrollbar-style" = "error"
"ui/control-containment" = "error"

[rules."accessibility/focus-indicator"]
level = "error"
options = { forbidEmptyFocus = true, requiredColor = "#0088ff", allowedBorderWidths = [4] }
"##,
    );
    assert!(findings(&cfg, "accessibility/focus-indicator").is_empty());
    assert!(findings(&cfg, "ui/input-style").is_empty());
    assert!(findings(&cfg, "ui/scrollbar-style").is_empty());
    assert!(findings(&cfg, "ui/control-containment").is_empty());
}

#[test]
fn stacked_inline_suppressions_suppress_multiple_rules_on_the_same_target_line() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/stacked_ignore_node.gd",
        r#"class_name StackedIgnoreNode
extends Control

func _ready() -> void:
	var lbl := Label.new()
	# llm-lint-ignore accessibility/min-font-size: compact keycap caption
	# llm-lint-ignore ui/font-scale: compact keycap caption
	lbl.add_theme_font_size_override("font_size", 14)
	add_child(lbl)
"#,
    );
    let cfg = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 24 }

[rules]
"ui/font-scale" = "error"
"#,
    );
    assert!(findings(&cfg, "accessibility/min-font-size").is_empty());
    assert!(findings(&cfg, "ui/font-scale").is_empty());
    assert!(findings(&cfg, "architecture/comment-suppression").is_empty());
}
