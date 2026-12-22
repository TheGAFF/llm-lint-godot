#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{architecture::helpers::analyze_project, configuration::models::Project},
    shared::models::Diagnostic,
};
use support::{project, write};

const MIN_FONT_SIZE: &str = "accessibility/min-font-size";
const COMMENT_SUPPRESSION: &str = "architecture/comment-suppression";

fn findings(configured: &Project, targets: &[String], rule: &str) -> Vec<Diagnostic> {
    let report = analyze_project(configured, targets).unwrap();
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
fn off_by_default_and_resolves_literals_constants_aliases_and_expressions() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/constants/card_constants.gd",
        r#"class_name CardConstants
extends RefCounted

const FONT_TINY: int = 14
const FONT_OK: int = 24
const ZOOM_SIZES: PackedInt32Array = [16, 20, 24]
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/card_node.gd",
        r#"class_name CardNode
extends Control

const C = CardConstants
const _LOCAL_SMALL: int = 18

func build(narrow: bool, unit: float, zoom_idx: int) -> void:
	var a := Label.new()
	a.add_theme_font_size_override("font_size", 15)
	a.add_theme_font_size_override("font_size", _LOCAL_SMALL)
	a.add_theme_font_size_override("font_size", CardConstants.FONT_TINY)
	a.add_theme_font_size_override("font_size", C.FONT_TINY)
	a.add_theme_font_size_override("font_size", C.FONT_OK)
	a.add_theme_font_size_override("font_size", 16 if narrow else 24)
	a.add_theme_font_size_override("font_size", maxi(14, roundi(25.0 * unit)))
	a.add_theme_font_size_override("font_size", maxi(24, roundi(25.0 * unit)))
	a.add_theme_font_size_override("font_size", clampi(roundi(20.0 * unit), 12, 30))
	a.add_theme_font_size_override("font_size", clampi(roundi(20.0 * unit), 22, 30))
	a.add_theme_font_size_override("font_size", CardConstants.ZOOM_SIZES[zoom_idx])
"#,
    );

    let default_project = project(root.path(), "");
    assert!(findings(&default_project, &[], MIN_FONT_SIZE).is_empty());

    let enabled = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 22 }
"#,
    );
    let diags = findings(&enabled, &[], MIN_FONT_SIZE);
    let lines: Vec<usize> = diags.iter().map(|d| d.line).collect();
    assert_eq!(lines, vec![9, 10, 11, 12, 14, 15, 17, 19], "{diags:?}");
}

#[test]
fn propagates_through_unclamped_helpers_and_respects_clamping_helpers() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/helpers/theme_helpers.gd",
        r#"class_name ThemeHelpers
extends RefCounted

const _MIN_FONT: int = 24

static func clamped_label(text: String, font_size: int = 24) -> Label:
	var label := Label.new()
	label.text = text
	label.add_theme_font_size_override("font_size", maxi(font_size, _MIN_FONT))
	return label

static func raw_label(text: String, font_size: int = 14) -> Label:
	var label := Label.new()
	label.text = text
	label.add_theme_font_size_override("font_size", font_size)
	return label

static func nowrap_label(text: String, font_size: int) -> Label:
	return raw_label(text, font_size)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/panel_node.gd",
        r#"class_name PanelNode
extends Control

const _BADGE_SIZE: int = 15
const _TITLE_SIZE: int = 26

func build() -> void:
	ThemeHelpers.clamped_label("Safe", _BADGE_SIZE)
	ThemeHelpers.raw_label("Too small", _BADGE_SIZE)
	ThemeHelpers.nowrap_label("Also too small", _BADGE_SIZE)
	ThemeHelpers.nowrap_label("Readable", _TITLE_SIZE)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 22 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let locations: Vec<(&str, usize)> = diags.iter().map(|d| (d.path.as_str(), d.line)).collect();
    assert_eq!(
        locations,
        vec![
            ("src/features/ui/helpers/theme_helpers.gd", 12),
            ("src/features/ui/nodes/panel_node.gd", 9),
            ("src/features/ui/nodes/panel_node.gd", 10),
        ],
        "{diags:?}"
    );
}

#[test]
fn checks_theme_label_settings_draw_string_bbcode_and_scenes_with_suppressions() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/custom_draw_node.gd",
        r#"class_name CustomDrawNode
extends Control

func configure(theme_obj: Theme, settings: LabelSettings, font: Font) -> void:
	theme_obj.default_font_size = 16
	theme_obj.set_font_size("font_size", "Label", 18)
	settings.font_size = 14
	draw_string(font, Vector2.ZERO, "Hi", HORIZONTAL_ALIGNMENT_LEFT, -1, 15)
	var bb: String = "[font_size=12]Tiny[/font_size]"
	# llm-lint-ignore accessibility/min-font-size: Deliberate miniature keycap glyph.
	settings.font_size = 14
	push_warning(bb)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/badge_scene.tscn",
        r#"[gd_scene format=3]

[sub_resource type="LabelSettings" id="LabelSettings_1"]
font_size = 14

[node name="Root" type="Control"]

[node name="Caption" type="Label" parent="."]
theme_override_font_sizes/font_size = 16

[node name="Suppressed" type="Label" parent="."]
; llm-lint-ignore accessibility/min-font-size: Compact stamp graphic.
theme_override_font_sizes/font_size = 14
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/small_theme_resource.tres",
        r#"[gd_resource type="Theme" format=3]

[resource]
default_font_size = 15
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 22 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let locations: Vec<(&str, usize)> = diags.iter().map(|d| (d.path.as_str(), d.line)).collect();
    assert_eq!(
        locations,
        vec![
            ("src/features/ui/nodes/badge_scene.tscn", 4),
            ("src/features/ui/nodes/badge_scene.tscn", 9),
            ("src/features/ui/nodes/custom_draw_node.gd", 5),
            ("src/features/ui/nodes/custom_draw_node.gd", 6),
            ("src/features/ui/nodes/custom_draw_node.gd", 7),
            ("src/features/ui/nodes/custom_draw_node.gd", 8),
            ("src/features/ui/nodes/custom_draw_node.gd", 9),
            ("src/features/ui/nodes/small_theme_resource.tres", 4),
        ],
        "{diags:?}"
    );
    assert!(findings(&configured, &[], COMMENT_SUPPRESSION).is_empty());
}

#[test]
fn supports_path_overrides_and_exact_exceptions() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/hud_node.gd",
        r#"class_name HudNode
extends Control

func build() -> void:
	var label := Label.new()
	label.add_theme_font_size_override("font_size", 18)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/modal_node.gd",
        r#"class_name ModalNode
extends Control

func build() -> void:
	var label := Label.new()
	label.add_theme_font_size_override("font_size", 18)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 22 }

[[overrides]]
includes = ["src/features/ui/nodes/hud_node.gd"]
[overrides.rules."accessibility/min-font-size"]
level = "warn"
options = { minSize = 18 }

[[exceptions]]
rule = "accessibility/min-font-size"
path = "src/features/ui/nodes/modal_node.gd"
item = "add_theme_font_size_override"
reason = "Reviewed legacy modal exemption."
"#,
    );
    assert!(findings(&configured, &[], MIN_FONT_SIZE).is_empty());
}

#[test]
fn resolves_instance_method_wrappers_from_members_params_locals_and_casts() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/reward_text_node.gd",
        r#"class_name RewardTextNode
extends Label

func display(source: Variant, font_size: int, color: Color) -> void:
	add_theme_font_size_override("font_size", font_size)
	add_theme_color_override("font_color", color)
	text = str(source)

func clamped_display(source: Variant, font_size: int) -> void:
	add_theme_font_size_override("font_size", maxi(font_size, 24))
	text = str(source)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/tab_bar_node.gd",
        r#"class_name TabBarNode
extends HBoxContainer

func set_tab_metrics(_height: float, font_size: int) -> void:
	add_theme_font_size_override("font_size", font_size)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/stage_node.gd",
        r#"class_name StageNode
extends Control

var tabs: TabBarNode
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/card_consumer_node.gd",
        r#"class_name CardConsumerNode
extends Control

var _tabs: TabBarNode
var _stage: StageNode

func _wrap_display(font_size: int) -> void:
	var lbl := RewardTextNode.new()
	lbl.display("wrapped", font_size, Color.WHITE)

func build(param_label: RewardTextNode, child: Node) -> void:
	_tabs.set_tab_metrics(48.0, 18)
	_stage.tabs.set_tab_metrics(48.0, 20)
	param_label.display("param", 16, Color.WHITE)
	var desc := RewardTextNode.new()
	desc.display("inferred", 15, Color.WHITE)
	desc.display("safe", 24, Color.WHITE)
	desc.clamped_display("clamped", 14)
	var typed_lbl: RewardTextNode = get_node("Title")
	typed_lbl.display("typed", 17, Color.WHITE)
	var cast_lbl := child.get_child(0) as RewardTextNode
	cast_lbl.display("cast", 19, Color.WHITE)
	(get_node("Caption") as RewardTextNode).display("paren_cast", 21, Color.WHITE)
	_wrap_display(15)
	_wrap_display(26)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 24 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let lines: Vec<usize> = diags.iter().map(|d| d.line).collect();
    assert_eq!(lines, vec![12, 13, 14, 16, 20, 22, 23, 24], "{diags:?}");
}

#[test]
fn tracks_local_eval_outcomes_from_ternaries_clamps_and_arrays() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/local_outcome_node.gd",
        r#"class_name LocalOutcomeNode
extends Control

const ZOOM_SIZES: PackedInt32Array = [16, 20, 26]

func build(tight: bool, many: bool, compact: bool, unit: float, idx: int) -> void:
	var lbl := Label.new()
	var chip_sz: int = (13 if tight else (14 if many else (15 if compact else 24)))
	lbl.add_theme_font_size_override("font_size", chip_sz)
	var lo_max: int = maxi(16, roundi(28.0 * unit))
	lbl.add_theme_font_size_override("font_size", lo_max)
	var safe_max: int = maxi(24, roundi(14.0 * unit))
	lbl.add_theme_font_size_override("font_size", safe_max)
	var lo_clamp: int = clampi(roundi(24.0 * unit), 18, 32)
	lbl.add_theme_font_size_override("font_size", lo_clamp)
	var safe_clamp: int = clampi(roundi(14.0 * unit), 24, 32)
	lbl.add_theme_font_size_override("font_size", safe_clamp)
	var arr_sz: int = ZOOM_SIZES[idx]
	lbl.add_theme_font_size_override("font_size", arr_sz)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 24 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let lines: Vec<usize> = diags.iter().map(|d| d.line).collect();
    assert_eq!(lines, vec![9, 9, 9, 11, 15, 19], "{diags:?}");
}

#[test]
fn propagates_vector2i_and_vector2_components_without_flagging_unrelated_axes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/reward_text_node.gd",
        r#"class_name RewardTextNode
extends Label

func display(source: Variant, font_size: int) -> void:
	add_theme_font_size_override("font_size", font_size)
	text = str(source)
"#,
    );
    write(
        root.path(),
        "src/features/ui/helpers/tag_helpers.gd",
        r#"class_name TagHelpers
extends RefCounted

static func nowrap_label(text: String, font_size: int) -> Label:
	var lbl := Label.new()
	lbl.text = text
	lbl.add_theme_font_size_override("font_size", font_size)
	return lbl

static func _tag_with_pad(text: String, size_and_compact: Vector2i) -> Label:
	var _pad: int = 4 if size_and_compact.y == 1 else 8
	return nowrap_label(text, size_and_compact.x)

static func tag(text: String, font_size: int = 15) -> Label:
	return _tag_with_pad(text, Vector2i(font_size, 0))

static func kind_tag(text: String, font_size: int = 24) -> Label:
	return _tag_with_pad(text, Vector2i(font_size, 1))
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/vec_card_node.gd",
        r#"class_name VecCardNode
extends Control

var _labels: Array[RewardTextNode] = []
var _font_sizes: Array[Vector2i] = []

func _add_label(source: String, fonts: Vector2i) -> void:
	var lbl := RewardTextNode.new()
	lbl.display(source, fonts.x)
	_labels.append(lbl)
	_font_sizes.append(fonts)

func _apply_density(wide: bool, factor: float) -> void:
	for index: int in _labels.size():
		var font_size: int = roundi(_font_sizes[index].y * factor) if wide else _font_sizes[index].x
		_labels[index].add_theme_font_size_override("font_size", font_size)

func build() -> void:
	_add_label("ok", Vector2i(28, 24))
	_add_label("small_y", Vector2i(24, 22))
	var local_pair := Vector2i(24, 18)
	_add_label("local_y", local_pair)
	_font_sizes.append(Vector2i(23, 20))
	TagHelpers.kind_tag("ok", 24)
	TagHelpers.kind_tag("small", 16)
	_apply_vec2(Vector2(18.0, 26.0))
	_apply_vec2(Vector2(26.0, 12.0))

func _apply_vec2(pair: Vector2) -> void:
	var lbl := Label.new()
	lbl.add_theme_font_size_override("font_size", roundi(pair.x))
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 24 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let locations: Vec<(&str, usize)> = diags.iter().map(|d| (d.path.as_str(), d.line)).collect();
    assert_eq!(
        locations,
        vec![
            ("src/features/ui/helpers/tag_helpers.gd", 14),
            ("src/features/ui/nodes/vec_card_node.gd", 20),
            ("src/features/ui/nodes/vec_card_node.gd", 22),
            ("src/features/ui/nodes/vec_card_node.gd", 23),
            ("src/features/ui/nodes/vec_card_node.gd", 23),
            ("src/features/ui/nodes/vec_card_node.gd", 25),
            ("src/features/ui/nodes/vec_card_node.gd", 26),
        ],
        "{diags:?}"
    );
}

#[test]
fn checks_minimum_font_size_property_and_scaled_base_constants() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/scaled_and_min_node.gd",
        r#"class_name ScaledAndMinNode
extends Control

const _CHIP_FONT: float = 16.0
const _SMALL_MIN: int = 18

func _set_min(target: Node, sz: int) -> void:
	target.minimum_font_size = sz

func build(lbl: Label, wide: bool, compact: bool, density: float, unit: float, size: Vector2) -> void:
	lbl.minimum_font_size = _SMALL_MIN
	lbl.minimum_font_size = 24
	_set_min(lbl, 16)
	lbl.add_theme_font_size_override("font_size", roundi(15 * density))
	lbl.add_theme_font_size_override("font_size", roundi(_CHIP_FONT * density))
	lbl.add_theme_font_size_override("font_size", floori(18.0 / density))
	lbl.add_theme_font_size_override("font_size", roundi((20 if compact else 28) * density))
	var chip_font: int = roundi(_CHIP_FONT * density) if wide else int(_CHIP_FONT)
	lbl.add_theme_font_size_override("font_size", chip_font)
	lbl.add_theme_font_size_override("font_size", roundi(unit * 4.1))
	lbl.add_theme_font_size_override("font_size", roundi(size.y * 0.17))
	lbl.add_theme_font_size_override("font_size", roundi(size.x / 16.0))
	lbl.add_theme_font_size_override("font_size", roundi(28.0 * density))
	lbl.add_theme_font_size_override("font_size", maxi(24, roundi(15 * density)))
	lbl.add_theme_font_size_override("font_size", clampi(roundi(15 * density), 24, 36))
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules."accessibility/min-font-size"]
level = "error"
options = { minSize = 24 }
"#,
    );
    let diags = findings(&configured, &[], MIN_FONT_SIZE);
    let lines: Vec<usize> = diags.iter().map(|d| d.line).collect();
    assert_eq!(lines, vec![11, 13, 14, 15, 16, 17, 19], "{diags:?}");
}
