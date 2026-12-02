use super::super::{children, text};
use tree_sitter::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Shape {
    Unknown,
    Other,
    UntypedDictionary,
    TypedDictionary,
    DictionaryArray,
}

impl Shape {
    pub(in super::super) fn is_violation(self) -> bool {
        matches!(self, Self::UntypedDictionary | Self::DictionaryArray)
    }

    fn is_dictionary_or_array(self) -> bool {
        self.is_violation() || self == Self::TypedDictionary
    }

    fn alternative(self, other: Self) -> Self {
        if self == other || self.is_violation() {
            self
        } else if other.is_violation() {
            other
        } else {
            Self::Unknown
        }
    }
}

pub(in super::super) fn annotation(node: Node<'_>, source: &str) -> Shape {
    match node.kind() {
        "type" => node
            .named_child(0)
            .map_or(Shape::Unknown, |child| annotation(child, source)),
        "identifier" => match text(node, source) {
            "Dictionary" => Shape::UntypedDictionary,
            "Variant" | "Array" => Shape::Unknown,
            _ => Shape::Other,
        },
        "subscript" => generic_annotation(node, source),
        "attribute" => Shape::Other,
        _ => Shape::Unknown,
    }
}

fn generic_annotation(node: Node<'_>, source: &str) -> Shape {
    let Some(name) = node
        .named_child(0)
        .filter(|base| base.kind() == "identifier")
    else {
        return Shape::Unknown;
    };
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return Shape::Unknown;
    };
    let parts: Vec<_> = children(arguments)
        .filter(|part| part.kind() != "comment")
        .collect();
    match (text(name, source), parts.as_slice()) {
        ("Array", [element]) => match annotation(*element, source) {
            Shape::UntypedDictionary | Shape::DictionaryArray => Shape::DictionaryArray,
            Shape::Unknown => Shape::Unknown,
            Shape::Other | Shape::TypedDictionary => Shape::Other,
        },
        ("Dictionary", [key, value]) => {
            if [key, value].into_iter().any(|part| {
                text(*part, source) == "Variant" || annotation(*part, source).is_violation()
            }) {
                Shape::UntypedDictionary
            } else {
                Shape::TypedDictionary
            }
        }
        _ => Shape::Unknown,
    }
}

pub(in super::super) fn initializer<'a>(
    node: Node<'a>,
    source: &str,
    mut resolve: impl FnMut(Node<'a>) -> Shape,
) -> Shape {
    expression(node, source, &mut resolve)
}

fn expression<'a>(
    node: Node<'a>,
    source: &str,
    resolve: &mut impl FnMut(Node<'a>) -> Shape,
) -> Shape {
    match node.kind() {
        "dictionary" => Shape::UntypedDictionary,
        "array" => {
            let has_dictionary = children(node)
                .filter(|child| child.kind() != "comment")
                .any(|child| expression(child, source, resolve).is_dictionary_or_array());
            if has_dictionary {
                Shape::DictionaryArray
            } else {
                Shape::Other
            }
        }
        "parenthesized_expression" => children(node)
            .find(|child| child.kind() != "comment")
            .map_or(Shape::Unknown, |child| expression(child, source, resolve)),
        "conditional_expression" => expression_field(node, "left", source, resolve)
            .alternative(expression_field(node, "right", source, resolve)),
        "binary_operator"
            if node
                .child_by_field_name("op")
                .is_some_and(|op| op.kind() == "as") =>
        {
            let Some(target) = node.child_by_field_name("right") else {
                return Shape::Unknown;
            };
            match annotation(target, source) {
                Shape::Unknown => expression_field(node, "left", source, resolve),
                known => known,
            }
        }
        "call" => constructor_or_call(node, source, resolve),
        "identifier" | "name" | "attribute" | "attribute_call" | "subscript" => resolve(node),
        "string" | "string_name" | "integer" | "float" | "true" | "false" | "null" => Shape::Other,
        _ => Shape::Unknown,
    }
}

fn expression_field<'a>(
    node: Node<'a>,
    field: &str,
    source: &str,
    resolve: &mut impl FnMut(Node<'a>) -> Shape,
) -> Shape {
    node.child_by_field_name(field)
        .map_or(Shape::Unknown, |child| expression(child, source, resolve))
}

fn constructor_or_call<'a>(
    node: Node<'a>,
    source: &str,
    resolve: &mut impl FnMut(Node<'a>) -> Shape,
) -> Shape {
    let callee = node
        .named_child(0)
        .filter(|child| child.kind() == "identifier")
        .map(|child| text(child, source));
    match callee {
        Some("Dictionary") => Shape::UntypedDictionary,
        Some("Array") => node
            .child_by_field_name("arguments")
            .and_then(|arguments| children(arguments).find(|argument| argument.kind() != "comment"))
            .map_or(Shape::Other, |argument| {
                match expression(argument, source, resolve) {
                    Shape::DictionaryArray => Shape::DictionaryArray,
                    _ => Shape::Other,
                }
            }),
        _ => resolve(node),
    }
}
