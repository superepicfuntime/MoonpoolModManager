UPDATE ownership_priority SET overrider_mod_id=mod_id WHERE overrider_mod_id IS NULL;

CREATE TABLE ownership_priority_repaired (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    overrider_mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    version_file_id INTEGER NOT NULL REFERENCES version_files(id) ON DELETE CASCADE,
    backup_id INTEGER REFERENCES backups(id),
    PRIMARY KEY (profile_id, destination, mod_id)
);

INSERT INTO ownership_priority_repaired (profile_id,destination,mod_id,overrider_mod_id,version_file_id,backup_id)
SELECT profile_id,destination,mod_id,overrider_mod_id,version_file_id,backup_id FROM ownership_priority;

DROP TABLE ownership_priority;
ALTER TABLE ownership_priority_repaired RENAME TO ownership_priority;
