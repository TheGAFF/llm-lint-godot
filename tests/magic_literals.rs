#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{architecture::helpers::analyze_project, configuration::models::Project},
    shared::models::Diagnostic,
};
use support::{project, write};

const MAGIC_STRING: &str = "architecture/magic-string";
const MAGIC_NUMBER: &str = "architecture/magic-number";
const DUPLICATE_CONSTANT: &str = "architecture/duplicate-constant";

const MODEL: &str = "src/features/combat/models/boss_move_model.gd";
const OTHER: &str = "src/features/ui/nodes/boss_beam_node.gd";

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
fn flags_magic_strings_in_domain_expressions_and_exempts_safe_contexts() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        MODEL,
        r#"class_name BossMoveModel
extends RefCounted

const BEAM: StringName = &"beam"
const ALLOWED_LIST: Array[StringName] = [&"supernova", &"mud_sling"]

@export var move_id: StringName = &"default_move"
@export_group("Tuning")
@export var label: String = "Default Label"

func check_move(kind: String, info: Dictionary[String, int]) -> String:
	if kind == "laser_eye" or kind in ["solar_crown", &"bubble_shield"]:
		info["primary_hue"] = 1
	match kind:
		"above":
			return "hit"
		"two words":
			return ""
	var _path: String = "res://src/features/combat/models/boss_move_model.gd"
	var _node_path: NodePath = ^"HUD/Title"
	var _sep: String = ","
	var _nl: String = "\n"
	var _formatted: String = "%d / %d" % [1, 2]
	var _formatted_two: String = "{a} + {b}".format({ "a": 1 })
	var _prose: String = "Press start to continue"
	push_warning("Unexpected move kind")
	assert(kind != "", "Kind must be populated")
	return _formatted + _formatted_two + _prose + _path + _sep + _nl + str(_node_path)
"#,
    );
    let configured = project(root.path(), "");
    let diagnostics = findings(&configured, &[], MAGIC_STRING);
    let actuals: Vec<&str> = diagnostics.iter().map(|d| d.actual.as_str()).collect();
    assert_eq!(
        actuals,
        vec![
            "\"laser_eye\"",
            "\"solar_crown\"",
            "&\"bubble_shield\"",
            "\"primary_hue\"",
            "\"above\"",
            "\"hit\"",
            "\"two words\"",
            "\"a\"",
        ]
    );
    assert!(diagnostics.iter().all(|d| d.severity == "error"));
}

#[test]
fn flags_non_trivial_magic_numbers_and_exempts_const_export_and_trivial_values() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        MODEL,
        r#"class_name BossMoveModel
extends RefCounted

enum State {
	IDLE = 0,
	ACTIVE = 10,
}

const MILLI_SCALE: float = 1000.0
const MAX_BYTES: int = 2 * 1024 * 1024

@export var max_hp: int = 100
@export_range(0, 500, 5) var speed_milli: int = 250

func compute(value: int, delta: float) -> float:
	var base: int = value + 0 + 1 - 1 + 2
	var neg_one: int = -1
	var neg_two: int = -2
	var half: float = delta * 0.5 + 1.0 - 1.0 + 2.0 + 0.0
	var scaled: float = float(base + neg_one + neg_two) / 1000.0
	return half + scaled + 0.000000001 + float(10_000)
"#,
    );
    let configured = project(root.path(), "");
    let diagnostics = findings(&configured, &[], MAGIC_NUMBER);
    let actuals: Vec<&str> = diagnostics.iter().map(|d| d.actual.as_str()).collect();
    assert_eq!(actuals, vec!["-2", "1000.0", "0.000000001", "10_000"]);
}

#[test]
fn detects_duplicate_constants_across_files_and_supports_scoped_checks() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        MODEL,
        r#"class_name BossMoveModel
extends RefCounted

const _BEAM: StringName = &"beam"
const _EPSILON: float = 0.000000001
const _MAX_HP: int = 10
const _VERSION: int = 1
"#,
    );
    write(
        root.path(),
        OTHER,
        r#"class_name BossBeamNode
extends Node

const BEAM: String = "beam"
const EPSILON: float = 0.000000001
const _GRID_COLS: int = 10
const _VERSION: int = 1
"#,
    );
    let configured = project(root.path(), "");
    let all = findings(&configured, &[], DUPLICATE_CONSTANT);
    assert_eq!(all.len(), 4, "{all:?}");
    let scoped = findings(&configured, &[MODEL.to_owned()], DUPLICATE_CONSTANT);
    let items: Vec<&str> = scoped.iter().map(|d| d.item.as_str()).collect();
    assert_eq!(items, vec!["_BEAM", "_EPSILON"]);
}

#[test]
fn supports_comment_suppressions_overrides_and_options() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        MODEL,
        r#"class_name BossMoveModel
extends RefCounted

func demo(kind: String) -> int:
	# llm-lint-ignore architecture/magic-string: Protocol literal verified inline.
	if kind == "special_token":
		# llm-lint-ignore architecture/magic-number: External wire constant.
		return 42
	return 100
"#,
    );
    write(
        root.path(),
        "src/features/combat/testing/test_boss_move.gd",
        r#"extends RefCounted

func test_demo() -> void:
	var _s: String = "inline_test_value"
	var _n: int = 999
"#,
    );
    let config = r#"
[rules."architecture/magic-number"]
level = "error"
[rules."architecture/magic-number".options]
allowedNumbers = ["-1", "0", "1", "2", "100"]

[[overrides]]
includes = ["**/testing/**"]
[overrides.rules]
"architecture/magic-string" = "off"
"architecture/magic-number" = "off"
"architecture/duplicate-constant" = "off"
"#;
    let configured = project(root.path(), config);
    assert!(findings(&configured, &[], MAGIC_STRING).is_empty());
    assert!(findings(&configured, &[], MAGIC_NUMBER).is_empty());
    assert!(findings(&configured, &[], DUPLICATE_CONSTANT).is_empty());
}
