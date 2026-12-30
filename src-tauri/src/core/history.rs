use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    pub mod_id: Option<String>,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub version: String,
    pub status: String,
    pub imported_at: String,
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
        let enabled = connection.query_row("SELECT COUNT(DISTINCT v.mod_id) FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=1 AND d.status='enabled'", [], |row| row.get(0))?;
        Ok(DashboardSummary {
            mods,
            enabled,
            recent: history(&connection, None, 5)?,
        })
    }

    pub fn versions(&self, mod_id: String) -> Result<Vec<VersionInfo>, CoreError> {
        let connection = self.connect()?;
        versions(&connection, &mod_id)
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
        let updated = transaction.execute("UPDATE error_history SET last_seen_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), occurrences=occurrences+1, minor=?4 WHERE id=(SELECT id FROM error_history WHERE profile_id=1 AND source=?1 AND message=?2 AND mod_id IS ?3 AND julianday('now')-julianday(last_seen_at)<1.0/1440 ORDER BY last_seen_at DESC LIMIT 1)", params![source, message, mod_id, minor])?;
        if updated == 0 {
            transaction.execute(
                "INSERT INTO error_history (profile_id,source,message,mod_id,minor) VALUES (1,?1,?2,?3,?4)",
                params![source, message, mod_id, minor],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn errors(&self) -> Result<Vec<ErrorHistoryItem>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT id,mod_id,source,message,created_at,last_seen_at,occurrences,minor FROM error_history WHERE profile_id=1 ORDER BY last_seen_at DESC,id DESC LIMIT 100")?;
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
        self.connect()?
            .execute("DELETE FROM error_history WHERE profile_id=1", [])?;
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
    let mut query = connection.prepare("SELECT v.version, COALESCE(d.status, 'staged'), v.imported_at FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=1 WHERE v.mod_id=?1 ORDER BY v.imported_at DESC, v.id DESC")?;
    let rows = query.query_map([mod_id], |row| {
        Ok(VersionInfo {
            version: row.get(0)?,
            status: row.get(1)?,
            imported_at: row.get(2)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn history(
    connection: &Connection,
    mod_id: Option<&str>,
    limit: i64,
) -> Result<Vec<HistoryItem>, CoreError> {
    let mut query = connection.prepare("SELECT id, mod_id, action, detail, created_at FROM history WHERE profile_id=1 AND action <> 'update_checked' AND (?1 IS NULL OR mod_id=?1) ORDER BY created_at DESC, id DESC LIMIT ?2")?;
    let rows = query.query_map(params![mod_id, limit], |row| {
        Ok(HistoryItem {
            id: row.get(0)?,
            mod_id: row.get(1)?,
            action: row.get(2)?,
            detail: row.get(3)?,
            created_at: row.get(4)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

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
        assert_eq!(reopened.errors().unwrap().len(), 3);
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
}
