use super::models::GitTargetMode;
use crate::{
    features::{
        architecture::helpers::PRUNED_NAMES,
        configuration::{
            helpers::{inside, native::system_tool, safe_path},
            models::Project,
        },
    },
    shared::models::{Outcome, TargetScope},
};
use std::{
    collections::BTreeSet,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn resolve_targets(
    project: &Project,
    explicit_args: &[String],
    mode: &GitTargetMode,
) -> Outcome<Option<TargetScope>> {
    let Some(mut scope) = resolve_git_targets(project, mode)? else {
        return Ok(Some(TargetScope::from_paths(explicit_args)));
    };
    if scope.is_empty() && explicit_args.is_empty() {
        return Ok(None);
    }
    scope.paths.extend(explicit_args.iter().cloned());
    Ok(Some(scope))
}

fn resolve_git_targets(project: &Project, mode: &GitTargetMode) -> Outcome<Option<TargetScope>> {
    match mode {
        GitTargetMode::None => Ok(None),
        GitTargetMode::Changed => Ok(Some(collect_changed(project)?)),
        GitTargetMode::Since(reference) => Ok(Some(collect_since(project, reference)?)),
    }
}

fn collect_changed(project: &Project) -> Outcome<TargetScope> {
    let prefix = git_prefix(&project.root)?;
    let raw = git_output(
        &project.root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )
    .map_err(|error| format!("--changed requires a Git repository: {error}"))?;
    let paths = parse_porcelain_z(&raw);
    Ok(normalize_targets(project, &prefix, paths, &["", "HEAD"]))
}

fn collect_since(project: &Project, reference: &str) -> Outcome<TargetScope> {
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
    Ok(normalize_targets(project, &prefix, paths, &[&commit]))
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

fn normalize_targets(
    project: &Project,
    prefix: &str,
    raw_paths: Vec<String>,
    revisions: &[&str],
) -> TargetScope {
    let mut resolved = BTreeSet::new();
    let mut deleted_paths = BTreeSet::new();
    for raw in raw_paths {
        let slash = raw.replace('\\', "/");
        let Some(relative) = slash.strip_prefix(prefix) else {
            continue;
        };
        let relative = relative.trim_end_matches('/');
        if relative.is_empty() || is_ignored(project, relative) {
            continue;
        }
        if !project.root.join(relative).exists() && safe_path(relative).is_ok() {
            deleted_paths.insert(relative.to_owned());
        }
        let target = existing_or_parent(&project.root, relative);
        resolved.insert(target);
    }
    let deleted_uids = recover_deleted_uids(&project.root, prefix, &deleted_paths, revisions);
    TargetScope {
        paths: collapse_ancestors(resolved),
        deleted_paths,
        deleted_uids,
    }
}

fn recover_deleted_uids(
    root: &Path,
    prefix: &str,
    deleted_paths: &BTreeSet<String>,
    revisions: &[&str],
) -> BTreeSet<String> {
    let mut queries = Vec::new();
    let mut input = String::new();
    for path in deleted_paths {
        if !has_uid_extension(path) {
            continue;
        }
        for revision in revisions {
            input.push_str(revision);
            input.push(':');
            input.push_str(prefix);
            input.push_str(path);
            input.push('\n');
            queries.push(path.as_str());
        }
    }
    if queries.is_empty() {
        return BTreeSet::new();
    }
    let Ok(raw) = git_cat_file_batch(root, input.as_bytes()) else {
        return BTreeSet::new();
    };
    parse_batch_uids(&raw, &queries)
}

fn has_uid_extension(path: &str) -> bool {
    [".uid", ".import", ".tscn", ".tres"]
        .iter()
        .any(|suffix| path.ends_with(suffix))
}

fn git_cat_file_batch(root: &Path, input: &[u8]) -> Outcome<Vec<u8>> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let mut child = Command::new(system_tool(name)?)
        .current_dir(root)
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        drop(stdin.write_all(input));
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err("git cat-file --batch failed".into());
    }
    Ok(output.stdout)
}

fn parse_batch_uids(raw: &[u8], queries: &[&str]) -> BTreeSet<String> {
    let mut uids = BTreeSet::new();
    let mut cursor = 0;
    for path in queries {
        let Some(newline) = raw[cursor..].iter().position(|&byte| byte == b'\n') else {
            break;
        };
        let header = std::str::from_utf8(&raw[cursor..cursor + newline]).unwrap_or("");
        cursor += newline + 1;
        if header.ends_with(" missing") {
            continue;
        }
        let Some(size) = header
            .rsplit_once(' ')
            .and_then(|(_, size)| size.parse::<usize>().ok())
        else {
            break;
        };
        if cursor + size > raw.len() {
            break;
        }
        if let Ok(text) = std::str::from_utf8(&raw[cursor..cursor + size]) {
            extract_blob_uids(path, text, &mut uids);
        }
        cursor = (cursor + size + 1).min(raw.len());
    }
    uids
}

fn extract_blob_uids(path: &str, text: &str, uids: &mut BTreeSet<String>) {
    if path.ends_with(".uid") {
        let trimmed = text.trim();
        if trimmed.starts_with("uid://") {
            uids.insert(trimmed.to_owned());
        }
        return;
    }
    if path.ends_with(".import") {
        for line in text.lines() {
            if let Some(uid) = line
                .trim()
                .strip_prefix("uid=\"")
                .and_then(|tail| tail.strip_suffix('"'))
                .filter(|uid| uid.starts_with("uid://"))
            {
                uids.insert(uid.to_owned());
            }
        }
        return;
    }
    for line in text.lines().filter(|line| line.starts_with("[gd_")) {
        if let Some((_, tail)) = line.split_once("uid=\"")
            && let Some((uid, _)) = tail.split_once('"')
            && uid.starts_with("uid://")
        {
            uids.insert(uid.to_owned());
        }
    }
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
