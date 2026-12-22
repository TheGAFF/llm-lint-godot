use crate::shared::models::{AssetCoverageGap, Diagnostic, Function, Reference};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::Metadata,
    path::PathBuf,
    time::UNIX_EPOCH,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileStat {
    pub size: u64,
    pub mtime_sec: i64,
    pub mtime_nsec: u32,
}

impl FileStat {
    pub(crate) fn from_metadata(metadata: &Metadata) -> Self {
        let (mtime_sec, mtime_nsec) = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or((0, 0), |duration| {
                (
                    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
                    duration.subsec_nanos(),
                )
            });
        Self {
            size: metadata.len(),
            mtime_sec,
            mtime_nsec,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CacheStats {
    pub stat_hits: usize,
    pub hash_hits: usize,
    pub misses: usize,
    pub snapshot_hit: bool,
    pub native_hits: usize,
    pub native_misses: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PriorState {
    pub uids: BTreeMap<String, String>,
    pub outgoing_paths: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedFunctionSummary {
    pub name: String,
    pub static_method: bool,
    pub line: usize,
    pub end_line: usize,
    pub column: usize,
}

impl CachedFunctionSummary {
    pub(crate) fn from_function(function: &Function) -> Self {
        Self {
            name: function.name.clone(),
            static_method: function.static_method,
            line: function.line,
            end_line: function.end_line,
            column: function.column,
        }
    }

    pub(crate) fn into_summary_function(self) -> Function {
        Function {
            fingerprint: String::new(),
            semantic: Vec::new(),
            operators: Vec::new(),
            data_only: false,
            name: self.name,
            static_method: self.static_method,
            line: self.line,
            end_line: self.end_line,
            column: self.column,
            tokens: Vec::new(),
            shape: Vec::new(),
            blockers: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedMapper {
    pub name: String,
    pub scope: String,
    pub output: String,
    pub line: usize,
    pub column: usize,
    pub annotated: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedContractScript {
    pub classes: BTreeSet<String>,
    pub aliases: BTreeMap<String, String>,
    pub functions: Vec<CachedMapper>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedField {
    pub ty: String,
    pub value: String,
    pub exported: bool,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedMethod {
    pub parameters: Vec<String>,
    pub output: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedIdentifierScript {
    pub base: String,
    pub fields: BTreeMap<String, CachedField>,
    pub methods: BTreeMap<String, CachedMethod>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum CachedConstKey {
    String(String),
    Number { name: String, value: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedConstEntry {
    pub key: CachedConstKey,
    pub name: String,
    pub raw_value: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedUnusedExtra {
    pub import_refs: Vec<(usize, String)>,
    pub shader_includes: Vec<(usize, String)>,
    pub json_paths: Option<Result<Vec<String>, (usize, String)>>,
    pub text_strings: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedSourcePayload {
    pub owner: String,
    pub layer: String,
    pub testing: bool,
    pub class_name: Option<String>,
    pub base: Option<String>,
    pub code_lines: usize,
    pub instance_state: bool,
    pub first_content_line: usize,
    pub references: Vec<Reference>,
    pub class_uses: Vec<(String, usize, usize)>,
    pub diagnostics: Vec<Diagnostic>,
    pub native_suppressions: Vec<(usize, String)>,
    pub lint_suppressions: Vec<(usize, String)>,
    pub functions: Vec<CachedFunctionSummary>,
    pub io_references: Vec<(usize, String)>,
    pub ext_resources: Vec<(usize, Option<String>, Option<String>)>,
    pub retained_text: Option<String>,
    pub stub_text: Option<String>,
    pub stub_sha256: Option<String>,
    pub contracts: Option<CachedContractScript>,
    pub identifier_script: Option<CachedIdentifierScript>,
    pub magic_diagnostics: Vec<Diagnostic>,
    pub const_entries: Vec<CachedConstEntry>,
    pub has_direct_font_api: bool,
    #[serde(default)]
    pub has_ui_api: bool,
    pub called_methods: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedDocumentPayload {
    pub text: String,
    pub owner: String,
    pub layer: String,
    pub testing: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedFileSummary {
    pub uids: Vec<(String, String)>,
    pub outgoing_hints: Vec<String>,
    pub document: Option<CachedDocumentPayload>,
    pub source: Option<(CachedSourcePayload, bool)>,
    pub unused_extra: CachedUnusedExtra,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedFileRow {
    pub stat: FileStat,
    pub sha256: String,
    pub doc_hash: String,
    pub summary: CachedFileSummary,
    pub duplicates_blob: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct CachedVisibilityEffect {
    pub diagnostics: Vec<Diagnostic>,
    pub internal: Vec<(String, usize, String)>,
    pub external: Vec<(String, usize, String)>,
    pub uncertain: Vec<(String, u8)>,
    pub dict_fields: Vec<(usize, String, u8)>,
    pub dict_returns: Vec<(usize, String, u8)>,
    pub dict_record_maps: Vec<(String, usize, usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CachedScriptEffectsRow {
    pub sha256: String,
    pub literals_sig: String,
    pub literals_diagnostics: Vec<Diagnostic>,
    pub visibility_sig: String,
    pub visibility: Option<CachedVisibilityEffect>,
    pub accessibility_sig: String,
    pub accessibility_diagnostics: Vec<Diagnostic>,
}

#[derive(Default)]
pub(crate) struct EffectPatches {
    pub literals: Vec<(String, String, String, Vec<Diagnostic>)>,
    pub visibility: Vec<(String, String, String, CachedVisibilityEffect)>,
    pub accessibility: Vec<(String, String, String, Vec<Diagnostic>)>,
}

impl CacheSession {
    pub(crate) fn apply_effect_patches(&mut self, patches: EffectPatches) {
        for (path, sha256, sig, diags) in patches.literals {
            let entry = self.entry_for_effect(&path, &sha256);
            entry.literals_sig = sig;
            entry.literals_diagnostics = diags;
            let cloned = entry.clone();
            self.effect_upserts.insert(path, cloned);
        }
        for (path, sha256, sig, effect) in patches.visibility {
            let entry = self.entry_for_effect(&path, &sha256);
            entry.visibility_sig = sig;
            entry.visibility = Some(effect);
            let cloned = entry.clone();
            self.effect_upserts.insert(path, cloned);
        }
        for (path, sha256, sig, diags) in patches.accessibility {
            let entry = self.entry_for_effect(&path, &sha256);
            entry.accessibility_sig = sig;
            entry.accessibility_diagnostics = diags;
            let cloned = entry.clone();
            self.effect_upserts.insert(path, cloned);
        }
    }

    fn entry_for_effect(&mut self, path: &str, sha256: &str) -> &mut CachedScriptEffectsRow {
        let entry = self.script_effects.entry(path.to_owned()).or_default();
        if entry.sha256 != sha256 {
            *entry = CachedScriptEffectsRow {
                sha256: sha256.to_owned(),
                ..CachedScriptEffectsRow::default()
            };
        }
        entry
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedNativeFinding {
    pub rule: String,
    pub level: String,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedNativeRow {
    pub sha256: String,
    pub tool_key: String,
    pub findings: Vec<CachedNativeFinding>,
    pub formatting_dirty: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedArchitectureSnapshot {
    pub diagnostics: Vec<Diagnostic>,
    pub asset_coverage_gaps: Vec<AssetCoverageGap>,
    pub unused_assets: BTreeSet<String>,
    pub doc_declarations: BTreeMap<String, Vec<String>>,
    pub doc_broken_targets: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedDuplicateMatch {
    pub left_path: String,
    pub left_fn: usize,
    pub right_path: String,
    pub right_fn: usize,
    pub left_start: usize,
    pub right_start: usize,
    pub length: usize,
    pub kind: String,
    pub similarity_bits: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CachedDuplicateSnapshot {
    pub settings_hash: String,
    pub file_hashes: BTreeMap<String, String>,
    pub matches: Vec<CachedDuplicateMatch>,
}

#[derive(Default)]
pub(crate) struct CacheSession {
    pub path: Option<PathBuf>,
    pub policy: String,
    pub include_duplicates: bool,
    pub files: BTreeMap<String, CachedFileRow>,
    pub script_effects: BTreeMap<String, CachedScriptEffectsRow>,
    pub native_checks: BTreeMap<String, CachedNativeRow>,
    pub snapshots: BTreeMap<String, (String, Vec<u8>)>,
    pub prior: PriorState,
    pub stats: CacheStats,
    pub present_paths: Option<BTreeSet<String>>,
    pub stat_touches: Vec<(String, FileStat)>,
    pub file_upserts: Vec<(String, CachedFileRow)>,
    pub effect_upserts: BTreeMap<String, CachedScriptEffectsRow>,
    pub native_upserts: BTreeMap<String, CachedNativeRow>,
    pub snapshot_upserts: BTreeMap<String, (String, Vec<u8>)>,
}
