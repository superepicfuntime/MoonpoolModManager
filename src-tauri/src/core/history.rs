use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;

const ROLLBACK_QUERY: &str = "SELECT m.id,m.name,v.version,(SELECT p.version FROM mod_versions p JOIN history h ON h.mod_id=p.mod_id AND h.profile_id=(SELECT id FROM active_profile) AND h.action IN ('mod_enabled','mod_rolled_back') AND h.detail='Enabled '||p.mod_id||' '||p.version WHERE p.mod_id=m.id AND p.version<>v.version ORDER BY h.id DESC LIMIT 1) FROM mods m JOIN mod_versions v ON v.mod_id=m.id JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' WHERE (?1 IS NULL OR m.id=?1) ORDER BY m.name COLLATE NOCASE";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    pub mod_id: Option<String>,
    #[serde(default)]
    pub mod_name: Option<String>,
    pub action: String,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSummary {
    pub mods: i64,
    pub enabled: i64,
    pub recent: Vec<HistoryItem>,
    #[serde(default)]
    pub snapshot: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub version: String,
    pub status: String,
    pub imported_at: String,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackCandidate {
    pub mod_id: String,
    pub name: String,
    pub current: String,
    pub previous: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackResult {
    pub applied: Vec<String>,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorHistoryItem {
    pub id: i64,
    pub mod_id: Option<String>,
    pub source: String,
    pub message: String,
    pub created_at: String,
    pub last_seen_at: String,
    pub occurrences: i64,
    pub minor: bool,
}

impl Catalog {
    pub fn history(&self, mod_id: Option<String>) -> Result<Vec<HistoryItem>, CoreError> {
        let connection = self.connect()?;
        history(&connection, mod_id.as_deref(), 100)
    }

    pub fn dashboard(&self) -> Result<DashboardSummary, CoreError> {
        let connection = self.connect()?;
        let mods = connection.query_row("SELECT COUNT(*) FROM mods", [], |row| row.get(0))?;
        let enabled = connection.query_row("SELECT COUNT(DISTINCT v.mod_id) FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled'", [], |row| row.get(0))?;
        Ok(DashboardSummary {
            mods,
            enabled,
            recent: history(&connection, None, 5)?,
            snapshot: snapshot(&connection)?,
        })
    }

    pub fn versions(&self, mod_id: String) -> Result<Vec<VersionInfo>, CoreError> {
        let connection = self.connect()?;
        versions(&connection, &mod_id)
    }

    pub fn rollback_candidates(
        &self,
        mod_id: Option<String>,
    ) -> Result<Vec<RollbackCandidate>, CoreError> {
        if let Some(id) = &mod_id {
            super::paths::id(id)?;
        }
        let connection = self.connect()?;
        let mut query = connection.prepare(ROLLBACK_QUERY)?;
        let rows = query.query_map([mod_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut candidates = Vec::new();
        for row in rows {
            let (mod_id, name, current, previous) = row?;
            if let Some(previous) = previous {
                candidates.push(RollbackCandidate {
                    mod_id,
                    name,
                    current,
                    previous,
                });
            }
        }
        Ok(candidates)
    }

    pub fn rollback_mods(
        &self,
        mod_id: Option<String>,
        confirm: bool,
    ) -> Result<RollbackResult, CoreError> {
        if !confirm {
            return Err(CoreError::Deployment(
                "confirm before rolling back deployed versions".into(),
            ));
        }
        let _critical = self.begin_critical_operation()?;
        let candidates = self.rollback_candidates(mod_id)?;
        if candidates.is_empty() {
            return Err(CoreError::Deployment(
                "no previous successfully deployed version is available".into(),
            ));
        }
        let mut applied = Vec::new();
        let mut failures = Vec::new();
        for candidate in candidates {
            let result = self
                .plan_deployment(candidate.mod_id.clone(), candidate.previous.clone())
                .and_then(|plan| {
                    let conflicts = plan
                        .files
                        .iter()
                        .filter(|file| {
                            matches!(
                                file.status,
                                super::deployment::PlanStatus::Unowned
                                    | super::deployment::PlanStatus::Edited
                                    | super::deployment::PlanStatus::OtherMod
                                    | super::deployment::PlanStatus::Unsafe
                            ) || file.excluded && file.remove
                        })
                        .map(|file| file.destination.clone())
                        .collect::<Vec<_>>();
                    if !conflicts.is_empty() {
                        return Err(CoreError::Deployment(format!(
                            "review conflicts for {}",
                            conflicts.join(", ")
                        )));
                    }
                    self.apply_deployment(super::deployment::ApplyRequest {
                        mod_id: candidate.mod_id.clone(),
                        version: candidate.previous.clone(),
                        resolutions: Vec::new(),
                    })
                });
            match result {
                Ok(_) => applied.push(candidate.mod_id),
                Err(error) => failures.push(format!("{}: {error}", candidate.name)),
            }
        }
        Ok(RollbackResult { applied, failures })
    }

    pub fn record_error(
        &self,
        source: String,
        message: String,
        mod_id: Option<String>,
        minor: bool,
    ) -> Result<(), CoreError> {
        if source.trim().is_empty() || message.trim().is_empty() {
            return Err(CoreError::Catalog(
                "error source and message are required".into(),
            ));
        }
        if let Some(id) = &mod_id {
            super::paths::id(id)?;
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = transaction.execute("UPDATE error_history SET last_seen_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), occurrences=occurrences+1, minor=MIN(minor,?4) WHERE id=(SELECT id FROM error_history WHERE profile_id=(SELECT id FROM active_profile) AND (source=?1 OR (?3 IS NOT NULL AND mod_id=?3 AND ?1 IN ('Updates','Library','Edit Mod','Library updates') AND source IN ('Updates','Library','Edit Mod','Library updates'))) AND message=?2 AND mod_id IS ?3 ORDER BY last_seen_at DESC,id DESC LIMIT 1)", params![source, message, mod_id, minor])?;
        if updated == 0 {
            transaction.execute(
                "INSERT INTO error_history (profile_id,source,message,mod_id,minor) VALUES ((SELECT id FROM active_profile),?1,?2,?3,?4)",
                params![source, message, mod_id, minor],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn errors(&self) -> Result<Vec<ErrorHistoryItem>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT id,mod_id,source,message,created_at,last_seen_at,occurrences,minor FROM error_history WHERE profile_id=(SELECT id FROM active_profile) ORDER BY last_seen_at DESC,id DESC LIMIT 100")?;
        let rows = query.query_map([], |row| {
            Ok(ErrorHistoryItem {
                id: row.get(0)?,
                mod_id: row.get(1)?,
                source: row.get(2)?,
                message: row.get(3)?,
                created_at: row.get(4)?,
                last_seen_at: row.get(5)?,
                occurrences: row.get(6)?,
                minor: row.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn clear_errors(&self) -> Result<(), CoreError> {
        self.connect()?.execute(
            "DELETE FROM error_history WHERE profile_id=(SELECT id FROM active_profile)",
            [],
        )?;
        Ok(())
    }

    pub fn clear_error(&self, id: i64) -> Result<(), CoreError> {
        self.connect()?.execute(
            "DELETE FROM error_history WHERE id=?1 AND profile_id=(SELECT id FROM active_profile)",
            [id],
        )?;
        Ok(())
    }
}

pub(super) fn versions(
    connection: &Connection,
    mod_id: &str,
) -> Result<Vec<VersionInfo>, CoreError> {
    let exists = connection
        .query_row("SELECT 1 FROM mods WHERE id=?1", [&mod_id], |_| Ok(()))
        .optional()?;
    if exists.is_none() {
        return Err(CoreError::InvalidImport("mod not found".into()));
    }
    let mut query = connection.prepare("SELECT v.version, COALESCE(d.status, 'staged'), v.imported_at, COALESCE((SELECT SUM(size_bytes) FROM version_files WHERE version_id=v.id),0) FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY v.imported_at DESC, v.id DESC")?;
    let rows = query.query_map([mod_id], |row| {
        Ok(VersionInfo {
            version: row.get(0)?,
            status: row.get(1)?,
            imported_at: row.get(2)?,
            size_bytes: row.get(3)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn history(
    connection: &Connection,
    mod_id: Option<&str>,
    limit: i64,
) -> Result<Vec<HistoryItem>, CoreError> {
    let query = if mod_id.is_some() {
        "SELECT h.id, h.mod_id, (SELECT m.name FROM mods m WHERE m.id=h.mod_id), h.action, h.detail, h.created_at FROM history h WHERE h.profile_id=(SELECT id FROM active_profile) AND h.mod_id=?1 AND h.action <> 'update_checked' ORDER BY h.created_at DESC, h.id DESC LIMIT ?2"
    } else {
        "SELECT h.id, h.mod_id, (SELECT m.name FROM mods m WHERE m.id=h.mod_id), h.action, h.detail, h.created_at FROM history h WHERE h.profile_id=(SELECT id FROM active_profile) AND h.action <> 'update_checked' ORDER BY h.created_at DESC, h.id DESC LIMIT ?1"
    };
    let mut query = connection.prepare(query)?;
    let row = |row: &rusqlite::Row<'_>| {
        Ok(HistoryItem {
            id: row.get(0)?,
            mod_id: row.get(1)?,
            mod_name: row.get(2)?,
            action: row.get(3)?,
            detail: row.get(4)?,
            created_at: row.get(5)?,
        })
    };
    let rows = if mod_id.is_some() {
        query.query_map(params![mod_id, limit], row)?
    } else {
        query.query_map([limit], row)?
    };
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn snapshot(connection: &Connection) -> Result<Vec<String>, CoreError> {
    let mut query = connection.prepare("WITH latest AS (SELECT mod_id,MAX(id) id FROM history WHERE profile_id=(SELECT id FROM active_profile) AND mod_id IS NOT NULL AND action IN ('mod_staged','mod_enabled','mod_disabled','mod_rolled_back','mod_settings_saved','mod_settings_merged','repository_linked') GROUP BY mod_id), versions AS (SELECT mod_id,MAX(imported_at) imported_at FROM mod_versions GROUP BY mod_id) SELECT m.id FROM mods m JOIN versions v ON v.mod_id=m.id LEFT JOIN latest l ON l.mod_id=m.id LEFT JOIN history h ON h.id=l.id ORDER BY COALESCE(h.created_at,v.imported_at) DESC,COALESCE(h.id,0) DESC,m.id COLLATE NOCASE LIMIT 3")?;
    query
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(CoreError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    #[test]
    fn rollback_candidates_use_previous_successful_deployments() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','archive'); INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','one'),(2,'sample','2','two'); INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'enabled'); INSERT INTO history (profile_id,mod_id,action,detail) VALUES (1,'sample','mod_enabled','Enabled sample 1'),(1,'sample','mod_enabled','Enabled sample 2');").unwrap();
        let candidates = catalog.rollback_candidates(Some("sample".into())).unwrap();
        assert_eq!(candidates[0].previous, "1");
        assert_eq!(candidates[0].current, "2");
        assert!(
            catalog
                .rollback_candidates(Some("missing".into()))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn hides_update_checks_from_activity() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO history (profile_id,action,detail) VALUES (1,'update_checked','check')", []).unwrap();
        connection
            .execute(
                "INSERT INTO history (profile_id,action,detail) VALUES (1,'mod_staged','stage')",
                [],
            )
            .unwrap();
        drop(connection);
        assert_eq!(catalog.history(None).unwrap().len(), 1);
    }

    #[test]
    fn dashboard_snapshot_orders_recent_mod_changes_and_activity_resolves_names() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('alpha','Alpha','archive'),('beta','Beta Mod','folder'),('gamma','Gamma','archive'),('delta','Delta','archive');
        INSERT INTO mod_versions (mod_id,version,payload_path,imported_at) VALUES ('alpha','1','alpha','2026-01-01'),('beta','1','beta','2026-01-02'),('gamma','1','gamma','2026-01-03'),('delta','1','delta','2026-01-04');
        INSERT INTO history (profile_id,mod_id,action,detail,created_at) VALUES (1,'alpha','mod_staged','old','2026-01-05'),(1,'beta','mod_staged','old','2026-01-06'),(1,'alpha','mod_disabled','new','2026-01-07'),(1,'gamma','mod_enabled','new','2026-01-08'),(1,'removed','mod_removed','old','2026-01-09'),(1,'beta','update_checked','hidden','2026-01-10');").unwrap();
        drop(connection);
        let dashboard = catalog.dashboard().unwrap();
        assert_eq!(dashboard.snapshot, ["gamma", "alpha", "beta"]);
        assert_eq!(dashboard.recent[0].mod_name, None);
        assert_eq!(dashboard.recent[1].mod_name.as_deref(), Some("Gamma"));
        assert_eq!(dashboard.recent[2].mod_name.as_deref(), Some("Alpha"));
        assert_eq!(
            catalog.history(Some("beta".into())).unwrap()[0]
                .mod_name
                .as_deref(),
            Some("Beta Mod")
        );
        assert!(
            !dashboard
                .recent
                .iter()
                .any(|item| item.action == "update_checked")
        );
    }

    #[test]
    fn activity_uses_profile_and_mod_indexes_and_filters_both_queries() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO history (profile_id,mod_id,action,detail) VALUES (1,'sample','mod_enabled','shown'),(1,'other','mod_enabled','other'),(1,'sample','update_checked','hidden');").unwrap();
        let plan = |sql: &str| {
            connection
                .prepare(sql)
                .unwrap()
                .query_map([], |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
                .join(" ")
        };
        let filtered = plan(
            "EXPLAIN QUERY PLAN SELECT id,mod_id,action,detail,created_at FROM history WHERE profile_id=(SELECT id FROM active_profile) AND mod_id='sample' AND action <> 'update_checked' ORDER BY created_at DESC,id DESC LIMIT 100",
        );
        assert!(
            filtered.contains("history_profile_mod_created_idx"),
            "{filtered}"
        );
        let global = plan(
            "EXPLAIN QUERY PLAN SELECT id,mod_id,action,detail,created_at FROM history WHERE profile_id=(SELECT id FROM active_profile) AND action <> 'update_checked' ORDER BY created_at DESC,id DESC LIMIT 100",
        );
        assert!(
            global.contains("history_profile_created_id_idx"),
            "{global}"
        );
        let rollback = plan(
            "EXPLAIN QUERY PLAN SELECT detail FROM history WHERE profile_id=(SELECT id FROM active_profile) AND action IN ('mod_enabled','mod_rolled_back') AND mod_id='sample' ORDER BY id DESC LIMIT 1",
        );
        assert!(
            rollback.contains("history_profile_action_id_idx"),
            "{rollback}"
        );
        let rollback = plan(&format!(
            "EXPLAIN QUERY PLAN {}",
            ROLLBACK_QUERY.replace("?1", "'sample'")
        ));
        assert!(
            rollback.contains("history_profile_action_id_idx"),
            "{rollback}"
        );
        assert_eq!(history(&connection, Some("sample"), 100).unwrap().len(), 1);
        assert_eq!(history(&connection, None, 100).unwrap().len(), 2);
    }

    #[test]
    fn versions_report_staged_payload_size() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder'); INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','one'),(2,'sample','2','two'); INSERT INTO version_files (version_id,relative_path,sha256,size_bytes) VALUES (1,'a','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',100),(1,'b','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',200);").unwrap();
        drop(connection);
        let versions = catalog.versions("sample".into()).unwrap();
        assert_eq!(
            versions
                .iter()
                .find(|version| version.version == "1")
                .unwrap()
                .size_bytes,
            300
        );
        assert_eq!(
            versions
                .iter()
                .find(|version| version.version == "2")
                .unwrap()
                .size_bytes,
            0
        );
    }

    #[test]
    fn persists_errors_separately_and_combines_only_recent_duplicates() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        catalog
            .record_error(
                "Library".into(),
                "could not deploy".into(),
                Some("sample".into()),
                false,
            )
            .unwrap();
        catalog
            .record_error(
                "Library".into(),
                "could not deploy".into(),
                Some("sample".into()),
                false,
            )
            .unwrap();
        catalog
            .record_error("Settings".into(), "could not deploy".into(), None, false)
            .unwrap();
        let reopened = Catalog::new(catalog_path(root.path()));
        let errors = reopened.errors().unwrap();
        assert_eq!(errors.len(), 2);
        assert!(errors.iter().any(|item| item.source == "Settings"));
        let repeated = errors.iter().find(|item| item.source == "Library").unwrap();
        assert_eq!(repeated.mod_id.as_deref(), Some("sample"));
        assert_eq!(repeated.occurrences, 2);
        assert!(!repeated.minor);
        assert!(reopened.history(None).unwrap().is_empty());
        let connection = reopened.connect().unwrap();
        connection.execute("UPDATE error_history SET last_seen_at='2000-01-01T00:00:00.000Z' WHERE source='Library'", []).unwrap();
        drop(connection);
        reopened
            .record_error(
                "Library".into(),
                "could not deploy".into(),
                Some("sample".into()),
                false,
            )
            .unwrap();
        assert_eq!(reopened.errors().unwrap().len(), 2);
        assert_eq!(
            reopened
                .errors()
                .unwrap()
                .iter()
                .find(|item| item.source == "Library")
                .unwrap()
                .occurrences,
            3
        );
        reopened.clear_errors().unwrap();
        assert!(reopened.errors().unwrap().is_empty());
    }

    #[test]
    fn persists_minor_errors_without_hiding_them_from_history() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        catalog
            .record_error("Settings".into(), "invalid path".into(), None, true)
            .unwrap();
        catalog
            .record_error("Library".into(), "failed to deploy".into(), None, false)
            .unwrap();
        let reopened = Catalog::new(catalog_path(root.path()));
        let errors = reopened.errors().unwrap();
        assert!(
            errors
                .iter()
                .find(|item| item.message == "invalid path")
                .unwrap()
                .minor
        );
        assert!(
            !errors
                .iter()
                .find(|item| item.message == "failed to deploy")
                .unwrap()
                .minor
        );
    }

    #[test]
    fn update_errors_from_different_views_share_one_mod_history_entry() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        for source in ["Updates", "Edit Mod", "Library"] {
            catalog
                .record_error(
                    source.into(),
                    "source failed".into(),
                    Some("sample".into()),
                    false,
                )
                .unwrap();
        }
        catalog
            .record_error("Library".into(), "source failed".into(), None, false)
            .unwrap();
        let errors = catalog.errors().unwrap();
        assert_eq!(errors.len(), 2);
        assert_eq!(
            errors
                .iter()
                .find(|error| error.mod_id.is_some())
                .unwrap()
                .occurrences,
            3
        );
    }

    #[test]
    fn migration_merges_old_update_errors_and_keeps_unrelated_history() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("PRAGMA user_version=19; INSERT INTO error_history (profile_id,source,message,mod_id,occurrences) VALUES (1,'Library','same',NULL,2),(1,'Updates','same','sample',1),(1,'Edit Mod','same','sample',2),(1,'Settings','same',NULL,1),(1,'Library','ambiguous',NULL,1),(1,'Updates','ambiguous','one',1),(1,'Updates','ambiguous','two',1);").unwrap();
        drop(connection);
        let reopened = Catalog::new(catalog_path(root.path()));
        let errors = reopened.errors().unwrap();
        assert_eq!(errors.len(), 5);
        let merged = errors
            .iter()
            .find(|error| error.message == "same" && error.mod_id.as_deref() == Some("sample"))
            .unwrap();
        assert_eq!(merged.occurrences, 5);
        assert!(
            errors
                .iter()
                .any(|error| error.message == "same" && error.source == "Settings")
        );
        assert!(
            errors
                .iter()
                .any(|error| error.message == "ambiguous" && error.mod_id.is_none())
        );
    }

    #[test]
    fn migration_combines_repeats_across_time_and_keeps_other_sources_separate() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("PRAGMA user_version=21; INSERT INTO error_history (profile_id,source,message,mod_id,occurrences,minor,created_at,last_seen_at) VALUES (1,'Updates','same','sample',2,1,'2026-01-01','2026-01-02'),(1,'Edit Mod','same','sample',3,0,'2026-01-03','2026-01-04'),(1,'Settings','same','sample',1,0,'2026-01-01','2026-01-01');").unwrap();
        drop(connection);
        let reopened = Catalog::new(catalog_path(root.path()));
        let errors = reopened.errors().unwrap();
        assert_eq!(errors.len(), 2);
        let repeated = errors
            .iter()
            .find(|item| item.source != "Settings")
            .unwrap();
        assert_eq!(repeated.occurrences, 5);
        assert_eq!(repeated.created_at, "2026-01-01");
        assert_eq!(repeated.last_seen_at, "2026-01-04");
        assert!(!repeated.minor);
    }
}
