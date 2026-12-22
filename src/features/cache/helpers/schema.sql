CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE files (
    path TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime_sec INTEGER NOT NULL,
    mtime_nsec INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    doc_hash TEXT NOT NULL,
    summary_blob BLOB NOT NULL,
    duplicates_blob BLOB
) STRICT;

CREATE TABLE script_effects (
    path TEXT PRIMARY KEY,
    sha256 TEXT NOT NULL,
    literals_sig TEXT NOT NULL,
    literals_blob BLOB NOT NULL,
    visibility_sig TEXT NOT NULL,
    visibility_blob BLOB NOT NULL,
    accessibility_sig TEXT NOT NULL,
    accessibility_blob BLOB NOT NULL
) STRICT;

CREATE TABLE native_checks (
    path TEXT PRIMARY KEY,
    sha256 TEXT NOT NULL,
    tool_key TEXT NOT NULL,
    findings_blob BLOB NOT NULL,
    formatting_dirty INTEGER CHECK (formatting_dirty IN (0, 1))
) STRICT;

CREATE TABLE snapshots (
    key TEXT PRIMARY KEY,
    digest TEXT NOT NULL,
    payload BLOB NOT NULL
) STRICT;
