use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub staging_path: Option<String>,
    pub game_path: Option<String>,
}

impl Catalog {
    pub fn setup_attention(&self) -> Result<bool, CoreError> {
        let settings = self.settings()?;
        Ok([settings.staging_path, settings.game_path]
            .iter()
            .any(|path| path.as_ref().is_some_and(|path| !Path::new(path).is_dir())))
    }

    pub fn strategy(&self) -> Result<String, CoreError> {
        let connection = self.connect()?;
        connection
            .query_row(
                "SELECT value FROM settings WHERE key='deployment_strategy'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map(|value| value.unwrap_or_else(|| "auto".into()))
            .map_err(CoreError::from)
    }

    pub fn set_strategy(&self, strategy: String) -> Result<String, CoreError> {
        if !matches!(strategy.as_str(), "auto" | "hard_link" | "copy" | "symlink") {
            return Err(CoreError::InvalidPath {
                field: "deployment strategy",
                message: "choose auto, hard links only, copy only, or symbolic links".into(),
            });
        }
        let connection = self.connect()?;
        connection.execute("INSERT INTO settings (key,value) VALUES ('deployment_strategy',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [&strategy])?;
        Ok(strategy)
    }

    pub fn settings(&self) -> Result<Settings, CoreError> {
        let connection = self.connect()?;
        let paths = connection.query_row(
            "SELECT staging_path, game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| {
                Ok(Settings {
                    staging_path: row.get(0)?,
                    game_path: row.get(1)?,
                })
            },
        )?;
        Ok(paths)
    }

    pub fn save_settings(&self, settings: Settings) -> Result<Settings, CoreError> {
        let staging = normalize_folder(settings.staging_path.as_deref(), "staging folder")?;
        let game = normalize_folder(settings.game_path.as_deref(), "game folder")?;
        if let (Some(staging), Some(game)) = (&staging, &game)
            && (staging.starts_with(game) || game.starts_with(staging))
        {
            return Err(CoreError::InvalidPath {
                field: "folder selection",
                message: "staging and game folders cannot be the same or contain one another"
                    .into(),
            });
        }
        let settings = Settings {
            staging_path: staging.map(path_string).transpose()?,
            game_path: game.map(path_string).transpose()?,
        };
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let current: (Option<String>, Option<String>) = transaction.query_row(
            "SELECT staging_path, game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mods: i64 = transaction.query_row("SELECT COUNT(*) FROM mods", [], |row| row.get(0))?;
        let owned: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM file_ownership WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )?;
        if current.0.is_some() && current.0 != settings.staging_path && mods > 0 {
            return Err(CoreError::InvalidPath {
                field: "staging folder",
                message: "staged mods exist; moving the staging folder is not supported yet".into(),
            });
        }
        if current.1.is_some() && current.1 != settings.game_path && owned > 0 {
            return Err(CoreError::InvalidPath {
                field: "game folder",
                message: "deployed files exist; disable them before changing the game folder"
                    .into(),
            });
        }
        transaction.execute(
            "UPDATE profile_paths SET staging_path = ?1, game_path = ?2 WHERE profile_id=(SELECT id FROM active_profile)",
            params![settings.staging_path, settings.game_path],
        )?;
        transaction.execute(
            "UPDATE profile_paths SET staging_path=?1",
            [&settings.staging_path],
        )?;
        transaction.execute(
            "INSERT INTO history (profile_id, action, detail) VALUES ((SELECT id FROM active_profile), 'settings_saved', 'Updated staging and game folders')",
            [],
        )?;
        transaction.commit()?;
        super::staging_recovery::sync(&mut connection, &self.recovery, true)?;
        Ok(settings)
    }
}

pub(super) fn normalize_folder(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<PathBuf>, CoreError> {
    let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };
    let path = Path::new(value.trim());
    if !path.is_absolute() {
        return Err(CoreError::InvalidPath {
            field,
            message: "choose an absolute folder path".into(),
        });
    }
    let metadata = std::fs::metadata(path).map_err(|error| CoreError::PathAccess {
        field,
        message: error.to_string(),
    })?;
    if !metadata.is_dir() {
        return Err(CoreError::InvalidPath {
            field,
            message: "the selected path is not a folder".into(),
        });
    }
    dunce::canonicalize(path)
        .map(Some)
        .map_err(|error| CoreError::PathAccess {
            field,
            message: error.to_string(),
        })
}

fn path_string(path: PathBuf) -> Result<String, CoreError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| CoreError::InvalidPath {
            field: "folder selection",
            message: "the path contains text that cannot be stored".into(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    fn setup() -> (tempfile::TempDir, Catalog) {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        (root, catalog)
    }

    #[test]
    fn saves_and_reloads_selected_folders_without_touching_them() {
        let (root, catalog) = setup();
        let staging = root.path().join("staging");
        let game = root.path().join("game");
        std::fs::create_dir(&staging).unwrap();
        std::fs::create_dir(&game).unwrap();
        assert_eq!(catalog.settings().unwrap(), Settings::default());
        let settings = Settings {
            staging_path: Some(staging.to_str().unwrap().into()),
            game_path: Some(game.to_str().unwrap().into()),
        };
        let saved = catalog.save_settings(settings).unwrap();
        assert_eq!(catalog.settings().unwrap(), saved);
        assert_eq!(std::fs::read_dir(staging).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(game).unwrap().count(), 0);
    }

    #[test]
    fn refuses_missing_files_and_overlapping_folders() {
        let (root, catalog) = setup();
        let game = root.path().join("game");
        std::fs::create_dir(&game).unwrap();
        let nested = game.join("nested");
        std::fs::create_dir(&nested).unwrap();
        let overlapping = Settings {
            staging_path: Some(nested.to_str().unwrap().into()),
            game_path: Some(game.to_str().unwrap().into()),
        };
        assert!(matches!(
            catalog.save_settings(overlapping),
            Err(CoreError::InvalidPath { .. })
        ));
        assert!(matches!(
            catalog.save_settings(Settings {
                staging_path: Some("relative".into()),
                game_path: None
            }),
            Err(CoreError::InvalidPath { .. })
        ));
        assert!(matches!(
            catalog.save_settings(Settings {
                staging_path: Some(game.join("missing").to_str().unwrap().into()),
                game_path: None
            }),
            Err(CoreError::PathAccess { .. })
        ));
        assert_eq!(catalog.settings().unwrap(), Settings::default());
    }

    #[test]
    fn refuses_a_file_as_a_folder_and_allows_clearing_a_saved_path() {
        let (root, catalog) = setup();
        let folder = root.path().join("folder");
        let file = root.path().join("file");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&file, "example").unwrap();
        catalog
            .save_settings(Settings {
                staging_path: Some(folder.to_str().unwrap().into()),
                game_path: None,
            })
            .unwrap();
        assert!(matches!(
            catalog.save_settings(Settings {
                staging_path: Some(file.to_str().unwrap().into()),
                game_path: None
            }),
            Err(CoreError::InvalidPath { .. })
        ));
        assert_eq!(
            catalog.save_settings(Settings::default()).unwrap(),
            Settings::default()
        );
        assert_eq!(catalog.settings().unwrap(), Settings::default());
    }
}
