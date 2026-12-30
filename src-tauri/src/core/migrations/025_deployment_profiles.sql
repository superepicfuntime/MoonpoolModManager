CREATE VIEW IF NOT EXISTS active_profile AS
SELECT COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key='active_profile'), 1) AS id;

CREATE TABLE IF NOT EXISTS profile_selections (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    version TEXT NOT NULL,
    PRIMARY KEY (profile_id, mod_id)
);
