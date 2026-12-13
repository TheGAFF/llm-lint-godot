use super::models::GitTargetMode;
use crate::{
    features::{
        architecture::helpers::PRUNED_NAMES,
        configuration::{
            helpers::{inside, native::system_tool},
            models::Project,
        },
    },
    shared::models::Outcome,
};
use std::{collections::BTreeSet, path::Path, process::Command};

pub(super) fn resolve_targets(
    project: &Project,
    explicit_args: &[String],
    mode: &GitTargetMode,
) -> Outcome<Option<Vec<String>>> {
    let Some(mut git_paths) = resolve_git_targets(project, mode)? else {
        return Ok(Some(explicit_args.to_vec()));
    };
    if git_paths.is_empty() && explicit_args.is_empty() {
        return Ok(None);
    }
    git_paths.extend(explicit_args.iter().cloned());
    Ok(Some(git_paths))
}

fn resolve_git_targets(project: &Project, mode: &GitTargetMode) -> Outcome<Option<Vec<String>>> {
    match mode {
        GitTargetMode::None => Ok(None),
        GitTargetMode::Changed => Ok(Some(collect_changed(project)?)),
        GitTargetMode::Since(reference) => Ok(Some(collect_since(project, reference)?)),
    }
}

fn collect_changed(project: &Project) -> Outcome<Vec<String>> {
    let prefix = git_prefix(&project.root)?;
    let raw = git_output(
        &project.root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )
    .map_err(|error| format!("--changed requires a Git repository: {error}"))?;
    let paths = parse_porcelain_z(&raw);
    Ok(normalize_targets(project, &prefix, paths))
}

fn collect_since(project: &Project, reference: &str) -> Outcome<Vec<String>> {
    let prefix = git_prefix(&project.root)?;
    let spec = format!("{reference}^{{commit}}");
    let commit = git_output(
        &project.root,
        &["rev-parse", "--verify", "--end-of-options", &spec],
    )
    .map_err(|error| format!("Invalid --since {reference:?}: {error}"))?;
    let commit = String::from_utf8(commit)?
        .trim_end_matches(['\n', '\r'])
        .to_owned();
    let diff = git_output(&project.root, &["diff", "--name-status", "-z", &commit])?;
    let untracked = git_output(
        &project.root,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?;
    let mut paths = parse_diff_name_status_z(&diff);
    paths.extend(parse_nul_list(&untracked));
    Ok(normalize_targets(project, &prefix, paths))
}

fn git_prefix(root: &Path) -> Outcome<String> {
    let out = git_output(root, &["rev-parse", "--show-prefix"])
        .map_err(|error| format!("Git target resolution requires a Git repository: {error}"))?;
    Ok(String::from_utf8(out)?
        .trim_end_matches(['\n', '\r'])
        .to_owned())
}

fn git_output(root: &Path, args: &[&str]) -> Outcome<Vec<u8>> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let result = Command::new(system_tool(name)?)
        .current_dir(root)
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(args)
        .output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .trim()
            .to_owned()
            .into());
    }
    Ok(result.stdout)
}

fn parse_porcelain_z(raw: &[u8]) -> Vec<String> {
    let mut entries = raw.split(|byte| *byte == 0);
    let mut paths = Vec::new();
    while let Some(record) = entries.next() {
        if record.len() < 4 {
            continue;
        }
        let status = &record[..2];
        if let Ok(path) = std::str::from_utf8(&record[3..]) {
            paths.push(path.to_owned());
        }
        if (status.contains(&b'R') || status.contains(&b'C'))
            && let Some(original) = entries.next()
            && let Ok(path) = std::str::from_utf8(original)
        {
            paths.push(path.to_owned());
        }
    }
    paths
}

fn parse_diff_name_status_z(raw: &[u8]) -> Vec<String> {
    let mut entries = raw.split(|byte| *byte == 0);
    let mut paths = Vec::new();
    while let Some(status) = entries.next() {
        if status.is_empty() {
            continue;
        }
        let Some(first) = entries.next() else {
            break;
        };
        if let Ok(path) = std::str::from_utf8(first) {
            paths.push(path.to_owned());
        }
        if matches!(status[0], b'R' | b'C')
            && let Some(second) = entries.next()
            && let Ok(path) = std::str::from_utf8(second)
        {
            paths.push(path.to_owned());
        }
    }
    paths
}

fn parse_nul_list(raw: &[u8]) -> Vec<String> {
    raw.split(|byte| *byte == 0)
        .filter(|item| !item.is_empty())
        .filter_map(|item| std::str::from_utf8(item).ok().map(str::to_owned))
        .collect()
}

fn normalize_targets(project: &Project, prefix: &str, raw_paths: Vec<String>) -> Vec<String> {
    let mut resolved = BTreeSet::new();
    for raw in raw_paths {
        let slash = raw.replace('\\', "/");
        let Some(relative) = slash.strip_prefix(prefix) else {
            continue;
        };
        let relative = relative.trim_end_matches('/');
        if relative.is_empty() || is_ignored(project, relative) {
            continue;
        }
        let target = existing_or_parent(&project.root, relative);
        resolved.insert(target);
    }
    collapse_ancestors(resolved)
}

fn is_ignored(project: &Project, path: &str) -> bool {
    path.split('/')
        .any(|part| PRUNED_NAMES.contains(&part) || part == ".llm-lint")
        || project
            .settings
            .excluded
            .iter()
            .any(|entry| entry.skip_discovery && inside(path, &entry.path))
}

fn existing_or_parent(root: &Path, relative: &str) -> String {
    let mut candidate = Path::new(relative);
    loop {
        if candidate.as_os_str().is_empty() {
            return ".".into();
        }
        if root.join(candidate).exists() {
            return candidate.to_string_lossy().replace('\\', "/");
        }
        candidate = candidate.parent().unwrap_or_else(|| Path::new(""));
    }
}

fn collapse_ancestors(paths: BTreeSet<String>) -> Vec<String> {
    if paths.contains(".") {
        return vec![".".into()];
    }
    let mut collapsed: Vec<String> = Vec::new();
    for path in paths {
        if collapsed.iter().any(|ancestor| inside(&path, ancestor)) {
            continue;
        }
        collapsed.push(path);
    }
    collapsed
}
