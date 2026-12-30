use std::fs;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use super::error::CoreError;
use super::paths;

pub(super) fn migrate(connection: &Connection) -> Result<(), CoreError> {
    let has_paths: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='profile_paths')",
        [],
        |row| row.get(0),
    )?;
    if !has_paths {
        return Ok(());
    }
    let staging: Option<String> = connection
        .query_row(
            "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let Some(staging) = staging else {
        return Ok(());
    };
    let staging = Path::new(&staging);
    let legacy = staging.join("mods");
    let legacy_exists = match fs::symlink_metadata(&legacy) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(layout_error(
                "the legacy mods path is not a regular directory; resolve it before continuing",
            ));
        }
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    let mut query = connection.prepare("SELECT id FROM mods")?;
    let ids = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    let mut moves = Vec::new();
    for id in ids.iter().filter(|_| legacy_exists) {
        paths::id(id)?;
        let source = legacy.join(id);
        let target = staging.join(id);
        match fs::symlink_metadata(&source) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(layout_error(format!(
                    "legacy mod {id} is not a regular directory"
                )));
            }
            Ok(_) => {
                if target.exists() || fs::symlink_metadata(&target).is_ok() {
                    return Err(layout_error(format!(
                        "cannot migrate {id}: {} already exists; resolve the conflict before continuing",
                        target.display()
                    )));
                }
                if id.eq_ignore_ascii_case("mods") || id.eq_ignore_ascii_case("backups") {
                    return Err(layout_error(format!("cannot migrate reserved mod ID {id}")));
                }
                moves.push((source, target));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    for (source, target) in moves {
        fs::rename(source, target)?;
    }
    let mut query =
        connection.prepare("SELECT id, mod_id, version, payload_path FROM mod_versions WHERE payload_path LIKE 'mods/%' OR payload_path NOT LIKE (mod_id || '/%')")?;
    let versions = query
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    for (id, mod_id, version, path) in versions {
        if let Some(path) = legacy_path(&path, &mod_id).or_else(|| {
            let expected = format!("{mod_id}/{version}/payload");
            (path == format!("{version}/payload") && staging.join(&expected).is_dir())
                .then_some(expected)
        }) {
            connection.execute(
                "UPDATE mod_versions SET payload_path=?1 WHERE id=?2",
                params![path, id],
            )?;
        }
    }
    let mut query = connection.prepare("SELECT id, plan FROM operation_journal WHERE (?1 OR state='pending') AND plan LIKE '%mods/%'")?;
    let journals = query
        .query_map([legacy_exists], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    for (id, plan) in journals {
        let Ok(mut value) = serde_json::from_str::<Value>(&plan) else {
            continue;
        };
        let Some(entries) = value.get_mut("entries").and_then(Value::as_array_mut) else {
            continue;
        };
        let mut changed = false;
        for entry in entries {
            if let Some(path) = entry.get("staged").and_then(Value::as_str)
                && let Some(mod_id) = path
                    .strip_prefix("mods/")
                    .and_then(|path| path.split('/').next())
                && ids.iter().any(|id| id == mod_id)
                && let Some(path) = legacy_path(path, mod_id)
            {
                entry["staged"] = Value::String(path);
                changed = true;
            }
        }
        if changed {
            connection.execute(
                "UPDATE operation_journal SET plan=?1 WHERE id=?2",
                params![
                    serde_json::to_string(&value)
                        .map_err(|error| layout_error(error.to_string()))?,
                    id
                ],
            )?;
        }
    }
    if legacy_exists {
        let mut remaining = fs::read_dir(&legacy)?;
        if remaining.next().transpose()?.is_none() {
            fs::remove_dir(&legacy)?;
        } else {
            connection.execute("INSERT INTO history (profile_id, action, detail) SELECT 1, 'staging_migration_notice', 'Legacy mods folder retained because it contains entries not owned by the catalog' WHERE NOT EXISTS (SELECT 1 FROM history WHERE action='staging_migration_notice')", [])?;
        }
    }
    Ok(())
}

fn legacy_path(path: &str, mod_id: &str) -> Option<String> {
    let prefix = format!("mods/{mod_id}/");
    path.strip_prefix(&prefix)
        .filter(|path| paths::relative(path).is_ok())
        .map(|path| format!("{mod_id}/{path}"))
}

fn layout_error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::{Catalog, catalog_path};
    use std::path::PathBuf;

    fn setup() -> (tempfile::TempDir, Catalog, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        fs::create_dir(&staging).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(super::super::settings::Settings {
                staging_path: Some(staging.to_string_lossy().into()),
                game_path: None,
            })
            .unwrap();
        (root, catalog, staging)
    }

    #[test]
    fn migrates_known_mods_and_keeps_unowned_entries() {
        let (_root, catalog, staging) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','mods/sample/1/payload')", []).unwrap();
        drop(connection);
        fs::create_dir_all(staging.join("mods/sample/1/payload")).unwrap();
        fs::write(staging.join("mods/sample/1/payload/file"), b"mod").unwrap();
        fs::write(staging.join("mods/unowned"), b"keep").unwrap();
        let connection = catalog.connect().unwrap();
        assert_eq!(
            fs::read(staging.join("sample/1/payload/file")).unwrap(),
            b"mod"
        );
        assert_eq!(fs::read(staging.join("mods/unowned")).unwrap(), b"keep");
        let payload: String = connection
            .query_row(
                "SELECT payload_path FROM mod_versions WHERE mod_id='sample'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(payload, "sample/1/payload");
        assert!(staging.join("mods").exists());
    }

    #[test]
    fn refuses_destination_conflicts_without_moving_files() {
        let (_root, catalog, staging) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        drop(connection);
        fs::create_dir_all(staging.join("mods/sample")).unwrap();
        fs::write(staging.join("mods/sample/file"), b"old").unwrap();
        fs::create_dir(staging.join("sample")).unwrap();
        fs::write(staging.join("sample/file"), b"new").unwrap();
        assert!(
            catalog
                .connect()
                .unwrap_err()
                .to_string()
                .contains("already exists")
        );
        assert_eq!(fs::read(staging.join("mods/sample/file")).unwrap(), b"old");
        assert_eq!(fs::read(staging.join("sample/file")).unwrap(), b"new");
    }

    #[test]
    fn removes_an_empty_legacy_folder_and_updates_recovery_paths() {
        let (_root, catalog, staging) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','mods/sample/1/payload')", []).unwrap();
        connection.execute("INSERT INTO operation_journal (profile_id,action,state,plan) VALUES (1,'deploy','completed',?1)", [r#"{"entries":[{"staged":"mods/sample/1/payload/file"}]}"#]).unwrap();
        drop(connection);
        fs::create_dir_all(staging.join("mods/sample/1/payload")).unwrap();
        let connection = catalog.connect().unwrap();
        assert!(!staging.join("mods").exists());
        let plan: String = connection
            .query_row("SELECT plan FROM operation_journal", [], |row| row.get(0))
            .unwrap();
        assert!(plan.contains("sample/1/payload/file"));
        assert!(!plan.contains("mods/sample"));
    }

    #[test]
    fn repairs_payload_paths_that_omitted_the_mod_id() {
        let (_root, catalog, staging) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','1/payload')", []).unwrap();
        drop(connection);
        fs::create_dir_all(staging.join("sample/1/payload")).unwrap();
        let connection = catalog.connect().unwrap();
        let path: String = connection
            .query_row(
                "SELECT payload_path FROM mod_versions WHERE mod_id='sample'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(path, "sample/1/payload");
    }
}
