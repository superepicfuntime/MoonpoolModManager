use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

use super::catalog::Catalog;
use super::error::CoreError;
use super::import::{managed_dir, remove_managed};
use super::paths;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OldVersion {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub size_bytes: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupUsage {
    pub total_bytes: i64,
    pub current_bytes: i64,
    pub old_bytes: i64,
    pub versions: Vec<OldVersion>,
}

impl Catalog {
    pub fn cleanup_usage(&self) -> Result<CleanupUsage, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT m.id,m.name,v.version,COALESCE((SELECT SUM(f.size_bytes) FROM version_files f WHERE f.version_id=v.id),0),v.id=(SELECT x.id FROM mod_versions x WHERE x.mod_id=m.id ORDER BY x.imported_at DESC,x.id DESC LIMIT 1),EXISTS(SELECT 1 FROM deployments d WHERE d.version_id=v.id AND d.status='enabled'),EXISTS(SELECT 1 FROM profile_selections s WHERE s.mod_id=m.id AND s.version=v.version),EXISTS(SELECT 1 FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id WHERE f.version_id=v.id) FROM mods m JOIN mod_versions v ON v.mod_id=m.id ORDER BY m.name COLLATE NOCASE,v.imported_at DESC,v.id DESC")?;
        let mut total_bytes = 0;
        let mut versions = Vec::new();
        let mut counts = std::collections::HashMap::new();
        for row in query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, bool>(6)?,
                row.get::<_, bool>(7)?,
            ))
        })? {
            let (id, name, version, size, latest, enabled, selected, owned) = row?;
            total_bytes += size;
            *counts.entry(id.clone()).or_insert(0) += 1;
            if !latest && !enabled && !selected && !owned {
                versions.push(OldVersion {
                    mod_id: id,
                    name,
                    version,
                    size_bytes: size,
                });
            }
        }
        versions.retain(|item| counts.get(&item.mod_id).is_some_and(|count| *count > 1));
        let old_bytes = versions.iter().map(|item| item.size_bytes).sum();
        Ok(CleanupUsage {
            total_bytes,
            current_bytes: total_bytes - old_bytes,
            old_bytes,
            versions,
        })
    }

    pub fn cleanup_old_versions(&self, confirm: bool) -> Result<Vec<String>, CoreError> {
        if !confirm {
            return Err(CoreError::InvalidImport(
                "confirm cleanup before removing old staged versions".into(),
            ));
        }
        let _critical = self.begin_critical_operation()?;
        let mut errors = Vec::new();
        for item in self.cleanup_usage()?.versions {
            if let Err(error) = self.remove_version(item.mod_id.clone(), item.version.clone(), true)
            {
                errors.push(format!("{} {}: {error}", item.name, item.version));
            }
        }
        Ok(errors)
    }

    pub fn remove_version(
        &self,
        mod_id: String,
        version: String,
        confirm: bool,
    ) -> Result<(), CoreError> {
        if !confirm {
            return Err(CoreError::InvalidImport(
                "confirm removal before deleting a staged version".into(),
            ));
        }
        let _critical = self.begin_critical_operation()?;
        paths::id(&mod_id)?;
        paths::version(&version)?;
        let connection = self.connect()?;
        let (id, payload): (i64, String) = connection
            .query_row(
                "SELECT id,payload_path FROM mod_versions WHERE mod_id=?1 AND version=?2",
                params![mod_id, version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| CoreError::InvalidImport("staged version not found".into()))?;
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM mod_versions WHERE mod_id=?1",
            [&mod_id],
            |row| row.get(0),
        )?;
        if count <= 1 {
            return Err(CoreError::InvalidImport(
                "keep at least one staged version; use Remove Mod to remove the entire mod".into(),
            ));
        }
        let owned: i64 = connection.query_row("SELECT COUNT(*) FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id WHERE f.version_id=?1", [id], |row| row.get(0))?;
        let enabled: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM deployments WHERE version_id=?1 AND status='enabled') OR EXISTS(SELECT 1 FROM profile_selections WHERE mod_id=?2 AND version=?3)", params![id, mod_id, version], |row| row.get(0))?;
        if owned > 0 || enabled {
            return Err(CoreError::InvalidImport(
                "disable this version or deploy another version before removing it".into(),
            ));
        }
        let staging: Option<String> = connection.query_row(
            "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )?;
        let target = if let Some(staging) = staging.as_deref() {
            let target = Path::new(staging).join(paths::relative(&payload)?);
            let target = target
                .parent()
                .ok_or_else(|| CoreError::InvalidImport("invalid staged version path".into()))?;
            if target == Path::new(staging) || target == Path::new(staging).join(&mod_id) {
                return Err(CoreError::InvalidImport(
                    "invalid staged version folder".into(),
                ));
            }
            match fs::symlink_metadata(target) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(CoreError::InvalidImport(
                        "the staged version is not a regular directory".into(),
                    ));
                }
                Ok(_) => Some(target.to_path_buf()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            }
        } else {
            None
        };
        let trash = if let (Some(staging), Some(target)) = (staging.as_deref(), target.as_ref()) {
            managed_dir(Path::new(staging), &[".modmanager", "trash"])?;
            let trash = Path::new(staging)
                .join(".modmanager/trash")
                .join(Uuid::new_v4().to_string());
            fs::rename(target, &trash)?;
            Some((trash, target.clone()))
        } else {
            None
        };
        let transaction = connection.unchecked_transaction()?;
        let result = (|| {
            transaction.execute("DELETE FROM deployments WHERE version_id=?1", [id])?;
            transaction.execute("DELETE FROM mod_versions WHERE id=?1", [id])?;
            transaction.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'version_removed',?2)", params![mod_id, format!("Removed staged version {version}")])?;
            transaction.commit()?;
            Ok::<_, CoreError>(())
        })();
        if let Err(error) = result {
            if let Some((trash, target)) = &trash {
                fs::rename(trash, target)?;
            }
            return Err(error);
        }
        if let Some((trash, _)) = trash {
            remove_managed(&trash)?;
        }
        Ok(())
    }

    pub fn remove_mod(
        &self,
        mod_id: String,
        confirm: bool,
        keep_edits: bool,
    ) -> Result<(), CoreError> {
        if !confirm {
            return Err(CoreError::InvalidImport(
                "confirm removal before deleting staged versions".into(),
            ));
        }
        let _critical = self.begin_critical_operation()?;
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        let name = connection
            .query_row("SELECT name FROM mods WHERE id=?1", [&mod_id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .ok_or_else(|| CoreError::InvalidImport("mod not found".into()))?;
        let owned = connection.query_row("SELECT COUNT(*) FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE o.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1", [&mod_id], |row| row.get::<_, i64>(0))?;
        drop(connection);
        if owned > 0 {
            self.disable_mod(mod_id.clone(), keep_edits)?;
        }
        let connection = self.connect()?;
        let staging = connection
            .query_row(
                "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
                [],
                |row| row.get::<_, Option<String>>(0),
            )?
            .map(PathBuf::from);
        let target = if let Some(staging) = staging {
            validate_root(&staging, &mod_id, &connection)?
        } else {
            None
        };
        let trash = if let (Some(staging), Some(target)) = (
            self.settings()?.staging_path.map(PathBuf::from),
            target.as_ref(),
        ) {
            if target.exists() {
                managed_dir(&staging, &[".modmanager", "trash"])?;
                let trash = staging
                    .join(".modmanager")
                    .join("trash")
                    .join(Uuid::new_v4().to_string());
                fs::rename(target, &trash)?;
                Some((trash, target.clone()))
            } else {
                None
            }
        } else {
            None
        };
        let transaction = connection.unchecked_transaction()?;
        let result = (|| {
            transaction.execute("DELETE FROM deployments WHERE profile_id=(SELECT id FROM active_profile) AND version_id IN (SELECT id FROM mod_versions WHERE mod_id=?1)", [&mod_id])?;
            transaction.execute("DELETE FROM mods WHERE id=?1", [&mod_id])?;
            transaction.execute(
                "DELETE FROM settings WHERE key=?1",
                [format!("mod_strategy:{mod_id}")],
            )?;
            transaction.execute(
                "DELETE FROM settings WHERE key IN (?1,?2)",
                params![
                    format!("mod_primary_config:{mod_id}"),
                    format!("mod_auto_merge:{mod_id}")
                ],
            )?;
            transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'mod_removed', ?2)", params![mod_id, format!("Removed {name} ({mod_id}); backups were retained")])?;
            transaction.commit()?;
            Ok::<_, CoreError>(())
        })();
        if let Err(error) = result {
            if let Some((trash, target)) = &trash {
                fs::rename(trash, target)?;
            }
            return Err(error);
        }
        if let Some((trash, _)) = trash {
            remove_managed(&trash).map_err(|error| {
                CoreError::ImportIo(format!(
                    "mod removed, but cleanup failed at {}: {error}",
                    trash.display()
                ))
            })?;
        }
        Ok(())
    }
}

fn validate_root(
    staging: &Path,
    id: &str,
    connection: &rusqlite::Connection,
) -> Result<Option<PathBuf>, CoreError> {
    let parent = staging;
    let target = paths::mod_root(connection, staging, id)?;
    match fs::symlink_metadata(parent) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(CoreError::InvalidImport(
                "the staging folder is not a regular directory".into(),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Some(target));
        }
        Err(error) => return Err(error.into()),
    }
    match fs::symlink_metadata(&target) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(CoreError::InvalidImport(
                "the managed mod folder is not a regular directory".into(),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(Some(target))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_keeps_latest_and_any_profile_selection_and_reports_usage() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(super::super::catalog::catalog_path(
            &root.path().join("data"),
        ));
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','archive')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample/1/payload'),(2,'sample','2','sample/2/payload'),(3,'sample','3','sample/3/payload')", []).unwrap();
        connection.execute("INSERT INTO version_files (version_id,relative_path,sha256,size_bytes) VALUES (1,'a',?1,100),(2,'a',?1,200),(3,'a',?1,300)", [format!("{:0<64}", "a")]).unwrap();
        connection
            .execute("INSERT INTO profiles (id,name) VALUES (2,'Second')", [])
            .unwrap();
        connection.execute("INSERT INTO profile_selections (profile_id,mod_id,version) VALUES (2,'sample','2')", []).unwrap();
        let usage = catalog.cleanup_usage().unwrap();
        assert_eq!(usage.total_bytes, 600);
        assert_eq!(usage.old_bytes, 100);
        assert_eq!(usage.versions[0].version, "1");
        assert!(
            catalog
                .remove_version("sample".into(), "2".into(), true)
                .is_err()
        );
        assert!(catalog.cleanup_old_versions(false).is_err());
        assert!(catalog.cleanup_old_versions(true).unwrap().is_empty());
        assert!(catalog.cleanup_usage().unwrap().versions.is_empty());
    }
    use crate::core::catalog::catalog_path;
    use crate::core::deployment::ApplyRequest;
    use crate::core::import::{Destination, SourceKind, StageRequest};
    use crate::core::settings::Settings;

    fn setup() -> (tempfile::TempDir, Catalog, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let game = root.path().join("game");
        fs::create_dir(&staging).unwrap();
        fs::create_dir(&game).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_str().unwrap().into()),
                game_path: Some(game.to_str().unwrap().into()),
            })
            .unwrap();
        (root, catalog, staging, game)
    }

    fn stage(root: &Path, catalog: &Catalog) {
        let source = root.join("source");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"mod").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "Sample".into(),
                version: "1".into(),
                dependencies: vec![],
                exclusions: None,
                source_url: None,
                destinations: inspection
                    .files
                    .iter()
                    .map(|file| Destination {
                        path: file.path.clone(),
                        destination: file.destination.clone(),
                        exclude: false,
                        config_override: None,
                    })
                    .collect(),
            })
            .unwrap();
    }

    #[test]
    fn removes_staged_versions_and_keeps_history_after_confirmation() {
        let (root, catalog, staging, _) = setup();
        stage(root.path(), &catalog);
        assert!(catalog.remove_mod("sample".into(), false, false).is_err());
        assert!(staging.join("sample").exists());
        catalog.remove_mod("sample".into(), true, false).unwrap();
        assert!(!staging.join("sample").exists());
        assert!(catalog.list_mods().unwrap().is_empty());
        assert!(
            catalog
                .history(Some("sample".into()))
                .unwrap()
                .iter()
                .any(|item| item.action == "mod_removed")
        );
    }

    #[test]
    fn removes_only_an_inactive_staged_version() {
        let (root, catalog, staging, _) = setup();
        stage(root.path(), &catalog);
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','2','sample/2/payload')", []).unwrap();
        drop(connection);
        fs::create_dir_all(staging.join("sample/2/payload")).unwrap();
        fs::write(staging.join("sample/2/payload/file"), b"keep until removed").unwrap();
        assert!(
            catalog
                .remove_version("sample".into(), "2".into(), false)
                .is_err()
        );
        catalog
            .remove_version("sample".into(), "2".into(), true)
            .unwrap();
        assert!(!staging.join("sample/2").exists());
        assert!(staging.join("sample/1").exists());
        assert!(
            catalog
                .remove_version("sample".into(), "1".into(), true)
                .is_err()
        );
        assert!(
            catalog
                .history(Some("sample".into()))
                .unwrap()
                .iter()
                .any(|item| item.action == "version_removed")
        );
    }

    #[test]
    fn disables_before_removal_and_preserves_original_backups() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog);
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/a.asi"), b"original").unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "1".into(),
                resolutions: vec![crate::core::deployment::ConflictChoice {
                    destination: "plugins/a.asi".into(),
                    action: crate::core::deployment::Resolution::BackupReplace,
                    observed_hash: plan.files[0].existing_hash.clone(),
                }],
            })
            .unwrap();
        catalog.remove_mod("sample".into(), true, false).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"original");
        assert!(staging.join("backups").exists());
        assert!(!staging.join("sample").exists());
        assert!(
            catalog
                .history(Some("sample".into()))
                .unwrap()
                .iter()
                .any(|item| item.action == "mod_removed")
        );
    }
}
