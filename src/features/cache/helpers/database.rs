use super::policy::policy_fingerprint;
use crate::{
    features::{
        cache::models::{
            CacheSession, CachedArchitectureSnapshot, CachedDuplicateSnapshot, CachedFileRow,
            CachedFileSummary, CachedNativeFinding, CachedNativeRow, CachedScriptEffectsRow,
            CachedVisibilityEffect, FileStat, PriorState,
        },
        configuration::models::Project,
    },
    shared::{models::Outcome, paths::guarded_path},
};
use rayon::prelude::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const APPLICATION_ID: i32 = 0x474c_4341;
const SCHEMA_VERSION: i32 = 5;
const LINTER_VERSION: &str = env!("CARGO_PKG_VERSION");

fn cache_path(root: &Path) -> Outcome<PathBuf> {
    const FILE: &str = ".tools/godot-llm-lint/cache.sqlite3";
    for suffix in ["-journal", "-wal", "-shm"] {
        guarded_path(root, Path::new(&format!("{FILE}{suffix}")))?;
    }
    guarded_path(root, Path::new(FILE))
}

impl CacheSession {
    pub(crate) fn open(project: &Project, disabled: bool, include_duplicates: bool) -> Self {
        let Ok(policy) = policy_fingerprint(project) else {
            return Self::default();
        };
        if disabled {
            return Self {
                policy,
                include_duplicates,
                ..Self::default()
            };
        }
        let Ok(path) = cache_path(&project.root) else {
            return Self {
                policy,
                include_duplicates,
                ..Self::default()
            };
        };
        let mut session = Self {
            path: Some(path.clone()),
            policy,
            include_duplicates,
            ..Self::default()
        };
        if session.populate_from_disk(&path).is_err() {
            // If existing database is corrupt or unreadable, recreate on flush or degrade gracefully.
            session.files.clear();
            session.script_effects.clear();
            session.native_checks.clear();
            session.snapshots.clear();
            session.prior = PriorState::default();
        }
        session
    }

    fn populate_from_disk(&mut self, path: &Path) -> Outcome<()> {
        if !path.try_exists()? {
            return Ok(());
        }
        let db = open_connection(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if !schema_matches(&db)? {
            return Err("Incompatible cache schema".into());
        }
        load_native(&db, self)?;
        let version = meta_value(&db, "linter_version")?;
        let saved_policy = meta_value(&db, "policy_fingerprint")?;
        if version.as_deref() != Some(LINTER_VERSION)
            || saved_policy.as_deref() != Some(self.policy.as_str())
        {
            return Ok(());
        }
        load_files(&db, self)?;
        load_effects(&db, self)?;
        load_snapshots(&db, self)?;
        build_prior_state(self);
        Ok(())
    }

    pub(crate) fn architecture_snapshot(&self, digest: &str) -> Option<CachedArchitectureSnapshot> {
        let (saved_digest, payload) = self.snapshots.get("architecture_v1")?;
        if saved_digest != digest {
            return None;
        }
        serde_json::from_slice(payload).ok()
    }

    pub(crate) fn store_architecture_snapshot(
        &mut self,
        digest: String,
        snapshot: &CachedArchitectureSnapshot,
    ) {
        if let Ok(bytes) = serde_json::to_vec(snapshot) {
            self.snapshots
                .insert("architecture_v1".into(), (digest.clone(), bytes.clone()));
            self.snapshot_upserts
                .insert("architecture_v1".into(), (digest, bytes));
        }
    }

    pub(crate) fn duplicate_snapshot(
        &self,
        settings_hash: &str,
    ) -> Option<CachedDuplicateSnapshot> {
        let (saved_digest, payload) = self.snapshots.get("duplicates_v1")?;
        if saved_digest != settings_hash {
            return None;
        }
        serde_json::from_slice(payload).ok()
    }

    pub(crate) fn store_duplicate_snapshot(
        &mut self,
        settings_hash: String,
        snapshot: &CachedDuplicateSnapshot,
    ) {
        if let Ok(bytes) = serde_json::to_vec(snapshot) {
            self.snapshots.insert(
                "duplicates_v1".into(),
                (settings_hash.clone(), bytes.clone()),
            );
            self.snapshot_upserts
                .insert("duplicates_v1".into(), (settings_hash, bytes));
        }
    }

    pub(crate) fn flush(&mut self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let has_writes = self.present_paths.is_some()
            || !self.stat_touches.is_empty()
            || !self.file_upserts.is_empty()
            || !self.effect_upserts.is_empty()
            || !self.native_upserts.is_empty()
            || !self.snapshot_upserts.is_empty();
        if !has_writes {
            return;
        }
        drop(write_to_disk(&path, self));
    }
}

fn open_connection(path: &Path, flags: OpenFlags) -> Outcome<Connection> {
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.pragma_update(None, "trusted_schema", false)?;
    db.busy_timeout(Duration::from_secs(3))?;
    Ok(db)
}

fn schema_matches(db: &Connection) -> Outcome<bool> {
    let id = db.pragma_query_value(None, "application_id", |row| row.get::<_, i32>(0))?;
    let version = db.pragma_query_value(None, "user_version", |row| row.get::<_, i32>(0))?;
    Ok(id == APPLICATION_ID && version == SCHEMA_VERSION)
}

fn ensure_writable_db(path: &Path) -> Outcome<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.try_exists()? {
        if let Ok(db) = open_connection(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            && schema_matches(&db).unwrap_or(false)
        {
            drop(db.pragma_update(None, "journal_mode", "WAL"));
            drop(db.pragma_update(None, "synchronous", "NORMAL"));
            return Ok(db);
        }
        for suffix in ["", "-wal", "-shm", "-journal"] {
            drop(fs::remove_file(format!("{}{suffix}", path.display())));
        }
    }
    let db = open_connection(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    drop(db.pragma_update(None, "journal_mode", "WAL"));
    drop(db.pragma_update(None, "synchronous", "NORMAL"));
    db.execute_batch(include_str!("schema.sql"))?;
    db.pragma_update(None, "application_id", APPLICATION_ID)?;
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(db)
}

fn meta_value(db: &Connection, key: &str) -> Outcome<Option<String>> {
    Ok(db
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

fn load_files(db: &Connection, session: &mut CacheSession) -> Outcome<()> {
    let sql = if session.include_duplicates {
        "SELECT path, size, mtime_sec, mtime_nsec, sha256, doc_hash, summary_blob, duplicates_blob FROM files"
    } else {
        "SELECT path, size, mtime_sec, mtime_nsec, sha256, doc_hash, summary_blob, NULL FROM files"
    };
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query([])?;
    let mut raw_rows = Vec::new();
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let size_i64: i64 = row.get(1)?;
        let mtime_sec: i64 = row.get(2)?;
        let mtime_nsec_i64: i64 = row.get(3)?;
        let sha256: String = row.get(4)?;
        let doc_hash: String = row.get(5)?;
        let summary_bytes: Vec<u8> = row.get(6)?;
        let duplicates_blob: Option<Vec<u8>> = row.get(7)?;
        let stat = FileStat {
            size: u64::try_from(size_i64).unwrap_or(0),
            mtime_sec,
            mtime_nsec: u32::try_from(mtime_nsec_i64).unwrap_or(0),
        };
        raw_rows.push((path, stat, sha256, doc_hash, summary_bytes, duplicates_blob));
    }
    let decoded: Vec<(String, CachedFileRow)> = raw_rows
        .into_par_iter()
        .filter_map(
            |(path, stat, sha256, doc_hash, summary_bytes, duplicates_blob)| {
                let summary = serde_json::from_slice::<CachedFileSummary>(&summary_bytes).ok()?;
                Some((
                    path,
                    CachedFileRow {
                        stat,
                        sha256,
                        doc_hash,
                        summary,
                        duplicates_blob,
                    },
                ))
            },
        )
        .collect();
    session.files.extend(decoded);
    Ok(())
}

fn load_effects(db: &Connection, session: &mut CacheSession) -> Outcome<()> {
    let mut stmt = db.prepare(
        "SELECT path, sha256, literals_sig, literals_blob, visibility_sig, visibility_blob,
                accessibility_sig, accessibility_blob FROM script_effects",
    )?;
    let mut rows = stmt.query([])?;
    let mut raw_rows = Vec::new();
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let sha256: String = row.get(1)?;
        let literals_sig: String = row.get(2)?;
        let literals_raw: Vec<u8> = row.get(3)?;
        let visibility_sig: String = row.get(4)?;
        let visibility_raw: Vec<u8> = row.get(5)?;
        let accessibility_sig: String = row.get(6)?;
        let accessibility_raw: Vec<u8> = row.get(7)?;
        raw_rows.push((
            path,
            sha256,
            literals_sig,
            literals_raw,
            visibility_sig,
            visibility_raw,
            accessibility_sig,
            accessibility_raw,
        ));
    }
    let decoded: Vec<(String, CachedScriptEffectsRow)> = raw_rows
        .into_par_iter()
        .map(
            |(
                path,
                sha256,
                literals_sig,
                literals_raw,
                visibility_sig,
                visibility_raw,
                accessibility_sig,
                accessibility_raw,
            )| {
                let literals_diagnostics =
                    serde_json::from_slice(&literals_raw).unwrap_or_default();
                let visibility: Option<CachedVisibilityEffect> =
                    serde_json::from_slice(&visibility_raw).ok();
                let accessibility_diagnostics =
                    serde_json::from_slice(&accessibility_raw).unwrap_or_default();
                (
                    path,
                    CachedScriptEffectsRow {
                        sha256,
                        literals_sig,
                        literals_diagnostics,
                        visibility_sig,
                        visibility,
                        accessibility_sig,
                        accessibility_diagnostics,
                    },
                )
            },
        )
        .collect();
    session.script_effects.extend(decoded);
    Ok(())
}

fn load_native(db: &Connection, session: &mut CacheSession) -> Outcome<()> {
    let mut stmt = db.prepare(
        "SELECT path, sha256, tool_key, findings_blob, formatting_dirty FROM native_checks",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let sha256: String = row.get(1)?;
        let tool_key: String = row.get(2)?;
        let raw: Vec<u8> = row.get(3)?;
        let dirty: Option<i64> = row.get(4)?;
        let Ok(findings) = serde_json::from_slice::<Vec<CachedNativeFinding>>(&raw) else {
            continue;
        };
        session.native_checks.insert(
            path,
            CachedNativeRow {
                sha256,
                tool_key,
                findings,
                formatting_dirty: dirty.map(|val| val != 0),
            },
        );
    }
    Ok(())
}

fn load_snapshots(db: &Connection, session: &mut CacheSession) -> Outcome<()> {
    let mut stmt = db.prepare("SELECT key, digest, payload FROM snapshots")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        session
            .snapshots
            .insert(row.get(0)?, (row.get(1)?, row.get(2)?));
    }
    Ok(())
}

fn build_prior_state(session: &mut CacheSession) {
    let mut uids = std::collections::BTreeMap::new();
    for row in session.files.values() {
        for (uid, target) in &row.summary.uids {
            uids.insert(uid.clone(), target.clone());
        }
    }
    let mut outgoing_paths = std::collections::BTreeMap::new();
    for (path, row) in &session.files {
        let mut targets = BTreeSet::new();
        for hint in &row.summary.outgoing_hints {
            if let Some(uid_target) = uids.get(hint) {
                targets.insert(uid_target.clone());
            } else {
                targets.insert(hint.clone());
            }
        }
        if !targets.is_empty() {
            outgoing_paths.insert(path.clone(), targets);
        }
    }
    session.prior = PriorState {
        uids,
        outgoing_paths,
    };
}

fn write_to_disk(path: &Path, session: &mut CacheSession) -> Outcome<()> {
    let mut db = ensure_writable_db(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version = meta_value(&tx, "linter_version")?;
    let saved_policy = meta_value(&tx, "policy_fingerprint")?;
    if version.as_deref() != Some(LINTER_VERSION)
        || saved_policy.as_deref() != Some(session.policy.as_str())
    {
        tx.execute_batch("DELETE FROM files; DELETE FROM script_effects; DELETE FROM snapshots;")?;
        tx.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('linter_version', ?1)",
            [LINTER_VERSION],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('policy_fingerprint', ?1)",
            [session.policy.as_str()],
        )?;
    }
    prune_missing_rows(&tx, session.present_paths.as_ref())?;
    write_file_changes(&tx, session)?;
    write_effect_changes(&tx, session)?;
    write_native_changes(&tx, session)?;
    write_snapshot_changes(&tx, session)?;
    tx.commit()?;
    Ok(())
}

fn prune_missing_rows(tx: &Connection, present: Option<&BTreeSet<String>>) -> Outcome<()> {
    let Some(present) = present else {
        return Ok(());
    };
    let mut existing = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT path FROM files")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            if !present.contains(&path) {
                existing.push(path);
            }
        }
    }
    if existing.is_empty() {
        return Ok(());
    }
    let mut del_file = tx.prepare("DELETE FROM files WHERE path = ?1")?;
    let mut del_effect = tx.prepare("DELETE FROM script_effects WHERE path = ?1")?;
    let mut del_native = tx.prepare("DELETE FROM native_checks WHERE path = ?1")?;
    for path in existing {
        del_file.execute([&path])?;
        del_effect.execute([&path])?;
        del_native.execute([&path])?;
    }
    Ok(())
}

fn write_file_changes(tx: &Connection, session: &mut CacheSession) -> Outcome<()> {
    if !session.stat_touches.is_empty() {
        let mut touch = tx.prepare(
            "UPDATE files SET size = ?2, mtime_sec = ?3, mtime_nsec = ?4 WHERE path = ?1",
        )?;
        for (path, stat) in session.stat_touches.drain(..) {
            touch.execute(params![
                path,
                i64::try_from(stat.size).unwrap_or(i64::MAX),
                stat.mtime_sec,
                i64::from(stat.mtime_nsec),
            ])?;
        }
    }
    if !session.file_upserts.is_empty() {
        let mut upsert = tx.prepare(
            "INSERT INTO files (path, size, mtime_sec, mtime_nsec, sha256, doc_hash, summary_blob, duplicates_blob)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, COALESCE(?8, (SELECT duplicates_blob FROM files WHERE path = ?1)))
             ON CONFLICT(path) DO UPDATE SET
               size = excluded.size,
               mtime_sec = excluded.mtime_sec,
               mtime_nsec = excluded.mtime_nsec,
               sha256 = excluded.sha256,
               doc_hash = excluded.doc_hash,
               summary_blob = excluded.summary_blob,
               duplicates_blob = COALESCE(excluded.duplicates_blob,
                   CASE WHEN files.sha256 = excluded.sha256 THEN files.duplicates_blob ELSE NULL END)",
        )?;
        for (path, row) in session.file_upserts.drain(..) {
            let summary_blob = serde_json::to_vec(&row.summary)?;
            upsert.execute(params![
                path,
                i64::try_from(row.stat.size).unwrap_or(i64::MAX),
                row.stat.mtime_sec,
                i64::from(row.stat.mtime_nsec),
                row.sha256,
                row.doc_hash,
                summary_blob,
                row.duplicates_blob,
            ])?;
        }
    }
    Ok(())
}

fn write_effect_changes(tx: &Connection, session: &mut CacheSession) -> Outcome<()> {
    if session.effect_upserts.is_empty() {
        return Ok(());
    }
    let mut upsert = tx.prepare(
        "INSERT OR REPLACE INTO script_effects
         (path, sha256, literals_sig, literals_blob, visibility_sig, visibility_blob, accessibility_sig, accessibility_blob)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (path, row) in std::mem::take(&mut session.effect_upserts) {
        let literals_blob = serde_json::to_vec(&row.literals_diagnostics)?;
        let visibility_blob = serde_json::to_vec(&row.visibility)?;
        let accessibility_blob = serde_json::to_vec(&row.accessibility_diagnostics)?;
        upsert.execute(params![
            path,
            row.sha256,
            row.literals_sig,
            literals_blob,
            row.visibility_sig,
            visibility_blob,
            row.accessibility_sig,
            accessibility_blob,
        ])?;
    }
    Ok(())
}

fn write_native_changes(tx: &Connection, session: &mut CacheSession) -> Outcome<()> {
    if session.native_upserts.is_empty() {
        return Ok(());
    }
    let mut upsert = tx.prepare(
        "INSERT INTO native_checks (path, sha256, tool_key, findings_blob, formatting_dirty)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(path) DO UPDATE SET
           sha256 = excluded.sha256,
           tool_key = excluded.tool_key,
           findings_blob = excluded.findings_blob,
           formatting_dirty = COALESCE(excluded.formatting_dirty,
               CASE WHEN native_checks.sha256 = excluded.sha256 AND native_checks.tool_key = excluded.tool_key
                    THEN native_checks.formatting_dirty ELSE NULL END)",
    )?;
    for (path, row) in std::mem::take(&mut session.native_upserts) {
        let findings_blob = serde_json::to_vec(&row.findings)?;
        upsert.execute(params![
            path,
            row.sha256,
            row.tool_key,
            findings_blob,
            row.formatting_dirty.map(i64::from),
        ])?;
    }
    Ok(())
}

fn write_snapshot_changes(tx: &Connection, session: &mut CacheSession) -> Outcome<()> {
    if session.snapshot_upserts.is_empty() {
        return Ok(());
    }
    let mut upsert =
        tx.prepare("INSERT OR REPLACE INTO snapshots (key, digest, payload) VALUES (?1, ?2, ?3)")?;
    for (key, (digest, payload)) in std::mem::take(&mut session.snapshot_upserts) {
        upsert.execute(params![key, digest, payload])?;
    }
    Ok(())
}
