use super::batches;
use crate::shared::models::Outcome;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Output,
};

pub(super) fn changed_paths(
    root: &Path,
    binary: &Path,
    paths: &[String],
    mut invoke: impl FnMut(&[String]) -> Outcome<Output>,
    mut emit: impl FnMut(&Output),
) -> Outcome<Vec<String>> {
    let mut check = Check {
        root,
        invoke: &mut invoke,
        emit: &mut emit,
        changed: BTreeSet::new(),
    };
    batches::run(binary, paths, |batch| {
        check.batch(batch)?;
        Ok(0)
    })?;
    Ok(paths
        .iter()
        .filter(|path| check.changed.contains(*path))
        .cloned()
        .collect())
}

struct Check<'a, F, E> {
    root: &'a Path,
    invoke: &'a mut F,
    emit: &'a mut E,
    changed: BTreeSet<String>,
}

impl<F, E> Check<'_, F, E>
where
    F: FnMut(&[String]) -> Outcome<Output>,
    E: FnMut(&Output),
{
    fn batch(&mut self, paths: &[String]) -> Outcome<()> {
        let output = (self.invoke)(paths)?;
        match output.status.code() {
            Some(0) => (self.emit)(&output),
            Some(1) => {
                // One requested file is unambiguous even for a trusted custom formatter.
                if paths.len() == 1 {
                    self.changed.insert(paths[0].clone());
                    (self.emit)(&output);
                } else if let Some(changed) = parse_changed(self.root, paths, &output.stdout) {
                    self.changed.extend(changed);
                    (self.emit)(&output);
                } else {
                    // Probe output is suppressed; only accepted batches/leaves are emitted.
                    let middle = paths.len() / 2;
                    self.batch(&paths[..middle])?;
                    self.batch(&paths[middle..])?;
                }
            }
            _ => {
                (self.emit)(&output);
                return Err("gdstyle failed without a lint result".into());
            }
        }
        Ok(())
    }
}

fn parse_changed(root: &Path, paths: &[String], stdout: &[u8]) -> Option<Vec<String>> {
    if paths.iter().any(|path| path.contains(['\r', '\n'])) {
        return None;
    }
    let text = std::str::from_utf8(stdout).ok()?;
    let mut requested = BTreeMap::new();
    for path in paths {
        if requested.insert(normalized(root, path), path).is_some() {
            return None;
        }
    }
    let mut changed = BTreeSet::new();
    let mut count = None;
    for line in text.lines().filter(|line| !line.is_empty()) {
        if let Some(written) = line.strip_prefix("Would reformat: ") {
            if count.is_some() {
                return None;
            }
            let path = requested.get(&normalized(root, written))?;
            if !changed.insert((*path).clone()) {
                return None;
            }
        } else {
            let written = line
                .strip_suffix(" files would be reformatted.")
                .or_else(|| line.strip_suffix(" file would be reformatted."))?;
            if count.replace(written.parse::<usize>().ok()?).is_some() {
                return None;
            }
        }
    }
    (count == Some(changed.len()) && !changed.is_empty()).then(|| changed.into_iter().collect())
}

fn normalized(root: &Path, written: &str) -> String {
    let root = root.to_string_lossy().replace('\\', "/");
    let value = written.replace('\\', "/");
    let value = value.strip_prefix(&format!("{root}/")).unwrap_or(&value);
    value
        .split('/')
        .filter(|part| *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
#[path = "formatting/tests.rs"]
mod tests;
