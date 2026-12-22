mod shapes;

use super::{ClassId, Index, Kind, MemberId, Value, at, children, text};
use crate::shared::models::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

pub(super) use shapes::{Shape, annotation, initializer};

pub(super) const RULE: &str = "architecture/dictionary-contract";
const EXPECTED: &str = "Use a named model for fixed fields or a Dictionary with concrete key and value types for lookups";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Origin(pub(super) ClassId, pub(super) usize, pub(super) usize);

impl Value {
    pub(super) fn shape(self) -> Shape {
        if let Self::Dictionary(shape, _) = self {
            shape
        } else {
            Shape::Unknown
        }
    }

    pub(super) fn with_map_origin(self, origin: Option<Origin>) -> Self {
        match self {
            Self::Dictionary(Shape::TypedDictionary, current) => {
                Self::Dictionary(Shape::TypedDictionary, origin.or(current))
            }
            _ => self,
        }
    }

    pub(super) fn dictionary(shape: Shape, origin: Option<Origin>) -> Option<Self> {
        matches!(
            shape,
            Shape::UntypedDictionary | Shape::TypedDictionary | Shape::DictionaryArray
        )
        .then_some(Self::Dictionary(shape, origin))
    }
}

#[derive(Default)]
pub(super) struct Evidence<'a> {
    pub(super) fields: BTreeMap<MemberId<'a>, Shape>,
    pub(super) returns: BTreeMap<MemberId<'a>, Shape>,
    pub(super) record_maps: BTreeSet<Origin>,
}

pub(super) fn check<'a>(
    index: &Index<'a>,
    external: &BTreeSet<MemberId<'a>>,
    evidence: &Evidence<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (id, class) in index
        .classes
        .iter()
        .enumerate()
        .filter(|(_, class)| class.lint)
    {
        let mut check = Check {
            id,
            index,
            evidence,
            diagnostics,
        };
        for (&name, member) in &class.members {
            match member.kind {
                Kind::Variable | Kind::Constant => {
                    let inferred = evidence.fields.get(&(id, name)).copied();
                    check.slot(name, member.node, member.name, "type", inferred);
                }
                Kind::Method
                    if !name.starts_with('_')
                        || index.engine_callback(id, name)
                        || external.contains(&(id, name)) =>
                {
                    check.parameters(name, member.node);
                    let inferred = evidence.returns.get(&(id, name)).copied();
                    check.slot(
                        &format!("{name}.return"),
                        member.node,
                        member.name,
                        "return_type",
                        inferred,
                    );
                }
                _ => {}
            }
        }
        for signal in children(class.body).filter(|node| node.kind() == "signal_statement") {
            if let Some(name) = signal.child_by_field_name("name") {
                check.parameters(text(name, &class.source.text), signal);
            }
        }
    }
}

struct Check<'a, 'b> {
    id: ClassId,
    index: &'b Index<'a>,
    evidence: &'b Evidence<'a>,
    diagnostics: &'b mut Vec<Diagnostic>,
}

impl Check<'_, '_> {
    fn parameters(&mut self, name: &str, node: Node<'_>) {
        let source = self.index.classes[self.id].source;
        for parameter in node
            .child_by_field_name("parameters")
            .into_iter()
            .flat_map(children)
        {
            let parameter_name = if parameter.kind() == "identifier" {
                Some(parameter)
            } else {
                parameter
                    .named_child(0)
                    .filter(|node| node.kind() == "identifier")
            };
            let Some(key) = parameter_name else { continue };
            let inferred = parameter
                .child_by_field_name("value")
                .map(|value| initializer(value, &source.text, |_| Shape::Unknown));
            self.slot(
                &format!("{name}.{}", text(key, &source.text)),
                parameter,
                key,
                "type",
                inferred,
            );
        }
    }

    fn slot(
        &mut self,
        item: &str,
        node: Node<'_>,
        name: Node<'_>,
        type_field: &str,
        inferred: Option<Shape>,
    ) {
        let source = self.index.classes[self.id].source;
        let declared = node
            .child_by_field_name(type_field)
            .filter(|ty| ty.kind() == "type");
        let shape = declared.map_or(Shape::Unknown, |ty| annotation(ty, &source.text));
        let shape = if shape == Shape::Unknown {
            inferred.unwrap_or(shape)
        } else {
            shape
        };
        let actual = match shape {
            Shape::UntypedDictionary => "Dictionary without concrete key and value types",
            Shape::DictionaryArray => "Collection of untyped dictionaries or dictionary records",
            Shape::TypedDictionary
                if self.evidence.record_maps.contains(&Origin(
                    self.id,
                    name.start_position().row,
                    name.start_position().column,
                )) =>
            {
                "Typed dictionary used as a record through property access"
            }
            _ => return,
        };
        let qualified = self.index.qualified(self.id, item);
        let root = source.class_name.as_deref().unwrap_or("<script>");
        self.diagnostics.push(at(
            source,
            declared.unwrap_or(name),
            RULE,
            &format!("{root}.{qualified}"),
            actual,
            EXPECTED,
        ));
    }
}
