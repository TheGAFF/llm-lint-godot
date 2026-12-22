# Before and after examples

Quick before-and-after examples for rules in Godot llm-lint. **Opt-in** rules are disabled by default; **warn** rules default to warnings. Short rule names omit the leading `architecture/` or `gdstyle/` prefix. Follow any rule link to the [complete rule reference](rules.md) for defaults, options, suppression syntax, and executable fixtures.

In the tables, `…` marks an omitted path prefix, `↵` a newline, `⇥` a tab, and `·` a space. See [README](../README.md) for setup and the [usage guide](usage.md) for configuration details.

## Ownership, file layout, and bundles

| Rule(s) | Before | After |
| --- | --- | --- |
| [feature-layout](rules.md#architecturefeature-layout) | `scripts/run_service.gd` | `src/features/run/services/run_service.gd` |
| [file-name](rules.md#architecturefile-name) | `src/features/Run Mode/nodes/RunNode.gd` | `src/features/run_mode/nodes/run_node.gd` |
| [role-placement](rules.md#architecturerole-placement) | `src/features/run/run_service.gd` | `src/features/run/services/run_service.gd` |
| [role-filename](rules.md#architecturerole-filename) | `…/queries/run.gd` | `…/queries/run_query.gd` |
| [class-name](rules.md#architectureclass-name) | `run_model.gd` declares `class_name EverythingManager` | `class_name RunModel` |
| [class-unique](rules.md#architectureclass-unique) | `hero_node.gd` and `enemy_node.gd` both declare `Player` | `class_name HeroNode` / `class_name EnemyNode` |
| [role-base](rules.md#architecturerole-base) | `…/models/run_model.gd`: `extends Node` | `extends RefCounted` |
| [role-layout-conflict](rules.md#architecturerole-layout-conflict) | `…/run_queries.gd` alongside `…/queries/run_query.gd` | Move collection functions into `…/queries/*_query.gd`; remove the collection |
| [collection-size](rules.md#architecturecollection-size) | `…/run_queries.gd`: 1,200 code lines (default limit: 300) | Split into focused `…/queries/*_query.gd` files |
| [testing-name](rules.md#architecturetesting-name) | `…/testing/save.gd` | `…/testing/test_save.gd` |
| [asset-kind](rules.md#architectureasset-kind) | `…/assets/blip.ogg`: music or sound effect? | `…/assets/sound_effects/blip_sound_effect.ogg` |
| [asset-collision](rules.md#architectureasset-collision) | `music_battle.ogg` suggests `battle_music.ogg`, which already exists | Give the incoming track a distinct name: `boss_battle_music.ogg` |
| [companion-files](rules.md#architecturecompanion-files) | `player_node.gd` lacks its configured required `.gd.uid` companion | `player_node.gd` + `player_node.gd.uid` (pairs are project-configured) |
| [empty-directory](rules.md#architectureempty-directory) | `src/shared/fixtures/` contains only `.gitkeep` with no exception | Remove the unused directory, or declare an exact `[[exceptions]]` entry with `item = "<directory>"` |
| [bundle-placement](rules.md#architecturebundle-placement) | Bundle-enabled owner places `…/nodes/slime_node.gd` in an owner-wide role bucket | Move under a subject directory: `…/enemies/slime/slime_node.gd` |
| [bundle-companion](rules.md#architecturebundle-companion) | Exclusive companion `…/components/slime_node.gd` lives apart from `…/slime/slime_scene.tscn` | Co-locate beside its anchor: `…/slime/slime_node.gd` |
| [bundle-size](rules.md#architecturebundle-size) | Subject directory exceeds `[bundles].max_files` direct Godot files | Split into focused sub-subjects or declare an exact `[[bundles.exclusions]]` entry |
| [bundle-configuration](rules.md#architecturebundle-configuration) | `[[bundles.companions]]` references deleted anchor `slime_scene.tscn` | Update or remove the stale bundle companion or exclusion entry |

## Dependencies, resources, and reachability

| Rule(s) | Before | After |
| --- | --- | --- |
| [dependency-direction](rules.md#architecturedependency-direction) | `src/shared/queries/run_query.gd` loads `src/features/run/models/run_model.gd` | Move the caller to `src/features/run/queries/run_query.gd` |
| [feature-contract](rules.md#architecturefeature-contract) | `combat.feature.toml` lists nonexistent `public = ["services/missing.gd"]` | Place at `src/features/combat/combat.feature.toml` with valid `depends_on` and existing narrow `public` globs |
| [feature-dependency](rules.md#architecturefeature-dependency) **opt-in** | `combat` imports `inventory` without declaring it in `combat.feature.toml` | Add `"inventory"` to `depends_on` in `combat.feature.toml`, or remove the coupling |
| [feature-private-access](rules.md#architecturefeature-private-access) **opt-in** | `combat` loads `inventory/helpers/internal_helper.gd` outside `public` | Import a path exported by `inventory.feature.toml`'s `public` list |
| [dependency-cycle](rules.md#architecturedependency-cycle) **opt-in** | `combat` depends on `inventory` and `inventory` depends on `combat` | Break the cycle by extracting neutral primitives to `shared` or inverting callbacks |
| [dependency-stale](rules.md#architecturedependency-stale) **opt-in** | `combat.feature.toml` lists `"shop"` in `depends_on` with no runtime references | Remove unused `"shop"` from `depends_on` |
| [feature-fan-out](rules.md#architecturefeature-fan-out) **opt-in** | `combat` imports 6 sibling features (limit `max = 4`) | Split responsibilities or consolidate shared contracts within configured fan-out limits |
| [reference](rules.md#architecturereference) | `load("res://…/Run_Model.gd")`, but only `run_model.gd` exists | `load("res://…/run_model.gd")` with exact casing |
| [dynamic-load](rules.md#architecturedynamic-load) | `load(path)` with no declared bounds | `load("res://src/features/content/resources/world_resource.tres")`; or declare function-specific roots and a reason |
| [dynamic-load-bound](rules.md#architecturedynamic-load-bound) | Declared `roots = ["user://saves"]`, but `load("user://other/run_resource.tres")` | `load("user://saves/run_resource.tres")` |
| [dynamic-load-stale](rules.md#architecturedynamic-load-stale) | `[[dynamic_loads]]` still names deleted `load_run` | Remove that unused declaration |
| [unused-asset](rules.md#architectureunused-asset) | `…/assets/icons/old_icon.png` has no reachable Godot consumer | Remove the unused asset and its `.import`/`.uid` sidecars, or wire its consumer |
| [unused-file](rules.md#architectureunused-file) **warn** | `…/services/legacy_service.gd` is unreachable from runtime, plugin, or test entrypoints | Wire the file, register it in `[[entrypoints]]`, or delete it |
| [resource-id-name](rules.md#architectureresource-id-name) **opt-in** | `fireball_resource.tres`: `id = &"icebolt"` | `id = &"fireball"` |
| [resource-id-type](rules.md#architectureresource-id-type) **opt-in** | `@export var id: String = "fireball"` | `@export var id: StringName = &"fireball"` |
| [stringname-literal](rules.md#architecturestringname-literal) **opt-in** | `var id: StringName = "fireball"` | `var id: StringName = &"fireball"` |

## Encapsulation, contracts, and utilities

| Rule(s) | Before | After |
| --- | --- | --- |
| [function-role](rules.md#architecturefunction-role) | `static func validate_run() -> bool:` in `…/queries/run_query.gd` | Move it to `…/validators/run_validator.gd` |
| [utility-state](rules.md#architectureutility-state) | A query owns `var count: int = 0` and instance `func get_count()` | Put state in `run_model.gd`; query via `static func get_count(run: RunModel) -> int:` |
| [member-underscore-required](rules.md#architecturemember-underscore-required) | File-local `var cooldown: float` and `func recalculate_path()` look public | `var _cooldown: float` and `func _recalculate_path()` |
| [private-member-access](rules.md#architectureprivate-member-access) | Another script calls `spawner._recalculate_path()` | Expose `recalculate_path()`; call `spawner.recalculate_path()` |
| [local-variable-snake-case](rules.md#architecturelocal-variable-snake-case) | Function-local `var _SpawnCount: int = 99` | `var spawn_count: int = 99` |
| [magic-string](rules.md#architecturemagic-string) | `if kind in ["beam", "supernova"]:` | `if kind in BossMoveConstants.SPEED_SCALED:` |
| [magic-number](rules.md#architecturemagic-number) | `return float(milli) / 1000.0` | `return float(milli) / MILLI_SCALE` |
| [duplicate-constant](rules.md#architectureduplicate-constant) | `const _BEAM = "beam"` in two scripts | Share `BossMoveConstants.BEAM` in one `*_constants.gd` module |
| [dictionary-contract](rules.md#architecturedictionary-contract) **opt-in** | `signal changed(snapshot: Dictionary)` and `var scores: Dictionary = {}` | `signal changed(snapshot: RunSnapshotModel)` and `var scores: Dictionary[StringName, int] = {}` |
| [mapper-return-type](rules.md#architecturemapper-return-type) | `func map_user_dto() -> Array[UserDto]:` | `func map_user_dtos() -> Array[UserDto]:` |
| [mapper-output-declaration](rules.md#architecturemapper-output-declaration) | `func map_user_dto() -> UserDto:`, but `UserDto` is undeclared | Declare `class UserDto:`<br>`⇥extends RefCounted`, or resolve an existing class |

## Documentation

| Rule(s) | Before | After |
| --- | --- | --- |
| [document-role](rules.md#architecturedocument-role) | `…/docs/brain_dump.md` | `…/docs/guides/run_guide.md` |
| [document-collision](rules.md#architecturedocument-collision) | `…/docs/save_guide.md` suggests `…/docs/guides/save_guide.md`, which already exists | Preserve both topics: name the incoming document `…/docs/guides/autosave_guide.md` |
| [document-metadata](rules.md#architecturedocument-metadata) | TOML front matter: `reviewed = "9999-01-01"` | An actual review date: `reviewed = "2026-11-10"` |
| [document-blueprint](rules.md#architecturedocument-blueprint) | Decision section: `## Explanation` | `## Rationale` in the role's required section order |
| [document-structure](rules.md#architecturedocument-structure) | Guide's `Steps`: `- Resume the run.` | `1. Resume the run.` (ordered steps) |
| [document-sources](rules.md#architecturedocument-sources) | Key Files declares `../outside.txt` | Declare `src/features/run/models/run_model.gd` with its purpose |
| [document-reference](rules.md#architecturedocument-reference) | Markdown link `[Guide](missing.md)` or miscased path | Link to an existing, exact-case file, heading, or active asset |
| [document-stale](rules.md#architecturedocument-stale) | `run_model.gd` changed; its guide still carries the old `sources_hash` | Review sources/prose, then `godot-llm-lint docs review …/run_guide.md --reviewed 2026-11-10` |
| [document-size](rules.md#architecturedocument-size) | A 900-line, 9,000-word guide | Split focused `*_guide.md` / `*_reference.md` topics; each ≤150 lines / 1,500 words by default |

## Duplication, accessibility, and suppressions

| Rule(s) | Before | After |
| --- | --- | --- |
| [duplicates/exact](rules.md#duplicatesexact), [duplicates/renamed](rules.md#duplicatesrenamed) | Two 20-line / 200-token damage bodies, pasted verbatim or with only identifiers renamed | Extract `_apply_damage(target, amount)`; both callers reuse it |
| [duplicates/similar](rules.md#duplicatessimilar) | Large `apply_burn()` / `apply_poison()` bodies with nearly identical AST structure | Review behavior; extract common steps into `_apply_status()` and retain distinct conditions |
| [accessibility/min-contrast](rules.md#accessibilitymin-contrast) **opt-in** | `button` pairs `#fffdf2` text on `#dfba3b` fill (`1.83:1 < 4.5:1`) | Use dark `#162039` text on `#dfba3b` (`8.94:1 >= 4.5:1`) |
| [accessibility/min-font-size](rules.md#accessibilitymin-font-size) **opt-in** | `caption.add_theme_font_size_override("font_size", 16)` with `minSize = 22` | Use a readable size constant `>= 22`, e.g. `const _BODY_FONT_SIZE: int = 24` |
| [accessibility/min-touch-target](rules.md#accessibilitymin-touch-target) **opt-in** | `icon_button.custom_minimum_size = Vector2(32, 32)` with `minSize = 48` | Size interactive controls to at least `Vector2(48, 48)` |
| [accessibility/focus-indicator](rules.md#accessibilityfocus-indicator) **opt-in** | `btn.add_theme_stylebox_override("focus", StyleBoxEmpty.new())` | Provide a visible `StyleBoxFlat` focus ring matching configured border width and color |
| [comment-suppression](rules.md#architecturecomment-suppression) | `# llm-lint-ignore *`<br>`@export var id: String = "external"` | With the ID-type rule enabled:<br>`# llm-lint-ignore architecture/resource-id-type: External schema requires String.`<br>`@export var id: String = "external"` |
| [native-suppression](rules.md#architecturenative-suppression) | `# gdstyle:ignore-file` hides the entire script | Inside a spawn loop:<br>`# reason: Each spawn needs its own node.`<br>`var enemy: Node = Node.new() # gdstyle:ignore=quality/allocation-in-loop` |
| [exception-stale](rules.md#architectureexception-stale) | `[[exceptions]]` still exempts a corrected `architecture/class-name` violation | Remove that exact unused exception |

## UI design system and buttons

All `ui/*` rules are **opt-in** and ship with built-in defaults (see [UI design system and button standards](usage.md#ui-design-system-and-button-standards)).

| Rule(s) | Before | After |
| --- | --- | --- |
| [ui/button-size](rules.md#uibutton-size) **opt-in** | `custom_minimum_size = Vector2(160, 32)` | `custom_minimum_size = Vector2(160, 56)` (or `Vector2(0, 56)` for responsive width) |
| [ui/button-padding](rules.md#uibutton-padding) **opt-in** | `sb.set_content_margin_all(2)` | `sb.content_margin_left = 16; …` within configured bounds/presets (or `0x0` for icon buttons) |
| [ui/button-margin](rules.md#uibutton-margin) **opt-in** | `add_theme_constant_override("h_separation", 5)` | `add_theme_constant_override("h_separation", 8)` |
| [ui/button-type](rules.md#uibutton-type) **opt-in** | `sb.set_corner_radius_all(24)` (pill) or asymmetric borders | Uniform `2px` border and corner radius `<= 12px` (or a registered custom type) |
| [ui/button-color](rules.md#uibutton-color) **opt-in** | `sb.bg_color = Color("#ff00ff")` | Harmonious OKLCH button color (e.g. `Color("#52e7aa")`) or configured UI neutral |
| [ui/color-palette](rules.md#uicolor-palette) **opt-in** | `const _TEXT_COLOR := Color("#ff11aa")` | Color from `[ui.colors].elements` or `[ui.colors.button_oklch].base_colors` |
| [ui/button-reusable](rules.md#uibutton-reusable) **opt-in** | `var play := Button.new()` with inline style override | `var play := PrimaryButtonNode.new()` or configured factory/reusable `.tscn` |
| [ui/panel-style](rules.md#uipanel-style) **opt-in** | Panel `StyleBoxFlat` with asymmetric border or `corner_radius = 24` | Uniform border width (`0/2/4px`) and corner radius `<= 12px` (or approved helper) |
| [ui/control-containment](rules.md#uicontrol-containment) **opt-in** | Adding a `VBoxContainer` inside a `Button` without syncing `custom_minimum_size` (or mutating layout in `_draw`) | Sync `custom_minimum_size` via `minimum_size_changed` or use an approved card-button component |
| [ui/input-style](rules.md#uiinput-style) **opt-in** | `LineEdit` height `32px` or `StyleBoxEmpty` focus style | Height `48–88px` (step `4`), uniform border, radius `<= 12px`, and visible focus style |
| [ui/slider-style](rules.md#uislider-style) **opt-in** | `HSlider` height `24px` without focus style | Height `48–96px` (step `4`), radius `<= 12px`, and visible focus style |
| [ui/separator-style](rules.md#uiseparator-style) **opt-in** | Unstyled `HSeparator` or `2px` `ColorRect` hairline | Styled `HSeparator`/`VSeparator` with allowed thickness (`1–2px`) |
| [ui/scrollbar-style](rules.md#uiscrollbar-style) **opt-in** | Inline `ScrollBar` override or `ScrollContainer` missing `follow_focus = true` | Centralize scrollbar styles in theme files (`8–24px`, radius `<= 8px`) and enable `follow_focus` |
| [ui/progress-style](rules.md#uiprogress-style) **opt-in** | `ProgressBar` with asymmetric border or `corner_radius = 20` | Uniform border, radius `<= 12px`, and configured heights/components |
| [ui/badge-style](rules.md#uibadge-style) **opt-in** | Badge label with `autowrap_mode != AUTOWRAP_OFF` or pill radius `24` | Single-line label, uniform border, and corner radius `<= 12px` |
| [ui/toggle-reusable](rules.md#uitoggle-reusable) **opt-in** | Raw `CheckButton.new()` / `CheckBox.new()` / `TabBar.new()` | Instantiate a configured reusable toggle or tab component |
| [ui/font-scale](rules.md#uifont-scale) **opt-in** | `add_theme_font_size_override("font_size", 27)` off scale | Pick a configured typography token (`24..48` step `4`) or hero size `>= 56` |

## Naming and syntax

| Rule(s) | Before | After |
| --- | --- | --- |
| [naming/class-name-pascal-case](rules.md#gdstylenamingclass-name-pascal-case) | `class_name enemy_boss` | `class_name EnemyBoss` |
| [naming/file-name-snake-case](rules.md#gdstylenamingfile-name-snake-case) | `BossAI.gd` | `boss_ai.gd` |
| [naming/function-name-snake-case](rules.md#gdstylenamingfunction-name-snake-case) | `func SpawnENEMY() -> void:` | `func spawn_enemy() -> void:` |
| [naming/variable-name-snake-case](rules.md#gdstylenamingvariable-name-snake-case) | `var MaxHP: int = 999` | `var max_hp: int = 999` |
| [naming/constant-name-screaming-case](rules.md#gdstylenamingconstant-name-screaming-case) | `const maxHP: int = 999` | `const MAX_HP: int = 999` |
| [naming/enum-name-pascal-case](rules.md#gdstylenamingenum-name-pascal-case), [naming/enum-member-screaming-case](rules.md#gdstylenamingenum-member-screaming-case) | `enum gameState { idle, running }` | `enum GameState { IDLE, RUNNING }` |
| [naming/signal-name-snake-case](rules.md#gdstylenamingsignal-name-snake-case), [naming/signal-past-tense](rules.md#gdstylenamingsignal-past-tense) | `signal Player_die` | `signal player_died` |
| [naming/private-underscore-prefix](rules.md#gdstylenamingprivate-underscore-prefix) | `@export var _speed: float = 20.0` | `@export var speed: float = 20.0` |
| [naming/node-name-pascal-case](rules.md#gdstylenamingnode-name-pascal-case) | `$world/bad_guy` | Rename scene nodes and reference: `$World/BadGuy` |
| [order/class-member-order](rules.md#gdstyleorderclass-member-order) | `func _ready()` appears before `signal died` | Declare `signal died` before the methods |
| [architecture/syntax](rules.md#architecturesyntax), [syntax/lex-error](rules.md#gdstylesyntaxlex-error) | `var title: String = "boss` (unterminated string) | `var title: String = "boss"` |
| [syntax/reserved-identifier](rules.md#gdstylesyntaxreserved-identifier) | `var namespace: int = 1` | `var namespace_id: int = 1` |

## Code quality

Numeric limits are configurable. Large bodies below are summarized rather than printed in full.

| Rule(s) | Before | After |
| --- | --- | --- |
| [quality/type-hint](rules.md#gdstylequalitytype-hint) | `var hp = 100`; `func damage(enemy):` | `var hp: int = 100`; `func damage(enemy: EnemyNode) -> void:` |
| [quality/allocation-in-loop](rules.md#gdstylequalityallocation-in-loop) | `RegEx.new()` on every loop iteration | Create `var regex: RegEx = RegEx.new()` before the loop; reuse it |
| [quality/await-in-loop](rules.md#gdstylequalityawait-in-loop) | `await _animate(enemy)` inside every loop iteration | Start animations together; `await animations_finished` outside the loop |
| [quality/process-get-node](rules.md#gdstylequalityprocess-get-node) | `$HUD/Score.text = str(score)` inside `_process()` | Cache `@onready var _score_label: Label = $HUD/Score`; update `_score_label.text` |
| [quality/duplicate-dict-key](rules.md#gdstylequalityduplicate-dict-key) | `{ "hp": 100, "hp": 0 }` | `{ "hp": 100, "shield": 0 }` |
| [quality/duplicated-load](rules.md#gdstylequalityduplicated-load) | Two `preload("res://…/enemy_scene.tscn")` calls in one script | One `const ENEMY_SCENE = preload("res://…/enemy_scene.tscn")`; reuse it |
| [quality/no-self-assign](rules.md#gdstylequalityno-self-assign) | `hp = hp` | Remove the no-op assignment |
| [quality/self-comparison](rules.md#gdstylequalityself-comparison) | `if hp == hp:` | Compare the intended values: `if hp == max_hp:` |
| [quality/unnecessary-pass](rules.md#gdstylequalityunnecessary-pass) | `hp -= 1`<br>`pass` | `hp -= 1` |
| [quality/unreachable-code](rules.md#gdstylequalityunreachable-code) | `return hp`<br>`save_run()` | `save_run()`<br>`return hp` |
| [quality/no-else-return](rules.md#gdstylequalityno-else-return) | `if dead:↵⇥return 0↵else:↵⇥return hp` | `if dead:↵⇥return 0↵return hp` |
| [quality/empty-function](rules.md#gdstylequalityempty-function) **opt-in** | `func save_run() -> void:↵⇥pass` | Implement `save_run()` or remove the unused stub |
| [quality/no-debug-print](rules.md#gdstylequalityno-debug-print) **opt-in** | `print_debug("HERE!!!", player, enemies)` left in production | Remove the debugging call |
| [quality/max-parameters](rules.md#gdstylequalitymax-parameters) | `func spawn(x, y, hp, speed, damage, armor, tier, color):` (8 parameters; default limit: 5) | `func spawn(spec: SpawnModel) -> void:` |
| [quality/max-function-length](rules.md#gdstylequalitymax-function-length) | `tick()`: 500 lines (default limit: 200) | Extract focused `_move()`, `_target()`, `_attack()` helpers, each below the limit |
| [quality/max-file-length](rules.md#gdstylequalitymax-file-length) | `everything_node.gd`: 10,000 lines (default limit: 2,000) | Split into `player_node.gd`, `combat_service.gd` and other focused scripts below the limit |
| [quality/max-nesting-depth](rules.md#gdstylequalitymax-nesting-depth) | 20 nested `if` / `for` blocks in one function | Guard clauses and extracted helpers; at most 2 nested blocks here |
| [quality/max-branches](rules.md#gdstylequalitymax-branches) | `handle_action()`: 200 `if` / `elif` branches | Dispatch through `_handlers[action].call()` or focused handlers |
| [quality/max-returns](rules.md#gdstylequalitymax-returns) | `calculate_damage()`: 200 return statements | Separate calculation steps; one final `return damage` |
| [quality/max-local-variables](rules.md#gdstylequalitymax-local-variables) | `simulate()`: 200 locals for unrelated tasks | Extract focused functions, each using only a few locals |
| [quality/max-class-variables](rules.md#gdstylequalitymax-class-variables) | `GodNode`: 200 member variables | Move distinct state into focused `RunModel`, `InventoryModel`, etc. |
| [quality/max-public-methods](rules.md#gdstylequalitymax-public-methods) | `GodService` exposes 200 public methods | Split services by responsibility; keep file-local helpers private |
| [quality/max-inner-classes](rules.md#gdstylequalitymax-inner-classes) | `everything.gd` nests 200 unrelated classes | Extract `*_model.gd` files; retain only closely related inner classes |

## Formatting

`formatting/check` verifies the pinned formatter's output; individual `format/*` rules report specific issues. These examples use the default tab indentation.

| Rule(s) | Before | After |
| --- | --- | --- |
| [formatting/check](rules.md#formattingcheck) | `var hp:int=100` | `var hp: int = 100` |
| [format/boolean-operators](rules.md#gdstyleformatboolean-operators) | `if !dead && armed:` | `if not dead and armed:` |
| [format/operator-spacing](rules.md#gdstyleformatoperator-spacing) | `hp=hp+damage*2` | `hp = hp + damage * 2` |
| [format/brace-spacing](rules.md#gdstyleformatbrace-spacing) | `{"hp": 100}` | `{ "hp": 100 }` |
| [format/call-paren-spacing](rules.md#gdstyleformatcall-paren-spacing) | `spawn (enemy)` | `spawn(enemy)` |
| [format/colon-spacing](rules.md#gdstyleformatcolon-spacing) | `var hp :int = 100` | `var hp: int = 100` |
| [format/comma-spacing](rules.md#gdstyleformatcomma-spacing) | `Vector2(1 ,2)` | `Vector2(1, 2)` |
| [format/comment-spacing](rules.md#gdstyleformatcomment-spacing) | `#0 means inactive.` | `# 0 means inactive.` |
| [format/double-quotes](rules.md#gdstyleformatdouble-quotes) | `var title: String = 'Boss'` | `var title: String = "Boss"` |
| [format/enum-one-per-line](rules.md#gdstyleformatenum-one-per-line) | `enum State { IDLE, RUNNING }` | `enum State {↵⇥IDLE,↵⇥RUNNING,↵}` |
| [format/extra-spacing](rules.md#gdstyleformatextra-spacing) | `print( value )` | `print(value)` |
| [format/number-literals](rules.md#gdstyleformatnumber-literals) | `0xFF` | `0xff` |
| [format/float-literal-zeros](rules.md#gdstyleformatfloat-literal-zeros) | `var weight: float = 1.` | `var weight: float = 1.0` |
| [format/large-number-underscores](rules.md#gdstyleformatlarge-number-underscores) | `var gold: int = 10000000` | `var gold: int = 10_000_000` |
| [format/one-statement-per-line](rules.md#gdstyleformatone-statement-per-line) | `move(); attack(); save()` | `move()↵attack()↵save()` |
| [format/no-unnecessary-parens](rules.md#gdstyleformatno-unnecessary-parens) | `if (alive):` | `if alive:` |
| [format/no-tabs-as-spaces](rules.md#gdstyleformatno-tabs-as-spaces) | Four-space function-body indents with `use_tabs = true` | Tab indents |
| [format/blank-lines](rules.md#gdstyleformatblank-lines) | Five blank lines between top-level methods | Two blank lines |
| [format/max-line-length](rules.md#gdstyleformatmax-line-length) | One 400-character `spawn(...)` line (default limit: 100) | Parenthesized multiline call, each line ≤100 characters |
| [format/trailing-comma](rules.md#gdstyleformattrailing-comma) | `[↵⇥1↵]` | `[↵⇥1,↵]` |
| [format/trailing-newline](rules.md#gdstyleformattrailing-newline) | `return hp↵↵` at end of file | `return hp↵` |
| [format/trailing-whitespace](rules.md#gdstyleformattrailing-whitespace) | `return hp···↵` | `return hp↵` |
