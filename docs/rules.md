# Rule reference

Generated from the rule catalog and executable examples. After changing either source, regenerate this file with `cargo test --locked --test rule_examples regenerate_rule_documentation -- --ignored`. Use `godot-llm-lint rules --json` to inspect rule IDs.

Custom and individually selected native rules have passing/failing fixtures. Rules inherited from pinned upstream groups retain upstream coverage and local group integration tests.

## accessibility/focus-indicator

Focusable controls and Themes must define visible, consistent focus StyleBox indicators matching configured border width and color policies.

Default: **off**. Levels: off, warn, error.

Options: `forbidEmptyFocus`, `requiredColor`, `minBorderWidth`, `allowedBorderWidths`.

[Complete executable fixture](../examples/rules/accessibility--focus-indicator.json).

### Passing

`src/features/ui/nodes/focus_demo_node.gd`

```gdscript
class_name FocusDemoNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	var focus := StyleBoxFlat.new()
	focus.draw_center = false
	focus.set_border_width_all(4)
	focus.border_color = Color("#0088ff")
	edit.add_theme_stylebox_override("focus", focus)
	add_child(edit)
```

### Failing

`src/features/ui/nodes/focus_demo_node.gd`

```gdscript
class_name FocusDemoNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	var focus := StyleBoxEmpty.new()
	edit.add_theme_stylebox_override("focus", focus)
	add_child(edit)
```

## accessibility/min-contrast

UI text and interactive controls must meet the configured WCAG 2.1 contrast ratio against their background.

Default: **off**. Levels: off, warn, error.

Options: `minRatio`, `largeTextMinRatio`, `largeTextFontSize`, `checkDisabled`, `disabledMinRatio`, `defaultForeground`, `defaultBackground`.

[Complete executable fixture](../examples/rules/accessibility--min-contrast.json).

### Passing

`src/features/ui/nodes/action_card_node.gd`

```gdscript
class_name ActionCardNode
extends Control

func _ready() -> void:
	var button := Button.new()
	var normal := StyleBoxFlat.new()
	normal.bg_color = Color("#dfba3b")
	button.add_theme_stylebox_override("normal", normal)
	button.add_theme_color_override("font_color", Color("#162039"))
	add_child(button)
```

### Failing

`src/features/ui/nodes/action_card_node.gd`

```gdscript
class_name ActionCardNode
extends Control

func _ready() -> void:
	var button := Button.new()
	var normal := StyleBoxFlat.new()
	normal.bg_color = Color("#dfba3b")
	button.add_theme_stylebox_override("normal", normal)
	button.add_theme_color_override("font_color", Color("#fffdf2"))
	add_child(button)
```

## accessibility/min-font-size

UI font sizes must meet the configured minimum pixel size for readability.

Default: **off**. Levels: off, warn, error.

Options: `minSize`.

[Complete executable fixture](../examples/rules/accessibility--min-font-size.json).

### Passing

`src/features/ui/nodes/dialog_card_node.gd`

```gdscript
class_name DialogCardNode
extends Control

const _BODY_FONT_SIZE: int = 24

func _ready() -> void:
	var caption := Label.new()
	caption.add_theme_font_size_override("font_size", _BODY_FONT_SIZE)
	add_child(caption)
```

### Failing

`src/features/ui/nodes/dialog_card_node.gd`

```gdscript
class_name DialogCardNode
extends Control

const _BODY_FONT_SIZE: int = 16

func _ready() -> void:
	var caption := Label.new()
	caption.add_theme_font_size_override("font_size", _BODY_FONT_SIZE)
	add_child(caption)
```

## accessibility/min-touch-target

Interactive UI controls must meet the configured minimum pixel touch target size.

Default: **off**. Levels: off, warn, error.

Options: `minSize`.

[Complete executable fixture](../examples/rules/accessibility--min-touch-target.json).

### Passing

`src/features/ui/nodes/touch_demo_node.gd`

```gdscript
class_name TouchDemoNode
extends Control

func _ready() -> void:
	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 48)
	add_child(slider)
```

### Failing

`src/features/ui/nodes/touch_demo_node.gd`

```gdscript
class_name TouchDemoNode
extends Control

func _ready() -> void:
	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 32)
	add_child(slider)
```

## architecture/asset-collision

Suggested asset destinations must not overwrite existing files.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--asset-collision.json).

### Passing

`llm-lint.godot.toml`

```text
version=1
```

### Failing

`src/features/ui/assets/music/music_addition.ogg`

```text

```

## architecture/asset-kind

Assets must have an unambiguous supported role; classify ambiguous media explicitly.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--asset-kind.json).

### Passing

`llm-lint.godot.toml`

```text
version=1
```

### Failing

`src/features/ui/assets/play.svg`

```text

```

## architecture/bundle-companion

Exclusive companions must live beside their resolved scene, resource or script anchor.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--bundle-companion.json).

### Passing

`src/shared/subject/sample_node.gd`

```gdscript
extends Node
```

### Failing

`src/shared/components/sample_node.gd`

```gdscript
extends Node
```

## architecture/bundle-configuration

Companion declarations and directory exclusions must reference existing, applicable bundle subjects.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--bundle-configuration.json).

### Passing

`llm-lint.godot.toml`

```text
version = 1
[bundles]
owners = ['src/shared']
```

### Failing

`llm-lint.godot.toml`

```text
version = 1
[bundles]
owners = ['src/shared']
[[bundles.companions]]
anchor = 'src/shared/subject/sample_scene.tscn'
paths = ['src/shared/subject/sample_node.gd']
```

## architecture/bundle-placement

Bundle-enabled owners put managed Godot files under a subject directory.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--bundle-placement.json).

### Passing

`src/shared/subject/sample_node.gd`

```gdscript
extends Node
```

### Failing

`src/shared/nodes/sample_node.gd`

```gdscript
extends Node
```

## architecture/bundle-size

Bundle-enabled directories must stay within the direct authored Godot file cap.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--bundle-size.json).

### Passing

`src/shared/subject/sample_node.gd`

```gdscript
extends Node
```

### Failing

`src/shared/subject/other_node.gd`

```gdscript
extends Node
```

## architecture/class-name

ReadRunQuery

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--class-name.json).

### Passing

`src/features/run/queries/read_run_query.gd`

```gdscript
class_name ReadRunQuery
extends RefCounted
static func get_run() -> int:
	return 1
```

### Failing

`src/features/run/queries/read_run_query.gd`

```gdscript
class_name Wrong
extends Node
static func validate_run() -> bool:
	return true
```

## architecture/class-unique

One globally unique class_name

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--class-unique.json).

### Passing

`addons/vendor/test.gd`

```gdscript
class_name VendorTest
extends Node
func badlyNamed() -> void:
	pass
```

### Failing

`addons/vendor/test.gd`

```gdscript
class_name VendorTest
extends Node
func badlyNamed() -> void:
	pass
```

## architecture/collection-size

At most 2 code lines

Default: **error**. Levels: off, warn, error.

Options: `max`.

[Complete executable fixture](../examples/rules/architecture--collection-size.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/run_queries.gd`

```gdscript
class_name RunQueries
extends RefCounted
static func get_run() -> int:
	return 1
```

## architecture/comment-suppression

Next-line suppressions name one configurable architecture rule and a nonempty reason, and must suppress a diagnostic.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--comment-suppression.json).

### Passing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
@export var id: StringName = &"base"
```

### Failing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
# llm-lint-ignore architecture/resource-id-type: Unused suppression.
@export var id: StringName = &"base"
```

## architecture/companion-files

Matched source files require all configured companion files with exact casing.

Default: **error**. Levels: off, warn, error.

Options: `pairs`.

[Complete executable fixture](../examples/rules/architecture--companion-files.json).

### Passing

`src/shared/mappers.gd`

```gdscript
class UserDto:
	extends RefCounted
static func map_user_dto() -> UserDto:
	return UserDto.new()
```

### Failing

`src/shared/mappers.gd`

```gdscript
class UserDto:
	extends RefCounted
static func map_user_dto() -> UserDto:
	return UserDto.new()
```

## architecture/dependency-cycle

Feature dependencies must form an acyclic graph across both declared contracts and runtime references.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dependency-cycle.json).

### Passing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory"]
public = [
	"services/combat_service.gd",
]
```

### Failing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory"]
public = [
	"services/combat_service.gd",
]
```

## architecture/dependency-direction

shared -> shared; features -> shared/features; runtime cannot load testing/editor/tooling

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dependency-direction.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/models/run_model.gd`

```gdscript
extends RefCounted
const TEST = preload("res://src/features/run/testing/fixture.gd")
```

## architecture/dependency-stale

Remove unused feature names from depends_on in <feature>.feature.toml.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dependency-stale.json).

### Passing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory"]
public = [
	"services/combat_service.gd",
]
```

### Failing

`src/features/combat/combat.feature.toml`

```text
depends_on = [
	"inventory",
]
public = [
	"services/combat_service.gd",
]
```

## architecture/dictionary-contract

Use named models for fixed-field dictionary contracts and concrete types for lookup maps.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dictionary-contract.json).

### Passing

`src/features/run/models/run_model.gd`

```gdscript
class_name RunModel
extends RefCounted

signal changed(snapshot: RunSnapshotModel)

var scores_by_player: Dictionary[StringName, int] = {}

func score(player_id: StringName) -> int:
	var defaults: Dictionary = {"score": 0}
	return int(scores_by_player.get(player_id, defaults["score"]))
```

### Failing

`src/features/run/models/run_model.gd`

```gdscript
class_name RunModel
extends RefCounted

signal changed(snapshot: Dictionary)

var snapshots: Array[Dictionary] = []
```

## architecture/document-blueprint

Each document follows its role-specific ordered heading blueprint.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-blueprint.json).

### Passing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "2026-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Rationale

- Resume interrupted play.

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "2026-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Explanation

- Resume interrupted play.

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

## architecture/document-collision

Suggested document destinations must not overwrite existing files or share a destination.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-collision.json).

### Passing

`llm-lint.godot.toml`

```text
version=1
```

### Failing

`src/features/run/docs/guides/save.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

## architecture/document-metadata

Role documents require valid, nonfuture reviewed dates and strict TOML review metadata.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-metadata.json).

### Passing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "2026-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Rationale

- Resume interrupted play.

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "9999-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Rationale

- Resume interrupted play.

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

## architecture/document-reference

Maintained Markdown must reference existing, exactly cased project files, headings and used assets.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-reference.json).

### Passing

`README.md`

```text
[Source](project.godot)
```

### Failing

`README.md`

```text
[Source](missing.md)
```

## architecture/document-role

Markdown documents require a specification, guide, reference, standard, decision or verification role.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-role.json).

### Passing

`llm-lint.godot.toml`

```text
version=1
```

### Failing

`src/features/run/docs/dump.md`

```text
# Run
```

## architecture/document-size

Documents stay within role-specific line and word budgets; remove repetition or split focused topics.

Default: **error**. Levels: off, warn, error.

Options: `max_lines`, `max_words`.

[Complete executable fixture](../examples/rules/architecture--document-size.json).

### Passing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "2026-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Rationale

- Resume interrupted play.

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/decisions/checkpoint_decision.md`

```text
+++
reviewed = "2026-01-01"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Decision

- Preserve saves.

## Rationale

- word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word

## Alternatives

- Restarting was rejected.

## Consequences

- Save compatibility is required.

## Related Documents

- [Project](README.md).
```

## architecture/document-sources

Key Files declares meaningful, safe, case-sensitive source files or globs.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-sources.json).

### Passing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `../outside.txt` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

## architecture/document-stale

Living documents must be reviewed when their declared source contents or file sets change.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-stale.json).

### Passing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:0000000000000000000000000000000000000000000000000000000000000000"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

## architecture/document-structure

Role sections use concise prose, ordered or unordered lists, and defined tables.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--document-structure.json).

### Passing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

1. Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

### Failing

`src/features/run/docs/guides/checkpoint_guide.md`

```text
+++
reviewed = "2026-01-01"
sources_hash = "sha256:9b02d4924bd0ee0415d68dfe6348440aa508fdbdebdc270960c10a3b15196237"
+++
# Checkpoint

## Summary

Checkpoint behavior and its review evidence.

## Key Files

| Path | Purpose |
| --- | --- |
| `project.godot` | Project settings. |

## Prerequisites

- A configured project.

## Steps

- Resume the run.

## Validation

- Confirm the saved run resumes.

## Related Documents

- [Project](README.md).
```

## architecture/duplicate-constant

Share identical string constants and same-named numeric constants in a *_constants.gd module or enum instead of duplicating them across files.

Default: **error**. Levels: off, warn, error.

Options: `minFiles`, `allowedStrings`.

[Complete executable fixture](../examples/rules/architecture--duplicate-constant.json).

### Passing

`src/features/combat/models/boss_cast_model.gd`

```gdscript
class_name BossCastModel
extends RefCounted

func is_beam(kind: StringName) -> bool:
	return kind == BossMoveConstants.BEAM
```

### Failing

`src/features/combat/models/boss_cast_model.gd`

```gdscript
class_name BossCastModel
extends RefCounted

const _BEAM: StringName = &"beam"

func is_beam(kind: StringName) -> bool:
	return kind == _BEAM
```

## architecture/dynamic-load

Literal targets or a reasoned function-to-resource-root declaration

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dynamic-load.json).

### Passing

`src/shared/queries/load_query.gd`

```gdscript
extends RefCounted
static func load_value(path: String) -> Resource:
	return load(path)
```

### Failing

`src/shared/queries/load_query.gd`

```gdscript
extends RefCounted
static func load_value(path: String) -> Resource:
	return load(path)
```

## architecture/dynamic-load-bound

Load target within declared runtime roots

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dynamic-load-bound.json).

### Passing

`src/features/run/queries/load_run_query.gd`

```gdscript
extends RefCounted
```

### Failing

`src/features/run/queries/load_run_query.gd`

```gdscript
extends RefCounted
static func load_run(path: String) -> Resource:
	return load('user://other/run_resource.tres')
```

## architecture/dynamic-load-stale

Remove stale declaration

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--dynamic-load-stale.json).

### Passing

`src/features/run/queries/load_run_query.gd`

```gdscript
extends RefCounted
static func load_run(path: String) -> Resource:
	return load(path)
```

### Failing

`src/features/run/queries/load_run_query.gd`

```gdscript
extends RefCounted
```

## architecture/empty-directory

Authored directories must contain a child directory or a file other than .gitkeep or .keep. Use an exact exception with item <directory> for a planned use.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--empty-directory.json).

### Passing

`llm-lint.godot.toml`

```text
version = 1
[[exceptions]]
path = "src/shared/fixtures"
rule = "architecture/empty-directory"
item = "<directory>"
reason = "The fixture writer expects the directory to exist before running."
```

### Failing

`llm-lint.godot.toml`

```text
version = 1
```

## architecture/exception-stale

Remove unused exact exception

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--exception-stale.json).

### Passing

`src/features/run/models/run_model.gd`

```gdscript
class_name Wrong
extends RefCounted
```

### Failing

`src/features/run/models/run_model.gd`

```gdscript
extends RefCounted
```

## architecture/feature-contract

Feature manifests must live at <root>/features/<name>/<name>.feature.toml with valid depends_on features and existing narrow public paths or globs.

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--feature-contract.json).

### Passing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory"]
public = [
	"services/combat_service.gd",
]
```

### Failing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["missing_feature"]
public = [
	"services/**",
]
```

## architecture/feature-dependency

Runtime cross-feature references must target a feature declared in depends_on inside <feature>.feature.toml.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--feature-dependency.json).

### Passing

`src/features/combat/services/combat_service.gd`

```gdscript
class_name CombatService
extends RefCounted

static func count_slots() -> int:
	return InventoryService.max_slots()
```

### Failing

`src/features/combat/services/combat_service.gd`

```gdscript
class_name CombatService
extends RefCounted

static func count_slots() -> int:
	return InventoryService.max_slots()
```

## architecture/feature-fan-out

Features must stay within configured direct outgoing feature, external file, and transitive fan-out limits.

Default: **off**. Levels: off, warn, error.

Options: `max`, `max_external_files`, `max_transitive`.

[Complete executable fixture](../examples/rules/architecture--feature-fan-out.json).

### Passing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory"]
public = [
	"services/combat_service.gd",
]
```

### Failing

`src/features/combat/combat.feature.toml`

```text
depends_on = ["inventory", "loot"]
public = [
	"services/combat_service.gd",
]
```

## architecture/feature-layout

features/<owner>, shared, app or a registered plugin/tool owner

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--feature-layout.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`other.gd`

```gdscript
extends Node
```

## architecture/feature-private-access

Cross-feature and app references into another feature must target files matched by its public contract.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--feature-private-access.json).

### Passing

`src/features/combat/services/combat_service.gd`

```gdscript
class_name CombatService
extends RefCounted

static func count_slots() -> int:
	return InventoryService.max_slots()
```

### Failing

`src/features/combat/services/combat_service.gd`

```gdscript
class_name CombatService
extends RefCounted

static func count_slots() -> int:
	return InventoryCacheHelpers.raw_slot_limit()
```

## architecture/file-name

snake_case paths

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--file-name.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/testing/Run.gd`

```gdscript
extends Node
```

## architecture/function-role

validators

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--function-role.json).

### Passing

`src/features/run/queries/read_run_query.gd`

```gdscript
class_name ReadRunQuery
extends RefCounted
static func get_run() -> int:
	return 1
```

### Failing

`src/features/run/queries/read_run_query.gd`

```gdscript
class_name Wrong
extends Node
static func validate_run() -> bool:
	return true
```

## architecture/local-variable-snake-case

Function-local variables and loop and match bindings use snake_case without a leading underscore.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--local-variable-snake-case.json).

### Passing

`src/features/gameplay/nodes/spawner_node.gd`

```gdscript
class_name SpawnerNode
extends Node

func _ready() -> void:
	var spawn_cooldown: float = 2.5
	print(spawn_cooldown)
```

### Failing

`src/features/gameplay/nodes/spawner_node.gd`

```gdscript
class_name SpawnerNode
extends Node

func _ready() -> void:
	var _spawn_cooldown: float = 2.5
	print(_spawn_cooldown)
```

## architecture/magic-number

Extract non-trivial numeric literals to a named constant, enum, or shared *_constants.gd module.

Default: **error**. Levels: off, warn, error.

Options: `allowedNumbers`.

[Complete executable fixture](../examples/rules/architecture--magic-number.json).

### Passing

`src/features/combat/models/boss_move_model.gd`

```gdscript
class_name BossMoveModel
extends RefCounted

const MILLI_SCALE: float = 1000.0

func to_seconds(milli: int) -> float:
	return float(milli) / MILLI_SCALE
```

### Failing

`src/features/combat/models/boss_move_model.gd`

```gdscript
class_name BossMoveModel
extends RefCounted

func to_seconds(milli: int) -> float:
	return float(milli) / 1000.0
```

## architecture/magic-string

Extract inline magic string and StringName literals to a shared enum, typed StringName constant, or class constant.

Default: **error**. Levels: off, warn, error.

Options: `allowedStrings`, `allowedCalls`, `checkProse`.

[Complete executable fixture](../examples/rules/architecture--magic-string.json).

### Passing

`src/features/combat/models/boss_move_model.gd`

```gdscript
class_name BossMoveModel
extends RefCounted

var kind: StringName = BossMoveConstants.BEAM

func scales_with_speed() -> bool:
	return kind in BossMoveConstants.SPEED_SCALED
```

### Failing

`src/features/combat/models/boss_move_model.gd`

```gdscript
class_name BossMoveModel
extends RefCounted

var kind: String = ""

func scales_with_speed() -> bool:
	return kind in ["beam", "supernova"]
```

## architecture/mapper-output-declaration

Named mapper outputs resolve to local, shared, or known external declarations.

Default: **error**. Levels: off, warn, error.

Options: `externalTypes`.

[Complete executable fixture](../examples/rules/architecture--mapper-output-declaration.json).

### Passing

`src/shared/mappers.gd`

```gdscript
class UserDto:
	extends RefCounted
static func map_user_dto() -> UserDto:
	return UserDto.new()
```

### Failing

`src/shared/mappers.gd`

```gdscript
static func map_user_dto() -> UserDto:
	return UserDto.new()
```

## architecture/mapper-return-type

Mapper names identify their named output and plural collection payload.

Default: **error**. Levels: off, warn, error.

Options: `pluralForms`.

[Complete executable fixture](../examples/rules/architecture--mapper-return-type.json).

### Passing

`src/shared/mappers.gd`

```gdscript
class UserDto:
	extends RefCounted
static func map_user_dto() -> UserDto:
	return UserDto.new()
```

### Failing

`src/shared/mappers.gd`

```gdscript
class UserDto:
	extends RefCounted
static func map_wrong() -> UserDto:
	return UserDto.new()
```

## architecture/member-underscore-required

Methods and member variables used only in their own script file start with an underscore.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--member-underscore-required.json).

### Passing

`src/features/gameplay/nodes/spawner_node.gd`

```gdscript
class_name SpawnerNode
extends Node

var _spawn_cooldown: float = 2.5

func _recalculate_path() -> void:
	_spawn_cooldown = 1.0

func _ready() -> void:
	_recalculate_path()
```

### Failing

`src/features/gameplay/nodes/spawner_node.gd`

```gdscript
class_name SpawnerNode
extends Node

var spawn_cooldown: float = 2.5

func recalculate_path() -> void:
	spawn_cooldown = 1.0

func _ready() -> void:
	recalculate_path()
```

## architecture/native-suppression

One exact gdstyle rule with a same-line or adjacent '# reason: <explanation>'; no file-wide suppression

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--native-suppression.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason: Separate mutable instances
# gdstyle:ignore=quality/allocation-in-loop
extends RefCounted
```

### Failing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

## architecture/private-member-access

Calls, callable references, reads, and writes of underscore-prefixed script members stay within their declaring file, with an exception for inherited hooks.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--private-member-access.json).

### Passing

`src/features/ui/nodes/preview_node.gd`

```gdscript
class_name PreviewNode
extends Node

func refresh(spawner: SpawnerNode) -> void:
	spawner.recalculate_path()
```

### Failing

`src/features/ui/nodes/preview_node.gd`

```gdscript
class_name PreviewNode
extends Node

func refresh(spawner: SpawnerNode) -> void:
	spawner._recalculate_path()
```

## architecture/reference

Existing project-relative reference with exact path casing

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--reference.json).

### Passing

`src/app/scenes/main_scene.tscn`

```text
[gd_scene format=3]
[ext_resource type="Resource" path="uid://world1" id="1"]
```

### Failing

`src/app/scenes/main_scene.tscn`

```text
[gd_scene format=3]
[ext_resource path="uid://missing"]
```

## architecture/resource-id-name

Standalone scripted resource IDs match the filename without the extension and final _resource suffix, and are globally unique.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--resource-id-name.json).

### Passing

`src/features/content/resources/base_resource.tres`

```text
[gd_resource type="Resource" format=3]
[ext_resource type="Script" path="res://src/features/content/resources/base_resource.gd" id="s"]
[resource]
script = ExtResource("s")
id = &"base"
```

### Failing

`src/features/content/resources/base_resource.tres`

```text
[gd_resource type="Resource" format=3]
[ext_resource type="Script" path="res://src/features/content/resources/base_resource.gd" id="s"]
[resource]
script = ExtResource("s")
id = &"wrong"
```

## architecture/resource-id-type

Primary exported resource IDs use StringName; numeric IDs are excluded.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--resource-id-type.json).

### Passing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
@export var id: StringName = &"base"
```

### Failing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
@export var id: String = "base"
```

## architecture/role-base

RefCounted inheritance

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--role-base.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/models/run_model.gd`

```gdscript
extends Node
```

## architecture/role-filename

queries/<subject>_query.gd

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--role-filename.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/queries/run.gd`

```gdscript
extends RefCounted
static func get_run() -> int:
	return 1
```

## architecture/role-layout-conflict

Collection file XOR role directory

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--role-layout-conflict.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/run_queries.gd`

```gdscript
class_name RunQueries
extends RefCounted
static func get_run() -> int:
	return 1
```

## architecture/role-placement

Role folder with matching suffix, or owner-level functional collection

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--role-placement.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`other.gd`

```gdscript
extends Node
```

## architecture/stringname-literal

Use & literals in statically established StringName contexts; dynamic conversions are allowed.

Default: **off**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--stringname-literal.json).

### Passing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
@export var id: StringName = &"base"
```

### Failing

`src/features/content/resources/base_resource.gd`

```gdscript
class_name BaseResource
extends Resource
@export var id: StringName = "base"
```

## architecture/syntax

Syntax

Default: **error**. Input integrity: always an error.

[Complete executable fixture](../examples/rules/architecture--syntax.json).

### Passing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted
static func get_value() -> int:
	return 1
```

### Failing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted
static func get_value( -> int:
	return 1
```

## architecture/testing-name

test_*.gd, *_test_factory.gd or *_test_harness.gd

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--testing-name.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/testing/Run.gd`

```gdscript
extends Node
```

## architecture/unused-asset

Remove imported assets with no reachable Godot consumer from authored roots.

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--unused-asset.json).

### Passing

`src/shared/portraits/leaf_icon.png`

```text
texture
```

### Failing

`src/shared/portraits/leaf_icon.png`

```text
texture
```

## architecture/unused-file

Flag authored Godot scenes, scripts, resources, and shaders that are unreachable from runtime, plugin, or configured entrypoints.

Default: **warn**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--unused-file.json).

### Passing

`src/features/combat/services/damage_service.gd`

```gdscript
class_name DamageService
extends RefCounted

static func apply_hit() -> int:
	return 1
```

### Failing

`src/features/combat/services/damage_service.gd`

```gdscript
class_name DamageService
extends RefCounted

static func apply_hit() -> int:
	return 1
```

## architecture/utility-state

Static functions with private implementation helpers

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/architecture--utility-state.json).

### Passing

`src/shared/helpers/value_helpers.gd`

```gdscript
# reason:
# gdstyle:ignore=quality/type-hint
extends RefCounted
```

### Failing

`src/features/run/queries/other_query.gd`

```gdscript
extends RefCounted
var count: int = 0
func read() -> int:
	return count
```

## duplicates/exact

Exact

Default: **threshold**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/duplicates--exact.json).

### Passing

`src/features/ui/nodes/one_node.gd`

```gdscript
extends Node
func calculate_one(input: int) -> int:
	var total: int = input + 8
	if total > 10:
		total += 7
	return total * 3
```

### Failing

`src/features/run/calculators/one_calculator.gd`

```gdscript
extends RefCounted
static func compute_one(input: int) -> int:
	var total: int = input
	total = (total + 0) * 2 - input
	total = (total + 1) * 2 - input
	total = (total + 2) * 2 - input
	total = (total + 3) * 2 - input
	total = (total + 4) * 2 - input
	total = (total + 5) * 2 - input
	total = (total + 6) * 2 - input
	total = (total + 7) * 2 - input
	total = (total + 8) * 2 - input
	total = (total + 9) * 2 - input
	total = (total + 10) * 2 - input
	total = (total + 11) * 2 - input
	total = (total + 12) * 2 - input
	total = (total + 13) * 2 - input
	total = (total + 14) * 2 - input
	total = (total + 15) * 2 - input
	total = (total + 16) * 2 - input
	total = (total + 17) * 2 - input
	return total
static func compute_two(input: int) -> int:
	var total: int = input
	total = (total + 0) * 2 - input
	total = (total + 1) * 2 - input
	total = (total + 2) * 2 - input
	total = (total + 3) * 2 - input
	total = (total + 4) * 2 - input
	total = (total + 5) * 2 - input
	total = (total + 6) * 2 - input
	total = (total + 7) * 2 - input
	total = (total + 8) * 2 - input
	total = (total + 9) * 2 - input
	total = (total + 10) * 2 - input
	total = (total + 11) * 2 - input
	total = (total + 12) * 2 - input
	total = (total + 13) * 2 - input
	total = (total + 14) * 2 - input
	total = (total + 15) * 2 - input
	total = (total + 16) * 2 - input
	total = (total + 17) * 2 - input
	return total
```

## duplicates/renamed

Renamed

Default: **threshold**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/duplicates--renamed.json).

### Passing

`src/features/one/calculators/value_calculator.gd`

```gdscript
extends RefCounted
static func compute_value(input: int) -> int:
	var total: int = input
	total = (total + 0) * 2 - input
	total = (total + 1) * 2 - input
	total = (total + 2) * 2 - input
	total = (total + 3) * 2 - input
	total = (total + 4) * 2 - input
	total = (total + 5) * 2 - input
	total = (total + 6) * 2 - input
	total = (total + 7) * 2 - input
	total = (total + 8) * 2 - input
	total = (total + 9) * 2 - input
	total = (total + 10) * 2 - input
	total = (total + 11) * 2 - input
	total = (total + 12) * 2 - input
	total = (total + 13) * 2 - input
	total = (total + 14) * 2 - input
	total = (total + 15) * 2 - input
	total = (total + 16) * 2 - input
	total = (total + 17) * 2 - input
	return total
```

### Failing

`src/features/one/calculators/value_calculator.gd`

```gdscript
extends RefCounted
static func compute_value(input: int) -> int:
	var total: int = input
	total = (total + 0) * 2 - input
	total = (total + 1) * 2 - input
	total = (total + 2) * 2 - input
	total = (total + 3) * 2 - input
	total = (total + 4) * 2 - input
	total = (total + 5) * 2 - input
	total = (total + 6) * 2 - input
	total = (total + 7) * 2 - input
	total = (total + 8) * 2 - input
	total = (total + 9) * 2 - input
	total = (total + 10) * 2 - input
	total = (total + 11) * 2 - input
	total = (total + 12) * 2 - input
	total = (total + 13) * 2 - input
	total = (total + 14) * 2 - input
	total = (total + 15) * 2 - input
	total = (total + 16) * 2 - input
	total = (total + 17) * 2 - input
	return total
```

## duplicates/similar

Similar

Default: **threshold**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/duplicates--similar.json).

### Passing

`src/features/content/resources/one_resource.tres`

```text
[gd_resource format=3]
[resource]
values=[1,2,3,4,5]
```

### Failing

`src/features/ui/nodes/one_node.gd`

```gdscript
extends Node
func calculate_one(input: int) -> int:
	var total: int = input + 8
	if total > 10:
		total += 7
	return total * 3
```

## formatting/check

Verify native formatting without writing source

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/formatting--check.json).

### Passing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted


static func get_value() -> int:
	return 1
```

### Failing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted
static func get_value()->int:
    return 1
```

## gdstyle/format/blank-lines

Collapse 3+ blank lines to 2 between top-level members

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/boolean-operators

Use 'and'/'or'/'not' instead of '&&'/'||'/'!'

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/brace-spacing

Single-line dictionary literals need a space after '{' and before '}'

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/call-paren-spacing

No space between a callee and its opening '('

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/colon-spacing

No space before ':' and one space after (except `:=` and end of line)

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/comma-spacing

No space before ',' and one space after (except newline / closing bracket)

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/comment-spacing

Comments must have a space after #

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/double-quotes

Prefer double quotes for strings

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/enum-one-per-line

Each enum member on its own line

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/extra-spacing

Use one space between tokens and omit padding inside parentheses and brackets

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/gdstyle--format--extra-spacing.json).

### Passing

`src/shared/nodes/report_node.gd`

```gdscript
extends Node


func report(value: int) -> void:
	print(value)
```

### Failing

`src/shared/nodes/report_node.gd`

```gdscript
extends Node


func report(value: int) -> void:
	print( value )
```

## gdstyle/format/float-literal-zeros

Float literals need leading/trailing zeros

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/large-number-underscores

Large numbers (integer part >= large_number_threshold, default 10_000) should use underscores

Default: **error**. Levels: off, warn, error.

Options: `large_number_threshold`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/max-line-length

Lines must not exceed max length (default: 100)

Default: **error**. Levels: off, warn, error.

Options: `max_line_length`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/no-tabs-as-spaces

Use consistent indentation (tabs by default)

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/no-unnecessary-parens

No unnecessary parentheses in if/while conditions

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/number-literals

Use lowercase hex and binary literals

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/one-statement-per-line

One statement per line (no semicolons)

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/operator-spacing

One space around binary operators

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/trailing-comma

Trailing comma on last item of multi-line collections whose closing bracket starts its own line

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/trailing-newline

End each file with exactly one newline

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/format/trailing-whitespace

No trailing whitespace

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/class-name-pascal-case

Class names must use PascalCase

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/constant-name-screaming-case

Constants must use SCREAMING_SNAKE_CASE (or PascalCase for preloads)

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/enum-member-screaming-case

Enum members must use SCREAMING_SNAKE_CASE

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/enum-name-pascal-case

Enum names must use PascalCase

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/file-name-snake-case

File names must use snake_case

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/function-name-snake-case

Function names must use snake_case

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/node-name-pascal-case

$NodePath references should use PascalCase

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/private-underscore-prefix

Private members with _ should not have @export

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/signal-name-snake-case

Signal names must use snake_case

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/signal-past-tense

Signal names should use past tense

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/naming/variable-name-snake-case

Variable names must use snake_case

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/order/class-member-order

Class members must follow canonical ordering

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/allocation-in-loop

Flag .new() allocations inside loops

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/await-in-loop

Flag 'await' inside a for/while loop

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/duplicate-dict-key

Flag duplicate keys in dictionary literals

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/duplicated-load

Flag the same path passed to load()/preload() twice

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/empty-function

Flag functions whose body is only 'pass' (advisory, opt-in)

Default: **off**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-branches

Functions must not have too many branches

Default: **error**. Levels: off, warn, error.

Options: `max_branches`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-class-variables

Classes must not have too many member variables

Default: **error**. Levels: off, warn, error.

Options: `max_class_variables`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-file-length

Files must not exceed max length (default: 2000 lines)

Default: **error**. Levels: off, warn, error.

Options: `max_file_length`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-function-length

Functions must not exceed max length (default: 200 lines)

Default: **error**. Levels: off, warn, error.

Options: `max_function_length`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-inner-classes

Files must not have too many inner classes

Default: **error**. Levels: off, warn, error.

Options: `max_inner_classes`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-local-variables

Functions must not have too many local variables

Default: **error**. Levels: off, warn, error.

Options: `max_local_variables`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-nesting-depth

Functions must not nest blocks too deeply

Default: **error**. Levels: off, warn, error.

Options: `max_nesting_depth`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-parameters

Functions must not have too many parameters (default: 5)

Default: **error**. Levels: off, warn, error.

Options: `max_parameters`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-public-methods

Classes must not have too many public methods

Default: **error**. Levels: off, warn, error.

Options: `max_public_methods`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/max-returns

Functions must not have too many return statements

Default: **error**. Levels: off, warn, error.

Options: `max_returns`.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/no-debug-print

Flag leftover print()/print_debug() calls (advisory, opt-in)

Default: **off**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/no-else-return

Drop the 'else' when the 'if' branch returns

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/no-self-assign

Flag assignments of a variable to itself

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/process-get-node

Flag $/get_node() lookups inside _process/_physics_process

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/self-comparison

Flag comparisons of a value with itself

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/type-hint

Declarations should have explicit type hints (advisory, opt-in)

Default: **error**. Levels: off, warn, error.

[Complete executable fixture](../examples/rules/gdstyle--quality--type-hint.json).

### Passing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted
static func get_value() -> int:
	return 1
```

### Failing

`src/shared/queries/value_query.gd`

```gdscript
extends RefCounted
static func get_value():
	return 1
```

## gdstyle/quality/unnecessary-pass

'pass' alongside other statements is redundant

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/quality/unreachable-code

Flag code after return/break/continue

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/syntax/lex-error

Report lexer errors (unterminated strings, invalid numbers, bad characters)

Default: **error**. Input integrity: always an error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## gdstyle/syntax/reserved-identifier

Reserved words (namespace, trait, yield, ...) can't be used as names

Default: **error**. Levels: off, warn, error.

[Upstream rule reference](https://github.com/atelico/gdstyle/tree/v0.8.0).

## ui/badge-style

Badge labels and badge panels must maintain uniform borders, bounded corner radii, single-line text, and configured reusable badge components.

Default: **off**. Levels: off, warn, error.

Options: `uniform_border`, `max_corner_radius`, `require_single_line`, `allowed_components`.

[Complete executable fixture](../examples/rules/ui--badge-style.json).

### Passing

`src/features/ui/nodes/badge_demo_node.gd`

```gdscript
class_name BadgeDemoNode
extends Control

func _ready() -> void:
	var badge := Label.new()
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(8)
	badge.add_theme_stylebox_override("normal", sb)
	add_child(badge)
```

### Failing

`src/features/ui/nodes/badge_demo_node.gd`

```gdscript
class_name BadgeDemoNode
extends Control

func _ready() -> void:
	var badge := Label.new()
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(24)
	badge.add_theme_stylebox_override("normal", sb)
	add_child(badge)
```

## ui/button-color

Button colors must satisfy configured OKLCH lightness, chroma or gamut fraction, shade delta, and palette cardinality policies.

Default: **off**. Levels: off, warn, error.

Options: `base_lightness`, `lightness_tolerance`, `chroma`, `gamut_fraction`, `shade_lightness_deltas`, `hue_group_tolerance_deg`, `neutral_max_chroma`, `max_base_colors`, `max_shades_per_color`, `base_colors`.

[Complete executable fixture](../examples/rules/ui--button-color.json).

### Passing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#52e7aa")
	add_theme_stylebox_override("normal", sb)
```

### Failing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color("#ff00ff")
	add_theme_stylebox_override("normal", sb)
```

## ui/button-margin

Button expand margins, icon separations, and button container spacings must match configured rhythm tokens.

Default: **off**. Levels: off, warn, error.

Options: `allowed_expand_margins`, `allowed_icon_separations`, `allowed_container_separations`, `allowed_container_margins`.

[Complete executable fixture](../examples/rules/ui--button-margin.json).

### Passing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	add_theme_constant_override("h_separation", 8)
```

### Failing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	add_theme_constant_override("h_separation", 5)
```

## ui/button-padding

Button StyleBox content margins must match configured padding presets or bounds.

Default: **off**. Levels: off, warn, error.

Options: `allowed`, `min_x`, `max_x`, `min_y`, `max_y`, `allow_zero`.

[Complete executable fixture](../examples/rules/ui--button-padding.json).

### Passing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.content_margin_left = 16
	sb.content_margin_right = 16
	sb.content_margin_top = 10
	sb.content_margin_bottom = 10
	add_theme_stylebox_override("normal", sb)
```

### Failing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.content_margin_left = 4
	sb.content_margin_right = 4
	sb.content_margin_top = 2
	sb.content_margin_bottom = 2
	add_theme_stylebox_override("normal", sb)
```

## ui/button-reusable

Buttons must be instantiated via reusable button components, scenes, or configured factories rather than inline Button.new() or style overrides.

Default: **off**. Levels: off, warn, error.

Options: `component_paths`, `theme_owner_paths`, `allow_button_subclass_files`, `allow_button_root_scenes`, `allowed_factories`, `forbid_inline_stylebox_override`.

[Complete executable fixture](../examples/rules/ui--button-reusable.json).

### Passing

`src/features/ui/nodes/menu_panel_node.gd`

```gdscript
class_name MenuPanelNode
extends Control

func _ready() -> void:
	var play := PrimaryButtonNode.new()
	add_child(play)
```

### Failing

`src/features/ui/nodes/menu_panel_node.gd`

```gdscript
class_name MenuPanelNode
extends Control

func _ready() -> void:
	var play := Button.new()
	add_child(play)
```

## ui/button-size

Button custom minimum width and height must match configured touch target bounds, discrete scales, and pixel grid steps.

Default: **off**. Levels: off, warn, error.

Options: `min_width`, `max_width`, `allowed_widths`, `min_height`, `max_height`, `allowed_heights`, `step`.

[Complete executable fixture](../examples/rules/ui--button-size.json).

### Passing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	custom_minimum_size = Vector2(160, 56)
```

### Failing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	custom_minimum_size = Vector2(160, 32)
```

## ui/button-type

Button StyleBox shapes, custom button types, border uniformity, border widths, and corner radii must match configured standards.

Default: **off**. Levels: off, warn, error.

Options: `allowed_types`, `uniform_border`, `allowed_border_widths`, `max_corner_radius`, `pill_radius_threshold`, `custom_types`.

[Complete executable fixture](../examples/rules/ui--button-type.json).

### Passing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(8)
	add_theme_stylebox_override("normal", sb)
```

### Failing

`src/features/ui/nodes/action_button_node.gd`

```gdscript
class_name ActionButtonNode
extends Button

func _ready() -> void:
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(24)
	add_theme_stylebox_override("normal", sb)
```

## ui/color-palette

UI colors must belong to the configured UI elements colors list or approved button palette colors and shades.

Default: **off**. Levels: off, warn, error.

Options: `elements`, `ui_paths`, `ignore_paths`.

[Complete executable fixture](../examples/rules/ui--color-palette.json).

### Passing

`src/features/ui/nodes/panel_card_node.gd`

```gdscript
class_name PanelCardNode
extends PanelContainer

const _TEXT_COLOR := Color("#162039")
```

### Failing

`src/features/ui/nodes/panel_card_node.gd`

```gdscript
class_name PanelCardNode
extends PanelContainer

const _TEXT_COLOR := Color("#ff11aa")
```

## ui/control-containment

Layout containers and labels mounted inside BaseButtons must synchronize custom_minimum_size via minimum_size_changed or use whitelisted auto-sizing card button components, and draw callbacks must not synchronously mutate layout or theme overrides.

Default: **off**. Levels: off, warn, error.

Options: `forbid_unsized_button_children`, `require_minimum_size_sync`, `forbid_pre_mount_size_snapshot`, `forbid_layout_mutation_in_draw`, `allowed_card_components`.

[Complete executable fixture](../examples/rules/ui--control-containment.json).

### Passing

`src/features/ui/nodes/card_row_node.gd`

```gdscript
class_name CardRowNode
extends Control

func _ready() -> void:
	var btn := Button.new()
	var margin := MarginContainer.new()
	margin.minimum_size_changed.connect(func() -> void:
		btn.custom_minimum_size.y = margin.get_combined_minimum_size().y
	)
	btn.add_child(margin)
	add_child(btn)
```

### Failing

`src/features/ui/nodes/card_row_node.gd`

```gdscript
class_name CardRowNode
extends Control

func _ready() -> void:
	var btn := Button.new()
	var margin := MarginContainer.new()
	btn.add_child(margin)
	add_child(btn)
```

## ui/font-scale

UI font sizes must belong to the configured discrete typography scale or meet the display hero minimum size.

Default: **off**. Levels: off, warn, error.

Options: `allowed_sizes`, `hero_min_size`.

[Complete executable fixture](../examples/rules/ui--font-scale.json).

### Passing

`src/features/ui/nodes/heading_demo_node.gd`

```gdscript
class_name HeadingDemoNode
extends Control

func _ready() -> void:
	var lbl := Label.new()
	lbl.add_theme_font_size_override("font_size", 28)
	add_child(lbl)
```

### Failing

`src/features/ui/nodes/heading_demo_node.gd`

```gdscript
class_name HeadingDemoNode
extends Control

func _ready() -> void:
	var lbl := Label.new()
	lbl.add_theme_font_size_override("font_size", 27)
	add_child(lbl)
```

## ui/input-style

Text input controls (LineEdit, TextEdit, SpinBox) must follow configured height, border, corner radius, focus style, caret color, and reusable component policies.

Default: **off**. Levels: off, warn, error.

Options: `min_height`, `max_height`, `height_step`, `uniform_border`, `max_corner_radius`, `require_focus_style`, `forbid_empty_focus`, `require_caret_color`, `allowed_components`, `required_child_helpers`.

[Complete executable fixture](../examples/rules/ui--input-style.json).

### Passing

`src/features/ui/nodes/search_demo_node.gd`

```gdscript
class_name SearchDemoNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	edit.custom_minimum_size = Vector2(200, 48)
	add_child(edit)
```

### Failing

`src/features/ui/nodes/search_demo_node.gd`

```gdscript
class_name SearchDemoNode
extends Control

func _ready() -> void:
	var edit := LineEdit.new()
	edit.custom_minimum_size = Vector2(200, 36)
	add_child(edit)
```

## ui/panel-style

Panel and PanelContainer StyleBoxes must maintain uniform borders, allowed border widths, bounded corner radii, and configured corner details, paddings, and shadows.

Default: **off**. Levels: off, warn, error.

Options: `uniform_border`, `allowed_border_widths`, `max_corner_radius`, `pill_radius_threshold`, `allowed_corner_details`, `allowed_paddings`, `allowed_shadow_sizes`, `forbid_inline_stylebox_override`, `allowed_helpers`.

[Complete executable fixture](../examples/rules/ui--panel-style.json).

### Passing

`src/features/ui/nodes/card_panel_node.gd`

```gdscript
class_name CardPanelNode
extends Control

func _ready() -> void:
	var panel := PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(12)
	panel.add_theme_stylebox_override("panel", sb)
	add_child(panel)
```

### Failing

`src/features/ui/nodes/card_panel_node.gd`

```gdscript
class_name CardPanelNode
extends Control

func _ready() -> void:
	var panel := PanelContainer.new()
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(24)
	panel.add_theme_stylebox_override("panel", sb)
	add_child(panel)
```

## ui/progress-style

ProgressBar and TextureProgressBar controls must follow configured heights, uniform borders, bounded corner radii, and reusable component policies.

Default: **off**. Levels: off, warn, error.

Options: `allowed_heights`, `uniform_border`, `max_corner_radius`, `allowed_components`.

[Complete executable fixture](../examples/rules/ui--progress-style.json).

### Passing

`src/features/ui/nodes/meter_demo_node.gd`

```gdscript
class_name MeterDemoNode
extends Control

func _ready() -> void:
	var bar := ProgressBar.new()
	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(8)
	bar.add_theme_stylebox_override("fill", sb)
	add_child(bar)
```

### Failing

`src/features/ui/nodes/meter_demo_node.gd`

```gdscript
class_name MeterDemoNode
extends Control

func _ready() -> void:
	var bar := ProgressBar.new()
	var sb := StyleBoxFlat.new()
	sb.set_corner_radius_all(20)
	bar.add_theme_stylebox_override("fill", sb)
	add_child(bar)
```

## ui/scrollbar-style

ScrollBars and ScrollContainers must follow configured thickness bounds, corner radii, centralized theme overrides, and follow_focus navigation requirements.

Default: **off**. Levels: off, warn, error.

Options: `min_thickness`, `max_thickness`, `max_corner_radius`, `forbid_inline_scrollbar_override`, `require_follow_focus`, `allowed_theme_files`.

[Complete executable fixture](../examples/rules/ui--scrollbar-style.json).

### Passing

`src/features/ui/nodes/scroll_demo_node.gd`

```gdscript
class_name ScrollDemoNode
extends Control

func _ready() -> void:
	var scroll := ScrollContainer.new()
	scroll.follow_focus = true
	add_child(scroll)
```

### Failing

`src/features/ui/nodes/scroll_demo_node.gd`

```gdscript
class_name ScrollDemoNode
extends Control

func _ready() -> void:
	var scroll := ScrollContainer.new()
	add_child(scroll)
```

## ui/separator-style

Dividers must use styled HSeparator/VSeparator controls with allowed thicknesses rather than unstyled separators or ColorRect hairlines.

Default: **off**. Levels: off, warn, error.

Options: `allowed_thicknesses`, `forbid_unstyled_separator`, `forbid_color_rect_hairline`, `hairline_max_thickness`, `allowed_components`.

[Complete executable fixture](../examples/rules/ui--separator-style.json).

### Passing

`src/features/ui/nodes/divider_demo_node.gd`

```gdscript
class_name DividerDemoNode
extends Control

func _ready() -> void:
	var sep := HSeparator.new()
	var line := StyleBoxLine.new()
	line.thickness = 2
	sep.add_theme_stylebox_override("separator", line)
	add_child(sep)
```

### Failing

`src/features/ui/nodes/divider_demo_node.gd`

```gdscript
class_name DividerDemoNode
extends Control

func _ready() -> void:
	var rule := ColorRect.new()
	rule.custom_minimum_size = Vector2(0, 2)
	add_child(rule)
```

## ui/slider-style

Slider controls (HSlider, VSlider) must follow configured height, track height, corner radius, focus style, and reusable component policies.

Default: **off**. Levels: off, warn, error.

Options: `min_height`, `max_height`, `height_step`, `allowed_track_heights`, `max_corner_radius`, `require_focus_style`, `allowed_components`, `required_child_helpers`.

[Complete executable fixture](../examples/rules/ui--slider-style.json).

### Passing

`src/features/ui/nodes/slider_demo_node.gd`

```gdscript
class_name SliderDemoNode
extends Control

func _ready() -> void:
	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 48)
	add_child(slider)
```

### Failing

`src/features/ui/nodes/slider_demo_node.gd`

```gdscript
class_name SliderDemoNode
extends Control

func _ready() -> void:
	var slider := HSlider.new()
	slider.custom_minimum_size = Vector2(200, 32)
	add_child(slider)
```

## ui/toggle-reusable

Toggle switches, checkboxes, and tab controls must use configured reusable components instead of raw CheckButton, CheckBox, or TabBar instances.

Default: **off**. Levels: off, warn, error.

Options: `forbid_raw_check_controls`, `allowed_components`.

[Complete executable fixture](../examples/rules/ui--toggle-reusable.json).

### Passing

`src/features/ui/nodes/toggle_demo_node.gd`

```gdscript
class_name ToggleDemoNode
extends Control

func _ready() -> void:
	var toggle := JellySwitchNode.new()
	add_child(toggle)
```

### Failing

`src/features/ui/nodes/toggle_demo_node.gd`

```gdscript
class_name ToggleDemoNode
extends Control

func _ready() -> void:
	var toggle := CheckButton.new()
	add_child(toggle)
```
