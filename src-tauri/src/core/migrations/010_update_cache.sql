CREATE TABLE update_cache (
    mod_id TEXT PRIMARY KEY NOT NULL,
    repository TEXT NOT NULL,
    release_json TEXT NOT NULL,
    comparison TEXT NOT NULL,
    checked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
