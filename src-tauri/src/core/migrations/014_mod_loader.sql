ALTER TABLE mods ADD COLUMN loader INTEGER NOT NULL DEFAULT 0 CHECK (loader IN (0, 1));
UPDATE mods SET loader=1 WHERE id='vise';
