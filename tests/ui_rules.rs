#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{
        architecture::helpers::{
            analyze_project,
            ui::oklch::{
                gamut_fraction, hue_distance_deg, max_srgb_chroma, oklch_to_rgba, parse_hex_color,
                srgb_to_oklch,
            },
        },
        configuration::{
            helpers::{
                discover_project,
                ui::{
                    resolve_button_margin, resolve_button_oklch, resolve_button_padding,
                    resolve_button_reusable, resolve_button_size, resolve_button_type,
                    resolve_color_palette,
                },
            },
            models::{Project, Settings},
        },
    },
    shared::models::Diagnostic,
};
use std::process::Command;
use support::{project, write};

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
fn oklch_round_trip_gamut_fraction_and_transforms_are_accurate() {
    let mint = parse_hex_color("#52e7aa").unwrap();
    let oklch = mint.to_oklch();
    assert!((oklch.l - 0.828).abs() < 0.01, "L={}", oklch.l);
    assert!((oklch.c - 0.157).abs() < 0.01, "C={}", oklch.c);
    assert!((oklch.h - 163.0).abs() < 2.0, "H={}", oklch.h);

    let round_trip = oklch_to_rgba(oklch, 1.0);
    assert!((round_trip.r - mint.r).abs() < 1e-3);
    assert!((round_trip.g - mint.g).abs() < 1e-3);
    assert!((round_trip.b - mint.b).abs() < 1e-3);

    let max_c = max_srgb_chroma(oklch.l, oklch.h);
    assert!(max_c >= oklch.c - 1e-4, "max_c={max_c} c={}", oklch.c);
    let frac = gamut_fraction(oklch);
    assert!((0.80..=1.0).contains(&frac), "gamut_fraction={frac}");

    let gray = srgb_to_oklch(0.5, 0.5, 0.5);
    assert!(gray.c < 1e-5);
    assert!((hue_distance_deg(355.0, 5.0) - 10.0).abs() < 1e-6);

    let darker = mint.darkened(0.2);
    assert!(darker.to_oklch().l < oklch.l);
    let lighter = mint.lightened(0.2);
    assert!(lighter.to_oklch().l > oklch.l);
}

#[test]
fn ui_rules_are_off_by_default_and_use_library_defaults_when_enabled() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/panel_node.gd",
        r##"class_name PanelNode
extends Control

func _ready() -> void:
	var btn := Button.new()
	btn.custom_minimum_size = Vector2(30, 30)
	var sb := StyleBoxFlat.new()
	sb.border_width_top = 1
	sb.border_width_bottom = 4
	sb.set_corner_radius_all(24)
	sb.set_content_margin_all(2)
	sb.set_expand_margin_all(6)
	sb.bg_color = Color("#ff00ff")
	btn.add_theme_stylebox_override("normal", sb)
	btn.add_theme_constant_override("h_separation", 5)
	add_child(btn)
"##,
    );

    let default_cfg = project(root.path(), "");
    for rule in [
        "ui/button-size",
        "ui/button-padding",
        "ui/button-margin",
        "ui/button-type",
        "ui/button-color",
        "ui/color-palette",
        "ui/button-reusable",
    ] {
        assert!(
            findings(&default_cfg, rule).is_empty(),
            "{rule} should be off by default"
        );
    }

    let enabled = project(
        root.path(),
        r#"
[rules]
"ui/button-size" = "error"
"ui/button-padding" = "error"
"ui/button-margin" = "error"
"ui/button-type" = "error"
"ui/button-color" = "error"
"ui/color-palette" = "error"
"ui/button-reusable" = "error"
"#,
    );
    for rule in [
        "ui/button-size",
        "ui/button-padding",
        "ui/button-margin",
        "ui/button-type",
        "ui/button-color",
        "ui/color-palette",
        "ui/button-reusable",
    ] {
        assert!(
            !findings(&enabled, rule).is_empty(),
            "Expected library default finding for {rule}"
        );
    }
}

#[test]
fn button_size_checks_gd_scenes_steps_scales_and_wrappers() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/helpers/button_factory_helpers.gd",
        r#"class_name ButtonFactoryHelpers
extends RefCounted

static func make_button(text: String, height: int) -> Button:
	var btn := Button.new()
	btn.text = text
	btn.custom_minimum_size = Vector2(0, height)
	return btn
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/menu_node.gd",
        r#"class_name MenuNode
extends Control

func _ready() -> void:
	var ok := ButtonFactoryHelpers.make_button("Play", 56)
	var bad_h := ButtonFactoryHelpers.make_button("Tiny", 30)
	ok.custom_minimum_size = Vector2(120, 56)
	bad_h.custom_minimum_size.x = 123
	add_child(ok)
	add_child(bad_h)
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/dialog_scene.tscn",
        r#"[gd_scene format=3]

[node name="Root" type="Control"]

[node name="OkBtn" type="Button" parent="."]
custom_minimum_size = Vector2(120, 56)

[node name="BadBtn" type="Button" parent="."]
custom_minimum_size = Vector2(120, 36)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[ui.buttons.size]
min_width = 44
max_width = 320
allowed_heights = [48, 56, 72]
step = 4

[rules]
"ui/button-size" = "error"
"#,
    );
    let diags = findings(&configured, "ui/button-size");
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("menu_node.gd") && d.line == 6),
        "Expected wrapper height violation: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("menu_node.gd") && d.line == 8),
        "Expected step violation on width 123: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("dialog_scene.tscn") && d.line == 9),
        "Expected scene height violation: {diags:?}"
    );
}

#[test]
fn button_padding_and_margin_check_gd_and_scenes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/styled_button_node.gd",
        r#"class_name StyledButtonNode
extends Button

func _ready() -> void:
	var ok_sb := StyleBoxFlat.new()
	ok_sb.content_margin_left = 16
	ok_sb.content_margin_right = 16
	ok_sb.content_margin_top = 10
	ok_sb.content_margin_bottom = 10
	ok_sb.set_expand_margin_all(0)
	add_theme_stylebox_override("normal", ok_sb)

	var bad_sb := StyleBoxFlat.new()
	bad_sb.set_content_margin_all(5)
	bad_sb.expand_margin_left = 4
	add_theme_stylebox_override("hover", bad_sb)
	add_theme_constant_override("h_separation", 7)

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 13)
	var margin := MarginContainer.new()
	margin.add_theme_constant_override("margin_left", 15)
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/bar_scene.tscn",
        r#"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_bad"]
content_margin_left = 3.0
content_margin_right = 3.0
content_margin_top = 3.0
content_margin_bottom = 3.0
expand_margin_top = 2.0

[node name="Bar" type="HBoxContainer"]
theme_override_constants/separation = 11

[node name="Action" type="Button" parent="."]
theme_override_styles/normal = SubResource("sb_bad")
theme_override_constants/h_separation = 9
"#,
    );

    let configured = project(
        root.path(),
        r#"
[ui.buttons.padding]
allowed = [{ x = 16, y = 10 }, [20, 20, 12, 12]]

[ui.buttons.margin]
allowed_expand_margins = [0]
allowed_icon_separations = [8, 12]
allowed_container_separations = [8, 12, 16]
allowed_container_margins = [0, 8, 16]

[rules]
"ui/button-padding" = "error"
"ui/button-margin" = "error"
"#,
    );
    let pad = findings(&configured, "ui/button-padding");
    assert_eq!(pad.len(), 2, "{pad:?}");
    let margin = findings(&configured, "ui/button-margin");
    assert_eq!(margin.len(), 7, "{margin:?}");
}

#[test]
fn button_type_checks_builtin_shapes_custom_stylebox_and_uniform_borders() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/resources/rift_style_resource.gd",
        "class_name RiftStyleResource\nextends StyleBox\nvar color := Color(\"#52e7aa\")\n",
    );
    write(
        root.path(),
        "src/features/ui/nodes/type_button_node.gd",
        r#"class_name TypeButtonNode
extends Button

func _ready() -> void:
	var hex_sb := RiftStyleResource.new()
	add_theme_stylebox_override("normal", hex_sb)

	var flat_ok := StyleBoxFlat.new()
	flat_ok.set_border_width_all(2)
	flat_ok.set_corner_radius_all(8)
	add_theme_stylebox_override("hover", flat_ok)

	var bad_asym := StyleBoxFlat.new()
	bad_asym.border_width_left = 2
	bad_asym.border_width_bottom = 5
	bad_asym.set_corner_radius_all(24)
	add_theme_stylebox_override("pressed", bad_asym)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[ui.buttons]
allowed_types = ["hexagonal", "rounded-rect"]
uniform_border = true
allowed_border_widths = [0, 2, 4]
max_corner_radius = 12
pill_radius_threshold = 20

[[ui.buttons.custom_types]]
name = "hexagonal"
stylebox_classes = ["RiftStyleResource"]

[rules]
"ui/button-type" = "error"
"#,
    );
    let diags = findings(&configured, "ui/button-type");
    assert!(
        diags.iter().any(|d| d.actual.contains("pill")),
        "Expected pill shape error: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| d.actual.contains("asymmetric")),
        "Expected asymmetric border error: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| d.actual.contains("border width 5px")),
        "Expected disallowed border width 5px: {diags:?}"
    );
    assert!(
        !diags.iter().any(|d| d.actual.contains("hexagonal")),
        "hexagonal custom type should be allowed: {diags:?}"
    );
}

#[test]
fn button_color_supports_oklch_chroma_gamut_fraction_shades_and_cardinality() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/palette_button_node.gd",
        r##"class_name PaletteButtonNode
extends Button

const BASE_MINT := Color("#52e7aa")

func _ready() -> void:
	var normal := StyleBoxFlat.new()
	normal.bg_color = BASE_MINT
	normal.border_color = Color("#162039")
	add_theme_stylebox_override("normal", normal)

	var hover := StyleBoxFlat.new()
	hover.bg_color = BASE_MINT.lightened(0.15)
	add_theme_stylebox_override("hover", hover)

	var pressed := StyleBoxFlat.new()
	pressed.bg_color = BASE_MINT.darkened(0.18)
	add_theme_stylebox_override("pressed", pressed)

	var extra_shade := StyleBoxFlat.new()
	extra_shade.bg_color = BASE_MINT.darkened(0.08)
	add_theme_stylebox_override("focus", extra_shade)
"##,
    );
    write(
        root.path(),
        "src/features/ui/nodes/second_button_node.gd",
        r##"class_name SecondButtonNode
extends Button

func _ready() -> void:
	var blue := StyleBoxFlat.new()
	blue.bg_color = Color("#47d5f5")
	add_theme_stylebox_override("normal", blue)

	var purple := StyleBoxFlat.new()
	purple.bg_color = Color("#b784f8")
	add_theme_stylebox_override("hover", purple)
"##,
    );

    // Fixed chroma mode with max_base_colors = 2 and max_shades_per_color = 2
    let configured = project(
        root.path(),
        r##"
[ui.colors]
elements = [
  { name = "ink", hex = "#162039", roles = ["text", "border"] },
]

[ui.colors.button_oklch]
base_lightness = [0.80]
lightness_tolerance = 0.08
chroma = { min = 0.10, max = 0.19 }
shade_lightness_deltas = [-0.15, -0.07, 0.0, 0.07, 0.12]
max_base_colors = 2
max_shades_per_color = 2

[rules]
"ui/button-color" = "error"
"##,
    );
    let diags = findings(&configured, "ui/button-color");
    assert!(
        diags.iter().any(|d| d
            .expected
            .contains("at most 2 distinct button base hue families")),
        "Expected max_base_colors violation: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| d
            .expected
            .contains("at most 2 shades per button base color")),
        "Expected max_shades_per_color violation: {diags:?}"
    );

    // Opt-in gamut_fraction mode rejects low-gamut desaturated color
    let gamut_root = tempfile::tempdir().unwrap();
    write(
        gamut_root.path(),
        "src/features/ui/nodes/gamut_button_node.gd",
        r##"class_name GamutButtonNode
extends Button

func _ready() -> void:
	var ok_sb := StyleBoxFlat.new()
	ok_sb.bg_color = Color("#52e7aa")
	add_theme_stylebox_override("normal", ok_sb)

	var muted_sb := StyleBoxFlat.new()
	muted_sb.bg_color = Color("#9dc4b3")
	add_theme_stylebox_override("hover", muted_sb)
"##,
    );
    let gamut_cfg = project(
        gamut_root.path(),
        r#"
[ui.colors.button_oklch]
base_lightness = [0.80]
lightness_tolerance = 0.08
gamut_fraction = { target = 0.92, tolerance = 0.12 }

[rules]
"ui/button-color" = "error"
"#,
    );
    let gamut_diags = findings(&gamut_cfg, "ui/button-color");
    assert_eq!(gamut_diags.len(), 1, "{gamut_diags:?}");
    assert_eq!(gamut_diags[0].line, 10);
    assert!(gamut_diags[0].expected.contains("gamut"));
}

#[test]
fn color_palette_scopes_ui_paths_ignore_paths_and_allows_elements_plus_button_shades() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/card_node.gd",
        r##"class_name CardNode
extends Control

const INK := Color("#162039")
const MINT := Color("#52e7aa")
const MINT_HOVER := Color("#52e7aa").lightened(0.12)
const ROGUE := Color("#ff2299")
"##,
    );
    write(
        root.path(),
        "src/features/ui/effects/spark_node.gd",
        "class_name SparkNode\nextends Node2D\nconst SPARK := Color(\"#ff2299\")\n",
    );

    let configured = project(
        root.path(),
        r##"
[ui.colors]
elements = [
  { name = "ink", hex = "#162039", roles = ["text"] },
]
ui_paths = ["src/features/ui/**"]
ignore_paths = ["src/features/ui/effects/**"]

[ui.colors.button_oklch]
base_colors = ["#52e7aa"]
shade_lightness_deltas = [-0.10, 0.0, 0.10]
lightness_tolerance = 0.06

[rules]
"ui/color-palette" = "error"
"##,
    );
    let diags = findings(&configured, "ui/color-palette");
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].path, "src/features/ui/nodes/card_node.gd");
    assert_eq!(diags[0].line, 7);
}

#[test]
fn button_reusable_enforces_components_subclasses_scenes_factories_and_overrides() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/theme/theme_button_helpers.gd",
        r#"class_name ThemeButtonHelpers
extends RefCounted

static func button(label: String) -> Button:
	var btn := Button.new()
	btn.text = label
	return btn
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/cel_button_node.gd",
        r#"class_name CelButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	add_theme_stylebox_override("normal", sb)
"#,
    );
    write(
        root.path(),
        "src/features/ui/nodes/screen_node.gd",
        r#"class_name ScreenNode
extends Control

func _ready() -> void:
	var ok_sub := CelButtonNode.new()
	var ok_fac := ThemeButtonHelpers.button("Go")
	var bad_raw := Button.new()
	var bad_sb := StyleBoxFlat.new()
	ok_fac.add_theme_stylebox_override("normal", bad_sb)
	add_child(ok_sub)
	add_child(ok_fac)
	add_child(bad_raw)
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/reusable_button_scene.tscn",
        r#"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_root"]

[node name="ReusableButton" type="Button"]
theme_override_styles/normal = SubResource("sb_root")
"#,
    );
    write(
        root.path(),
        "src/features/ui/scenes/screen_scene.tscn",
        r#"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_inline"]

[node name="Screen" type="Control"]

[node name="InlineBtn" type="Button" parent="."]
theme_override_styles/normal = SubResource("sb_inline")
"#,
    );

    let configured = project(
        root.path(),
        r#"
[ui.buttons.reusable]
theme_owner_paths = ["src/features/ui/theme/**"]
allow_button_subclass_files = true
allow_button_root_scenes = true
allowed_factories = ["ThemeButtonHelpers.button"]
forbid_inline_stylebox_override = true

[rules]
"ui/button-reusable" = "error"
"#,
    );
    let diags = findings(&configured, "ui/button-reusable");
    assert_eq!(diags.len(), 3, "{diags:?}");
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("screen_node.gd") && d.line == 7),
        "Expected raw Button.new() error: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("screen_node.gd") && d.line == 9),
        "Expected inline stylebox override error: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.path.ends_with("screen_scene.tscn") && d.line == 8),
        "Expected inline scene button style error: {diags:?}"
    );
}

#[test]
fn ui_config_validation_rejects_invalid_values() {
    let cases = [
        (
            "[ui.colors]\nelements = [{ name = \"bad\", hex = \"not-hex\" }]\n",
            "Invalid hex color",
        ),
        (
            "[ui.colors.button_oklch]\nmax_base_colors = 0\n",
            "max_base_colors",
        ),
        (
            "[ui.buttons]\nallowed_types = [\"unknown-shape\"]\n",
            "Unknown button type",
        ),
        (
            "[ui.buttons.size]\nmin_width = 200\nmax_width = 100\n",
            "min <= max",
        ),
        (
            "[ui.colors.button_oklch]\ngamut_fraction = { target = 1.5, tolerance = 0.1 }\n",
            "gamut_fraction",
        ),
    ];
    for (toml_snippet, expected_err) in cases {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "project.godot", "config_version=5\n");
        write(root.path(), "src/app/nodes/root_node.gd", "extends Node\n");
        write(
            root.path(),
            "llm-lint.godot.toml",
            &format!("version = 1\n{toml_snippet}"),
        );
        let err = discover_project(root.path(), None).unwrap_err();
        assert!(
            err.to_string().contains(expected_err),
            "Expected '{expected_err}' in '{err}' for:\n{toml_snippet}"
        );
    }
}

#[test]
fn ui_rules_support_overrides_inline_suppressions_and_warm_cache_equivalence() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "project.godot", "config_version=5\n");
    write(
        root.path(),
        "src/features/ui/nodes/menu_node.gd",
        r#"class_name MenuNode
extends Control

func _ready() -> void:
	# llm-lint-ignore ui/button-reusable: intentional one-off widget
	var btn := Button.new()
	btn.custom_minimum_size = Vector2(20, 20)
	add_child(btn)
"#,
    );
    write(
        root.path(),
        "src/features/ui/testing/test_button_harness.gd",
        r#"class_name TestButtonHarness
extends Control

func _ready() -> void:
	var btn := Button.new()
	btn.custom_minimum_size = Vector2(10, 10)
	add_child(btn)
"#,
    );
    write(
        root.path(),
        "llm-lint.godot.toml",
        r#"version = 1

[rules]
"ui/button-size" = "error"
"ui/button-reusable" = "error"

[[overrides]]
includes = ["**/testing/**"]
[overrides.rules]
"ui/button-size" = "off"
"ui/button-reusable" = "off"
"#,
    );

    let configured = discover_project(root.path(), None).unwrap();
    assert!(findings(&configured, "ui/button-reusable").is_empty());
    let size_diags = findings(&configured, "ui/button-size");
    assert_eq!(size_diags.len(), 2, "{size_diags:?}");
    assert!(size_diags.iter().all(|d| d.path.ends_with("menu_node.gd")));

    // Verify cold vs warm CLI cache equivalence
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
fn ui_library_defaults_resolve_expected_ergonomic_baselines() {
    let settings = Settings::default();

    let size = resolve_button_size(&settings, "src/features/ui/nodes/btn.gd");
    assert_eq!(size.min_width, Some(48.0));
    assert_eq!(size.max_width, Some(640.0));
    assert_eq!(size.min_height, Some(48.0));
    assert_eq!(size.max_height, Some(120.0));
    assert_eq!(size.step, Some(4.0));
    assert!(size.allowed_widths.is_empty());
    assert!(size.allowed_heights.is_empty());

    let padding = resolve_button_padding(&settings, "src/features/ui/nodes/btn.gd");
    assert!(padding.allowed.is_empty());
    assert_eq!(padding.min_x, 8.0);
    assert_eq!(padding.max_x, 32.0);
    assert_eq!(padding.min_y, 4.0);
    assert_eq!(padding.max_y, 24.0);
    assert!(padding.allow_zero);

    let margin = resolve_button_margin(&settings, "src/features/ui/nodes/btn.gd");
    assert_eq!(margin.allowed_expand_margins, vec![0.0]);
    assert_eq!(margin.allowed_icon_separations, vec![8.0, 12.0]);
    assert_eq!(
        margin.allowed_container_separations,
        vec![4.0, 8.0, 12.0, 16.0, 20.0, 24.0]
    );
    assert_eq!(
        margin.allowed_container_margins,
        Some(vec![0.0, 8.0, 12.0, 16.0, 20.0, 24.0])
    );

    let button_type = resolve_button_type(&settings, "src/features/ui/nodes/btn.gd");
    assert_eq!(
        button_type.allowed_types,
        vec!["square", "rounded-rect", "chamfered"]
    );
    assert!(button_type.uniform_border);
    assert_eq!(button_type.allowed_border_widths, vec![0.0, 2.0, 3.0, 4.0]);
    assert_eq!(button_type.max_corner_radius, 12.0);
    assert_eq!(button_type.pill_radius_threshold, 20.0);

    let oklch = resolve_button_oklch(&settings, "src/features/ui/nodes/btn.gd");
    assert_eq!(oklch.base_lightness, vec![0.80]);
    assert_eq!(oklch.lightness_tolerance, 0.04);
    let chroma = oklch.chroma.expect("default chroma range");
    assert_eq!(chroma.min, 0.08);
    assert_eq!(chroma.max, 0.16);
    assert!(oklch.gamut_fraction.is_none());
    assert_eq!(oklch.shade_lightness_deltas, vec![-0.09, 0.0, 0.06]);
    assert_eq!(oklch.hue_group_tolerance_deg, 12.0);
    assert_eq!(oklch.neutral_max_chroma, 0.035);
    assert_eq!(oklch.max_base_colors, 6);
    assert_eq!(oklch.max_shades_per_color, 3);

    let palette = resolve_color_palette(&settings, "src/features/ui/nodes/btn.gd");
    let hexes: Vec<&str> = palette.elements.iter().map(|el| el.hex.as_str()).collect();
    for expected in [
        "#162039", "#fffdf2", "#fff9dc", "#2b3c63", "#526078", "#c5b896", "#465d91", "#dad9dc",
        "#0088ff", "#ffffff", "#000000",
    ] {
        assert!(
            hexes.contains(&expected),
            "Missing default UI color {expected} in {hexes:?}"
        );
    }

    let reusable = resolve_button_reusable(&settings, "src/features/ui/nodes/btn.gd");
    assert!(reusable.allow_button_subclass_files);
    assert!(reusable.allow_button_root_scenes);
    assert!(reusable.forbid_inline_stylebox_override);
}

#[test]
fn button_size_allows_zero_responsive_dimensions_and_enforces_default_bounds_and_step() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/responsive_button_node.gd",
        r#"class_name ResponsiveButtonNode
extends Button

func _ready() -> void:
	custom_minimum_size = Vector2(0, 56)
	custom_minimum_size = Vector2.ZERO
	custom_minimum_size.x = 0
	custom_minimum_size = Vector2(640, 120)
	custom_minimum_size = Vector2(44, 56)
	custom_minimum_size = Vector2(644, 56)
	custom_minimum_size = Vector2(122, 56)
	custom_minimum_size = Vector2(0, 124)
"#,
    );

    let configured = project(
        root.path(),
        r#"
[rules]
"ui/button-size" = "error"
"#,
    );
    let diags = findings(&configured, "ui/button-size");
    assert_eq!(diags.len(), 4, "{diags:?}");
    let lines: Vec<usize> = diags.iter().map(|d| d.line).collect();
    assert_eq!(lines, vec![9, 10, 11, 12], "{diags:?}");
}

#[test]
fn button_padding_handles_zero_padding_cleanly_in_bounds_and_allowed_modes() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/icon_button_node.gd",
        r#"class_name IconButtonNode
extends Button

func _ready() -> void:
	var zero_sb := StyleBoxFlat.new()
	zero_sb.set_content_margin_all(0)
	add_theme_stylebox_override("normal", zero_sb)

	var unset_sb := StyleBoxFlat.new()
	unset_sb.set_content_margin_all(-1)
	add_theme_stylebox_override("focus", unset_sb)

	var partial_zero_sb := StyleBoxFlat.new()
	partial_zero_sb.content_margin_left = 16
	partial_zero_sb.content_margin_right = 16
	partial_zero_sb.content_margin_top = 0
	partial_zero_sb.content_margin_bottom = 0
	add_theme_stylebox_override("hover", partial_zero_sb)
"#,
    );

    // Default bounds mode allows 0x0 for icon-only buttons/cards, skips -1 unset, rejects 16x0
    let default_bounds = project(
        root.path(),
        r#"
[rules]
"ui/button-padding" = "error"
"#,
    );
    let bounds_diags = findings(&default_bounds, "ui/button-padding");
    assert_eq!(bounds_diags.len(), 2, "{bounds_diags:?}");
    assert!(
        bounds_diags.iter().all(|d| d.line == 13),
        "{bounds_diags:?}"
    );

    // Opting out with allow_zero = false flags 0x0 too
    let strict_bounds = project(
        root.path(),
        r#"
[ui.buttons.padding]
allow_zero = false

[rules]
"ui/button-padding" = "error"
"#,
    );
    let strict_diags = findings(&strict_bounds, "ui/button-padding");
    assert!(
        strict_diags.iter().any(|d| d.line == 5),
        "Expected 0x0 flagged when allow_zero = false: {strict_diags:?}"
    );

    // Explicit allowed preset mode accepts { x = 0, y = 0 } when configured
    let allowed_zero = project(
        root.path(),
        r#"
[ui.buttons.padding]
allowed = [{ x = 0, y = 0 }, { x = 16, y = 10 }]

[rules]
"ui/button-padding" = "error"
"#,
    );
    let allowed_diags = findings(&allowed_zero, "ui/button-padding");
    assert_eq!(allowed_diags.len(), 1, "{allowed_diags:?}");
    assert_eq!(allowed_diags[0].line, 13);
}

#[test]
fn transparent_colors_and_undrawn_centers_do_not_trip_button_color_or_palette() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "src/features/ui/nodes/transparent_button_node.gd",
        r##"class_name TransparentButtonNode
extends Button

const CLEAR_NAMED := Color.TRANSPARENT
const CLEAR_TUPLE := Color(0, 0, 0, 0)
const CLEAR_HEX := Color("#ffffff00")
const CLEAR_HTML := Color.html("#ff00ff00")
const CLEAR_ALPHA := Color(Color("#ff00ff"), 0.0)
const CLEAR_RGBA8 := Color8(255, 0, 255, 0)

func _ready() -> void:
	var ghost := StyleBoxFlat.new()
	ghost.bg_color = CLEAR_NAMED
	ghost.border_color = CLEAR_TUPLE
	add_theme_stylebox_override("normal", ghost)

	var hex_ghost := StyleBoxFlat.new()
	hex_ghost.bg_color = CLEAR_HEX
	hex_ghost.border_color = CLEAR_ALPHA
	add_theme_stylebox_override("hover", hex_ghost)

	var ring := StyleBoxFlat.new()
	ring.draw_center = false
	ring.bg_color = Color("#162039")
	ring.border_color = Color("#0088ff")
	add_theme_stylebox_override("focus", ring)

	add_theme_color_override("font_color", Color("#ffffff00"))
"##,
    );
    write(
        root.path(),
        "src/features/ui/scenes/ghost_button_scene.tscn",
        r##"[gd_scene format=3]

[sub_resource type="StyleBoxFlat" id="sb_ghost"]
bg_color = Color(0, 0, 0, 0)
border_color = Color("#ffffff00")

[sub_resource type="StyleBoxFlat" id="sb_ring"]
draw_center = false
bg_color = Color(0.6, 0.6, 0.6, 1)
border_color = Color(0, 0.533333, 1, 1)

[node name="GhostButton" type="Button"]
theme_override_styles/normal = SubResource("sb_ghost")
theme_override_styles/focus = SubResource("sb_ring")
theme_override_colors/font_color = Color(1, 1, 1, 0)
"##,
    );

    let configured = project(
        root.path(),
        r#"
[rules]
"ui/button-color" = "error"
"ui/color-palette" = "error"
"#,
    );
    let btn_diags = findings(&configured, "ui/button-color");
    assert!(
        btn_diags.is_empty(),
        "Unexpected button-color findings: {btn_diags:?}"
    );

    let palette_diags = findings(&configured, "ui/color-palette");
    // Only the scene's explicit non-palette gray Color(0.6, 0.6, 0.6, 1) in sb_ring triggers palette,
    // while none of the transparent colors trigger palette.
    assert!(
        palette_diags
            .iter()
            .all(|d| d.path.ends_with("ghost_button_scene.tscn") && d.line == 9),
        "Transparent colors tripped ui/color-palette: {palette_diags:?}"
    );
}
