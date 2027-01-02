ALTER TABLE version_dependencies ADD COLUMN optional INTEGER NOT NULL DEFAULT 0 CHECK (optional IN (0,1));
