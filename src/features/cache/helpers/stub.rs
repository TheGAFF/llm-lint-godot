use tree_sitter::{Node, Tree};

const DIRECT_FONT_APIS: &[&str] = &[
    "font_size",
    "draw_string",
    "draw_multiline_string",
    "draw_char",
];

const DIRECT_UI_APIS: &[&str] = &[
    "Button",
    "BaseButton",
    "CheckButton",
    "CheckBox",
    "TextureButton",
    "OptionButton",
    "LinkButton",
    "MenuButton",
    "StyleBox",
    "custom_minimum_size",
    "content_margin",
    "expand_margin",
    "border_width",
    "corner_radius",
    "corner_detail",
    "theme_stylebox",
    "theme_color",
    "theme_constant",
    "set_stylebox",
    "set_color",
    "set_constant",
    "Color(",
    "Color8(",
    "Color.",
    "bg_color",
    "border_color",
    "h_separation",
    "v_separation",
    "separation",
    "margin_left",
    "margin_right",
    "margin_top",
    "margin_bottom",
    "ColorRect",
    "Panel",
    "PanelContainer",
    "Slider",
    "HSlider",
    "VSlider",
    "ScrollBar",
    "HScrollBar",
    "VScrollBar",
    "ScrollContainer",
    "Separator",
    "HSeparator",
    "VSeparator",
    "LineEdit",
    "TextEdit",
    "SpinBox",
    "ProgressBar",
    "TextureProgressBar",
    "TabBar",
    "TabContainer",
    "MarginContainer",
    "VBoxContainer",
    "HBoxContainer",
    "CenterContainer",
    "GridContainer",
    "StyleBoxLine",
    "StyleBoxEmpty",
    "autowrap_mode",
    "thickness",
    "focus_mode",
    "follow_focus",
    "caret_color",
    "get_combined_minimum_size",
    "minimum_size_changed",
    "shadow_size",
    "shadow_offset",
    "font_size",
    "draw_string",
    "draw_multiline_string",
    "draw_char",
    "Label",
    "RichTextLabel",
    "LabelSettings",
    "font_color",
    "default_color",
    "style_cel",
    "style_toggle_cel",
    "create_cel",
    "create_toggle",
    "create_shard",
    "style_button",
];

pub(crate) fn declaration_stub(text: &str, tree: &Tree) -> String {
    let root = tree.root_node();
    if root.has_error() {
        return text.to_owned();
    }
    let mut ranges = Vec::new();
    collect_function_bodies(root, text, &mut ranges);
    if ranges.is_empty() {
        return text.to_owned();
    }
    ranges.sort_by_key(|&(start, _)| start);
    let mut output = String::with_capacity(text.len() / 3 + 64);
    let mut cursor = 0;
    for (start, end) in ranges {
        if start < cursor || end > text.len() || start >= end {
            continue;
        }
        output.push_str(&text[cursor..start]);
        output.push_str("pass");
        let newlines = text[start..end]
            .bytes()
            .filter(|&byte| byte == b'\n')
            .count();
        for _ in 0..newlines {
            output.push('\n');
        }
        cursor = end;
    }
    output.push_str(&text[cursor..]);
    output
}

fn collect_function_bodies(node: Node<'_>, text: &str, ranges: &mut Vec<(usize, usize)>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "function_definition" {
            push_function_body(child, text, ranges);
        } else if child.kind() == "class_definition"
            && let Some(body) = child.child_by_field_name("body")
        {
            collect_function_bodies(body, text, ranges);
        }
    }
}

fn push_function_body(node: Node<'_>, text: &str, ranges: &mut Vec<(usize, usize)>) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let start = body.start_byte();
    let end = body.end_byte();
    if let Some(offset) = text
        .get(start..end)
        .and_then(|slice| slice.find(|ch: char| !ch.is_whitespace()))
    {
        ranges.push((start + offset, end));
    }
}

pub(crate) fn has_ui_api(text: &str) -> bool {
    DIRECT_UI_APIS.iter().any(|api| text.contains(api))
}

pub(crate) fn font_call_metadata(text: &str, tree: &Tree) -> (bool, Vec<String>) {
    let has_direct = DIRECT_FONT_APIS.iter().any(|api| text.contains(api));
    let mut methods = std::collections::BTreeSet::new();
    collect_parameterized_calls(tree.root_node(), text, false, &mut methods);
    (has_direct, methods.into_iter().collect())
}

fn collect_parameterized_calls(
    node: Node<'_>,
    text: &str,
    in_param_fn: bool,
    methods: &mut std::collections::BTreeSet<String>,
) {
    let next_in_fn = if node.kind() == "function_definition" {
        node.child_by_field_name("parameters")
            .is_some_and(|params| params.named_child_count() > 0)
    } else {
        in_param_fn
    };
    if next_in_fn
        && matches!(node.kind(), "call" | "attribute_call")
        && let Some(callee) = node.named_child(0)
        && let Some(slice) = text.get(callee.byte_range())
    {
        let name = slice.trim();
        if !name.is_empty() {
            methods.insert(name.to_owned());
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_parameterized_calls(child, text, next_in_fn, methods);
    }
}
