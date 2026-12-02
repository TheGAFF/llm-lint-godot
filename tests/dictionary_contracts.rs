#![cfg(test)]
mod support;

use godot_llm_lint::{
    features::{architecture::helpers::analyze_project, configuration::models::Project},
    shared::models::Diagnostic,
};
use support::{project, write};

const RULE: &str = "architecture/dictionary-contract";
const ERROR: &str = "[rules]\n'architecture/dictionary-contract'='error'\n";
const RUN: &str = "src/features/run/models/run_model.gd";
const SOURCE: &str = "src/features/run/services/source_service.gd";
const CONSUMER: &str = "src/features/ui/services/consumer_service.gd";

fn findings(configured: &Project, targets: &[String]) -> Vec<Diagnostic> {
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
        .filter(|diagnostic| diagnostic.rule == RULE)
        .collect()
}

fn items(diagnostics: &[Diagnostic]) -> Vec<&str> {
    let mut names: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic.item.as_str())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn diagnoses_explicit_contract_slots_and_skips_local_records() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        RUN,
        r#"class_name RunModel
extends RefCounted

signal changed(event: Dictionary, notes: Dictionary[StringName, Variant])
const DEFAULTS: Dictionary = {}
var _saved: Dictionary = {}
var records: Array[Dictionary] = []
var ranks: Dictionary[Variant, int] = {}
var lookup: Dictionary[StringName, int] = {}

func capture(event: Dictionary, fields: Array[Dictionary]) -> Dictionary:
	return _make_local()

func _make_local() -> Dictionary:
	var row: Dictionary = {"hp": 1}
	var include_row: Callable = func(value: Dictionary) -> Dictionary:
		return value
	var records: Array[Dictionary] = [row]
	return include_row.call(records[0])

func room_count() -> int:
	var defaults: Dictionary = {"count": 0}
	var only_local: Callable = func() -> Dictionary:
		return defaults
	return lookup.get(&"lobby", int(only_local.call()["count"]))

class Stage:
	extends RefCounted

	var _options: Dictionary = {}
"#,
    );
    write(
        root.path(),
        "src/features/run/testing/run_test_harness.gd",
        "extends RefCounted\n\nfunc harness_payload() -> Dictionary:\n\treturn {}\n",
    );
    let configured = project(root.path(), ERROR);
    let diagnostics = findings(&configured, &[]);
    assert_eq!(
        items(&diagnostics),
        [
            "<script>.harness_payload.return",
            "RunModel.DEFAULTS",
            "RunModel.Stage._options",
            "RunModel._saved",
            "RunModel.capture.event",
            "RunModel.capture.fields",
            "RunModel.capture.return",
            "RunModel.changed.event",
            "RunModel.changed.notes",
            "RunModel.ranks",
            "RunModel.records",
        ]
    );
    let event = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.item == "RunModel.changed.event")
        .unwrap();
    assert_eq!(
        (event.path.as_str(), event.line, event.column),
        (RUN, 4, 23)
    );
    assert_eq!(event.severity, "error");
    assert!(event.expected.contains("named model"));
}

#[test]
fn infers_direct_dictionary_flows_through_initializers_and_returns() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        SOURCE,
        "class_name SourceService\nextends RefCounted\n\nstatic func make_row() -> Dictionary:\n\treturn {}\n",
    );
    write(
        root.path(),
        RUN,
        r#"class_name RunModel
extends RefCounted

var base := {"hp": 1}
var alias := base
var copies := [{"hp": 1}]
var foreign := SourceService.make_row()
var from_constructor := Dictionary()

func from_default(row = {"hp": 1}) -> void:
	pass

func alias_return() -> Variant:
	var row := Dictionary()
	var alias := row
	return alias

func rows() -> Array:
	return Array([{"hp": 1}])

func external_return() -> Variant:
	return SourceService.make_row()

func unknown_value(raw: String) -> Variant:
	return JSON.parse_string(raw)
"#,
    );
    let configured = project(root.path(), ERROR);
    let diagnostics = findings(&configured, &[]);
    assert_eq!(
        items(&diagnostics),
        [
            "RunModel.alias",
            "RunModel.alias_return.return",
            "RunModel.base",
            "RunModel.copies",
            "RunModel.external_return.return",
            "RunModel.foreign",
            "RunModel.from_constructor",
            "RunModel.from_default.row",
            "RunModel.rows.return",
            "SourceService.make_row.return",
        ]
    );
}

#[test]
fn resolves_cross_script_contracts_in_full_and_owner_scoped_checks() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        SOURCE,
        r#"class_name SourceService
extends RefCounted

var lookup: Dictionary[StringName, int] = {}
var misused_field: Dictionary[String, int] = {"hp": 2}

func misused_return() -> Dictionary[String, int]:
	return misused_field

func _ingest(row: Dictionary) -> void:
	pass
"#,
    );
    write(
        root.path(),
        CONSUMER,
        r#"class_name ConsumerService
extends RefCounted

func read_row(source: SourceService) -> int:
	source._ingest({})
	var copy := source.misused_field
	return copy.hp + source.misused_return().hp + source.lookup.get(&"hp", 0)
"#,
    );
    let configured = project(root.path(), ERROR);
    let full = findings(&configured, &[]);
    let scoped = findings(&configured, &[SOURCE.into()]);
    let expected = [
        "SourceService._ingest.row",
        "SourceService.misused_field",
        "SourceService.misused_return.return",
    ];
    assert_eq!(items(&full), expected);
    assert_eq!(items(&scoped), expected);
    assert!(full.iter().all(|diagnostic| diagnostic.path == SOURCE));
    for diagnostic in full
        .iter()
        .filter(|diagnostic| diagnostic.item.contains("misused"))
    {
        assert!(
            diagnostic.actual.contains("property access"),
            "{diagnostic:?}"
        );
    }
}

#[test]
fn supports_severity_overrides_and_exact_exceptions() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        RUN,
        r#"class_name RunModel
extends RefCounted

var missing_schema: Dictionary = {}
var legacy_payload: Dictionary = {}
"#,
    );
    assert!(findings(&project(root.path(), ""), &[]).is_empty());

    let warning = project(
        root.path(),
        "[rules]\n'architecture/dictionary-contract'='warn'\n",
    );
    let diagnostics = findings(&warning, &[]);
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity == "warning")
    );

    let overridden = project(
        root.path(),
        &format!("{ERROR}\n[[overrides]]\nincludes=['{RUN}']\n[overrides.rules]\n'{RULE}'='off'\n"),
    );
    assert!(findings(&overridden, &[]).is_empty());

    let excepted = project(
        root.path(),
        &format!(
            "{ERROR}\n[[exceptions]]\npath='{RUN}'\nrule='{RULE}'\nitem='RunModel.legacy_payload'\nreason='Version 1 external wire payload'\n"
        ),
    );
    let diagnostics = findings(&excepted, &[]);
    assert_eq!(items(&diagnostics), ["RunModel.missing_schema"]);
    assert_eq!(diagnostics[0].severity, "error");
}

#[test]
fn next_line_exception_applies_only_at_the_diagnostic_location() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        RUN,
        r#"class_name RunModel
extends RefCounted

# llm-lint-ignore architecture/dictionary-contract: The engine expects property-list records.
func _get_property_list() -> Array[Dictionary]:
	return []

func import_saved(
	# llm-lint-ignore architecture/dictionary-contract: Version 1 file decoder accepts the raw payload.
	payload: Dictionary,
	record: Dictionary
) -> void:
	pass
"#,
    );
    let configured = project(root.path(), ERROR);
    let diagnostics = findings(&configured, &[]);
    assert_eq!(items(&diagnostics), ["RunModel.import_saved.record"]);
    let report = analyze_project(&configured, &[]).unwrap();
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.rule == "architecture/comment-suppression"),
        "{:?}",
        report.diagnostics
    );
}
