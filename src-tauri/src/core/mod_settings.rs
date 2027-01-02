use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{catalog::Catalog, config_merge, error::CoreError, import, paths};

const MAX_TEXT: u64 = 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingFile {
    pub path: String,
    pub destination: String,
    pub exists: bool,
    pub editable: bool,
    pub default_available: bool,
    pub merge_supported: bool,
    pub merge_available: bool,
    #[serde(default)]
    pub new_settings_available: bool,
    #[serde(default)]
    pub merge_issue: Option<String>,
    pub content: Option<String>,
    pub default_content: Option<String>,
    pub hash: Option<String>,
    pub issue: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingSave {
    pub mod_id: String,
    pub version: String,
    pub path: String,
    pub content: String,
    pub expected_hash: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingReset {
    pub mod_id: String,
    pub version: String,
    pub path: String,
    pub expected_hash: Option<String>,
    pub confirm: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingPreview {
    pub lines: Vec<ModSettingDiffLine>,
    pub additions: usize,
    pub removals: usize,
    #[serde(default)]
    pub new_settings: Option<Vec<ModSettingValue>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingValue {
    pub section: Option<String>,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingDiffLine {
    pub kind: &'static str,
    pub text: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingBackup {
    pub id: String,
    pub version: String,
    pub created_at: u64,
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettingBackupRequest {
    pub mod_id: String,
    pub version: String,
    pub path: String,
    pub backup_id: String,
    pub expected_hash: Option<String>,
    pub confirm: bool,
}

struct Context {
    game: Option<PathBuf>,
    staging: Option<PathBuf>,
    payload: String,
    archive: Option<String>,
    enabled: bool,
}

struct ConfigFile {
    path: String,
    destination: String,
    hash: String,
}

#[derive(Default)]
struct GeneratedIndex {
    claims: std::collections::HashMap<String, std::collections::HashSet<String>>,
    folders: std::collections::HashMap<String, std::collections::HashSet<String>>,
    names: std::collections::HashMap<String, std::collections::HashSet<String>>,
}

struct GeneratedScan<'a> {
    game: &'a Path,
    index: &'a GeneratedIndex,
    ids: &'a std::collections::HashSet<String>,
    requested: &'a std::collections::HashSet<String>,
    files: Vec<(String, String, String)>,
    visited: std::collections::HashMap<(PathBuf, bool), usize>,
}

impl GeneratedIndex {
    fn add_hints(&mut self, id: &str, destination: &str) {
        let destination = destination.replace('\\', "/");
        let path = Path::new(&destination);
        let id = id.to_ascii_lowercase();
        if let Some(stem) = path.file_stem().and_then(|value| value.to_str()) {
            for name in config_names(stem) {
                self.names.entry(name).or_default().insert(id.clone());
            }
        }
        for folder in config_folders(&destination) {
            self.folders.entry(folder).or_default().insert(id.clone());
        }
    }

    fn matches(&self, id: &str, path: &str, filename: &str, parent: &str) -> bool {
        let id = id.to_ascii_lowercase();
        if self
            .claims
            .get(&path.to_ascii_lowercase())
            .is_some_and(|owners| owners.iter().any(|owner| owner != &id))
        {
            return false;
        }
        let normalized = normalized_config(&id);
        if normalized.len() >= 3 && normalized == filename {
            return true;
        }
        let folders = config_folders(path);
        let mut folder_match = false;
        for folder in &folders {
            if let Some(owners) = self.folders.get(folder) {
                if owners.len() != 1 || !owners.contains(&id) {
                    return false;
                }
                folder_match = true;
                break;
            }
        }
        if normalized.len() >= 3
            && (normalized == parent
                || folders.iter().any(|folder| {
                    Path::new(folder)
                        .file_name()
                        .and_then(|value| value.to_str())
                        .is_some_and(|name| normalized_config(name) == normalized)
                }))
        {
            return true;
        }
        if let Some(stem) = Path::new(path).file_stem().and_then(|value| value.to_str()) {
            for name in config_names(stem) {
                if let Some(owners) = self.names.get(&name) {
                    return (owners.len() == 1 && owners.contains(&id))
                        || (folder_match && owners.contains(&id));
                }
            }
        }
        folder_match
    }
}

struct Defaults<'a> {
    context: &'a Context,
    archive: Option<tempfile::TempDir>,
    archive_checked: bool,
    archive_index: Option<std::collections::HashMap<String, Vec<PathBuf>>>,
}

impl<'a> Defaults<'a> {
    fn new(context: &'a Context) -> Self {
        Self {
            context,
            archive: None,
            archive_checked: false,
            archive_index: None,
        }
    }

    fn get(&mut self, file: &ConfigFile) -> Result<Option<String>, CoreError> {
        if file.hash.is_empty() {
            return Ok(None);
        }
        if let Some(text) = staged_default(self.context, file).ok().flatten() {
            return Ok(Some(text));
        }
        if !self.archive_checked {
            self.archive = archive_root(self.context)?;
            self.archive_checked = true;
        }
        if self.archive_index.is_none()
            && let Some(archive) = &self.archive
        {
            self.archive_index = Some(archive_index(archive.path())?);
        }
        archive_default(
            file,
            self.archive.as_ref().map(|directory| directory.path()),
            self.archive_index.as_ref(),
        )
    }
}

impl Catalog {
    pub fn mod_settings(
        &self,
        mod_id: String,
        version: String,
    ) -> Result<Vec<ModSettingFile>, CoreError> {
        paths::id(&mod_id)?;
        paths::version(&version)?;
        let connection = self.connect()?;
        let context = context(&connection, &mod_id, &version)?;
        let mut files = config_files(&connection, &mod_id, &version)?;
        if context.enabled
            && let Some(game) = &context.game
        {
            files.extend(generated_files(&connection, &mod_id, game, &files)?);
        }
        let mut defaults = Defaults::new(&context);
        let mut results = Vec::new();
        for file in files {
            let default = defaults.get(&file)?;
            let (current, issue) = if let Some(game) = &context.game {
                match safe_target(game, &file.destination).and_then(|target| read_text(&target)) {
                    Ok(value) => (value, None),
                    Err(error) => (None, Some(error.to_string())),
                }
            } else {
                (None, None)
            };
            let exists = current.is_some() || issue.is_some();
            let text = current
                .as_ref()
                .map(|(_, text)| text.clone())
                .or_else(|| default.clone());
            let (merged, new_settings) = match (&current, &default) {
                (Some((_, current)), Some(default)) => {
                    config_merge::merge_and_settings(&file.path, current, default)
                }
                _ => (None, None),
            };
            let merge_available = merged.as_ref().is_some_and(|merged| {
                current
                    .as_ref()
                    .is_some_and(|(_, current)| merged != current)
            });
            let merge_issue = if current.is_some()
                && default.is_some()
                && config_merge::supported(&file.path)
                && merged.is_none()
            {
                Some("This configuration could not be merged safely; review duplicate keys or invalid syntax manually.".into())
            } else {
                None
            };
            let new_settings_available = new_settings.is_some_and(|values| !values.is_empty());
            results.push(ModSettingFile {
                path: file.path.clone(),
                destination: file.destination,
                exists,
                editable: context.enabled
                    && context.game.as_ref().is_some_and(|path| path.is_dir())
                    && issue.is_none(),
                default_available: default.is_some(),
                merge_supported: config_merge::supported(&file.path),
                merge_available,
                new_settings_available,
                merge_issue,
                content: text,
                default_content: default,
                hash: current.map(|(hash, _)| hash),
                issue,
            });
        }
        Ok(results)
    }

    pub fn preferred_mod_setting(&self, mod_id: String) -> Result<Option<String>, CoreError> {
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        connection
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                [format!("mod_primary_config:{mod_id}")],
                |row| row.get(0),
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn set_preferred_mod_setting(
        &self,
        mod_id: String,
        path: Option<String>,
    ) -> Result<(), CoreError> {
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        if let Some(path) = &path {
            paths::relative(path)?;
            let mut versions =
                connection.prepare("SELECT version FROM mod_versions WHERE mod_id=?1")?;
            let versions = versions
                .query_map([&mod_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut known = false;
            for version in versions {
                if config_file(&connection, &mod_id, &version, path).is_ok() {
                    known = true;
                    break;
                }
            }
            if !known {
                return Err(error("choose a configuration file belonging to this mod"));
            }
        }
        if let Some(path) = path {
            connection.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![format!("mod_primary_config:{mod_id}"), path])?;
        } else {
            connection.execute(
                "DELETE FROM settings WHERE key=?1",
                [format!("mod_primary_config:{mod_id}")],
            )?;
        }
        super::staging_recovery::write_mod(&connection, &mod_id)?;
        Ok(())
    }

    pub fn auto_merge_mod_settings(&self, mod_id: String) -> Result<bool, CoreError> {
        paths::id(&mod_id)?;
        auto_merge(&self.connect()?, &mod_id)
    }

    pub fn set_auto_merge_mod_settings(
        &self,
        mod_id: String,
        enabled: bool,
    ) -> Result<(), CoreError> {
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        if enabled {
            connection.execute("INSERT INTO settings (key,value) VALUES (?1,'true') ON CONFLICT(key) DO UPDATE SET value=excluded.value", [format!("mod_auto_merge:{mod_id}")])?;
        } else {
            connection.execute(
                "DELETE FROM settings WHERE key=?1",
                [format!("mod_auto_merge:{mod_id}")],
            )?;
        }
        super::staging_recovery::write_mod(&connection, &mod_id)?;
        Ok(())
    }

    pub fn save_mod_setting(&self, save: ModSettingSave) -> Result<ModSettingFile, CoreError> {
        paths::id(&save.mod_id)?;
        paths::version(&save.version)?;
        let _critical = self.begin_critical_operation()?;
        let connection = self.connect()?;
        let context = context(&connection, &save.mod_id, &save.version)?;
        let file = config_file(&connection, &save.mod_id, &save.version, &save.path)?;
        let game = context
            .game
            .as_ref()
            .ok_or_else(|| error("choose a game folder in Settings"))?;
        if !game.is_dir() {
            return Err(error("the selected game folder is unavailable"));
        }
        if !context.enabled {
            return Err(error(
                "deploy this mod before editing its game configuration",
            ));
        }
        if save.content.len() as u64 > MAX_TEXT || save.content.contains('\0') {
            return Err(error("configuration text must be UTF-8 and at most 1 MB"));
        }
        let target = safe_target(game, &file.destination)?;
        let current = read_text(&target)?;
        if current.as_ref().map(|(hash, _)| hash.as_str()) != save.expected_hash.as_deref() {
            return Err(error(
                "this configuration changed outside Moonpool; reopen it before saving",
            ));
        }
        if let Some((_, content)) = &current
            && content == &save.content
        {
            return self
                .mod_settings(save.mod_id, save.version)?
                .into_iter()
                .find(|item| item.path == save.path)
                .ok_or_else(|| error("configuration not found"));
        }
        if current.is_some() {
            let staging = context
                .staging
                .as_ref()
                .ok_or_else(|| error("choose a staging folder for configuration backups"))?;
            backup(staging, &save.mod_id, &save.version, &file.path, &target)?;
        }
        write_text(&target, &save.content)?;
        connection.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'mod_settings_saved',?2)", params![save.mod_id, format!("Updated configuration {}", file.path)])?;
        self.mod_settings(save.mod_id, save.version)?
            .into_iter()
            .find(|item| item.path == save.path)
            .ok_or_else(|| error("configuration not found"))
    }

    pub fn reset_mod_setting(&self, reset: ModSettingReset) -> Result<ModSettingFile, CoreError> {
        if !reset.confirm {
            return Err(error("confirm before restoring default configuration"));
        }
        let _critical = self.begin_critical_operation()?;
        let connection = self.connect()?;
        let context = context(&connection, &reset.mod_id, &reset.version)?;
        let file = config_file(&connection, &reset.mod_id, &reset.version, &reset.path)?;
        let default = Defaults::new(&context)
            .get(&file)?
            .ok_or_else(|| error("no verified default is available for this configuration"))?;
        self.save_mod_setting(ModSettingSave {
            mod_id: reset.mod_id,
            version: reset.version,
            path: reset.path,
            content: default,
            expected_hash: reset.expected_hash,
        })
    }

    pub fn merge_mod_setting(&self, merge: ModSettingReset) -> Result<ModSettingFile, CoreError> {
        if !merge.confirm {
            return Err(error("confirm before merging new default settings"));
        }
        let _critical = self.begin_critical_operation()?;
        let connection = self.connect()?;
        let context = context(&connection, &merge.mod_id, &merge.version)?;
        let file = config_file(&connection, &merge.mod_id, &merge.version, &merge.path)?;
        let (current, merged, _) = merge_content(&context, &file, merge.expected_hash.as_deref())?;
        self.save_mod_setting(ModSettingSave {
            mod_id: merge.mod_id,
            version: merge.version,
            path: merge.path,
            content: merged,
            expected_hash: Some(current),
        })
    }

    pub fn preview_mod_setting_merge(
        &self,
        mod_id: String,
        version: String,
        path: String,
        expected_hash: Option<String>,
    ) -> Result<ModSettingPreview, CoreError> {
        let connection = self.connect()?;
        let context = context(&connection, &mod_id, &version)?;
        let file = config_file(&connection, &mod_id, &version, &path)?;
        let (hash, _, new_settings) = merge_content(&context, &file, expected_hash.as_deref())?;
        let current = read_text(&safe_target(
            context
                .game
                .as_ref()
                .ok_or_else(|| error("choose a game folder in Settings"))?,
            &file.destination,
        )?)?
        .ok_or_else(|| error("deploy this configuration before merging"))?;
        if current.0 != hash {
            return Err(error(
                "this configuration changed outside Moonpool; reopen it before merging",
            ));
        }
        Ok(ModSettingPreview {
            lines: Vec::new(),
            additions: 0,
            removals: 0,
            new_settings: Some(new_settings),
        })
    }

    pub fn mod_setting_backups(
        &self,
        mod_id: String,
        version: String,
        path: String,
    ) -> Result<Vec<ModSettingBackup>, CoreError> {
        let connection = self.connect()?;
        let context = context(&connection, &mod_id, &version)?;
        let file = config_file(&connection, &mod_id, &version, &path)?;
        let staging = context
            .staging
            .as_ref()
            .ok_or_else(|| error("choose a staging folder in Settings"))?;
        backup_candidates(&connection, staging, &mod_id, &file.path, None)
    }

    pub fn preview_mod_setting_backup(
        &self,
        request: ModSettingBackupRequest,
    ) -> Result<ModSettingPreview, CoreError> {
        let connection = self.connect()?;
        let context = context(&connection, &request.mod_id, &request.version)?;
        let file = config_file(
            &connection,
            &request.mod_id,
            &request.version,
            &request.path,
        )?;
        let staging = context
            .staging
            .as_ref()
            .ok_or_else(|| error("choose a staging folder in Settings"))?;
        let backup = backup_content(
            &connection,
            staging,
            &request.mod_id,
            &file.path,
            &request.backup_id,
        )?;
        let current = if let Some(game) = &context.game {
            read_text(&safe_target(game, &file.destination)?)?
        } else {
            None
        };
        if current.as_ref().map(|(hash, _)| hash.as_str()) != request.expected_hash.as_deref() {
            return Err(error(
                "this configuration changed outside Moonpool; reopen it before restoring",
            ));
        }
        Ok(diff(
            current
                .as_ref()
                .map(|(_, content)| content.as_str())
                .unwrap_or(""),
            &backup,
        ))
    }

    pub fn restore_mod_setting_backup(
        &self,
        request: ModSettingBackupRequest,
    ) -> Result<ModSettingFile, CoreError> {
        if !request.confirm {
            return Err(error("confirm before restoring a configuration backup"));
        }
        let _critical = self.begin_critical_operation()?;
        let connection = self.connect()?;
        let context = context(&connection, &request.mod_id, &request.version)?;
        let file = config_file(
            &connection,
            &request.mod_id,
            &request.version,
            &request.path,
        )?;
        let staging = context
            .staging
            .as_ref()
            .ok_or_else(|| error("choose a staging folder in Settings"))?;
        let backup = backup_content(
            &connection,
            staging,
            &request.mod_id,
            &file.path,
            &request.backup_id,
        )?;
        self.save_mod_setting(ModSettingSave {
            mod_id: request.mod_id,
            version: request.version,
            path: request.path,
            content: backup,
            expected_hash: request.expected_hash,
        })
    }
}

pub(super) fn settings_available(
    connection: &Connection,
    id: &str,
    version: &str,
    enabled: bool,
) -> Result<Option<bool>, CoreError> {
    let known = config_files(connection, id, version)?;
    if !known.is_empty() {
        return Ok(Some(true));
    }
    if !enabled {
        return Ok(Some(false));
    }
    let game: Option<String> = connection.query_row(
        "SELECT game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| row.get(0),
    )?;
    let Some(game) = game.filter(|path| Path::new(path).is_dir()) else {
        return Ok(Some(false));
    };
    match generated_files(connection, id, Path::new(&game), &known) {
        Ok(files) => Ok(Some(!files.is_empty())),
        Err(error) => {
            log::warn!("could not determine configuration for {id}: {error}");
            Ok(None)
        }
    }
}

pub(super) fn has_known_config(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<bool, CoreError> {
    Ok(!config_files(connection, id, version)?.is_empty())
}

pub(super) fn generated_availability(
    connection: &Connection,
    ids: &[String],
    game: &Path,
) -> Result<std::collections::HashMap<String, bool>, CoreError> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let index = generated_index(connection)?;
    let candidates = generated_candidates(game, &index, ids)?;
    let mut result = ids
        .iter()
        .map(|id| (id.clone(), false))
        .collect::<std::collections::HashMap<_, _>>();
    for (path, filename, parent) in candidates {
        for id in ids {
            if !result[id] && index.matches(id, &path, &filename, &parent) {
                result.insert(id.clone(), true);
            }
        }
    }
    Ok(result)
}

pub(super) fn new_defaults(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<bool, CoreError> {
    let context = context(connection, id, version)?;
    let Some(game) = &context.game else {
        return Ok(false);
    };
    let files = config_files(connection, id, version)?;
    let mut defaults = Defaults::new(&context);
    for file in files {
        if !config_merge::supported(&file.path) {
            continue;
        }
        let Some((_, current)) = read_text(&safe_target(game, &file.destination)?)? else {
            continue;
        };
        let default = defaults.get(&file)?;
        if let Some(default) = default
            && config_merge::new_settings(&file.path, &current, &default)
                .is_some_and(|values| !values.is_empty())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn auto_merge(connection: &Connection, id: &str) -> Result<bool, CoreError> {
    let value: Option<String> = connection
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("mod_auto_merge:{id}")],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value.as_deref() == Some("true"))
}

pub(super) fn merge_deployed(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<Vec<String>, CoreError> {
    if !auto_merge(connection, id)? {
        return Ok(Vec::new());
    }
    let context = context(connection, id, version)?;
    let Some(staging) = &context.staging else {
        return Ok(Vec::new());
    };
    let mut merged_files = Vec::new();
    let mut defaults = Defaults::new(&context);
    for file in config_files(connection, id, version)? {
        if !config_merge::supported(&file.path) {
            continue;
        }
        let Some(game) = &context.game else { continue };
        let target = safe_target(game, &file.destination)?;
        let Some((hash, current)) = read_text(&target)? else {
            continue;
        };
        let default = defaults.get(&file)?;
        let Some(default) = default else { continue };
        let Some(merged) = config_merge::merge(&file.path, &current, &default) else {
            log::warn!(
                "could not automatically merge configuration {} for {id}: duplicate keys or invalid syntax",
                file.path
            );
            continue;
        };
        if merged == current {
            continue;
        }
        if read_text(&target)?
            .as_ref()
            .is_none_or(|(actual, _)| actual != &hash)
        {
            return Err(error(format!(
                "{} changed before merging; retry deployment",
                file.path
            )));
        }
        backup(staging, id, version, &file.path, &target)?;
        write_text(&target, &merged)?;
        merged_files.push(file.path);
    }
    Ok(merged_files)
}

fn context(connection: &Connection, id: &str, version: &str) -> Result<Context, CoreError> {
    paths::id(id)?;
    paths::version(version)?;
    let (game, staging): (Option<String>, Option<String>) = connection.query_row("SELECT game_path,staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let (payload, archive, enabled): (String, Option<String>, bool) = connection.query_row("SELECT v.payload_path,v.original_archive_path,EXISTS(SELECT 1 FROM deployments d WHERE d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled') FROM mod_versions v WHERE v.mod_id=?1 AND v.version=?2", params![id, version], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.ok_or_else(|| error("this mod version has not been staged"))?;
    Ok(Context {
        game: game.map(PathBuf::from),
        staging: staging.map(PathBuf::from),
        payload,
        archive,
        enabled,
    })
}

fn config_files(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<Vec<ConfigFile>, CoreError> {
    let mut query = connection.prepare("SELECT f.relative_path,f.destination,f.sha256,f.config_override FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1 AND v.version=?2 AND f.destination IS NOT NULL ORDER BY f.relative_path")?;
    let rows = query.query_map(params![id, version], |row| {
        let path: String = row.get(0)?;
        let destination: String = row.get(1)?;
        let hash: String = row.get(2)?;
        let explicit: Option<bool> = row.get(3)?;
        Ok(if paths::config_for(&destination, explicit) {
            Some(ConfigFile {
                path,
                destination,
                hash,
            })
        } else {
            None
        })
    })?;
    rows.filter_map(|row| row.transpose())
        .collect::<Result<Vec<_>, _>>()
        .map_err(CoreError::from)
}

fn config_file(
    connection: &Connection,
    id: &str,
    version: &str,
    path: &str,
) -> Result<ConfigFile, CoreError> {
    paths::relative(path)?;
    let files = config_files(connection, id, version)?;
    if let Some(file) = files.iter().find(|file| file.path == path) {
        return Ok(ConfigFile {
            path: file.path.clone(),
            destination: file.destination.clone(),
            hash: file.hash.clone(),
        });
    }
    let context = context(connection, id, version)?;
    if context.enabled
        && let Some(game) = &context.game
        && let Some(file) = generated_files(connection, id, game, &files)?
            .into_iter()
            .find(|file| file.path == path)
    {
        return Ok(file);
    }
    Err(error("configuration file not found"))
}

fn generated_files(
    connection: &Connection,
    id: &str,
    game: &Path,
    known: &[ConfigFile],
) -> Result<Vec<ConfigFile>, CoreError> {
    let mut files = Vec::new();
    let mut index = generated_index(connection)?;
    let mut known_paths = std::collections::HashSet::new();
    for file in known {
        known_paths.insert(file.destination.replace('\\', "/").to_ascii_lowercase());
        index.add_hints(id, &file.destination);
    }
    for (relative, filename, parent) in generated_candidates(game, &index, &[id.to_string()])? {
        if known_paths.contains(&relative.to_ascii_lowercase())
            || !index.matches(id, &relative, &filename, &parent)
        {
            continue;
        }
        files.push(ConfigFile {
            path: relative.clone(),
            destination: relative,
            hash: String::new(),
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

fn generated_index(connection: &Connection) -> Result<GeneratedIndex, CoreError> {
    let mut index = GeneratedIndex::default();
    let mut ownership = connection.prepare("SELECT version_file_id FROM file_ownership WHERE profile_id=(SELECT id FROM active_profile)")?;
    let owned = ownership
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<Result<std::collections::HashSet<_>, _>>()?;
    let mut query = connection.prepare("SELECT f.id,f.destination,v.mod_id FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE f.destination IS NOT NULL")?;
    for row in query.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })? {
        let (file_id, destination, id) = row?;
        index
            .claims
            .entry(destination.replace('\\', "/").to_ascii_lowercase())
            .or_default()
            .insert(id.to_ascii_lowercase());
        if owned.contains(&file_id) {
            index.add_hints(&id, &destination);
        }
    }
    Ok(index)
}

fn config_folders(path: &str) -> Vec<String> {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    let mut parts = normalized.split('/').collect::<Vec<_>>();
    parts.pop();
    let mut folders = Vec::new();
    while parts.len() > 1 || parts.first().is_some_and(|part| !generic_config_name(part)) {
        let folder = parts.join("/");
        if let Some(name) = parts.last()
            && !generic_config_name(name)
        {
            folders.push(folder);
        }
        if parts.is_empty() {
            break;
        }
        parts.pop();
    }
    folders
}

fn config_names(stem: &str) -> Vec<String> {
    let name = normalized_config(stem);
    if name.len() < 3 || generic_config_name(&name) {
        return Vec::new();
    }
    let mut names = vec![name.clone()];
    for marker in [
        "preferences",
        "preference",
        "settings",
        "setting",
        "config",
        "options",
        "option",
    ] {
        if let Some(prefix) = name.strip_suffix(marker)
            && prefix.len() >= 3
            && !generic_config_name(prefix)
        {
            names.push(prefix.to_string());
        }
        if let Some(suffix) = name.strip_prefix(marker)
            && suffix.len() >= 3
            && !generic_config_name(suffix)
        {
            names.push(suffix.to_string());
        }
    }
    names
}

fn generic_config_name(name: &str) -> bool {
    matches!(
        name,
        "" | "bin"
            | "plugins"
            | "scripts"
            | "mods"
            | "mod"
            | "packages"
            | "addon-packs"
            | "addonpacks"
            | "content"
            | "assets"
            | "resources"
            | "lib"
            | "libraries"
            | "config"
            | "configs"
            | "configuration"
            | "settings"
            | "setting"
            | "preferences"
            | "preference"
            | "options"
            | "option"
            | "data"
            | "main"
            | "index"
            | "core"
            | "plugin"
            | "script"
            | "game"
            | "runtime"
            | "shared"
            | "common"
            | "default"
    )
}

fn normalized_config(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn generated_candidates(
    game: &Path,
    index: &GeneratedIndex,
    ids: &[String],
) -> Result<Vec<(String, String, String)>, CoreError> {
    let requested = ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect::<std::collections::HashSet<_>>();
    let ids = ids
        .iter()
        .map(|id| normalized_config(id))
        .filter(|id| id.len() >= 3)
        .collect::<std::collections::HashSet<_>>();
    let mut scan = GeneratedScan {
        game,
        index,
        ids: &ids,
        requested: &requested,
        files: Vec::new(),
        visited: std::collections::HashMap::new(),
    };
    let roots = [
        "",
        "plugins",
        "scripts",
        "config",
        "settings",
        "bin/plugins",
        "bin/scripts",
    ];
    for root in roots {
        let folder = if root.is_empty() {
            game.to_path_buf()
        } else {
            game.join(root)
        };
        scan.scan(&folder, if root.is_empty() { 2 } else { 0 }, false)?;
    }
    let mut targeted_roots = Vec::<String>::new();
    let mut folders = index
        .folders
        .iter()
        .filter(|(_, owners)| owners.iter().any(|owner| requested.contains(owner)))
        .map(|(folder, _)| folder)
        .collect::<Vec<_>>();
    folders.sort();
    for folder in folders {
        if roots
            .iter()
            .filter(|root| !root.is_empty())
            .any(|root| folder.starts_with(&format!("{root}/")) || folder == root)
            || targeted_roots
                .iter()
                .any(|root| folder.starts_with(&format!("{root}/")))
        {
            continue;
        }
        if safe_target(game, folder).is_ok() {
            targeted_roots.push(folder.clone());
            scan.scan(&game.join(paths::relative(folder)?), 0, true)?;
        }
    }
    scan.files.sort_by(|a, b| a.0.cmp(&b.0));
    scan.files.dedup_by(|a, b| a.0 == b.0);
    Ok(scan.files)
}

impl GeneratedScan<'_> {
    fn scan(&mut self, folder: &Path, depth: usize, targeted: bool) -> Result<(), CoreError> {
        if depth > 6
            || self
                .visited
                .get(&(folder.to_path_buf(), targeted))
                .is_some_and(|seen| *seen <= depth)
        {
            return Ok(());
        }
        self.visited.insert((folder.to_path_buf(), targeted), depth);
        if let Ok(metadata) = fs::symlink_metadata(folder)
            && metadata.file_type().is_symlink()
        {
            return Ok(());
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(self.game)
                .map_err(|_| error("generated configuration is outside the game folder"))?
                .to_string_lossy()
                .replace('\\', "/");
            if paths::vise_runtime_data(&relative) {
                continue;
            }
            if metadata.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                let targeted = targeted
                    || self
                        .index
                        .folders
                        .get(&relative.to_ascii_lowercase())
                        .is_some_and(|owners| {
                            owners.iter().any(|owner| self.requested.contains(owner))
                        })
                    || self.ids.contains(&normalized_config(&name));
                if depth < 2 || (targeted && depth < 6) {
                    self.scan(&entry.path(), depth + 1, targeted)?;
                }
            } else if metadata.is_file() && paths::is_config(&relative) {
                let filename = entry
                    .path()
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string();
                let parent = entry
                    .path()
                    .parent()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string();
                self.files.push((
                    relative,
                    normalized_config(&filename),
                    normalized_config(&parent),
                ));
            }
        }
        Ok(())
    }
}

fn safe_target(root: &Path, relative: &str) -> Result<PathBuf, CoreError> {
    let path = root.join(paths::relative(relative)?);
    let mut current = root.to_path_buf();
    if let Ok(metadata) = fs::symlink_metadata(&current)
        && metadata.file_type().is_symlink()
    {
        return Err(error("the configuration root is a symbolic link"));
    }
    for component in path
        .strip_prefix(root)
        .map_err(|_| error("configuration path is outside its root"))?
        .components()
    {
        current.push(component);
        if let Ok(metadata) = fs::symlink_metadata(&current)
            && metadata.file_type().is_symlink()
        {
            return Err(error("configuration paths cannot be symbolic links"));
        }
    }
    Ok(path)
}

fn read_text(path: &Path) -> Result<Option<(String, String)>, CoreError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(error("configuration is not a regular file"));
    }
    if metadata.len() > MAX_TEXT {
        return Err(error("configuration exceeds 1 MB"));
    }
    let data = fs::read(path)?;
    if data.len() as u64 > MAX_TEXT {
        return Err(error("configuration exceeds 1 MB"));
    }
    if data.contains(&0) {
        return Err(error("configuration is not a UTF-8 text file"));
    }
    let hash = import::hash_bytes(&data);
    let text =
        String::from_utf8(data).map_err(|_| error("configuration is not a UTF-8 text file"))?;
    Ok(Some((hash, text)))
}

fn archive_root(context: &Context) -> Result<Option<tempfile::TempDir>, CoreError> {
    let Some(staging) = &context.staging else {
        return Ok(None);
    };
    let Some(archive) = &context.archive else {
        return Ok(None);
    };
    let version = Path::new(&context.payload)
        .parent()
        .ok_or_else(|| error("invalid version folder"))?;
    let archive = safe_target(
        staging,
        &version.join(paths::relative(archive)?).to_string_lossy(),
    )?;
    if !archive.is_file() {
        return Ok(None);
    }
    let directory = tempfile::tempdir().map_err(CoreError::from)?;
    let mut limits = import::Limits::default();
    import::extract(&archive, directory.path(), &mut limits)
        .map_err(|error| self::error(format!("cannot read the source archive: {error}")))?;
    Ok(Some(directory))
}

fn staged_default(context: &Context, file: &ConfigFile) -> Result<Option<String>, CoreError> {
    if file.hash.is_empty() {
        return Ok(None);
    }
    let Some(staging) = &context.staging else {
        return Ok(None);
    };
    let candidate = safe_target(
        staging,
        &Path::new(&context.payload)
            .join(paths::relative(&file.path)?)
            .to_string_lossy(),
    )?;
    match read_text(&candidate) {
        Ok(Some((hash, text))) if hash == file.hash => Ok(Some(text)),
        Ok(_) => Ok(None),
        Err(error) => Err(error),
    }
}

fn archive_default(
    file: &ConfigFile,
    archive: Option<&Path>,
    index: Option<&std::collections::HashMap<String, Vec<PathBuf>>>,
) -> Result<Option<String>, CoreError> {
    if file.hash.is_empty() {
        return Ok(None);
    }
    let mut candidates = Vec::new();
    if let Some(archive) = archive {
        candidates.push(archive.join(paths::relative(&file.path)?));
        let name = Path::new(&file.path).file_name();
        if let Some(name) = name {
            if let Some(index) = index {
                candidates.extend(
                    index
                        .get(&name.to_string_lossy().to_ascii_lowercase())
                        .cloned()
                        .unwrap_or_default(),
                );
            } else {
                archive_candidates(archive, name, &mut candidates)?;
            }
        }
    }
    for candidate in candidates {
        if let Ok(Some((hash, text))) = read_text(&candidate)
            && hash == file.hash
        {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn archive_index(
    root: &Path,
) -> Result<std::collections::HashMap<String, Vec<PathBuf>>, CoreError> {
    fn scan(
        root: &Path,
        index: &mut std::collections::HashMap<String, Vec<PathBuf>>,
    ) -> Result<(), CoreError> {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                scan(&entry.path(), index)?;
            } else if metadata.is_file() {
                index
                    .entry(entry.file_name().to_string_lossy().to_ascii_lowercase())
                    .or_default()
                    .push(entry.path());
            }
        }
        Ok(())
    }
    let mut index = std::collections::HashMap::new();
    scan(root, &mut index)?;
    Ok(index)
}

fn archive_candidates(
    root: &Path,
    name: &std::ffi::OsStr,
    candidates: &mut Vec<PathBuf>,
) -> Result<(), CoreError> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            archive_candidates(&entry.path(), name, candidates)?;
        } else if metadata.is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(&name.to_string_lossy())
        {
            candidates.push(entry.path());
        }
    }
    Ok(())
}

fn write_text(path: &Path, content: &str) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| error("invalid configuration parent"))?,
    )?;
    temp.write_all(content.as_bytes())?;
    temp.flush()?;
    if path.exists() {
        temp.persist(path).map_err(|error| error.error)?;
    } else {
        temp.persist_noclobber(path).map_err(|error| error.error)?;
    }
    Ok(())
}

fn backup(
    staging: &Path,
    id: &str,
    version: &str,
    file: &str,
    target: &Path,
) -> Result<(), CoreError> {
    let folder = staging
        .join(".modmanager/config-backups")
        .join(id)
        .join(version)
        .join(paths::relative(file)?);
    fs::create_dir_all(&folder)?;
    fs::copy(target, folder.join(uuid::Uuid::new_v4().to_string()))?;
    Ok(())
}

fn merge_content(
    context: &Context,
    file: &ConfigFile,
    expected: Option<&str>,
) -> Result<(String, String, Vec<ModSettingValue>), CoreError> {
    if !config_merge::supported(&file.path) {
        return Err(error(
            "automatic merging supports INI/CFG text and JSON configurations only",
        ));
    }
    let game = context
        .game
        .as_ref()
        .ok_or_else(|| error("choose a game folder in Settings"))?;
    let current = read_text(&safe_target(game, &file.destination)?)?
        .ok_or_else(|| error("deploy this configuration before merging"))?;
    if Some(current.0.as_str()) != expected {
        return Err(error(
            "this configuration changed outside Moonpool; reopen it before merging",
        ));
    }
    let default = Defaults::new(context)
        .get(file)?
        .ok_or_else(|| error("no verified default is available for this configuration"))?;
    let merged = config_merge::merge(&file.path, &current.1, &default)
        .ok_or_else(|| error("no safe configuration merge is available"))?;
    let values = config_merge::new_settings(&file.path, &current.1, &default)
        .unwrap_or_default()
        .into_iter()
        .map(|(section, key, value)| ModSettingValue {
            section,
            key,
            value,
        })
        .collect();
    Ok((current.0, merged, values))
}

fn diff(current: &str, next: &str) -> ModSettingPreview {
    let diff = similar::TextDiff::from_lines(current, next);
    let mut lines = Vec::new();
    let (mut additions, mut removals) = (0, 0);
    for change in diff.iter_all_changes() {
        let kind = match change.tag() {
            similar::ChangeTag::Delete => {
                removals += 1;
                "removed"
            }
            similar::ChangeTag::Insert => {
                additions += 1;
                "added"
            }
            similar::ChangeTag::Equal => "context",
        };
        lines.push(ModSettingDiffLine {
            kind,
            text: change.value().trim_end_matches(['\r', '\n']).to_string(),
            old_line: change.old_index().map(|index| index + 1),
            new_line: change.new_index().map(|index| index + 1),
        });
    }
    ModSettingPreview {
        lines,
        additions,
        removals,
        new_settings: None,
    }
}

fn backup_candidates(
    connection: &Connection,
    staging: &Path,
    id: &str,
    path: &str,
    selected: Option<&str>,
) -> Result<Vec<ModSettingBackup>, CoreError> {
    let root = staging
        .join(".modmanager/config-backups")
        .join(paths::relative(id)?);
    let versions = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let basename = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let mut query = connection.prepare("SELECT DISTINCT f.relative_path FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1")?;
    let known = query
        .query_map([id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let ambiguous = known
        .iter()
        .filter(|item| Path::new(item).file_name().and_then(|name| name.to_str()) == Some(basename))
        .count()
        > 1;
    let mut backups = Vec::new();
    for version in versions {
        let version = version?;
        let metadata = fs::symlink_metadata(version.path())?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            continue;
        }
        let version_name = version.file_name().to_string_lossy().into_owned();
        if paths::version(&version_name).is_err() {
            continue;
        }
        let exact = safe_target(&root, &format!("{version_name}/{path}"))?;
        if exact.is_dir() {
            for entry in fs::read_dir(&exact)? {
                let entry = entry?;
                if uuid::Uuid::parse_str(&entry.file_name().to_string_lossy()).is_err() {
                    continue;
                }
                if selected.is_some_and(|selected| {
                    entry
                        .path()
                        .strip_prefix(&root)
                        .ok()
                        .map(|path| path.to_string_lossy().replace('\\', "/"))
                        .as_deref()
                        != Some(selected)
                }) {
                    continue;
                }
                if let Some(backup) = backup_item(&root, &entry.path(), &version_name)? {
                    backups.push(backup);
                }
            }
        }
        if !ambiguous {
            for entry in fs::read_dir(version.path())? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.len() <= 37
                    || name
                        .get(..36)
                        .and_then(|prefix| uuid::Uuid::parse_str(prefix).ok())
                        .is_none()
                    || name.as_bytes().get(36) != Some(&b'-')
                    || name.get(37..) != Some(basename)
                {
                    continue;
                }
                if selected.is_some_and(|selected| {
                    entry
                        .path()
                        .strip_prefix(&root)
                        .ok()
                        .map(|path| path.to_string_lossy().replace('\\', "/"))
                        .as_deref()
                        != Some(selected)
                }) {
                    continue;
                }
                if let Some(backup) = backup_item(&root, &entry.path(), &version_name)? {
                    backups.push(backup);
                }
            }
        }
    }
    backups.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(backups)
}

fn backup_item(
    root: &Path,
    path: &Path,
    version: &str,
) -> Result<Option<ModSettingBackup>, CoreError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| error("backup is outside the configuration backup folder"))?
        .to_string_lossy()
        .replace('\\', "/");
    let target = safe_target(root, &relative)?;
    let metadata = fs::symlink_metadata(&target)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Ok(None);
    }
    let created_at = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    Ok(Some(ModSettingBackup {
        id: relative,
        version: version.into(),
        created_at,
        size: metadata.len(),
        hash: import::hash(&target)?,
    }))
}

fn backup_content(
    connection: &Connection,
    staging: &Path,
    id: &str,
    path: &str,
    backup_id: &str,
) -> Result<String, CoreError> {
    let backup = backup_candidates(connection, staging, id, path, Some(backup_id))?
        .into_iter()
        .find(|backup| backup.id == backup_id)
        .ok_or_else(|| error("configuration backup not found"))?;
    let root = staging
        .join(".modmanager/config-backups")
        .join(paths::relative(id)?);
    let target = safe_target(&root, &backup.id)?;
    let (hash, content) =
        read_text(&target)?.ok_or_else(|| error("configuration backup is unavailable"))?;
    if hash != backup.hash {
        return Err(error(
            "configuration backup changed; reopen it before restoring",
        ));
    }
    Ok(content)
}

fn error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidPath {
        field: "mod settings",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        catalog::catalog_path,
        deployment::ApplyRequest,
        import::{Destination, SourceKind, StageRequest},
        settings::Settings,
    };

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

    fn stage(catalog: &Catalog, root: &Path) {
        stage_version(catalog, root, "1", b"enabled=true\r\n");
    }

    fn stage_version(catalog: &Catalog, root: &Path, version: &str, config: &[u8]) {
        fs::create_dir_all(root.join("plugins")).unwrap();
        fs::write(root.join("plugins/sample.asi"), b"runtime").unwrap();
        fs::write(root.join("plugins/sample.ini"), config).unwrap();
        let inspection = catalog
            .inspect_import(root.to_string_lossy().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "Sample".into(),
                version: version.into(),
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

    fn deploy(catalog: &Catalog) {
        catalog.set_strategy("copy".into()).unwrap();
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "1".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
    }

    fn stage_named(catalog: &Catalog, root: &Path, id: &str, paths: &[&str]) {
        for path in paths {
            let target = root.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, b"runtime").unwrap();
        }
        let inspection = catalog
            .inspect_import(root.to_string_lossy().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: id.into(),
                name: id.into(),
                version: "1".into(),
                dependencies: Vec::new(),
                exclusions: None,
                source_url: None,
                destinations: inspection
                    .files
                    .iter()
                    .map(|file| Destination {
                        path: file.path.clone(),
                        destination: Some(file.path.clone()),
                        exclude: false,
                        config_override: None,
                    })
                    .collect(),
            })
            .unwrap();
    }

    fn deploy_named(catalog: &Catalog, id: &str) {
        catalog.set_strategy("copy".into()).unwrap();
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: id.into(),
                version: "1".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
    }

    #[test]
    fn detects_defaults_saves_with_backup_and_rejects_stale_changes() {
        let (root, catalog, staging, game) = setup();
        stage(&catalog, &root.path().join("source"));
        let file = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        assert_eq!(file.content.as_deref(), Some("enabled=true\r\n"));
        assert!(!file.editable);
        assert!(!file.exists);
        let save = |content: &str, hash| ModSettingSave {
            mod_id: "sample".into(),
            version: "1".into(),
            path: file.path.clone(),
            content: content.into(),
            expected_hash: hash,
        };
        assert!(catalog.save_mod_setting(save("changed", None)).is_err());
        deploy(&catalog);
        let file = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        let edited = catalog
            .save_mod_setting(save("custom=true\r\n", file.hash.clone()))
            .unwrap();
        assert_eq!(
            fs::read(game.join("plugins/sample.ini")).unwrap(),
            b"custom=true\r\n"
        );
        assert_eq!(
            fs::read(staging.join("sample/1/payload/plugins/sample.ini")).unwrap(),
            b"enabled=true\r\n"
        );
        assert_eq!(
            fs::read_dir(staging.join(".modmanager/config-backups/sample/1/plugins/sample.ini"))
                .unwrap()
                .count(),
            1
        );
        fs::write(game.join("plugins/sample.ini"), "outside").unwrap();
        assert!(
            catalog
                .save_mod_setting(save("stale", edited.hash))
                .is_err()
        );
        assert!(
            catalog
                .reset_mod_setting(ModSettingReset {
                    mod_id: "sample".into(),
                    version: "1".into(),
                    path: file.path.clone(),
                    expected_hash: None,
                    confirm: false
                })
                .is_err()
        );
        let latest = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        let reset = catalog
            .reset_mod_setting(ModSettingReset {
                mod_id: "sample".into(),
                version: "1".into(),
                path: file.path.clone(),
                expected_hash: latest.hash.clone(),
                confirm: true,
            })
            .unwrap();
        assert_eq!(reset.content.as_deref(), Some("enabled=true\r\n"));
        assert_eq!(
            fs::read_dir(staging.join(".modmanager/config-backups/sample/1/plugins/sample.ini"))
                .unwrap()
                .count(),
            2
        );
    }

    #[test]
    fn configuration_hash_matches_exact_bytes_and_rejects_concurrent_growth() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("test.ini");
        fs::write(&path, b"\xef\xbb\xbfenabled=true\r\n").unwrap();
        let (hash, text) = read_text(&path).unwrap().unwrap();
        assert_eq!(hash, import::hash(&path).unwrap());
        assert_eq!(hash, import::hash_bytes(b"\xef\xbb\xbfenabled=true\r\n"));
        assert_eq!(text, "\u{feff}enabled=true\r\n");
        fs::write(&path, [b'x'; 1024 * 1024 + 1]).unwrap();
        assert!(read_text(&path).is_err());
    }

    #[test]
    fn generated_availability_shares_scans_and_preserves_other_mod_ownership() {
        let (root, catalog, _, game) = setup();
        let _ = root;
        fs::create_dir_all(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/alpha.ini"), "alpha").unwrap();
        fs::write(game.join("plugins/beta.ini"), "beta").unwrap();
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('other','Other','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'other','1','other');
            INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES (1,1,'beta.ini','plugins/beta.ini','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1);").unwrap();
        let result =
            generated_availability(&connection, &["alpha".into(), "beta".into()], &game).unwrap();
        assert!(result["alpha"]);
        assert!(!result["beta"]);
    }

    #[test]
    fn generated_settings_match_deployed_names_and_private_folders_after_deployment() {
        let (root, catalog, _, game) = setup();
        stage_named(
            &catalog,
            &root.path().join("first"),
            "first",
            &[
                "plugins/Example.asi",
                "plugins/UniqueRuntime.asi",
                "plugins/PrivatePack/native.asi",
                "custom/ExtraPack/native.asi",
            ],
        );
        stage_named(
            &catalog,
            &root.path().join("second"),
            "second",
            &["scripts/OtherRuntime.luau"],
        );
        fs::create_dir_all(game.join("plugins/PrivatePack/config/deep")).unwrap();
        fs::create_dir_all(game.join("custom/ExtraPack/sub")).unwrap();
        fs::write(game.join("custom/ExtraPack/sub/settings.json"), "{}").unwrap();
        fs::write(game.join("plugins/Example.ini"), "example").unwrap();
        fs::write(game.join("plugins/UniqueRuntime-settings.json"), "{}").unwrap();
        fs::write(
            game.join("plugins/PrivatePack/config/deep/options.ini"),
            "private",
        )
        .unwrap();
        fs::write(game.join("plugins/OtherRuntime.ini"), "other").unwrap();
        fs::write(game.join("plugins/UniqueRuntimeExtra.ini"), "unrelated").unwrap();
        assert_eq!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .find(|item| item.id == "first")
                .unwrap()
                .settings_available,
            Some(false)
        );
        assert!(
            catalog
                .mod_settings("first".into(), "1".into())
                .unwrap()
                .is_empty()
        );
        deploy_named(&catalog, "first");
        deploy_named(&catalog, "second");
        let files = catalog.mod_settings("first".into(), "1".into()).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>(),
            [
                "custom/ExtraPack/sub/settings.json",
                "plugins/Example.ini",
                "plugins/PrivatePack/config/deep/options.ini",
                "plugins/UniqueRuntime-settings.json"
            ]
        );
        assert!(
            files
                .iter()
                .all(|file| file.exists && file.editable && !file.default_available)
        );
        assert!(
            catalog
                .mod_settings("second".into(), "1".into())
                .unwrap()
                .iter()
                .any(|file| file.path == "plugins/OtherRuntime.ini")
        );
        let connection = catalog.connect().unwrap();
        let result =
            generated_availability(&connection, &["first".into(), "second".into()], &game).unwrap();
        assert!(result["first"]);
        assert!(result["second"]);
        catalog
            .save_mod_setting(ModSettingSave {
                mod_id: "first".into(),
                version: "1".into(),
                path: "plugins/PrivatePack/config/deep/options.ini".into(),
                content: "changed".into(),
                expected_hash: Some(import::hash_bytes(b"private")),
            })
            .unwrap();
        assert_eq!(
            fs::read_to_string(game.join("plugins/PrivatePack/config/deep/options.ini")).unwrap(),
            "changed"
        );
    }

    #[test]
    fn generated_settings_do_not_claim_shared_folders_or_another_mods_named_files() {
        let (root, catalog, _, game) = setup();
        stage_named(
            &catalog,
            &root.path().join("first"),
            "first",
            &["plugins/Shared/one.asi", "plugins/Named.asi"],
        );
        stage_named(
            &catalog,
            &root.path().join("second"),
            "second",
            &["plugins/Shared/two.asi", "plugins/Claimed.asi"],
        );
        deploy_named(&catalog, "first");
        deploy_named(&catalog, "second");
        fs::create_dir_all(game.join("plugins/Shared")).unwrap();
        for path in [
            "plugins/Shared/options.ini",
            "plugins/Claimed.ini",
            "plugins/Named.ini",
            "plugins/main.ini",
        ] {
            fs::write(game.join(path), "generated").unwrap();
        }
        let files = catalog.mod_settings("first".into(), "1".into()).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>(),
            ["plugins/Named.ini"]
        );
        let files = catalog.mod_settings("second".into(), "1".into()).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>(),
            ["plugins/Claimed.ini"]
        );
        let connection = catalog.connect().unwrap();
        let index = generated_index(&connection).unwrap();
        assert!(!index.matches("first", "plugins/Shared/options.ini", "options", "shared"));
        assert!(!index.matches("second", "plugins/Shared/options.ini", "options", "shared"));
        assert!(!index.matches("first", "plugins/Claimed.ini", "claimed", "plugins"));
        let mut shared_id = GeneratedIndex::default();
        shared_id.add_hints("sample", "plugins/sample/runtime.asi");
        shared_id.add_hints("other", "plugins/sample/other.asi");
        assert!(!shared_id.matches(
            "sample",
            "plugins/sample/generated.ini",
            "generated",
            "sample"
        ));
        assert!(shared_id.matches("sample", "plugins/sample/sample.ini", "sample", "sample"));
    }

    #[test]
    fn backup_preview_hashes_only_the_selected_candidate() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        let staging = root.path().join("staging");
        let backups = staging.join(".modmanager/config-backups/sample/1/plugins");
        fs::create_dir_all(&backups).unwrap();
        let selected = "1/plugins/sample.ini/11111111-1111-1111-1111-111111111111";
        let other = "1/plugins/sample.ini/22222222-2222-2222-2222-222222222222";
        fs::create_dir_all(backups.join("sample.ini")).unwrap();
        fs::write(
            staging
                .join(".modmanager/config-backups/sample")
                .join(selected),
            b"first",
        )
        .unwrap();
        fs::write(
            staging
                .join(".modmanager/config-backups/sample")
                .join(other),
            b"second",
        )
        .unwrap();
        let matches = backup_candidates(
            &connection,
            &staging,
            "sample",
            "plugins/sample.ini",
            Some(selected),
        )
        .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, selected);
        assert_eq!(matches[0].hash, import::hash_bytes(b"first"));
    }

    #[test]
    fn defaults_reuse_one_archive_and_keep_verified_fallbacks_for_multiple_files() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("source.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for (name, text) in [("first.ini", "one=true"), ("second.ini", "two=true")] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        let context = Context {
            game: None,
            staging: Some(root.path().to_path_buf()),
            payload: "sample/1/payload".into(),
            archive: Some("source/source.zip".into()),
            enabled: false,
        };
        let archive_target = root.path().join("sample/1/source/source.zip");
        fs::create_dir_all(archive_target.parent().unwrap()).unwrap();
        fs::copy(&archive, &archive_target).unwrap();
        let mut defaults = Defaults::new(&context);
        for (name, text) in [("first.ini", "one=true"), ("second.ini", "two=true")] {
            let file = ConfigFile {
                path: format!("plugins/{name}"),
                destination: format!("plugins/{name}"),
                hash: import::hash_bytes(text.as_bytes()),
            };
            assert_eq!(defaults.get(&file).unwrap().as_deref(), Some(text));
        }
        assert!(defaults.archive_checked);
        let directory = defaults.archive.as_ref().unwrap().path().to_path_buf();
        fs::remove_file(directory.join("first.ini")).unwrap();
        assert!(
            defaults
                .get(&ConfigFile {
                    path: "plugins/first.ini".into(),
                    destination: "plugins/first.ini".into(),
                    hash: import::hash_bytes(b"one=true")
                })
                .unwrap()
                .is_none()
        );
        assert_eq!(defaults.archive.as_ref().unwrap().path(), directory);
    }

    #[test]
    fn finds_generated_config_only_for_the_matching_mod_and_rejects_unowned_runtime() {
        let (root, catalog, _, game) = setup();
        stage(&catalog, &root.path().join("source"));
        deploy(&catalog);
        fs::create_dir_all(game.join("plugins/sample")).unwrap();
        fs::write(game.join("plugins/sample/generated.ini"), "generated").unwrap();
        fs::write(game.join("plugins/other.ini"), "other").unwrap();
        let files = catalog.mod_settings("sample".into(), "1".into()).unwrap();
        assert_eq!(files.len(), 2);
        let generated = files
            .iter()
            .find(|file| file.path.contains("generated"))
            .unwrap();
        assert_eq!(generated.content.as_deref(), Some("generated"));
        assert!(!generated.default_available);
        assert!(
            catalog
                .save_mod_setting(ModSettingSave {
                    mod_id: "sample".into(),
                    version: "1".into(),
                    path: "plugins/other.ini".into(),
                    content: "bad".into(),
                    expected_hash: None
                })
                .is_err()
        );
        assert!(
            catalog
                .save_mod_setting(ModSettingSave {
                    mod_id: "sample".into(),
                    version: "1".into(),
                    path: "plugins/sample.asi".into(),
                    content: "bad".into(),
                    expected_hash: None
                })
                .is_err()
        );
    }

    #[test]
    fn library_availability_tracks_known_and_generated_configuration() {
        let (root, catalog, _, game) = setup();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/sample.asi"), b"runtime").unwrap();
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Folder)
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
        assert_eq!(
            catalog.list_mods().unwrap()[0].settings_available,
            Some(false)
        );
        deploy(&catalog);
        fs::create_dir_all(game.join("scripts/.data/sample")).unwrap();
        fs::write(game.join("scripts/.data/sample/settings.json"), "{}").unwrap();
        assert_eq!(
            catalog.list_mods().unwrap()[0].settings_available,
            Some(false)
        );
        fs::create_dir_all(game.join("plugins/sample")).unwrap();
        fs::write(game.join("plugins/sample/generated.ini"), "generated").unwrap();
        assert_eq!(
            catalog.list_mods().unwrap()[0].settings_available,
            Some(true)
        );
    }

    #[test]
    fn vise_runtime_data_is_never_linked_as_generated_configuration() {
        let (root, catalog, _, game) = setup();
        stage(&catalog, &root.path().join("source"));
        deploy(&catalog);
        for directory in ["scripts/.data/sample", "bin/scripts/.data/sample"] {
            fs::create_dir_all(game.join(directory)).unwrap();
            fs::write(game.join(directory).join("settings.json"), "{}").unwrap();
            fs::write(game.join(directory).join("sample.ini"), "runtime").unwrap();
        }
        fs::create_dir_all(game.join("scripts/.data-other")).unwrap();
        fs::write(game.join("scripts/.data-other/sample.ini"), "allowed").unwrap();
        let files = catalog.mod_settings("sample".into(), "1".into()).unwrap();
        assert_eq!(files.len(), 2);
        assert!(
            files
                .iter()
                .any(|file| file.path == "scripts/.data-other/sample.ini")
        );
        for path in [
            "scripts/.data/sample/settings.json",
            "bin/scripts/.data/sample/sample.ini",
        ] {
            assert!(
                catalog
                    .set_preferred_mod_setting("sample".into(), Some(path.into()))
                    .is_err()
            );
            assert!(
                catalog
                    .save_mod_setting(ModSettingSave {
                        mod_id: "sample".into(),
                        version: "1".into(),
                        path: path.into(),
                        content: "bad".into(),
                        expected_hash: None
                    })
                    .is_err()
            );
        }
        assert_eq!(
            fs::read_to_string(game.join("scripts/.data/sample/settings.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn primary_config_and_auto_merge_are_preserved_per_mod() {
        let (root, catalog, _, game) = setup();
        stage(&catalog, &root.path().join("source"));
        assert!(
            catalog
                .set_preferred_mod_setting("sample".into(), Some("plugins/sample.asi".into()))
                .is_err()
        );
        catalog
            .set_preferred_mod_setting("sample".into(), Some("plugins/sample.ini".into()))
            .unwrap();
        assert_eq!(
            catalog
                .preferred_mod_setting("sample".into())
                .unwrap()
                .as_deref(),
            Some("plugins/sample.ini")
        );
        assert!(!catalog.auto_merge_mod_settings("sample".into()).unwrap());
        catalog
            .set_auto_merge_mod_settings("sample".into(), true)
            .unwrap();
        assert!(catalog.auto_merge_mod_settings("sample".into()).unwrap());
        deploy(&catalog);
        fs::create_dir_all(game.join("plugins/sample")).unwrap();
        fs::write(game.join("plugins/sample/generated.ini"), "generated").unwrap();
        catalog
            .set_preferred_mod_setting("sample".into(), Some("plugins/sample/generated.ini".into()))
            .unwrap();
        catalog
            .set_preferred_mod_setting("sample".into(), None)
            .unwrap();
        assert!(
            catalog
                .preferred_mod_setting("sample".into())
                .unwrap()
                .is_none()
        );
        catalog
            .set_auto_merge_mod_settings("sample".into(), false)
            .unwrap();
        assert!(!catalog.auto_merge_mod_settings("sample".into()).unwrap());
        catalog
            .set_auto_merge_mod_settings("sample".into(), true)
            .unwrap();
        catalog
            .set_preferred_mod_setting("sample".into(), Some("plugins/sample.ini".into()))
            .unwrap();
        catalog
            .edit_mod("sample".into(), "renamed".into(), "Sample".into())
            .unwrap();
        assert_eq!(
            catalog
                .preferred_mod_setting("renamed".into())
                .unwrap()
                .as_deref(),
            Some("plugins/sample.ini")
        );
        assert!(catalog.auto_merge_mod_settings("renamed".into()).unwrap());
    }

    #[test]
    fn opt_in_deployment_merges_missing_defaults_and_badges_pending_changes() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("source");
        stage(&catalog, &source);
        deploy(&catalog);
        fs::write(game.join("plugins/sample.ini"), "enabled=false\n").unwrap();
        stage_version(
            &catalog,
            &source,
            "2",
            b"enabled=true\n; added comment\nnew=2\n",
        );
        assert!(catalog.list_mods().unwrap()[0].new_config_defaults);
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                resolutions: vec![],
            })
            .unwrap();
        assert_eq!(
            fs::read_to_string(game.join("plugins/sample.ini")).unwrap(),
            "enabled=false\n"
        );
        assert!(catalog.list_mods().unwrap()[0].new_config_defaults);
        catalog
            .set_auto_merge_mod_settings("sample".into(), true)
            .unwrap();
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                resolutions: vec![],
            })
            .unwrap();
        assert_eq!(
            fs::read_to_string(game.join("plugins/sample.ini")).unwrap(),
            "enabled=false\n; added comment\nnew=2\n"
        );
        assert!(!catalog.list_mods().unwrap()[0].new_config_defaults);
        assert_eq!(
            fs::read_dir(staging.join(".modmanager/config-backups/sample/2/plugins/sample.ini"))
                .unwrap()
                .count(),
            1
        );
        assert_eq!(
            fs::read_to_string(staging.join("sample/2/payload/plugins/sample.ini")).unwrap(),
            "enabled=true\n; added comment\nnew=2\n"
        );
    }

    #[test]
    fn unsafe_or_binary_config_is_reported_without_preventing_other_files() {
        let (root, catalog, _, game) = setup();
        stage(&catalog, &root.path().join("source"));
        deploy(&catalog);
        fs::write(game.join("plugins/sample.ini"), b"bad\0text").unwrap();
        let file = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        assert!(!file.editable);
        assert!(file.issue.is_some());
        assert!(file.default_available);
    }

    #[test]
    fn layout_only_changes_are_mergeable_but_do_not_flag_new_values() {
        let (root, catalog, _, game) = setup();
        let source = root.path().join("source");
        stage(&catalog, &source);
        deploy(&catalog);
        fs::write(game.join("plugins/sample.ini"), "enabled=false\n").unwrap();
        stage_version(&catalog, &source, "2", b"; new layout\n\nenabled=true\n");
        let file = &catalog.mod_settings("sample".into(), "2".into()).unwrap()[0];
        assert!(file.merge_available);
        assert!(!file.new_settings_available);
        assert!(!catalog.list_mods().unwrap()[0].new_config_defaults);
    }

    #[test]
    fn merge_adds_verified_defaults_without_replacing_user_values() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("source");
        stage(&catalog, &source);
        deploy(&catalog);
        fs::write(game.join("plugins/sample.ini"), "enabled=false\r\n").unwrap();
        stage_version(
            &catalog,
            &source,
            "2",
            b"enabled=true\n; added option\ncount=2\n",
        );
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
        let file = &catalog.mod_settings("sample".into(), "2".into()).unwrap()[0];
        assert!(file.merge_available);
        assert!(file.new_settings_available);
        let preview = catalog
            .preview_mod_setting_merge(
                "sample".into(),
                "2".into(),
                file.path.clone(),
                file.hash.clone(),
            )
            .unwrap();
        assert_eq!(preview.new_settings.as_ref().unwrap().len(), 1);
        assert_eq!(preview.new_settings.as_ref().unwrap()[0].key, "count");
        assert_eq!(preview.new_settings.as_ref().unwrap()[0].value, "2");
        assert!(
            catalog
                .merge_mod_setting(ModSettingReset {
                    mod_id: "sample".into(),
                    version: "2".into(),
                    path: file.path.clone(),
                    expected_hash: file.hash.clone(),
                    confirm: false
                })
                .is_err()
        );
        let merged = catalog
            .merge_mod_setting(ModSettingReset {
                mod_id: "sample".into(),
                version: "2".into(),
                path: file.path.clone(),
                expected_hash: file.hash.clone(),
                confirm: true,
            })
            .unwrap();
        assert_eq!(
            merged.content.as_deref(),
            Some("enabled=false\n; added option\ncount=2\n")
        );
        assert!(!merged.merge_available);
        assert_eq!(
            fs::read(staging.join("sample/2/payload/plugins/sample.ini")).unwrap(),
            b"enabled=true\n; added option\ncount=2\n"
        );
        assert_eq!(
            fs::read_dir(staging.join(".modmanager/config-backups/sample/2"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn previews_and_restores_per_file_backups_across_versions() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("source");
        stage(&catalog, &source);
        deploy(&catalog);
        let file = catalog
            .mod_settings("sample".into(), "1".into())
            .unwrap()
            .remove(0);
        let edited = catalog
            .save_mod_setting(ModSettingSave {
                mod_id: "sample".into(),
                version: "1".into(),
                path: file.path.clone(),
                content: "enabled=false".into(),
                expected_hash: file.hash,
            })
            .unwrap();
        stage_version(&catalog, &source, "2", b"enabled=true\n; new\ncount=2\n");
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
        let backups = catalog
            .mod_setting_backups("sample".into(), "2".into(), file.path.clone())
            .unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].version, "1");
        let preview = catalog
            .preview_mod_setting_backup(ModSettingBackupRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                path: file.path.clone(),
                backup_id: backups[0].id.clone(),
                expected_hash: edited.hash.clone(),
                confirm: false,
            })
            .unwrap();
        assert_eq!(preview.additions, 1);
        assert_eq!(preview.removals, 1);
        assert!(
            catalog
                .restore_mod_setting_backup(ModSettingBackupRequest {
                    mod_id: "sample".into(),
                    version: "2".into(),
                    path: file.path.clone(),
                    backup_id: backups[0].id.clone(),
                    expected_hash: edited.hash.clone(),
                    confirm: false
                })
                .is_err()
        );
        let restored = catalog
            .restore_mod_setting_backup(ModSettingBackupRequest {
                mod_id: "sample".into(),
                version: "2".into(),
                path: file.path.clone(),
                backup_id: backups[0].id.clone(),
                expected_hash: edited.hash,
                confirm: true,
            })
            .unwrap();
        assert_eq!(restored.content.as_deref(), Some("enabled=true\r\n"));
        assert_eq!(
            fs::read(game.join("plugins/sample.ini")).unwrap(),
            b"enabled=true\r\n"
        );
        assert_eq!(
            catalog
                .mod_setting_backups("sample".into(), "2".into(), file.path)
                .unwrap()
                .len(),
            2
        );
        assert!(
            staging
                .join(".modmanager/config-backups/sample/2/plugins/sample.ini")
                .is_dir()
        );
    }

    #[test]
    fn archive_defaults_match_the_staged_hash_even_when_wrapped() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("source.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&source).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("wrapper/plugins/sample.asi", options)
            .unwrap();
        zip.write_all(b"runtime").unwrap();
        zip.start_file("wrapper/plugins/sample.ini", options)
            .unwrap();
        zip.write_all(b"enabled=true").unwrap();
        zip.finish().unwrap();
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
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
        let file = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        assert_eq!(file.default_content.as_deref(), Some("enabled=true"));
        let staged = staging
            .join("sample/1/payload")
            .join(paths::relative(&file.path).unwrap());
        crate::core::files::set_readonly(&staged, false).unwrap();
        fs::remove_file(staged).unwrap();
        let file = &catalog.mod_settings("sample".into(), "1".into()).unwrap()[0];
        assert_eq!(file.default_content.as_deref(), Some("enabled=true"));
    }
}
