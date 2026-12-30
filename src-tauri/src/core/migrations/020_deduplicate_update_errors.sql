CREATE TEMP TABLE update_error_groups AS
SELECT e.profile_id, e.message, MIN(e.id) AS id, MIN(e.created_at) AS created_at,
       MAX(e.last_seen_at) AS last_seen_at, SUM(e.occurrences) AS occurrences,
       MAX(e.minor) AS minor, MAX(e.mod_id) AS mod_id
FROM error_history e
WHERE e.source IN ('Updates', 'Edit Mod', 'Library', 'Library updates')
  AND EXISTS (
    SELECT 1 FROM error_history m WHERE m.profile_id=e.profile_id AND m.message=e.message
      AND m.mod_id IS NOT NULL AND m.source IN ('Updates', 'Edit Mod', 'Library', 'Library updates')
  )
  AND (e.mod_id IS NOT NULL OR e.source='Library')
  AND (e.mod_id IS NOT NULL OR (
    SELECT COUNT(DISTINCT m.mod_id) FROM error_history m WHERE m.profile_id=e.profile_id AND m.message=e.message
      AND m.mod_id IS NOT NULL AND m.source IN ('Updates', 'Edit Mod', 'Library', 'Library updates')
  )=1)
GROUP BY e.profile_id, e.message, COALESCE(e.mod_id, (
    SELECT MIN(m.mod_id) FROM error_history m WHERE m.profile_id=e.profile_id AND m.message=e.message
      AND m.mod_id IS NOT NULL AND m.source IN ('Updates', 'Edit Mod', 'Library', 'Library updates')
))
HAVING COUNT(*)>1;

UPDATE error_history SET mod_id=(SELECT mod_id FROM update_error_groups g WHERE g.id=error_history.id),
  occurrences=(SELECT occurrences FROM update_error_groups g WHERE g.id=error_history.id),
  created_at=(SELECT created_at FROM update_error_groups g WHERE g.id=error_history.id),
  last_seen_at=(SELECT last_seen_at FROM update_error_groups g WHERE g.id=error_history.id),
  minor=(SELECT minor FROM update_error_groups g WHERE g.id=error_history.id)
WHERE id IN (SELECT id FROM update_error_groups);

DELETE FROM error_history WHERE id IN (
  SELECT e.id FROM error_history e JOIN update_error_groups g ON g.profile_id=e.profile_id AND g.message=e.message
  WHERE e.id<>g.id AND (e.mod_id=g.mod_id OR (e.mod_id IS NULL AND e.source='Library'))
    AND e.source IN ('Updates', 'Edit Mod', 'Library', 'Library updates')
);

DROP TABLE update_error_groups;
