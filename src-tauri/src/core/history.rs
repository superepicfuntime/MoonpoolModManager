use rusqlite::{Connection, OptionalExtension, params};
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
}
