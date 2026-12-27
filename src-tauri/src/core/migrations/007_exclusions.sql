CREATE TABLE profile_exclusions (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    pattern TEXT NOT NULL,
    PRIMARY KEY (profile_id, pattern)
);

CREATE TABLE mod_exclusions (
    mod_id TEXT NOT NULL REFERENCES mods(id) ON DELETE CASCADE,
    pattern TEXT NOT NULL,
    PRIMARY KEY (mod_id, pattern)
);
