CREATE INDEX IF NOT EXISTS history_profile_mod_created_idx ON history(profile_id, mod_id, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_profile_action_id_idx ON history(profile_id, action, id DESC);
CREATE INDEX IF NOT EXISTS history_profile_created_id_idx ON history(profile_id, created_at DESC, id DESC);
DROP INDEX IF EXISTS history_profile_created_idx;
