PRAGMA defer_foreign_keys = ON;

CREATE TABLE version_files_new (
    id INTEGER PRIMARY KEY,
    version_id INTEGER NOT NULL REFERENCES mod_versions(id) ON DELETE CASCADE,
    relative_path TEXT NOT NULL,
    destination TEXT,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    UNIQUE (version_id, relative_path),
    UNIQUE (version_id, destination)
);

INSERT INTO version_files_new (id, version_id, relative_path, destination, sha256, size_bytes)
SELECT id, version_id, relative_path, destination, sha256, size_bytes FROM version_files;

DROP TABLE version_files;
ALTER TABLE version_files_new RENAME TO version_files;
CREATE INDEX version_files_destination_idx ON version_files(destination);
