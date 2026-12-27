PRAGMA defer_foreign_keys = ON;

CREATE TABLE backups_new (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    backup_path TEXT NOT NULL UNIQUE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO backups_new (id, profile_id, destination, backup_path, sha256, created_at)
SELECT id, profile_id, destination, backup_path, sha256, created_at FROM backups;

DROP TABLE backups;
ALTER TABLE backups_new RENAME TO backups;
CREATE INDEX backups_destination_idx ON backups(profile_id, destination);
