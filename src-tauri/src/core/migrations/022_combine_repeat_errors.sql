CREATE TEMP TABLE repeat_error_groups AS
SELECT profile_id, message, mod_id,
       CASE WHEN mod_id IS NOT NULL AND source IN ('Updates','Library','Edit Mod','Library updates') THEN 'Updates' ELSE source END AS group_source,
       MIN(id) AS id, MIN(created_at) AS created_at, MAX(last_seen_at) AS last_seen_at,
       SUM(occurrences) AS occurrences, MIN(minor) AS minor
FROM error_history
GROUP BY profile_id, message, mod_id,
         CASE WHEN mod_id IS NOT NULL AND source IN ('Updates','Library','Edit Mod','Library updates') THEN 'Updates' ELSE source END
HAVING COUNT(*)>1;

UPDATE error_history SET occurrences=(SELECT occurrences FROM repeat_error_groups g WHERE g.id=error_history.id),
  created_at=(SELECT created_at FROM repeat_error_groups g WHERE g.id=error_history.id),
  last_seen_at=(SELECT last_seen_at FROM repeat_error_groups g WHERE g.id=error_history.id),
  minor=(SELECT minor FROM repeat_error_groups g WHERE g.id=error_history.id)
WHERE id IN (SELECT id FROM repeat_error_groups);

DELETE FROM error_history WHERE id IN (
  SELECT e.id FROM error_history e JOIN repeat_error_groups g ON g.profile_id=e.profile_id AND g.message=e.message AND g.mod_id IS e.mod_id
    AND g.group_source=CASE WHEN e.mod_id IS NOT NULL AND e.source IN ('Updates','Library','Edit Mod','Library updates') THEN 'Updates' ELSE e.source END
  WHERE e.id<>g.id
);

DROP TABLE repeat_error_groups;
