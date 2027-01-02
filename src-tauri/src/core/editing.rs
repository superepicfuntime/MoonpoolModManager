use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::catalog::Catalog;
use super::dependencies::{self, Dependency};
use super::error::CoreError;
use super::history::{self, VersionInfo};
use super::paths;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEditData {
    pub versions: Vec<VersionInfo>,
    pub dependencies: std::collections::HashMap<String, Vec<Dependency>>,
    pub exclusions: Vec<String>,
    pub strategy: Option<String>,
    pub destinations: std::collections::HashMap<String, Vec<DeploymentDestination>>,
    pub folder_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentDestination {
    pub path: String,
    pub destination: Option<String>,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default, deserialize_with = "config_override_value")]
    pub config_override: Option<Option<bool>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEdit {
    pub mod_id: String,
    pub id: String,
    pub name: String,
    pub repository: Option<String>,
    pub source_url: Option<String>,
    pub dependencies: std::collections::HashMap<String, Vec<Dependency>>,
    pub exclusions: Vec<String>,
    #[serde(default)]
    pub strategy: Option<String>,
    #[serde(default)]
    pub destinations: std::collections::HashMap<String, Vec<DeploymentDestination>>,
    #[serde(default, deserialize_with = "folder_path_value")]
    pub folder_path: Option<Option<String>>,
}

struct EditChanges {
    dependencies: std::collections::HashMap<String, Vec<Dependency>>,
    exclusions: Vec<String>,
    repository: Option<String>,
    source_url: Option<String>,
    strategy: Option<String>,
    destinations: std::collections::HashMap<String, Vec<DeploymentDestination>>,
    folder_path: Option<Option<String>>,
}

fn folder_path_value<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

fn config_override_value<'de, D>(deserializer: D) -> Result<Option<Option<bool>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<bool>::deserialize(deserializer).map(Some)
}

impl Catalog {
    pub fn mod_edit_data(&self, mod_id: String) -> Result<ModEditData, CoreError> {
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        let versions = history::versions(&connection, &mod_id)?;
        let mut dependencies = std::collections::HashMap::new();
        let mut destinations = std::collections::HashMap::new();
        for version in &versions {
            let version_id = dependencies::version_id(&connection, &mod_id, &version.version)?;
            dependencies.insert(
                version.version.clone(),
                dependencies::dependencies(&connection, version_id)?,
            );
            let mut query = connection.prepare("SELECT relative_path,destination,config_override,explicit_destination,exclusion_override,explicit_exclusion FROM version_files WHERE version_id=?1 ORDER BY relative_path")?;
            let rows = query
                .query_map([version_id], |row| {
                    let path: String = row.get(0)?;
                    let destination: Option<String> = row.get(1)?;
                    let explicit: bool = row.get(3)?;
                    let override_exclusion: bool = row.get(4)?;
                    let excluded: bool = row.get(5)?;
                    Ok(DeploymentDestination {
                        automatic: destination.is_none()
                            && !explicit
                            && !override_exclusion
                            && !excluded
                            && super::exclusions::automatic(&path).is_some(),
                        path,
                        destination,
                        config_override: row.get::<_, Option<bool>>(2)?.map(Some),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            destinations.insert(version.version.clone(), rows);
        }
        let exclusions = super::exclusions::patterns(&connection, Some(&mod_id))?;
        let strategy = connection
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                [format!("mod_strategy:{mod_id}")],
                |row| row.get(0),
            )
            .optional()?;
        let folder_path = connection
            .query_row(
                "SELECT source_reference FROM mods WHERE id=?1 AND source_type='folder'",
                [&mod_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(ModEditData {
            versions,
            dependencies,
            exclusions,
            strategy,
            destinations,
            folder_path,
        })
    }

    pub fn save_mod_edit(&self, edit: ModEdit) -> Result<(), CoreError> {
        for (version, dependencies) in &edit.dependencies {
            paths::version(version)?;
            dependencies::validate(dependencies)?;
        }
        let exclusions = super::exclusions::normalize(edit.exclusions)?;
        if edit
            .strategy
            .as_deref()
            .is_some_and(|value| !matches!(value, "auto" | "hard_link" | "copy" | "symlink"))
        {
            return Err(invalid("invalid deployment strategy"));
        }
        for (version, destinations) in &edit.destinations {
            paths::version(version)?;
            let mut seen = std::collections::HashSet::new();
            let mut names = std::collections::HashSet::new();
            for item in destinations {
                paths::relative(&item.path)?;
                if item.config_override == Some(Some(true))
                    && (paths::vise_runtime_data(&item.path)
                        || item
                            .destination
                            .as_deref()
                            .is_some_and(paths::vise_runtime_data))
                {
                    return Err(invalid(format!(
                        "{} is VISE runtime data, not a configuration file",
                        item.path
                    )));
                }
                if item.config_override == Some(Some(true))
                    && (paths::is_manifest(&item.path)
                        || item.destination.as_deref().is_some_and(paths::is_manifest))
                {
                    return Err(invalid(format!(
                        "{} is a manifest, not a configuration file",
                        item.path
                    )));
                }
                if !names.insert(paths::key(&paths::relative(&item.path)?)) {
                    return Err(invalid(format!("duplicate staged file: {}", item.path)));
                }
                if let Some(destination) = item
                    .destination
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                {
                    let destination = paths::relative(destination)?;
                    if !seen.insert(paths::key(&destination)) {
                        return Err(invalid(format!(
                            "multiple files map to {}",
                            destination.display()
                        )));
                    }
                }
            }
        }
        let mut repository = edit
            .repository
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(super::git_sources::normalize_repository)
            .transpose()?;
        let mut source_url = super::import::manual_source_url(edit.source_url)?;
        if let Some(detected) = source_url
            .as_deref()
            .and_then(super::git_sources::repository_from_source)
        {
            if repository
                .as_ref()
                .is_some_and(|value| !value.eq_ignore_ascii_case(&detected))
            {
                return Err(invalid(
                    "choose either the Git repository or the manual source URL, not conflicting repositories",
                ));
            }
            repository = Some(detected);
            source_url = None;
        }
        let folder_path = edit.folder_path.map(validate_folder_source).transpose()?;
        if repository.is_some() && source_url.is_some() {
            return Err(invalid(
                "choose either a Git repository or a manual source URL, not both",
            ));
        }
        self.edit_mod_inner(
            edit.mod_id,
            edit.id,
            edit.name,
            Some(EditChanges {
                dependencies: edit.dependencies,
                exclusions,
                repository,
                source_url,
                strategy: edit.strategy,
                destinations: edit.destinations,
                folder_path,
            }),
        )
    }

    pub fn edit_mod(&self, old: String, id: String, name: String) -> Result<(), CoreError> {
        self.edit_mod_inner(old, id, name, None)
    }

    fn edit_mod_inner(
        &self,
        old: String,
        id: String,
        name: String,
        edit: Option<EditChanges>,
    ) -> Result<(), CoreError> {
        paths::id(&old)?;
        paths::id(&id)?;
        let name = name.trim();
        if name.is_empty() || name.len() > 120 {
            return Err(invalid("mod name must be 1–120 characters"));
        }
        if id.eq_ignore_ascii_case("mods")
            || id.eq_ignore_ascii_case("backups")
            || id.eq_ignore_ascii_case(".modmanager")
        {
            return Err(invalid("that mod ID is reserved for manager folders"));
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        transaction.execute("PRAGMA defer_foreign_keys=ON", [])?;
        let (previous_name, loader): (String, bool) = transaction
            .query_row("SELECT name,loader FROM mods WHERE id=?1", [&old], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?
            .ok_or_else(|| invalid("mod not found"))?;
        if old != id {
            if transaction
                .query_row(
                    "SELECT 1 FROM mods WHERE id=?1 COLLATE NOCASE AND id<>?2",
                    params![id, old],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                return Err(invalid("another mod already uses that ID"));
            }
            if id.eq_ignore_ascii_case("vise") && !loader {
                return Err(invalid("the VISE mod ID is reserved for the loader"));
            }
            if transaction
                .query_row(
                    "SELECT 1 FROM operation_journal WHERE state='pending'",
                    [],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                return Err(invalid(
                    "resolve pending deployment recovery before changing a mod ID",
                ));
            }
            if transaction.query_row("SELECT 1 FROM version_dependencies a JOIN version_dependencies b ON b.version_id=a.version_id AND b.dependency_id=?1 COLLATE NOCASE WHERE a.dependency_id=?2 COLLATE NOCASE AND a.dependency_id<>b.dependency_id LIMIT 1", params![id, old], |_| Ok(())).optional()?.is_some() {
                return Err(invalid("a version already references both IDs; remove the duplicate dependency first"));
            }
        }
        let staging: Option<String> = transaction.query_row(
            "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get(0),
        )?;
        let versions = version_paths(&transaction, &old)?;
        if let Some(EditChanges {
            dependencies: changed,
            destinations,
            folder_path,
            ..
        }) = &edit
        {
            for version in changed.keys() {
                dependencies::version_id(&transaction, &old, version)?;
            }
            for version in destinations.keys() {
                dependencies::version_id(&transaction, &old, version)?;
            }
            if folder_path.is_some() {
                let source: String = transaction.query_row(
                    "SELECT source_type FROM mods WHERE id=?1",
                    [&old],
                    |row| row.get(0),
                )?;
                if source != "folder" {
                    return Err(invalid(
                        "only folder mods can change their source directory",
                    ));
                }
                if let Some(Some(folder)) = folder_path {
                    let staging: Option<String> = transaction.query_row(
                        "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
                        [],
                        |row| row.get(0),
                    )?;
                    if let Some(staging) = staging {
                        let staging = dunce::canonicalize(staging)?;
                        let folder = Path::new(folder);
                        if folder.starts_with(&staging) || staging.starts_with(folder) {
                            return Err(invalid(
                                "the folder source cannot overlap the staging folder",
                            ));
                        }
                    }
                }
            }
        }
        for (_, version, path) in &versions {
            let relative = paths::relative(path)?;
            if old != id
                && (relative.file_name().and_then(|name| name.to_str()) != Some("payload")
                    || relative
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|name| name.to_str())
                        != Some(version.as_str()))
            {
                return Err(invalid(format!(
                    "cannot rename mod {old}: unexpected staging path {path}"
                )));
            }
        }
        let hardlinked: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1 AND o.deployment_mode='hard_link')",[&old],|row|row.get(0))?;
        let move_paths = if old != id && !hardlinked {
            if let Some(staging) = staging.as_deref() {
                let staging = Path::new(staging);
                let source = paths::mod_root(&transaction, staging, &old)?;
                rename_paths(staging, &source, &old, &id, !versions.is_empty())?
            } else {
                None
            }
        } else {
            if old != id && hardlinked {
                log::warn!(
                    "keeping the existing staging folder for {old} while renaming its ID; deployed hard links may be open"
                );
            }
            None
        };
        let result = (|| {
            if old != id {
                transaction.execute("UPDATE mods SET id=?1 WHERE id=?2", params![id, old])?;
                transaction.execute(
                    "UPDATE mod_versions SET mod_id=?1 WHERE mod_id=?2",
                    params![id, old],
                )?;
                for (version_id, version, _) in &versions {
                    if move_paths.is_none() {
                        continue;
                    }
                    transaction.execute(
                        "UPDATE mod_versions SET payload_path=?1 WHERE id=?2",
                        params![format!("{id}/{version}/payload"), version_id],
                    )?;
                }
                transaction.execute(
                    "UPDATE mod_exclusions SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute(
                    "UPDATE profile_selections SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute(
                    "UPDATE ownership_priority SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute(
                    "UPDATE ownership_priority SET overrider_mod_id=?1 WHERE overrider_mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute(
                    "UPDATE update_checks SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute(
                    "UPDATE error_history SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                transaction.execute("UPDATE version_dependencies SET dependency_id=?1 WHERE dependency_id=?2 COLLATE NOCASE", params![id, old])?;
                transaction.execute(
                    "UPDATE settings SET key=?1 WHERE key=?2",
                    params![format!("mod_strategy:{id}"), format!("mod_strategy:{old}")],
                )?;
                transaction.execute(
                    "UPDATE settings SET key=?1 WHERE key=?2",
                    params![
                        format!("mod_primary_config:{id}"),
                        format!("mod_primary_config:{old}")
                    ],
                )?;
                transaction.execute(
                    "UPDATE settings SET key=?1 WHERE key=?2",
                    params![
                        format!("mod_auto_merge:{id}"),
                        format!("mod_auto_merge:{old}")
                    ],
                )?;
                transaction.execute(
                    "UPDATE history SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                if transaction
                    .query_row(
                        "SELECT 1 FROM update_cache WHERE mod_id=?1 COLLATE NOCASE AND mod_id<>?2",
                        params![id, old],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some()
                {
                    return Err(invalid("another cached mod already uses that ID"));
                }
                transaction.execute(
                    "UPDATE update_cache SET mod_id=?1 WHERE mod_id=?2 COLLATE NOCASE",
                    params![id, old],
                )?;
                if move_paths.is_some() {
                    update_journals(&transaction, &old, &id)?;
                }
            }
            transaction.execute("UPDATE mods SET name=?1 WHERE id=?2", params![name, id])?;
            if let Some(EditChanges {
                dependencies,
                exclusions,
                repository,
                source_url,
                strategy,
                destinations,
                folder_path,
            }) = &edit
            {
                let previous_repository = transaction.query_row(
                    "SELECT repository FROM mods WHERE id=?1",
                    [&id],
                    |row| row.get::<_, Option<String>>(0),
                )?;
                let previous_source = transaction.query_row(
                    "SELECT source_url FROM mods WHERE id=?1",
                    [&id],
                    |row| row.get::<_, Option<String>>(0),
                )?;
                transaction.execute(
                    "UPDATE mods SET repository=?1,source_url=?2 WHERE id=?3",
                    params![repository, source_url, id],
                )?;
                if &previous_repository != repository || &previous_source != source_url {
                    transaction.execute("DELETE FROM update_cache WHERE mod_id=?1", [&id])?;
                    transaction.execute("DELETE FROM update_checks WHERE mod_id=?1", [&id])?;
                }
                if let Some(folder_path) = folder_path {
                    transaction.execute(
                        "UPDATE mods SET source_reference=?1 WHERE id=?2 AND source_type='folder'",
                        params![folder_path, id],
                    )?;
                }
                for (version, changed) in dependencies {
                    let version_id = dependencies::version_id(&transaction, &id, version)?;
                    transaction.execute(
                        "DELETE FROM version_dependencies WHERE version_id=?1",
                        [version_id],
                    )?;
                    for dependency in changed {
                        transaction.execute("INSERT INTO version_dependencies (version_id,dependency_id,range,optional) VALUES (?1,?2,?3,?4)", params![version_id, dependency.id, dependency.range,dependency.optional])?;
                    }
                }
                for (version, changed) in destinations {
                    let version_id = dependencies::version_id(&transaction, &id, version)?;
                    let mut updates = Vec::new();
                    for item in changed {
                        let destination = item
                            .destination
                            .as_deref()
                            .filter(|value| !value.trim().is_empty())
                            .map(paths::relative)
                            .transpose()?
                            .map(|path| path.to_string_lossy().replace('\\', "/"));
                        let existing = transaction.query_row("SELECT destination FROM version_files WHERE version_id=?1 AND relative_path=?2", params![version_id, item.path], |row| row.get::<_, Option<String>>(0)).optional()?.ok_or_else(|| invalid(format!("staged file not found: {}", item.path)))?;
                        if let Some(config_override) = item.config_override {
                            transaction.execute("UPDATE version_files SET config_override=?1 WHERE version_id=?2 AND relative_path=?3", params![config_override, version_id, item.path])?;
                        }
                        if existing != destination {
                            let automatic = existing.is_none()
                                && super::exclusions::automatic(&item.path).is_some();
                            updates.push((item.path.clone(), destination, automatic));
                        }
                    }
                    for (path, _, _) in &updates {
                        transaction.execute("UPDATE version_files SET destination=NULL WHERE version_id=?1 AND relative_path=?2", params![version_id, path])?;
                    }
                    for (path, destination, automatic) in updates {
                        transaction.execute("UPDATE version_files SET destination=?1, explicit_destination=1, exclusion_override=CASE WHEN ?5 AND ?1 IS NOT NULL THEN 1 ELSE exclusion_override END, explicit_exclusion=?2 WHERE version_id=?3 AND relative_path=?4", params![destination, destination.is_none(), version_id, path, automatic])?;
                    }
                }
                if let Some(strategy) = strategy {
                    transaction.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![format!("mod_strategy:{id}"), strategy])?;
                } else {
                    transaction.execute(
                        "DELETE FROM settings WHERE key=?1",
                        [format!("mod_strategy:{id}")],
                    )?;
                }
                transaction.execute("DELETE FROM mod_exclusions WHERE mod_id=?1", [&id])?;
                for pattern in exclusions {
                    transaction.execute(
                        "INSERT INTO mod_exclusions (mod_id,pattern) VALUES (?1,?2)",
                        params![id, pattern],
                    )?;
                }
                if old == id && previous_name == name {
                    transaction.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'mod_edited',?2)", params![id, format!("Updated mod settings for {name}")])?;
                }
            }
            if old != id || previous_name != name {
                transaction.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'mod_edited',?2)", params![id, if old != id { format!("Renamed {previous_name} ({old}) to {name} ({id})") } else { format!("Renamed {previous_name} to {name}") }])?;
            }
            if let Some(staging) = &staging
                && Path::new(staging).is_dir()
            {
                super::staging_recovery::write_mod(&transaction, &id)?;
            }
            transaction.commit()?;
            Ok::<_, CoreError>(())
        })();
        if let Err(error) = result {
            if let Some((source, target, temporary)) = &move_paths
                && let Err(restore) = restore_paths(source, target, temporary.as_deref())
            {
                return Err(invalid(format!(
                    "{error}; could not restore staging: {restore}"
                )));
            }
            return Err(error);
        }
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(message.into())
}

fn validate_folder_source(value: Option<String>) -> Result<Option<String>, CoreError> {
    let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };
    let path = Path::new(value.trim());
    if !path.is_absolute() {
        return Err(invalid("choose an absolute folder source path"));
    }
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(invalid("the folder source must be a regular directory"));
    }
    let canonical = dunce::canonicalize(path)?;
    canonical
        .to_str()
        .map(|path| Some(path.to_owned()))
        .ok_or_else(|| invalid("the folder source path cannot be represented"))
}

fn version_paths(
    connection: &Connection,
    id: &str,
) -> Result<Vec<(i64, String, String)>, CoreError> {
    let mut query =
        connection.prepare("SELECT id,version,payload_path FROM mod_versions WHERE mod_id=?1")?;
    let rows = query.query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn exists(path: &Path) -> Result<bool, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn rename_paths(
    staging: &Path,
    source: &Path,
    old: &str,
    new: &str,
    versions: bool,
) -> Result<Option<(PathBuf, PathBuf, Option<PathBuf>)>, CoreError> {
    if !staging.is_dir() {
        return Err(invalid(
            "the selected staging folder is no longer available",
        ));
    }
    let target = staging.join(new);
    if !exists(source)? {
        if versions {
            return Err(invalid(format!("the staging folder for {old} is missing")));
        }
        if exists(&target)? {
            return Err(invalid("the destination mod folder already exists"));
        }
        return Ok(None);
    }
    if !fs::symlink_metadata(source)?.is_dir()
        || fs::symlink_metadata(source)?.file_type().is_symlink()
    {
        return Err(invalid("the current mod folder is not a regular directory"));
    }
    if exists(&target)? && !old.eq_ignore_ascii_case(new) {
        return Err(invalid("the destination mod folder already exists"));
    }
    if old.eq_ignore_ascii_case(new) {
        let names = fs::read_dir(staging)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        if names.iter().any(|name| name == new) {
            if names.iter().any(|name| name == old) {
                return Err(invalid("the destination mod folder already exists"));
            }
            return Ok(None);
        }
        let temporary = staging
            .join(".modmanager")
            .join(format!("rename-{}", Uuid::new_v4()));
        super::import::managed_dir(staging, &[".modmanager"])?;
        if let Err(error) = rename_directory(source, &temporary) {
            if rename_locked(&error) {
                log::warn!("keeping staging folder {}: {error}", source.display());
                return Ok(None);
            }
            return Err(error.into());
        }
        if let Err(error) = fs::rename(&temporary, &target) {
            if let Err(restore) = fs::rename(&temporary, source) {
                return Err(invalid(format!(
                    "{error}; could not restore staging: {restore}"
                )));
            }
            if rename_locked(&error) {
                log::warn!("keeping staging folder {}: {error}", source.display());
                return Ok(None);
            }
            return Err(error.into());
        }
        return Ok(Some((source.to_path_buf(), target, Some(temporary))));
    }
    if let Some(entry) = fs::read_dir(staging)?.filter_map(Result::ok).find(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(new)
    }) {
        return Err(invalid(format!(
            "the destination mod folder already exists: {}",
            entry.path().display()
        )));
    }
    if let Err(error) = rename_directory(source, &target) {
        if rename_locked(&error) {
            log::warn!("keeping staging folder {}: {error}", source.display());
            return Ok(None);
        }
        return Err(error.into());
    }
    Ok(Some((source.to_path_buf(), target, None)))
}

fn rename_locked(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::PermissionDenied
        || cfg!(windows) && error.raw_os_error() == Some(32)
}

fn rename_directory(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(source, target)
}

fn restore_paths(source: &Path, target: &Path, temporary: Option<&Path>) -> Result<(), CoreError> {
    if let Some(temporary) = temporary {
        if !exists(target)? {
            return Ok(());
        }
        fs::rename(target, temporary)?;
        fs::rename(temporary, source)?;
    } else if exists(target)? {
        fs::rename(target, source)?;
    }
    Ok(())
}

fn update_journals(connection: &Connection, old: &str, new: &str) -> Result<(), CoreError> {
    let mut query = connection.prepare("SELECT id,plan FROM operation_journal")?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    for (id, plan) in rows {
        let mut value: Value = serde_json::from_str(&plan)
            .map_err(|error| invalid(format!("invalid recovery journal: {error}")))?;
        if let Some(entries) = value.get_mut("entries").and_then(Value::as_array_mut) {
            let mut changed = false;
            for entry in entries {
                if let Some(path) = entry.get("staged").and_then(Value::as_str)
                    && let Some(suffix) = path.strip_prefix(&format!("{old}/"))
                {
                    entry["staged"] = Value::String(format!("{new}/{suffix}"));
                    changed = true;
                }
            }
            if changed {
                connection.execute(
                    "UPDATE operation_journal SET plan=?1 WHERE id=?2",
                    params![
                        serde_json::to_string(&value)
                            .map_err(|error| invalid(error.to_string()))?,
                        id
                    ],
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;
    use crate::core::settings::Settings;

    fn setup() -> (tempfile::TempDir, Catalog, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        fs::create_dir(&staging).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_string_lossy().into()),
                game_path: None,
            })
            .unwrap();
        (root, catalog, staging)
    }

    fn seed(catalog: &Catalog, staging: &Path) {
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type,loader) VALUES ('old','Old','folder',1), ('addon','Addon','folder',0);
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'old','1','old/1/payload'), (2,'addon','1','addon/1/payload');
            INSERT INTO version_dependencies (version_id,dependency_id) VALUES (2,'old');
            INSERT INTO mod_exclusions (mod_id,pattern) VALUES ('old','plugins/test/**');
            INSERT INTO history (profile_id,mod_id,action,detail) VALUES (1,'old','mod_staged','old');
            INSERT INTO update_cache (mod_id,repository,release_json,comparison) VALUES ('old','repo','{}','none');
            INSERT INTO operation_journal (profile_id,action,state,plan) VALUES (1,'deploy','completed','{\"entries\":[{\"staged\":\"old/1/payload/file\"}]}');").unwrap();
        fs::create_dir_all(staging.join("old/1/payload")).unwrap();
        fs::create_dir_all(staging.join("addon/1/payload")).unwrap();
        fs::write(staging.join("old/1/payload/file"), b"unchanged").unwrap();
    }

    #[test]
    fn renames_identity_paths_dependencies_and_recovery_without_changing_versions() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        catalog
            .edit_mod("old".into(), "new".into(), "New name".into())
            .unwrap();
        assert!(!staging.join("old").exists());
        assert_eq!(
            fs::read(staging.join("new/1/payload/file")).unwrap(),
            b"unchanged"
        );
        let connection = catalog.connect().unwrap();
        let (id, name, loader): (String, String, bool) = connection
            .query_row(
                "SELECT id,name,loader FROM mods WHERE id='new'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (id.as_str(), name.as_str(), loader),
            ("new", "New name", true)
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT payload_path FROM mod_versions WHERE id=1",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "new/1/payload"
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT dependency_id FROM version_dependencies WHERE version_id=2",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "new"
        );
        assert!(
            connection
                .query_row(
                    "SELECT 1 FROM mod_exclusions WHERE mod_id='new'",
                    [],
                    |_| Ok(())
                )
                .optional()
                .unwrap()
                .is_some()
        );
        assert!(
            connection
                .query_row("SELECT 1 FROM update_cache WHERE mod_id='new'", [], |_| Ok(
                    ()
                ))
                .optional()
                .unwrap()
                .is_some()
        );
        assert!(
            connection
                .query_row("SELECT 1 FROM history WHERE mod_id='new'", [], |_| Ok(()))
                .optional()
                .unwrap()
                .is_some()
        );
        assert!(
            connection
                .query_row("SELECT plan FROM operation_journal", [], |row| row
                    .get::<_, String>(0))
                .unwrap()
                .contains("new/1/payload/file")
        );
        assert!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .any(|item| item.id == "new" && item.loader)
        );
    }

    #[test]
    fn renames_hardlinked_mod_without_moving_open_staging_and_keeps_paths_usable() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES (1,1,'file','plugins/file.asi',?1,1)",[format!("{:0<64}","a")]).unwrap();
        connection.execute("INSERT INTO file_ownership (profile_id,version_file_id,destination,staged_sha256,deployment_mode) VALUES (1,1,'plugins/file.asi',?1,'hard_link')",[format!("{:0<64}","a")]).unwrap();
        drop(connection);
        catalog
            .edit_mod("old".into(), "new".into(), "New".into())
            .unwrap();
        assert!(staging.join("old/1/payload/file").is_file());
        assert!(!staging.join("new").exists());
        assert_eq!(
            catalog.mod_folder("new", "1", false).unwrap(),
            dunce::canonicalize(staging.join("old/1/payload")).unwrap()
        );
        assert_eq!(catalog.list_mods().unwrap().len(), 2);
        let connection = catalog.connect().unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT payload_path FROM mod_versions WHERE id=1",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "old/1/payload"
        );
        assert!(
            connection
                .query_row("SELECT plan FROM operation_journal", [], |row| row
                    .get::<_, String>(0))
                .unwrap()
                .contains("old/1/payload/file")
        );
    }

    #[test]
    fn rejects_conflicts_without_changing_catalog_or_staging() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        fs::create_dir(staging.join("taken")).unwrap();
        fs::write(staging.join("taken/file"), b"unowned").unwrap();
        assert!(
            catalog
                .edit_mod("old".into(), "taken".into(), "New".into())
                .unwrap_err()
                .to_string()
                .contains("already exists")
        );
        assert!(staging.join("old/1/payload/file").exists());
        assert_eq!(fs::read(staging.join("taken/file")).unwrap(), b"unowned");
        assert!(
            catalog
                .edit_mod("old".into(), "addon".into(), "New".into())
                .is_err()
        );
        assert!(
            catalog
                .edit_mod("old".into(), "mods".into(), "New".into())
                .is_err()
        );
        assert!(
            catalog
                .edit_mod("old".into(), "old".into(), " ".into())
                .is_err()
        );
        assert!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .any(|item| item.id == "old")
        );
    }

    #[test]
    fn allows_case_only_id_changes() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        catalog
            .edit_mod("old".into(), "OLD".into(), "Old".into())
            .unwrap();
        assert_eq!(
            fs::read(staging.join("OLD/1/payload/file")).unwrap(),
            b"unchanged"
        );
        assert!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .any(|item| item.id == "OLD")
        );
    }

    #[test]
    fn renames_profile_selections_and_both_ownership_roles_without_foreign_key_failures() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES (1,1,'plugins/a.asi','plugins/a.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),(2,2,'plugins/b.asi','plugins/b.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1); INSERT INTO profiles (id,name) VALUES (2,'Second'); INSERT INTO profile_selections (profile_id,mod_id,version) VALUES (1,'old','1'),(2,'old','1'); INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id) VALUES (1,'plugins/a.asi','old','old',1),(1,'plugins/b.asi','addon','old',2); INSERT INTO update_checks (mod_id,checked_at,error) VALUES ('old','2026-01-01','old error'); INSERT INTO error_history (profile_id,mod_id,source,message) VALUES (1,'old','Library','old error');").unwrap();
        drop(connection);
        catalog
            .edit_mod("old".into(), "new".into(), "New".into())
            .unwrap();
        let connection = catalog.connect().unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT COUNT(*) FROM profile_selections WHERE mod_id='new'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            2
        );
        assert_eq!(connection.query_row("SELECT COUNT(*) FROM ownership_priority WHERE mod_id='new' AND overrider_mod_id='new'", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(connection.query_row("SELECT COUNT(*) FROM ownership_priority WHERE mod_id='addon' AND overrider_mod_id='new'", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(
            connection
                .query_row(
                    "SELECT COUNT(*) FROM update_checks WHERE mod_id='new'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT COUNT(*) FROM error_history WHERE mod_id='new'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        assert!(staging.join("new/1/payload/file").is_file());
    }

    #[test]
    fn case_only_rename_preserves_profile_and_ownership_references() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES (1,1,'plugins/a.asi','plugins/a.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1); INSERT INTO profile_selections (profile_id,mod_id,version) VALUES (1,'old','1'); INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id) VALUES (1,'plugins/a.asi','old','old',1);").unwrap();
        drop(connection);
        catalog
            .edit_mod("old".into(), "OLD".into(), "Old".into())
            .unwrap();
        let connection = catalog.connect().unwrap();
        assert_eq!(
            connection
                .query_row("SELECT mod_id FROM profile_selections", [], |row| row
                    .get::<_, String>(0))
                .unwrap(),
            "OLD"
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT mod_id || ':' || overrider_mod_id FROM ownership_priority",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "OLD:OLD"
        );
    }

    #[test]
    fn consolidated_edit_loads_once_and_saves_all_fields_atomically() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let data = catalog.mod_edit_data("old".into()).unwrap();
        assert_eq!(data.versions[0].version, "1");
        assert!(data.dependencies["1"].is_empty());
        assert_eq!(data.exclusions, vec!["plugins/test/**"]);
        let edit =
            |id: &str, repository: Option<&str>, source: Option<&str>, dependency: &str| ModEdit {
                mod_id: "old".into(),
                id: id.into(),
                name: "Updated".into(),
                repository: repository.map(str::to_owned),
                source_url: source.map(str::to_owned),
                dependencies: std::collections::HashMap::from([(
                    "1".into(),
                    vec![Dependency {
                        id: dependency.into(),
                        range: None,
                        optional: false,
                    }],
                )]),
                exclusions: vec!["plugins/new/**".into()],
                strategy: None,
                destinations: std::collections::HashMap::new(),
                folder_path: None,
            };
        assert!(
            catalog
                .save_mod_edit(edit(
                    "new",
                    Some("owner/repo"),
                    Some("https://example.com"),
                    "addon"
                ))
                .is_err()
        );
        assert!(staging.join("old/1/payload/file").exists());
        assert!(
            catalog
                .save_mod_edit(edit("new", Some("owner/repo"), None, "invalid id"))
                .is_err()
        );
        assert!(staging.join("old/1/payload/file").exists());
        catalog
            .save_mod_edit(edit("new", Some("owner/repo"), None, "addon"))
            .unwrap();
        assert!(!staging.join("old").exists());
        let data = catalog.mod_edit_data("new".into()).unwrap();
        assert_eq!(data.dependencies["1"][0].id, "addon");
        assert_eq!(data.exclusions, vec!["plugins/new/**"]);
        let connection = catalog.connect().unwrap();
        assert_eq!(
            connection
                .query_row("SELECT repository FROM mods WHERE id='new'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "owner/repo"
        );
    }

    #[test]
    fn edits_mod_strategy_and_version_destinations_without_touching_payload() {
        let (_root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO version_files (version_id,relative_path,destination,sha256,size_bytes) VALUES (1,'plugins/a.asi','plugins/a.asi',?1,1),(1,'plugins/b.asi','plugins/b.asi',?1,1)", [format!("{:0<64}", "a")]).unwrap();
        drop(connection);
        let data = catalog.mod_edit_data("old".into()).unwrap();
        assert_eq!(data.destinations["1"].len(), 2);
        let edit = || ModEdit {
            mod_id: "old".into(),
            id: "old".into(),
            name: "Old".into(),
            repository: None,
            source_url: None,
            dependencies: std::collections::HashMap::new(),
            exclusions: Vec::new(),
            strategy: Some("copy".into()),
            folder_path: None,
            destinations: std::collections::HashMap::from([(
                "1".into(),
                vec![
                    DeploymentDestination {
                        path: "plugins/a.asi".into(),
                        destination: Some("plugins/b.asi".into()),
                        config_override: None,
                        automatic: false,
                    },
                    DeploymentDestination {
                        path: "plugins/b.asi".into(),
                        destination: Some("plugins/a.asi".into()),
                        config_override: None,
                        automatic: false,
                    },
                ],
            )]),
        };
        catalog.save_mod_edit(edit()).unwrap();
        let data = catalog.mod_edit_data("old".into()).unwrap();
        assert_eq!(data.strategy.as_deref(), Some("copy"));
        assert_eq!(
            data.destinations["1"][0].destination.as_deref(),
            Some("plugins/b.asi")
        );
        assert_eq!(
            fs::read(staging.join("old/1/payload/file")).unwrap(),
            b"unchanged"
        );
        let mut edit = edit();
        edit.strategy = None;
        edit.destinations.clear();
        catalog.save_mod_edit(edit).unwrap();
        assert!(
            catalog
                .mod_edit_data("old".into())
                .unwrap()
                .strategy
                .is_none()
        );
    }

    #[test]
    fn edits_or_clears_folder_source_and_rejects_staging_overlap() {
        let (root, catalog, staging) = setup();
        seed(&catalog, &staging);
        let new_source = root.path().join("new-source");
        fs::create_dir(&new_source).unwrap();
        let edit = |folder_path: Option<Option<String>>| ModEdit {
            mod_id: "old".into(),
            id: "old".into(),
            name: "Old".into(),
            repository: None,
            source_url: None,
            dependencies: std::collections::HashMap::new(),
            exclusions: Vec::new(),
            strategy: None,
            destinations: std::collections::HashMap::new(),
            folder_path,
        };
        catalog
            .save_mod_edit(edit(Some(Some(new_source.to_string_lossy().into()))))
            .unwrap();
        assert_eq!(
            catalog
                .mod_edit_data("old".into())
                .unwrap()
                .folder_path
                .as_deref(),
            dunce::canonicalize(&new_source).unwrap().to_str()
        );
        assert!(
            catalog
                .save_mod_edit(edit(Some(Some(staging.to_string_lossy().into()))))
                .unwrap_err()
                .to_string()
                .contains("overlap")
        );
        catalog.save_mod_edit(edit(Some(None))).unwrap();
        assert!(
            catalog
                .mod_edit_data("old".into())
                .unwrap()
                .folder_path
                .is_none()
        );
        assert!(staging.join("old/1/payload/file").exists());
    }

    #[test]
    fn folder_source_null_clears_but_an_absent_field_preserves_it() {
        let base = serde_json::json!({"modId":"old","id":"old","name":"Old","repository":null,"sourceUrl":null,"dependencies":{},"exclusions":[]});
        let absent: ModEdit = serde_json::from_value(base.clone()).unwrap();
        assert!(absent.folder_path.is_none());
        let mut explicit = base;
        explicit["folderPath"] = serde_json::Value::Null;
        let explicit: ModEdit = serde_json::from_value(explicit).unwrap();
        assert_eq!(explicit.folder_path, Some(None));
    }
}
