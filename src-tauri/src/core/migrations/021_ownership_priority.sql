CREATE TABLE IF NOT EXISTS ownership_priority (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    overrider_mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    version_file_id INTEGER NOT NULL REFERENCES version_files(id) ON DELETE CASCADE,
    backup_id INTEGER REFERENCES backups(id),
    PRIMARY KEY (profile_id, destination, mod_id)
);
