use super::{batches, formatting};
use crate::{
    features::{
        cache::{
            helpers::policy::sha256_hex,
            models::{CacheSession, CachedNativeFinding, CachedNativeRow},
        },
        configuration::{
            helpers::native::{self, NativeOverride},
            models::Project,
            rules,
        },
        execution::models::NativeFinding,
    },
    shared::models::Outcome,
};
use std::{
    collections::BTreeMap,
    fs,
    process::{Command, Output},
};

pub fn native_checks(project: &Project, paths: &[String], formatting: bool) -> Outcome<i32> {
    native_checks_with(project, paths, formatting, None, None, &mut |_| {})
}

pub(crate) fn native_checks_with(
    project: &Project,
    paths: &[String],
    formatting: bool,
    selected: Option<&NativeOverride>,
    cache: Option<&mut CacheSession>,
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let (binary, binary_sha) = resolve_binary(project, selected)?;
    if paths.is_empty() {
        return Ok(0);
    }
    let Some(session) = cache else {
        return run_uncached(project, &binary, paths, formatting, observe);
    };
    let Ok(toml_bytes) = fs::read(project.root.join("gdstyle.toml")) else {
        return run_uncached(project, &binary, paths, formatting, observe);
    };
    let mut key_material = binary_sha.into_bytes();
    key_material.push(b':');
    key_material.extend_from_slice(&toml_bytes);
    let tool_key = sha256_hex(&key_material);
    run_cached(
        project, &binary, paths, formatting, &tool_key, session, observe,
    )
}

fn resolve_binary(
    project: &Project,
    selected: Option<&NativeOverride>,
) -> Outcome<(std::path::PathBuf, String)> {
    if let Some(selected) = selected {
        let path = selected.verified_path(&project.root)?;
        let sha = sha256_hex(&fs::read(&path)?);
        return Ok((path, sha));
    }
    let tool = project
        .settings
        .gdstyle
        .as_ref()
        .ok_or("Run godot-llm-lint init to configure the pinned gdstyle")?;
    let release = native::release_for_host()?;
    if !tool.auto && !tool.sha256.eq_ignore_ascii_case(&release.executable_sha256) {
        return Err("Project configuration cannot authorize custom gdstyle executables; supply --gdstyle-executable and --gdstyle-sha256".into());
    }
    let binary = native::cache_path(&project.root, release)?;
    native::verify(&binary, &release.executable_sha256).map_err(|error| {
        format!("Run godot-llm-lint init to provision the pinned gdstyle: {error}")
    })?;
    Ok((binary, release.executable_sha256.to_ascii_lowercase()))
}

fn run_uncached(
    project: &Project,
    binary: &std::path::Path,
    paths: &[String],
    formatting: bool,
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let mut status = batches::run(binary, paths, |batch| {
        invoke(project, binary, batch, observe)
    })?;
    if formatting {
        status = status.max(formatting_checks(project, binary, paths, observe)?);
    }
    Ok(status)
}

fn run_cached(
    project: &Project,
    binary: &std::path::Path,
    paths: &[String],
    formatting: bool,
    tool_key: &str,
    session: &mut CacheSession,
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let mut lint_misses = Vec::new();
    let mut fmt_misses = Vec::new();
    let mut file_shas = BTreeMap::new();
    for path in paths {
        let sha = if let Some(row) = session.files.get(path) {
            row.sha256.clone()
        } else if let Ok(bytes) = fs::read(project.root.join(path)) {
            sha256_hex(&bytes)
        } else {
            lint_misses.push(path.clone());
            if formatting {
                fmt_misses.push(path.clone());
            }
            continue;
        };
        let cached = session
            .native_checks
            .get(path)
            .filter(|entry| entry.sha256 == sha && entry.tool_key == tool_key);
        match cached {
            Some(entry) => {
                session.stats.native_hits += 1;
                if formatting && entry.formatting_dirty.is_none() {
                    fmt_misses.push(path.clone());
                }
            }
            None => {
                session.stats.native_misses += 1;
                lint_misses.push(path.clone());
                if formatting {
                    fmt_misses.push(path.clone());
                }
            }
        }
        file_shas.insert(path.clone(), sha);
    }
    if !lint_misses.is_empty() {
        let mut recorded: BTreeMap<String, Vec<CachedNativeFinding>> = lint_misses
            .iter()
            .map(|path| (path.clone(), Vec::new()))
            .collect();
        batches::run(binary, &lint_misses, |batch| {
            invoke(project, binary, batch, &mut |finding| {
                recorded
                    .entry(finding.path.to_owned())
                    .or_default()
                    .push(CachedNativeFinding {
                        rule: finding.rule.to_owned(),
                        level: finding.level.to_owned(),
                        line: finding.line,
                        column: finding.column,
                        message: finding.message.map(str::to_owned),
                    });
            })
        })?;
        for (path, findings) in recorded {
            if let Some(sha) = file_shas.get(&path) {
                let row = CachedNativeRow {
                    sha256: sha.clone(),
                    tool_key: tool_key.to_owned(),
                    findings,
                    formatting_dirty: None,
                };
                session.native_checks.insert(path.clone(), row.clone());
                session.native_upserts.insert(path, row);
            }
        }
    }
    if formatting && !fmt_misses.is_empty() {
        let mut dirty_paths = std::collections::BTreeSet::new();
        formatting_checks(project, binary, &fmt_misses, &mut |finding| {
            dirty_paths.insert(finding.path.to_owned());
        })?;
        for path in fmt_misses {
            if let Some(entry) = session.native_checks.get_mut(&path) {
                entry.formatting_dirty = Some(dirty_paths.contains(&path));
                session.native_upserts.insert(path, entry.clone());
            }
        }
    }
    emit_cached_native(project, paths, formatting, session, observe)
}

fn emit_cached_native(
    project: &Project,
    paths: &[String],
    formatting: bool,
    session: &CacheSession,
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let mut status = 0;
    for path in paths {
        let Some(entry) = session.native_checks.get(path) else {
            continue;
        };
        for item in &entry.findings {
            let definition = rules::lookup(&item.rule)?
                .ok_or_else(|| format!("Unknown native rule: {}", item.rule))?;
            let level = rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                &item.rule,
                path,
                &definition.default,
            );
            if level == "off" {
                continue;
            }
            if level == "error" {
                status = 1;
            }
            observe(NativeFinding {
                rule: &item.rule,
                level,
                path,
                line: item.line,
                column: item.column,
                message: item.message.as_deref(),
            });
        }
    }
    if formatting {
        for path in paths {
            let Some(entry) = session.native_checks.get(path) else {
                continue;
            };
            if entry.formatting_dirty != Some(true) {
                continue;
            }
            let level = rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                "formatting/check",
                path,
                "error",
            );
            if level == "off" {
                continue;
            }
            if level == "error" {
                status = 1;
            }
            observe(NativeFinding {
                rule: "formatting/check",
                level,
                path,
                line: None,
                column: None,
                message: None,
            });
        }
    }
    Ok(status)
}

fn invoke(
    project: &Project,
    binary: &std::path::Path,
    paths: &[String],
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let result = command_output(project, binary, paths, false)?;
    lint_result(project, &result, observe)
}

fn command_output(
    project: &Project,
    binary: &std::path::Path,
    paths: &[String],
    formatting: bool,
) -> Outcome<Output> {
    let mut command = Command::new(binary);
    command.current_dir(&project.root);
    command.arg(if formatting { "fmt" } else { "check" });
    command.args(["--config", "gdstyle.toml", "--no-color"]);
    if formatting {
        command.arg("--check");
    } else {
        command.args(["--format", "json"]);
    }
    command.arg("--").args(paths);
    Ok(command.output()?)
}

fn lint_result(
    project: &Project,
    result: &Output,
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    if !matches!(result.status.code(), Some(0 | 1)) {
        return Err(format!(
            "gdstyle tool failure: {}",
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout)?;
    let mut errors = 0;
    for diagnostic in diagnostics {
        let id = format!(
            "gdstyle/{}",
            diagnostic["rule"].as_str().ok_or("Missing native rule")?
        );
        let definition = rules::lookup(&id)?.ok_or_else(|| format!("Unknown native rule: {id}"))?;
        let file = diagnostic["file"]
            .as_str()
            .ok_or("Missing native diagnostic path")?;
        let path = std::path::Path::new(file);
        let filename = path
            .strip_prefix(&project.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let level = rules::level(
            &project.settings.rules,
            &project.settings.overrides,
            &id,
            &filename,
            &definition.default,
        );
        if level == "off" {
            continue;
        }
        if level == "error" {
            errors += 1;
        }
        let message = diagnostic["message"]
            .as_str()
            .unwrap_or("Native diagnostic");
        observe(NativeFinding {
            rule: &id,
            level,
            path: &filename,
            line: diagnostic["span"]["line"].as_i64(),
            column: diagnostic["span"]["column"].as_i64(),
            message: Some(message),
        });
    }
    Ok(i32::from(errors > 0))
}

fn formatting_checks(
    project: &Project,
    binary: &std::path::Path,
    paths: &[String],
    observe: &mut dyn FnMut(NativeFinding<'_>),
) -> Outcome<i32> {
    let active = paths
        .iter()
        .filter(|path| {
            rules::level(
                &project.settings.rules,
                &project.settings.overrides,
                "formatting/check",
                path,
                "error",
            ) != "off"
        })
        .cloned()
        .collect::<Vec<_>>();
    let changed = formatting::changed_paths(
        &project.root,
        binary,
        &active,
        |batch| command_output(project, binary, batch, true),
        |_| {},
    )?;
    let mut status = 0;
    for path in &changed {
        let level = rules::level(
            &project.settings.rules,
            &project.settings.overrides,
            "formatting/check",
            path,
            "error",
        );
        observe(NativeFinding {
            rule: "formatting/check",
            level,
            path,
            line: None,
            column: None,
            message: None,
        });
        if level == "error" {
            status = 1;
        }
    }
    Ok(status)
}
