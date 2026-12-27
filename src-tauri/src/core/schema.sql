CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE profiles (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);

CREATE TABLE profile_paths (
    profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
    staging_path TEXT,
    game_path TEXT
);

CREATE TABLE mods (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    source_type TEXT NOT NULL CHECK (source_type IN ('archive', 'folder', 'standalone', 'github')),
    source_reference TEXT
);

CREATE TABLE mod_versions (
    id INTEGER PRIMARY KEY,
    mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    version TEXT NOT NULL,
    payload_path TEXT NOT NULL,
    original_archive_path TEXT,
    imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (mod_id, version)
);

CREATE TABLE version_files (
    id INTEGER PRIMARY KEY,
    version_id INTEGER NOT NULL REFERENCES mod_versions(id) ON DELETE CASCADE,
    relative_path TEXT NOT NULL,
    destination TEXT,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    UNIQUE (version_id, relative_path),
    UNIQUE (version_id, destination)
);

CREATE TABLE deployments (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    version_id INTEGER NOT NULL REFERENCES mod_versions(id),
    status TEXT NOT NULL CHECK (status IN ('enabled', 'disabled', 'failed')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (profile_id, version_id)
);

CREATE TABLE backups (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    backup_path TEXT NOT NULL UNIQUE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE file_ownership (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    version_file_id INTEGER NOT NULL REFERENCES version_files(id),
    destination TEXT NOT NULL,
    staged_sha256 TEXT NOT NULL CHECK (length(staged_sha256) = 64),
    deployment_mode TEXT NOT NULL CHECK (deployment_mode IN ('hard_link', 'copy', 'symlink')),
    backup_id INTEGER REFERENCES backups(id),
    UNIQUE (profile_id, destination)
);

CREATE TABLE operation_journal (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    action TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'completed', 'failed')),
    plan TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE history (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
    mod_id TEXT,
    action TEXT NOT NULL,
    detail TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX version_files_destination_idx ON version_files(destination);
CREATE INDEX history_profile_created_idx ON history(profile_id, created_at);
CREATE INDEX journal_profile_state_idx ON operation_journal(profile_id, state);
CREATE INDEX backups_destination_idx ON backups(profile_id, destination);

INSERT INTO profiles (id, name) VALUES (1, 'Default');
INSERT INTO profile_paths (profile_id) VALUES (1);
