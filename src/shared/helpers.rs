use super::models::{Diagnostic, Role};
use std::sync::OnceLock;

pub fn registry() -> super::models::Outcome<&'static [Role]> {
    // Build-time parity is checked by the repository's role-catalog generator.
    static ROLES: OnceLock<Result<Vec<Role>, String>> = OnceLock::new();
    ROLES
        .get_or_init(|| {
            serde_json::from_str::<Vec<Role>>(include_str!("../../policy/functional-roles.json"))
                .map_err(|error| format!("Invalid functional roles catalog: {error}"))
        })
        .as_deref()
        .map_err(|error| error.clone().into())
}

pub fn snake_case(name: &str) -> bool {
    !name.is_empty()
        && name.split('_').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        })
}

pub fn has_role_suffix(stem: &str, role: &str) -> bool {
    stem.strip_suffix(role)
        .and_then(|subject| subject.strip_suffix('_'))
        .is_some_and(|subject| {
            snake_case(subject) && subject.chars().any(|ch| ch.is_ascii_lowercase())
        })
}

pub fn normalize_subject(value: &str) -> String {
    let mut output = String::new();
    for ch in value.chars() {
        if ch.is_ascii_uppercase() && !output.is_empty() && !output.ends_with('_') {
            output.push('_');
        }
        if ch.is_ascii_alphanumeric() {
            output.push(ch.to_ascii_lowercase());
        } else if !output.is_empty() && !output.ends_with('_') {
            output.push('_');
        }
    }
    output.trim_matches('_').to_owned()
}

pub fn pascal_case(name: &str) -> String {
    name.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or(String::new(), |first| {
                format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
            })
        })
        .collect()
}

pub fn claimed_role(name: &str, roles: &[Role]) -> String {
    let first = name.split('_').next().unwrap_or("");
    roles
        .iter()
        .find(|role| role.2.split_whitespace().any(|verb| verb == first))
        .map_or_else(|| "helpers".into(), |role| role.1.clone())
}

pub fn issue(
    path: &str,
    line: usize,
    column: usize,
    rule: &str,
    item: &str,
    actual: &str,
    expected: &str,
) -> Diagnostic {
    Diagnostic {
        severity: "error".into(),
        path: path.into(),
        line,
        column,
        rule: rule.into(),
        item: item.into(),
        actual: actual.into(),
        expected: expected.into(),
        document_sources: None,
    }
}
