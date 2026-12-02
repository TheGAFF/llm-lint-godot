use crate::{
    features::configuration::models::Project,
    shared::{
        helpers::{has_role_suffix, issue, normalize_subject},
        models::{Diagnostic, Outcome, Source},
    },
};
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
pub struct ScriptRole {
    pub role: String,
}

#[derive(serde::Deserialize)]
pub struct ScriptCatalog {
    pub extensions: Vec<String>,
    pub roles: Vec<ScriptRole>,
}

const PREFIX_ROLE_HINTS: &[(&str, &str)] = &[
    ("verify_", "verifier"),
    ("smoke_", "verifier"),
    ("test_", "test"),
    ("capture_", "capture"),
    ("build_", "builder"),
    ("prepare_", "builder"),
    ("export_", "builder"),
    ("check_", "checker"),
];

pub fn catalog() -> Outcome<&'static ScriptCatalog> {
    static CATALOG: OnceLock<Result<ScriptCatalog, String>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            serde_json::from_str::<ScriptCatalog>(include_str!(
                "../../../../policy/script-roles.json"
            ))
            .map_err(|error| format!("Invalid script roles catalog: {error}"))
        })
        .as_ref()
        .map_err(|error| error.clone().into())
}

pub(crate) fn is_script(path: &str) -> bool {
    let Some((_, extension)) = path.rsplit('/').next().unwrap_or(path).rsplit_once('.') else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    catalog()
        .map(|roles| roles.extensions.iter().any(|item| item == &extension))
        .unwrap_or(false)
}

pub(crate) fn check(
    project: &Project,
    source: &Source,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<()> {
    let roles = &catalog()?.roles;
    let local = source
        .path
        .strip_prefix(&format!("{}/", source.owner))
        .unwrap_or(&source.path);
    let filename = local.rsplit('/').next().unwrap_or(local);
    let (stem, extension) = filename.rsplit_once('.').unwrap_or((filename, ""));
    let valid_suffix = roles.iter().any(|entry| has_role_suffix(stem, &entry.role));
    let suggested = suggest_filename(stem, &extension.to_ascii_lowercase(), roles);
    let destination = if let Some((directory, _)) = local.rsplit_once('/') {
        format!("{}/{directory}/{suggested}", source.owner)
    } else {
        format!("{}/<subfolder>/{suggested}", source.owner)
    };
    if !local.contains('/') && !super::bundles::enabled(project, source) {
        diagnostics.push(issue(
            &source.path,
            1,
            1,
            "architecture/role-placement",
            "<script>",
            &source.path,
            &destination,
        ));
    }
    if !valid_suffix {
        diagnostics.push(issue(
            &source.path,
            1,
            1,
            "architecture/role-filename",
            "<script>",
            filename,
            &destination,
        ));
    }
    Ok(())
}

fn suggest_filename(stem: &str, extension: &str, roles: &[ScriptRole]) -> String {
    let normalized = normalize_subject(stem);
    if let Some(entry) = roles
        .iter()
        .find(|entry| normalized.ends_with(&format!("_{}", entry.role)))
    {
        let subject = ensure_letter(
            normalized
                .strip_suffix(&format!("_{}", entry.role))
                .unwrap_or(&normalized),
        );
        return format!("{subject}_{}.{extension}", entry.role);
    }
    if let Some(subject) = normalized.strip_suffix("_rigs") {
        let subject = ensure_letter(subject);
        return format!("{subject}_rig.{extension}");
    }
    if let Some(subject) = normalized
        .strip_prefix("apply_")
        .and_then(|rest| rest.strip_suffix("_localization"))
    {
        let subject = ensure_letter(subject);
        return format!("{subject}_localization.{extension}");
    }
    for (prefix, role) in PREFIX_ROLE_HINTS {
        if let Some(subject) = normalized.strip_prefix(prefix) {
            let subject = ensure_letter(subject);
            return format!("{subject}_{role}.{extension}");
        }
    }
    let subject = ensure_letter(&normalized);
    format!("{subject}_<script_type>.{extension}")
}

fn ensure_letter(subject: &str) -> String {
    if subject.chars().any(|ch| ch.is_ascii_lowercase()) {
        subject.to_owned()
    } else {
        format!("custom_{subject}").trim_end_matches('_').to_owned()
    }
}
