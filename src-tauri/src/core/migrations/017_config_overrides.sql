ALTER TABLE version_files ADD COLUMN config_override INTEGER CHECK (config_override IN (0, 1));
