use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use super::{catalog::Catalog, error::CoreError, paths};

impl Catalog {
    pub fn mod_folder(
        &self,
        mod_id: &str,
        version: &str,
        source: bool,
    ) -> Result<PathBuf, CoreError> {
        paths::id(mod_id)?;
        paths::version(version)?;
        let connection = self.connect()?;
        let (kind, reference): (String, Option<String>) = connection
            .query_row(
                "SELECT source_type, source_reference FROM mods WHERE id=?1",
                [mod_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| error("mod not found"))?;
        if source {
            if kind != "folder" {
                return Err(error("this mod does not have a source folder"));
            }
            let reference = reference
                .filter(|path| !path.trim().is_empty())
                .ok_or_else(|| error("no source folder is configured for this mod"))?;
            let folder = PathBuf::from(reference);
            return directory(&folder);
        }
        let staging: Option<String> = connection.query_row(
            "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )?;
        let staging = staging.ok_or_else(|| error("choose a staging folder in Settings"))?;
        let payload: String = connection
            .query_row(
                "SELECT payload_path FROM mod_versions WHERE mod_id=?1 AND version=?2",
                params![mod_id, version],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| error("this mod version has not been staged"))?;
        let relative = paths::relative(&payload)?;
        if !relative.ends_with("payload")
            || relative
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                != Some(version)
        {
            return Err(error("the staged folder is outside the mod version"));
        }
        let staging = Path::new(&staging);
        directory(&paths::mod_root(&connection, staging, mod_id)?)?;
        directory(
            &staging.join(
                relative
                    .parent()
                    .ok_or_else(|| error("invalid staged folder"))?,
            ),
        )?;
        directory(&staging.join(relative))
    }
}

fn error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(message.into())
}

fn directory(path: &Path) -> Result<PathBuf, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            Ok(path.to_path_buf())
        }
        Ok(_) => Err(error(format!(
            "folder is not a regular directory: {}",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(self::error(format!(
            "folder is unavailable: {}",
            path.display()
        ))),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resolves_staged_and_source_folders_and_rejects_missing_or_unsafe_paths() {
        let temporary = tempdir().unwrap();
        let staging = temporary.path().join("staging");
        let source = temporary.path().join("source");
        fs::create_dir_all(staging.join("sample/1/payload")).unwrap();
        fs::create_dir_all(&source).unwrap();
        let catalog = Catalog::new(temporary.path().join("catalog.sqlite3"));
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "UPDATE profile_paths SET staging_path=?1 WHERE profile_id=1",
                [staging.to_str().unwrap()],
            )
            .unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type,source_reference) VALUES ('sample','Sample','folder',?1), ('archive','Archive','archive',NULL)", [source.to_str().unwrap()]).unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','sample/1/payload'), ('archive','1','../outside')", []).unwrap();
        assert_eq!(
            catalog.mod_folder("sample", "1", false).unwrap(),
            staging.join("sample/1/payload")
        );
        assert_eq!(catalog.mod_folder("sample", "1", true).unwrap(), source);
        assert!(catalog.mod_folder("archive", "1", true).is_err());
        assert!(catalog.mod_folder("archive", "1", false).is_err());
        assert!(catalog.mod_folder("missing", "1", false).is_err());
        assert!(catalog.mod_folder("../invalid", "1", false).is_err());
        fs::remove_dir(&source).unwrap();
        fs::remove_dir(staging.join("sample/1/payload")).unwrap();
        assert!(
            catalog
                .mod_folder("sample", "1", false)
                .unwrap_err()
                .to_string()
                .contains("unavailable")
        );
        assert!(
            catalog
                .mod_folder("sample", "1", true)
                .unwrap_err()
                .to_string()
                .contains("unavailable")
        );
    }
}
