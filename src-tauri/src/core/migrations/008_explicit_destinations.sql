ALTER TABLE version_files ADD COLUMN explicit_destination INTEGER NOT NULL DEFAULT 0;
UPDATE version_files SET explicit_destination=1 WHERE destination IS NOT NULL;
