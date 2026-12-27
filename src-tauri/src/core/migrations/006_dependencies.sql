CREATE TABLE version_dependencies (
    version_id INTEGER NOT NULL REFERENCES mod_versions(id) ON DELETE CASCADE,
    dependency_id TEXT NOT NULL,
    range TEXT,
    PRIMARY KEY (version_id, dependency_id)
);
