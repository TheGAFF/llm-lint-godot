#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{
        architecture::helpers::{
            analyze_project,
            ui::oklch::{Rgba, parse_hex_color, wcag_contrast_ratio},
        },
        configuration::{
            helpers::{
                accessibility::{
                    DEFAULT_CHECK_DISABLED, DEFAULT_DISABLED_MIN_RATIO,
                    DEFAULT_LARGE_TEXT_FONT_SIZE, DEFAULT_LARGE_TEXT_MIN_RATIO,
                    DEFAULT_MIN_CONTRAST_RATIO, MIN_CONTRAST, MinContrastOptions,
                },
                discover_project,
            },
            models::Project,
        },
    },
    shared::models::Diagnostic,
};
use std::process::Command;
use support::{project, write};

const COMMENT_SUPPRESSION: &str = "architecture/comment-suppression";

fn findings(configured: &Project, rule: &str) -> Vec<Diagnostic> {
    let report = analyze_project(configured, &[]).unwrap();
    let syntax: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "architecture/syntax")
        .collect();
    assert!(syntax.is_empty(), "{syntax:?}");
    report
        .diagnostics
        .into_iter()
        .filter(|d| d.rule == rule)
        .collect()
}

#[test]
fn wcag_contrast_math_and_alpha_compositing_are_accurate() {
    let white = parse_hex_color("#ffffff").unwrap();
    let black = parse_hex_color("#000000").unwrap();
    assert!((wcag_contrast_ratio(white, black) - 21.0).abs() < 1e-3);
    assert!((wcag_contrast_ratio(black, white) - 21.0).abs() < 1e-3);
    assert!((wcag_contrast_ratio(white, white) - 1.0).abs() < 1e-6);

    let cream = parse_hex_color("#fffdf2").unwrap();
    let gold = parse_hex_color("#dfba3b").unwrap();
    let cream_on_gold = wcag_contrast_ratio(cream, gold);
    assert!(
        (cream_on_gold - 1.83).abs() < 0.05,
        "expected ~1.83:1, got {cream_on_gold:.3}"
    );

    let ink = parse_hex_color("#162039").unwrap();
    let ink_on_gold = wcag_contrast_ratio(ink, gold);
    assert!(
        ink_on_gold > 8.0,
        "expected >8.0:1 for ink on gold, got {ink_on_gold:.3}"
    );

    // Translucent foreground compositing: 50% black over white -> mid-gray (~#808080, ~3.95:1)
    let half_black = Rgba::new(0.0, 0.0, 0.0, 0.5);
    let composited = half_black.over(white);
    assert!((composited.r - 0.5).abs() < 1e-6);
    assert!((composited.a - 1.0).abs() < 1e-6);
    let half_ratio = wcag_contrast_ratio(half_black, white);
    assert!(
        half_ratio > 3.5 && half_ratio < 4.5,
        "expected ~3.95:1 for 50% black on white, got {half_ratio:.3}"
    );
}

#[test]
fn contrast_config_defaults_and_validation() {
    let defaults = MinContrastOptions::default();
    assert!((defaults.min_ratio - DEFAULT_MIN_CONTRAST_RATIO).abs() < 1e-9);
    assert!((defaults.large_text_min_ratio - DEFAULT_LARGE_TEXT_MIN_RATIO).abs() < 1e-9);
    assert_eq!(defaults.large_text_font_size, DEFAULT_LARGE_TEXT_FONT_SIZE);
    assert_eq!(defaults.check_disabled, DEFAULT_CHECK_DISABLED);
    assert!((defaults.disabled_min_ratio - DEFAULT_DISABLED_MIN_RATIO).abs() < 1e-9);
    assert!(defaults.default_foreground.is_none());
    assert!(defaults.default_background.is_none());

    let bad_ratio = tempfile::tempdir().unwrap();
    write(bad_ratio.path(), "project.godot", "config_version=5\n");
    write(
        bad_ratio.path(),
        "llm-lint.godot.toml",
        "version = 1\n[rules.\"accessibility/min-contrast\"]\nlevel = \"error\"\noptions = { minRatio = 25.0 }\n",
    );
    assert!(discover_project(bad_ratio.path(), None).is_err());

    let bad_font = tempfile::tempdir().unwrap();
    write(bad_font.path(), "project.godot", "config_version=5\n");
    write(
        bad_font.path(),
        "llm-lint.godot.toml",
        "version = 1\n[rules.\"accessibility/min-contrast\"]\nlevel = \"error\"\noptions = { largeTextFontSize = 0 }\n",
    );
    assert!(discover_project(bad_font.path(), None).is_err());

    let bad_hex = tempfile::tempdir().unwrap();
    write(bad_hex.path(), "project.godot", "config_version=5\n");
    write(
        bad_hex.path(),
        "llm-lint.godot.toml",
        "version = 1\n[rules.\"accessibility/min-contrast\"]\nlevel = \"error\"\noptions = { defaultForeground = \"not-a-hex\" }\n",
    );
    assert!(discover_project(bad_hex.path(), None).is_err());
}

#[test]
fn off_by_default_and_checks_gdscript_button_states_large_text_and_disabled() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/state_button_node.gd",
        r##"class_name StateButtonNode
extends Control

func _ready() -> void:
	var good_btn := Button.new()
	var good_sb := StyleBoxFlat.new()
	good_sb.bg_color = Color("#dfba3b")
	good_btn.add_theme_stylebox_override("normal", good_sb)
	good_btn.add_theme_color_override("font_color", Color("#162039"))
	add_child(good_btn)

	var bad_pressed := Button.new()
	var dark_sb := StyleBoxFlat.new()
	dark_sb.bg_color = Color("#2b3c63")
	var gold_sb := StyleBoxFlat.new()
	gold_sb.bg_color = Color("#dfba3b")
	var dis_sb := StyleBoxFlat.new()
	dis_sb.bg_color = Color("#dad9dc")
	bad_pressed.add_theme_stylebox_override("normal", dark_sb)
	bad_pressed.add_theme_stylebox_override("pressed", gold_sb)
	bad_pressed.add_theme_stylebox_override("disabled", dis_sb)
	bad_pressed.add_theme_color_override("font_color", Color("#fffdf2"))
	bad_pressed.add_theme_color_override("font_disabled_color", Color("#c4c4c4"))
	add_child(bad_pressed)

	var heading_btn := Button.new()
	var mid_sb := StyleBoxFlat.new()
	mid_sb.bg_color = Color("#767676")
	heading_btn.add_theme_stylebox_override("normal", mid_sb)
	heading_btn.add_theme_color_override("font_color", Color("#ffffff"))
	heading_btn.add_theme_font_size_override("font_size", 36)
	add_child(heading_btn)

	var hidden_btn := Button.new()
	hidden_btn.add_theme_stylebox_override("normal", gold_sb)
	hidden_btn.add_theme_color_override("font_color", Color.TRANSPARENT)
	add_child(hidden_btn)
"##,
    );

    let default_proj = project(root.path(), "");
    assert!(findings(&default_proj, MIN_CONTRAST).is_empty());

    // Default checkDisabled = false, largeTextFontSize = 24 -> heading_btn passes (4.54 >= 3.0),
    // disabled state is skipped, only bad_pressed pressed state fails!
    let standard = project(
        root.path(),
        r#"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5, largeTextMinRatio = 3.0, largeTextFontSize = 36 }
"#,
    );
    let diags = findings(&standard, MIN_CONTRAST);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(diags[0].actual.contains("pressed bg #dfba3b"), "{diags:?}");
    assert!(diags[0].actual.contains("fg #fffdf2"), "{diags:?}");

    // Opt into checkDisabled = true -> disabled state also flags!
    let with_disabled = project(
        root.path(),
        r#"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5, checkDisabled = true, disabledMinRatio = 3.0 }
"#,
    );
    let dis_diags = findings(&with_disabled, MIN_CONTRAST);
    assert_eq!(dis_diags.len(), 2, "{dis_diags:?}");
    assert!(
        dis_diags
            .iter()
            .any(|d| d.actual.contains("disabled bg #dad9dc") && d.actual.contains("(disabled)")),
        "{dis_diags:?}"
    );
}

fn write_toggle_card_palette(root: &std::path::Path) {
    write(
        root,
        "src/features/ui/theme/palette_constants.gd",
        r##"class_name PaletteConstants
extends RefCounted

enum Tone {
	GOLD,
	SURFACE_DARK,
}

const GOLD: Color = Color("#dfba3b")
const GOLD_HOVER: Color = Color("#edcf70")
const GOLD_PRESSED: Color = Color("#c19e10")
const SURFACE_DARK: Color = Color("#2b3c63")
const BORDER_DARK: Color = Color("#465d91")
const INK: Color = Color("#162039")
const CREAM: Color = Color("#fffdf2")
const DISABLED_FILL: Color = Color("#dad9dc")

const BASE_COLORS: Dictionary = {
	Tone.GOLD: GOLD,
	Tone.SURFACE_DARK: SURFACE_DARK,
}
const HOVER_COLORS: Dictionary = {
	Tone.GOLD: GOLD_HOVER,
	Tone.SURFACE_DARK: BORDER_DARK,
}
const PRESSED_COLORS: Dictionary = {
	Tone.GOLD: GOLD_PRESSED,
	Tone.SURFACE_DARK: INK,
}
"##,
    );
    write(
        root,
        "src/features/ui/theme/card_style_helpers.gd",
        r##"class_name CardStyleHelpers
extends RefCounted

static func style_toggle_cel(
	button: Button,
	idle_tone: PaletteConstants.Tone,
	selected_tone: PaletteConstants.Tone,
) -> void:
	var normal := StyleBoxFlat.new()
	normal.bg_color = PaletteConstants.BASE_COLORS[idle_tone]
	var pressed := StyleBoxFlat.new()
	pressed.bg_color = PaletteConstants.BASE_COLORS[selected_tone]
	button.add_theme_stylebox_override("normal", normal)
	button.add_theme_stylebox_override("pressed", pressed)
"##,
    );
}

#[test]
fn checks_toggle_card_child_labels_and_respects_dynamic_recoloring() {
    let root = tempfile::tempdir().unwrap();
    write_toggle_card_palette(root.path());
    // Failing card: dark idle, bright gold selected, static cream child label (never recolored!)
    write(
        root.path(),
        "src/features/ui/nodes/broken_toggle_card_node.gd",
        r##"class_name BrokenToggleCardNode
extends Control

func _ready() -> void:
	var card := Button.new()
	card.toggle_mode = true
	CardStyleHelpers.style_toggle_cel(card, PaletteConstants.Tone.SURFACE_DARK, PaletteConstants.Tone.GOLD)
	var vbox := VBoxContainer.new()
	card.add_child(vbox)
	var title := Label.new()
	title.add_theme_color_override("font_color", PaletteConstants.CREAM)
	vbox.add_child(title)
	add_child(card)
"##,
    );
    // Passing card: recolors _title in a toggled handler -> no false positive on pressed/hover_pressed!
    write(
        root.path(),
        "src/features/ui/nodes/fixed_toggle_card_node.gd",
        r##"class_name FixedToggleCardNode
extends Control

var _title: Label

func _ready() -> void:
	var card := Button.new()
	card.toggle_mode = true
	CardStyleHelpers.style_toggle_cel(card, PaletteConstants.Tone.SURFACE_DARK, PaletteConstants.Tone.GOLD)
	card.toggled.connect(_on_card_toggled)
	var vbox := VBoxContainer.new()
	card.add_child(vbox)
	_title = Label.new()
	_title.add_theme_color_override("font_color", PaletteConstants.CREAM)
	vbox.add_child(_title)
	add_child(card)

func _on_card_toggled(pressed_state: bool) -> void:
	if pressed_state:
		_title.add_theme_color_override("font_color", PaletteConstants.INK)
	else:
		_title.add_theme_color_override("font_color", PaletteConstants.CREAM)
"##,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5 }
"#,
    );
    let diags = findings(&configured, MIN_CONTRAST);
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("broken_toggle_card_node.gd")
                && d.actual.contains("pressed bg #dfba3b")),
        "expected broken toggle card pressed contrast failure: {diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.path.ends_with("fixed_toggle_card_node.gd")),
        "fixed toggle card should not false-positive: {diags:?}"
    );
}

#[test]
fn checks_tscn_ancestor_chains_button_states_and_theme_resources() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/scenes/modal_card_scene.tscn",
        r##"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_dark"]
bg_color = Color("#2b3c63")

[sub_resource type="StyleBoxFlat" id="sb_gold"]
bg_color = Color("#dfba3b")

[node name="Root" type="PanelContainer"]
theme_override_styles/panel = SubResource("sb_dark")

[node name="Layout" type="VBoxContainer" parent="."]

[node name="GoodTitle" type="Label" parent="Layout"]
theme_override_colors/font_color = Color("#fffdf2")

[node name="BadMuted" type="Label" parent="Layout"]
theme_override_colors/font_color = Color("#526078")

[node name="ToggleCard" type="Button" parent="Layout"]
theme_override_styles/normal = SubResource("sb_dark")
theme_override_styles/pressed = SubResource("sb_gold")
theme_override_colors/font_color = Color("#fffdf2")
theme_override_colors/font_pressed_color = Color("#162039")

[node name="CardLabel" type="Label" parent="Layout/ToggleCard"]
theme_override_colors/font_color = Color("#fffdf2")
"##,
    );
    write(
        root.path(),
        "src/features/ui/theme/bad_theme_resource.tres",
        r##"[gd_resource type="Theme" format=3]

[sub_resource type="StyleBoxFlat" id="sb_btn"]
bg_color = Color("#dfba3b")

[resource]
Button/colors/font_color = Color("#fffdf2")
Button/styles/normal = SubResource("sb_btn")
"##,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5 }
"#,
    );
    let diags = findings(&configured, MIN_CONTRAST);
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("modal_card_scene.tscn") && d.item == "BadMuted.font_color"),
        "expected BadMuted failure on dark panel: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("modal_card_scene.tscn")
                && d.item == "CardLabel.font_color"
                && d.actual.contains("pressed bg #dfba3b")),
        "expected CardLabel failure on ancestor ToggleCard pressed state: {diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.item == "GoodTitle.font_color" || d.item.starts_with("ToggleCard.")),
        "good controls should pass: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("bad_theme_resource.tres")),
        "expected Theme contrast failure: {diags:?}"
    );
}

#[test]
fn does_not_false_positive_on_orphan_labels_without_known_background() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/orphan_label_node.gd",
        r##"class_name OrphanLabelNode
extends Control

func _ready() -> void:
	var lbl := Label.new()
	lbl.add_theme_color_override("font_color", Color("#fffdf2"))
	add_child(lbl)
"##,
    );

    let configured = project(
        root.path(),
        r##"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5, defaultForeground = "#162039", defaultBackground = "#fff9dc" }
"##,
    );
    let diags = findings(&configured, MIN_CONTRAST);
    assert!(
        diags.is_empty(),
        "orphan label with unknown parent container should not false-positive: {diags:?}"
    );
}

#[test]
fn supports_overrides_inline_suppressions_and_warm_cache_equivalence() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/banner_node.gd",
        r##"class_name BannerNode
extends Control

func _ready() -> void:
	var btn := Button.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#dfba3b")
	btn.add_theme_stylebox_override("normal", sb)
	# llm-lint-ignore accessibility/min-contrast: Intentional watermark preview.
	btn.add_theme_color_override("font_color", Color("#fffdf2"))
	add_child(btn)

	var btn2 := Button.new()
	btn2.add_theme_stylebox_override("normal", sb)
	btn2.add_theme_color_override("font_color", Color("#fffdf2"))
	add_child(btn2)
"##,
    );
    write(
        root.path(),
        "src/features/ui/testing/test_preview.gd",
        r##"class_name TestPreview
extends Control

func _ready() -> void:
	var btn := Button.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#dfba3b")
	btn.add_theme_stylebox_override("normal", sb)
	btn.add_theme_color_override("font_color", Color("#fffdf2"))
	add_child(btn)
"##,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5 }

[[overrides]]
includes = ["**/testing/**"]
[overrides.rules]
"accessibility/min-contrast" = "off"
"#,
    );
    assert!(findings(&configured, COMMENT_SUPPRESSION).is_empty());
    let diags = findings(&configured, MIN_CONTRAST);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].path, "src/features/ui/nodes/banner_node.gd");
    assert_eq!(diags[0].line, 15);

    let bin = env!("CARGO_BIN_EXE_godot-llm-lint");
    let first = Command::new(bin)
        .current_dir(root.path())
        .args(["architecture", "--json"])
        .output()
        .unwrap();
    let warm = Command::new(bin)
        .current_dir(root.path())
        .args(["architecture", "--json"])
        .output()
        .unwrap();
    let cold = Command::new(bin)
        .current_dir(root.path())
        .args(["architecture", "--no-cache", "--json"])
        .output()
        .unwrap();
    assert_eq!(first.stdout, warm.stdout);
    assert_eq!(warm.stdout, cold.stdout);
}

#[test]
fn avoids_false_positives_on_member_helper_buttons_disabled_dicts_dynamic_labels_and_label_boxes() {
    let root = tempfile::tempdir().unwrap();
    write_toggle_card_palette(root.path());
    write(
        root.path(),
        "src/features/ui/theme/dark_palette_constants.gd",
        r##"class_name DarkPaletteConstants
extends RefCounted

enum Tone {
	GOLD,
	SURFACE_DARK,
}

const GOLD: Color = Color("#dfba3b")
const SURFACE_DARK: Color = Color("#2b3c63")
const INK: Color = Color("#162039")
const CREAM: Color = Color("#fffdf2")
const DISABLED_FILL: Color = Color("#dad9dc")

const BASE_COLORS: Dictionary = {
	Tone.GOLD: GOLD,
	Tone.SURFACE_DARK: SURFACE_DARK,
}
const DISABLED_COLORS: Dictionary = {
	Tone.GOLD: DISABLED_FILL,
	Tone.SURFACE_DARK: INK,
}
"##,
    );
    write(
        root.path(),
        "src/features/ui/theme/dark_button_factory.gd",
        r##"class_name DarkButtonFactory
extends RefCounted

static func create_cel(
	tone: DarkPaletteConstants.Tone = DarkPaletteConstants.Tone.GOLD,
) -> Button:
	var btn := Button.new()
	var sb := StyleBoxFlat.new()
	sb.bg_color = DarkPaletteConstants.BASE_COLORS[tone]
	btn.add_theme_stylebox_override("normal", sb)
	return btn

static func make_label(text_value: String, tint: Color = DarkPaletteConstants.INK) -> Label:
	var lbl := Label.new()
	lbl.text = text_value
	lbl.add_theme_color_override("font_color", tint)
	return lbl
"##,
    );
    write(
        root.path(),
        "src/features/ui/nodes/precision_cases_node.gd",
        r##"class_name PrecisionCasesNode
extends Control

var _dark_btn: Button

func _ready() -> void:
	_dark_btn = DarkButtonFactory.create_cel(DarkPaletteConstants.Tone.SURFACE_DARK)
	var child_lbl := Label.new()
	child_lbl.add_theme_color_override("font_color", DarkPaletteConstants.CREAM)
	_dark_btn.add_child(child_lbl)
	add_child(_dark_btn)

	var boxed_lbl: Label = Label.new()
	var dark_sb := StyleBoxFlat.new()
	dark_sb.bg_color = DarkPaletteConstants.INK
	boxed_lbl.add_theme_stylebox_override("normal", dark_sb)
	add_child(boxed_lbl)

func _dynamic_badge(flag: bool, accent: Color) -> Label:
	var badge: Label = DarkButtonFactory.make_label("Tag", DarkPaletteConstants.CREAM if flag else accent)
	var dark_sb := StyleBoxFlat.new()
	dark_sb.bg_color = DarkPaletteConstants.INK
	badge.add_theme_stylebox_override("normal", dark_sb)
	return badge
"##,
    );

    let configured = project(
        root.path(),
        r##"
[rules."accessibility/min-contrast"]
level = "error"
options = { minRatio = 4.5, checkDisabled = true, disabledMinRatio = 3.0, defaultForeground = "#162039" }
"##,
    );
    let diags = findings(&configured, MIN_CONTRAST);
    assert!(diags.is_empty(), "{diags:?}");
}
