use crate::{
    features::{
        cache::models::{CacheSession, FileStat},
        configuration::models::Project,
    },
    shared::{
        models::Outcome,
        paths::{DOC_REVIEWS_DIRECTORY, is_link},
    },
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) fn policy_fingerprint(project: &Project) -> Outcome<String> {
    let mut settings = serde_json::to_value(&project.settings)?;
    if let Some(native) = settings["gdstyle"].as_object_mut() {
        native.remove("executable");
    }
    Ok(sha256_hex(&serde_json::to_vec(&settings)?))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn compute_global_stub_sig<'a>(
    project: &Project,
    uids: &std::collections::BTreeMap<String, String>,
    autoloads: impl IntoIterator<Item = (&'a str, &'a str)>,
    stubs: impl IntoIterator<Item = (&'a str, Option<&'a str>, &'a str)>,
) -> (String, String) {
    let mut base_hasher = Sha256::new();
    for (uid, target) in uids {
        update_field(&mut base_hasher, uid.as_bytes());
        update_field(&mut base_hasher, target.as_bytes());
    }
    for (name, target) in autoloads {
        update_field(&mut base_hasher, name.as_bytes());
        update_field(&mut base_hasher, target.as_bytes());
    }
    for (path, class_name, stub_hash) in stubs {
        update_field(&mut base_hasher, path.as_bytes());
        update_field(&mut base_hasher, class_name.unwrap_or("").as_bytes());
        update_field(&mut base_hasher, stub_hash.as_bytes());
    }
    let stub_sig = format!("{:x}", base_hasher.clone().finalize());
    let dict_enabled = crate::features::configuration::rules::level(
        &project.settings.rules,
        &project.settings.overrides,
        "architecture/dictionary-contract",
        "",
        "off",
    ) != "off"
        || project.settings.overrides.iter().any(|ov| {
            ov.rules
                .get("architecture/dictionary-contract")
                .is_some_and(|setting| setting.level() != Some("off"))
        });
    base_hasher.update([u8::from(dict_enabled)]);
    let vis_sig = format!("{:x}", base_hasher.finalize());
    (stub_sig, vis_sig)
}

fn update_field(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
    hasher.update(bytes);
}

pub(crate) fn compute_architecture_digest(
    project: &Project,
    files: &BTreeSet<String>,
    empty_directories: &BTreeSet<String>,
    session: &CacheSession,
) -> Option<String> {
    let mut hasher = Sha256::new();
    update_field(&mut hasher, b"godot-llm-lint/arch-snapshot/v3");
    let utc_day = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    hasher.update(utc_day.to_le_bytes());
    for path in files {
        let row = session.files.get(path)?;
        update_field(&mut hasher, path.as_bytes());
        update_field(&mut hasher, row.sha256.as_bytes());
    }
    update_field(&mut hasher, b"--empty-dirs--");
    for dir in empty_directories {
        update_field(&mut hasher, dir.as_bytes());
    }
    update_field(&mut hasher, b"--git-index--");
    if let Ok(meta) = fs::symlink_metadata(project.root.join(".git/index")) {
        let stat = FileStat::from_metadata(&meta);
        hasher.update(stat.size.to_le_bytes());
        hasher.update(stat.mtime_sec.to_le_bytes());
        hasher.update(stat.mtime_nsec.to_le_bytes());
    }
    update_field(&mut hasher, b"--doc-records--");
    hash_doc_records(&project.root.join(DOC_REVIEWS_DIRECTORY), "", &mut hasher);
    Some(format!("{:x}", hasher.finalize()))
}

fn hash_doc_records(dir: &std::path::Path, prefix: &str, hasher: &mut Sha256) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<_> = entries.filter_map(Result::ok).collect();
    sorted.sort_by_key(fs::DirEntry::file_name);
    for entry in sorted {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            hash_doc_records(&path, &rel, hasher);
        } else if meta.is_file() {
            let stat = FileStat::from_metadata(&meta);
            update_field(hasher, rel.as_bytes());
            hasher.update(stat.size.to_le_bytes());
            hasher.update(stat.mtime_sec.to_le_bytes());
            hasher.update(stat.mtime_nsec.to_le_bytes());
        }
    }
}

pub(crate) fn intern_node_kind(kind: &str) -> &'static str {
    static KINDS: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let table = KINDS.get_or_init(|| {
        let language: tree_sitter::Language = tree_sitter_gdscript::LANGUAGE.into();
        let mut map = HashMap::new();
        let count = u16::try_from(language.node_kind_count()).unwrap_or(u16::MAX);
        for id in 0..count {
            if let Some(name) = language.node_kind_for_id(id) {
                map.entry(name.to_owned()).or_insert(name);
            }
        }
        map
    });
    table.get(kind).copied().unwrap_or("")
}
