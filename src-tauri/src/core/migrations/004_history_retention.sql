PRAGMA defer_foreign_keys = ON;

CREATE TABLE history_new (
    id INTEGER PRIMARY KEY,
    profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
    mod_id TEXT,
    action TEXT NOT NULL,
    detail TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO history_new (id, profile_id, mod_id, action, detail, created_at)
SELECT id, profile_id, mod_id, action, detail, created_at FROM history;

DROP TABLE history;
ALTER TABLE history_new RENAME TO history;
CREATE INDEX history_profile_created_idx ON history(profile_id, created_at);
