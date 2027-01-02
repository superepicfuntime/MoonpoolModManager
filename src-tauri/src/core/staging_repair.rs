use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;
use super::files::set_readonly;
use super::{import, paths};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagingIssue {
    pub relative: String,
    pub destination: Option<String>,
    pub status: String,
    pub expected_hash: String,
    pub current_hash: Option<String>,
}

#[derive(Clone)]
struct File {
    relative: String,
    destination: Option<String>,
    hash: String,
    config_override: Option<bool>,
}

impl Catalog {
    pub fn staging_issues(
        &self,
        mod_id: String,
        version: String,
    ) -> Result<Vec<StagingIssue>, CoreError> {
        paths::id(&mod_id)?;
        paths::version(&version)?;
        let connection = self.connect()?;
        let Context {
            staging, payload, ..
        } = context(&connection, &mod_id, &version)?;
        let root = staging.join(paths::relative(&payload)?);
        validate_directory(&staging, &root)?;
        if fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(error("the staged payload is a symbolic link"));
        }
        let files = files(&connection, &mod_id, &version)?;
        let mut issues = Vec::new();
        for file in files {
            if paths::config_for(
                file.destination.as_deref().unwrap_or(&file.relative),
                file.config_override,
            ) {
                continue;
            }
            let target = root.join(paths::relative(&file.relative)?);
            validate_directory(&staging, &target)?;
            let (status, current) = staged_status(&target, &file.hash)?;
            if let Some(status) = status {
                issues.push(StagingIssue {
                    relative: file.relative,
                    destination: file.destination,
                    status: status.into(),
                    expected_hash: file.hash,
                    current_hash: current,
                });
            }
        }
        Ok(issues)
    }

    pub fn reset_staging(
        &self,
        mod_id: String,
        version: String,
        confirm: bool,
    ) -> Result<usize, CoreError> {
        if !confirm {
            return Err(error("confirm staging reset before restoring files"));
        }
        let _critical = self.begin_critical_operation()?;
        paths::id(&mod_id)?;
        paths::version(&version)?;
        let connection = self.connect()?;
        let Context {
            staging,
            payload,
            source_type,
            source_reference,
            archive,
        } = context(&connection, &mod_id, &version)?;
        let payload = paths::relative(&payload)?;
        let root = staging.join(&payload);
        validate_directory(&staging, &root)?;
        if fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(error("the staged payload is a symbolic link"));
        }
        let mut affected = Vec::new();
        for file in files(&connection, &mod_id, &version)? {
            if paths::config_for(
                file.destination.as_deref().unwrap_or(&file.relative),
                file.config_override,
            ) {
                continue;
            }
            let target = root.join(paths::relative(&file.relative)?);
            if staged_status(&target, &file.hash)?.0.is_some() {
                affected.push(file);
            }
        }
        if affected.is_empty() {
            return Ok(0);
        }
        import::managed_dir(&staging, &[".modmanager"])?;
        let temporary = tempfile::tempdir_in(staging.join(".modmanager"))?;
        let archive_dir = temporary.path().join("archive");
        let mut originals = Vec::new();
        if let Some(archive) = archive {
            originals.push(
                root.parent()
                    .ok_or_else(|| error("invalid version folder"))?
                    .join(paths::relative(&archive)?),
            );
        }
        if source_type == "archive"
            && let Some(source) = source_reference.as_deref()
        {
            originals.push(PathBuf::from(source));
        }
        let mut archive_checked = false;
        let game: Option<String> = connection.query_row(
            "SELECT game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )?;
        let mut prepared = Vec::new();
        let mut failures = Vec::new();
        for (index, file) in affected.iter().enumerate() {
            let relative = paths::relative(&file.relative)?;
            let mut candidates = Vec::new();
            if let Some(source) = source_reference.as_deref() {
                if source_type == "folder" {
                    candidates.push(Path::new(source).join(&relative));
                }
                if source_type == "standalone"
                    && file.relative
                        == Path::new(source)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or_default()
                {
                    candidates.push(PathBuf::from(source));
                }
            }
            if let Some(game) = game.as_deref()
                && let Some(destination) = file.destination.as_deref()
            {
                let owned = connection.query_row("SELECT 1 FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE o.profile_id=(SELECT id FROM active_profile) AND o.destination=?1 COLLATE NOCASE AND v.mod_id=?2 AND v.version=?3 AND f.relative_path=?4", params![destination, mod_id, version, file.relative], |_| Ok(())).optional()?.is_some();
                if owned {
                    candidates.push(Path::new(game).join(paths::relative(destination)?));
                }
                if let Some(destination) = file.destination.as_deref() {
                    let mut backups = connection.prepare("SELECT backup_path FROM backups WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE AND sha256=?2")?;
                    let backup_paths = backups
                        .query_map(params![destination, file.hash], |row| {
                            row.get::<_, String>(0)
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    for backup in backup_paths {
                        let candidate = staging.join(paths::relative(&backup)?);
                        if validate_directory(&staging, &candidate).is_ok() {
                            candidates.push(candidate);
                        }
                    }
                }
            }
            let mut found = None;
            for candidate in candidates {
                if matches!(fs::symlink_metadata(&candidate), Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file())
                {
                    continue;
                }
                if !candidate.is_file() {
                    continue;
                }
                if import::hash(&candidate)? == file.hash {
                    found = Some(candidate);
                    break;
                }
            }
            if found.is_none() && !archive_checked {
                archive_checked = true;
                for original in &originals {
                    if !original.is_file()
                        || fs::symlink_metadata(original)?.file_type().is_symlink()
                    {
                        continue;
                    }
                    fs::create_dir_all(&archive_dir)?;
                    let mut limits = import::Limits::default();
                    if import::extract(original, &archive_dir, &mut limits).is_ok() {
                        break;
                    }
                    fs::remove_dir_all(&archive_dir)?;
                }
            }
            if found.is_none() && archive_dir.is_dir() {
                let candidate = archive_dir.join(&relative);
                if let Ok(metadata) = fs::symlink_metadata(&candidate)
                    && metadata.is_file()
                    && !metadata.file_type().is_symlink()
                    && import::hash(&candidate)? == file.hash
                {
                    found = Some(candidate);
                }
            }
            if let Some(candidate) = found {
                let copy = temporary.path().join(format!("restore-{index}"));
                fs::copy(&candidate, &copy)?;
                if import::hash(&copy)? != file.hash {
                    return Err(error(format!(
                        "restore candidate changed: {}",
                        file.relative
                    )));
                }
                set_readonly(&copy, true)?;
                prepared.push((file.clone(), copy));
            } else {
                failures.push(file.relative.clone());
            }
        }
        if !failures.is_empty() {
            return Err(error(format!(
                "cannot reset staging files: {}. Re-import a known-good version; no files were changed.",
                failures.join(", ")
            )));
        }
        for (file, _) in &prepared {
            let target = root.join(paths::relative(&file.relative)?);
            validate_directory(&staging, &target)?;
            let parent = target
                .parent()
                .ok_or_else(|| error("invalid staged file"))?;
            fs::create_dir_all(parent)?;
        }
        let mut changed = Vec::new();
        for (index, (file, copy)) in prepared.iter().enumerate() {
            let target = root.join(paths::relative(&file.relative)?);
            validate_directory(&staging, &target)?;
            let parent = target
                .parent()
                .ok_or_else(|| error("invalid staged file"))?;
            let mut missing_parents = Vec::new();
            let mut ancestor = parent;
            while !ancestor.exists() && ancestor.starts_with(&root) {
                missing_parents.push(ancestor.to_path_buf());
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| error("invalid staged parent"))?;
            }
            fs::create_dir_all(parent)?;
            let backup = temporary.path().join(format!("original-{index}"));
            let original = match fs::symlink_metadata(&target) {
                Ok(metadata) => {
                    if metadata.is_file()
                        && !metadata.file_type().is_symlink()
                        && metadata.permissions().readonly()
                    {
                        set_readonly(&target, false)?;
                    }
                    if let Err(operation) = fs::rename(&target, &backup) {
                        if metadata.is_file()
                            && !metadata.file_type().is_symlink()
                            && metadata.permissions().readonly()
                        {
                            fs::set_permissions(&target, metadata.permissions())?;
                        }
                        rollback(&changed)?;
                        return Err(operation.into());
                    }
                    Some(backup)
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            if let Err(operation) = fs::rename(copy, &target) {
                if let Some(original) = original {
                    fs::rename(original, &target)?;
                }
                rollback(&changed)?;
                for directory in missing_parents {
                    if directory.exists() {
                        fs::remove_dir(directory)?;
                    }
                }
                return Err(operation.into());
            }
            changed.push((target, original));
        }
        if let Err(operation) = connection.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'staging_reset',?2)", params![mod_id, format!("Reset {} staged file(s) for {version} to recorded hashes", changed.len())]) {
            rollback(&changed)?;
            return Err(operation.into());
        }
        Ok(changed.len())
    }
}

fn error(message: impl Into<String>) -> CoreError {
    CoreError::Deployment(message.into())
}

struct Context {
    staging: PathBuf,
    payload: String,
    source_type: String,
    source_reference: Option<String>,
    archive: Option<String>,
}

fn context(connection: &Connection, mod_id: &str, version: &str) -> Result<Context, CoreError> {
    let staging: Option<String> = connection.query_row(
        "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| row.get(0),
    )?;
    let staging =
        PathBuf::from(staging.ok_or_else(|| error("choose a staging folder in Settings"))?);
    if !staging.is_dir() {
        return Err(error("the selected staging folder is unavailable"));
    }
    let (payload, archive): (String, Option<String>) = connection.query_row("SELECT payload_path,original_archive_path FROM mod_versions WHERE mod_id=?1 AND version=?2", params![mod_id, version], |row| Ok((row.get(0)?, row.get(1)?))).optional()?.ok_or_else(|| error("this mod version has not been staged"))?;
    let (source_type, source_reference): (String, Option<String>) = connection.query_row(
        "SELECT source_type,source_reference FROM mods WHERE id=?1",
        [mod_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Context {
        staging,
        payload,
        source_type,
        source_reference,
        archive,
    })
}

fn files(connection: &Connection, mod_id: &str, version: &str) -> Result<Vec<File>, CoreError> {
    let mut query = connection.prepare("SELECT f.relative_path,f.destination,f.sha256,f.config_override FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1 AND v.version=?2 ORDER BY f.relative_path")?;
    let rows = query.query_map(params![mod_id, version], |row| {
        Ok(File {
            relative: row.get(0)?,
            destination: row.get(1)?,
            hash: row.get(2)?,
            config_override: row.get(3)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn validate_directory(root: &Path, target: &Path) -> Result<(), CoreError> {
    let mut current = root.to_path_buf();
    if fs::symlink_metadata(&current)?.file_type().is_symlink() {
        return Err(error("the staging root is a symbolic link"));
    }
    let relative = target
        .strip_prefix(root)
        .map_err(|_| error("staged path is outside the staging folder"))?;
    for component in relative.components() {
        current.push(component);
        if let Ok(metadata) = fs::symlink_metadata(&current)
            && metadata.file_type().is_symlink()
            && current != target
        {
            return Err(error(format!(
                "staging parent is a symbolic link: {}",
                current.display()
            )));
        }
    }
    Ok(())
}

fn staged_status(
    target: &Path,
    expected: &str,
) -> Result<(Option<&'static str>, Option<String>), CoreError> {
    match fs::symlink_metadata(target) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Ok((Some("unsafe"), None))
        }
        Ok(_) => {
            let current = import::hash(target)?;
            Ok((
                if current == expected {
                    None
                } else {
                    Some("changed")
                },
                Some(current),
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((Some("missing"), None)),
        Err(error) => Err(error.into()),
    }
}

fn rollback(changed: &[(PathBuf, Option<PathBuf>)]) -> Result<(), CoreError> {
    for (target, backup) in changed.iter().rev() {
        if fs::symlink_metadata(target).is_ok() {
            if target.is_file() && !fs::symlink_metadata(target)?.file_type().is_symlink() {
                set_readonly(target, false)?;
            }
            fs::remove_file(target)?;
        }
        if let Some(backup) = backup {
            fs::rename(backup, target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;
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
                staging_path: Some(staging.to_string_lossy().into()),
                game_path: Some(game.to_string_lossy().into()),
            })
            .unwrap();
        (root, catalog, staging, game)
    }

    fn stage(catalog: &Catalog, source: &Path, kind: SourceKind) {
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), kind)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "Sample".into(),
                version: "1".into(),
                dependencies: Vec::new(),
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

    fn change(path: &Path, contents: &[u8]) {
        set_readonly(path, false).unwrap();
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn resets_changed_staging_from_matching_folder_without_touching_game() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"original").unwrap();
        stage(&catalog, &source, SourceKind::Folder);
        catalog.set_strategy("copy".into()).unwrap();
        catalog
            .apply_deployment(crate::core::deployment::ApplyRequest {
                mod_id: "sample".into(),
                version: "1".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
        change(&staging.join("sample/1/payload/plugins/a.asi"), b"changed");
        assert_eq!(
            catalog.staging_issues("sample".into(), "1".into()).unwrap()[0].status,
            "changed"
        );
        assert!(
            catalog
                .reset_staging("sample".into(), "1".into(), false)
                .is_err()
        );
        assert_eq!(
            catalog
                .reset_staging("sample".into(), "1".into(), true)
                .unwrap(),
            1
        );
        assert_eq!(
            fs::read(staging.join("sample/1/payload/plugins/a.asi")).unwrap(),
            b"original"
        );
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"original");
        assert!(
            catalog
                .staging_issues("sample".into(), "1".into())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn reset_restores_from_archive_and_refuses_untrusted_changes() {
        use std::io::Write;
        let (root, catalog, staging, _) = setup();
        let archive = root.path().join("sample.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        writer
            .start_file("plugins/a.asi", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"original").unwrap();
        writer.finish().unwrap();
        stage(&catalog, &archive, SourceKind::Archive);
        let target = staging.join("sample/1/payload/plugins/a.asi");
        change(&target, b"changed");
        assert_eq!(
            catalog
                .reset_staging("sample".into(), "1".into(), true)
                .unwrap(),
            1
        );
        assert_eq!(fs::read(&target).unwrap(), b"original");
        change(&target, b"changed");
        let original = staging.join("sample/1/source/sample.zip");
        set_readonly(&original, false).unwrap();
        fs::remove_file(original).unwrap();
        fs::remove_file(&archive).unwrap();
        assert!(
            catalog
                .reset_staging("sample".into(), "1".into(), true)
                .unwrap_err()
                .to_string()
                .contains("no files were changed")
        );
        assert_eq!(fs::read(&target).unwrap(), b"changed");
    }
}
