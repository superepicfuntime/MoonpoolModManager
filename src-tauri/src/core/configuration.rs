use std::fs;
use std::io::Write;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::dependencies::{self, Dependency};
use super::error::CoreError;
use super::{exclusions, git_sources, paths};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Configuration {
    format: String,
    schema_version: u32,
    manager_version: String,
    #[serde(default)]
    catalog_version: Option<i64>,
    strategy: String,
    global_exclusions: Vec<String>,
    mods: Vec<ModConfiguration>,
    #[serde(default)]
    ownership: Option<Vec<OwnershipRule>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModConfiguration {
    id: String,
    name: String,
    repository: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    source_type: Option<String>,
    #[serde(default)]
    loader: bool,
    #[serde(default)]
    status: Option<String>,
    exclusions: Vec<String>,
    versions: Vec<VersionConfiguration>,
    #[serde(default)]
    strategy: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct VersionConfiguration {
    version: String,
    dependencies: Vec<Dependency>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    files: Option<Vec<FileConfiguration>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileConfiguration {
    path: String,
    destination: Option<String>,
    #[serde(default)]
    explicit_destination: bool,
    #[serde(default)]
    explicit_exclusion: bool,
    #[serde(default)]
    exclusion_override: bool,
    #[serde(default)]
    config_override: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnershipRule {
    destination: String,
    owner: String,
    winner: String,
    restore: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportConfigurationResult {
    pub applied: usize,
    pub missing: Vec<String>,
    #[serde(default)]
    pub deployment_pending: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModListItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ModList {
    format: String,
    schema_version: u32,
    mods: Vec<ModListItem>,
}

impl Catalog {
    pub fn export_mod_list(&self, path: String) -> Result<(), CoreError> {
        let path = Path::new(&path);
        if !path.is_absolute() || path.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(config_error(
                "choose an absolute file path in an existing folder",
            ));
        }
        let connection = self.connect()?;
        let mods = Catalog::basic_mods_connection(&connection)?
            .into_iter()
            .map(|item| ModListItem {
                id: item.id,
                name: item.name,
                version: item.version,
                source: item.repository.or(item.source_url),
                status: None,
            })
            .collect();
        let list = ModList {
            format: "moonpool-mod-list".into(),
            schema_version: 1,
            mods,
        };
        fs::write(
            path,
            serde_json::to_vec_pretty(&list).map_err(|error| config_error(error.to_string()))?,
        )?;
        Ok(())
    }

    pub fn import_mod_list(&self, path: String) -> Result<Vec<ModListItem>, CoreError> {
        let path = Path::new(&path);
        if !path.is_absolute() {
            return Err(config_error("choose an absolute mod list file"));
        }
        let data = fs::read(path)?;
        if data.len() > 1024 * 1024 {
            return Err(config_error("mod list exceeds 1 MB"));
        }
        let mut list: ModList =
            serde_json::from_slice(&data).map_err(|error| config_error(error.to_string()))?;
        if list.format != "moonpool-mod-list" || list.schema_version != 1 {
            return Err(config_error("unsupported mod list format"));
        }
        let mut seen = std::collections::HashSet::new();
        for item in &mut list.mods {
            paths::id(&item.id)?;
            paths::version(&item.version)?;
            if item.name.trim().is_empty() || item.name.len() > 120 {
                return Err(config_error("mod names must be 1–120 characters"));
            }
            if !seen.insert(item.id.to_ascii_lowercase()) {
                return Err(config_error("mod list contains duplicate IDs"));
            }
            if let Some(source) = &item.source {
                if source.starts_with("https://") || source.starts_with("http://") {
                    let url =
                        url::Url::parse(source).map_err(|error| config_error(error.to_string()))?;
                    if !url.username().is_empty() || url.password().is_some() {
                        return Err(config_error("mod list sources cannot contain credentials"));
                    }
                } else {
                    git_sources::normalize_repository(source)?;
                }
            }
        }
        let connection = self.connect()?;
        let current = Catalog::basic_mods_connection(&connection)?;
        for item in &mut list.mods {
            item.status = Some(
                current
                    .iter()
                    .find(|mod_item| mod_item.id.eq_ignore_ascii_case(&item.id))
                    .map(|mod_item| {
                        if mod_item.version == item.version {
                            "installed"
                        } else {
                            "different"
                        }
                    })
                    .unwrap_or("missing")
                    .into(),
            );
        }
        Ok(list.mods)
    }

    pub fn export_configuration(&self, path: String) -> Result<(), CoreError> {
        let path = Path::new(&path);
        if !path.is_absolute() || path.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(config_error(
                "choose an absolute file path in an existing folder",
            ));
        }
        let connection = self.connect()?;
        let mut query = connection.prepare(
            "SELECT id,name,repository,source_url,source_type,loader FROM mods ORDER BY id",
        )?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, bool>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        let mut mods = Vec::new();
        for (id, name, repository, source_url, source_type, loader) in rows {
            let exclusions = patterns(&connection, &id)?;
            let mut query = connection
                .prepare("SELECT v.id,v.version,COALESCE(d.status,'staged') FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY v.id")?;
            let versions = query
                .query_map([&id], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(query);
            let mut configs = Vec::new();
            for (version_id, version, status) in versions {
                let mut files = connection.prepare("SELECT relative_path,destination,explicit_destination,explicit_exclusion,exclusion_override,config_override FROM version_files WHERE version_id=?1 ORDER BY relative_path")?;
                let files = files
                    .query_map([version_id], |row| {
                        Ok(FileConfiguration {
                            path: row.get(0)?,
                            destination: row.get(1)?,
                            explicit_destination: row.get(2)?,
                            explicit_exclusion: row.get(3)?,
                            exclusion_override: row.get(4)?,
                            config_override: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                configs.push(VersionConfiguration {
                    version,
                    dependencies: dependencies::dependencies(&connection, version_id)?,
                    status: Some(status),
                    files: Some(files),
                });
            }
            let strategy = connection
                .query_row(
                    "SELECT value FROM settings WHERE key=?1",
                    [format!("mod_strategy:{id}")],
                    |row| row.get(0),
                )
                .optional()?;
            let status = mod_status(&connection, &id)?;
            mods.push(ModConfiguration {
                id,
                name,
                repository,
                source_url,
                source_type: Some(source_type),
                loader,
                status: Some(status),
                exclusions,
                versions: configs,
                strategy,
            });
        }
        let strategy: String = connection
            .query_row(
                "SELECT value FROM settings WHERE key='deployment_strategy'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "auto".into());
        let mut query = connection.prepare("SELECT destination,mod_id,overrider_mod_id,restore FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) ORDER BY destination,mod_id")?;
        let ownership = query
            .query_map([], |row| {
                Ok(OwnershipRule {
                    destination: row.get(0)?,
                    owner: row.get(1)?,
                    winner: row.get(2)?,
                    restore: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let config = Configuration {
            format: "modmanager-configuration".into(),
            schema_version: 2,
            manager_version: env!("CARGO_PKG_VERSION").into(),
            catalog_version: Some(
                connection.query_row("PRAGMA user_version", [], |row| row.get(0))?,
            ),
            strategy,
            global_exclusions: patterns(&connection, "")?,
            mods,
            ownership: Some(ownership),
        };
        let data =
            serde_json::to_vec_pretty(&config).map_err(|error| config_error(error.to_string()))?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                config_error(format!("could not create configuration file: {error}"))
            })?;
        file.write_all(&data)?;
        Ok(())
    }

    pub fn import_configuration(
        &self,
        path: String,
        confirm: bool,
    ) -> Result<ImportConfigurationResult, CoreError> {
        if !confirm {
            return Err(config_error(
                "confirm configuration import before replacing existing settings",
            ));
        }
        if fs::metadata(&path)?.len() > 5 * 1024 * 1024 {
            return Err(config_error("configuration file exceeds 5 MB"));
        }
        let data = fs::read(path)?;
        let mut config: Configuration = serde_json::from_slice(&data)
            .map_err(|error| config_error(format!("invalid configuration file: {error}")))?;
        if config.format != "modmanager-configuration" || !matches!(config.schema_version, 1 | 2) {
            return Err(config_error(
                "unsupported configuration format or schema version",
            ));
        }
        if !matches!(
            config.strategy.as_str(),
            "auto" | "hard_link" | "copy" | "symlink"
        ) {
            return Err(config_error("invalid deployment strategy"));
        }
        config.global_exclusions = exclusions::normalize(config.global_exclusions)?;
        let mut ids = std::collections::HashSet::new();
        let mut loader = None;
        for mod_config in &mut config.mods {
            paths::id(&mod_config.id)?;
            if mod_config.name.trim().is_empty() || mod_config.name.len() > 120 {
                return Err(config_error(format!(
                    "invalid mod name for {}",
                    mod_config.id
                )));
            }
            if mod_config.source_type.as_deref().is_some_and(|value| {
                !matches!(value, "archive" | "folder" | "standalone" | "github")
            }) {
                return Err(config_error(format!(
                    "invalid source type for {}",
                    mod_config.id
                )));
            }
            if mod_config.loader && loader.replace(mod_config.id.clone()).is_some() {
                return Err(config_error("multiple mods are marked as the loader"));
            }
            if mod_config
                .strategy
                .as_deref()
                .is_some_and(|value| !matches!(value, "auto" | "hard_link" | "copy" | "symlink"))
            {
                return Err(config_error("invalid mod deployment strategy"));
            }
            if !ids.insert(mod_config.id.clone()) {
                return Err(config_error(format!("duplicate mod ID {}", mod_config.id)));
            }
            mod_config.exclusions =
                exclusions::normalize(std::mem::take(&mut mod_config.exclusions))?;
            if let Some(repository) = &mod_config.repository {
                mod_config.repository = Some(git_sources::normalize_repository(repository)?);
            }
            if config.schema_version >= 2 {
                mod_config.source_url =
                    super::import::manual_source_url(mod_config.source_url.take())?;
                if mod_config.repository.is_some() && mod_config.source_url.is_some() {
                    return Err(config_error(format!(
                        "{} has both a Git repository and a manual source URL",
                        mod_config.id
                    )));
                }
            }
            if mod_config.status.as_deref().is_some_and(|status| {
                !matches!(status, "staged" | "enabled" | "disabled" | "failed")
            }) {
                return Err(config_error(format!(
                    "invalid deployment status for {}",
                    mod_config.id
                )));
            }
            let mut versions = std::collections::HashSet::new();
            for version in &mod_config.versions {
                paths::version(&version.version)?;
                if !versions.insert(version.version.clone()) {
                    return Err(config_error(format!(
                        "duplicate version {} for {}",
                        version.version, mod_config.id
                    )));
                }
                dependencies::validate(&version.dependencies)?;
                if version.status.as_deref().is_some_and(|status| {
                    !matches!(status, "staged" | "enabled" | "disabled" | "failed")
                }) {
                    return Err(config_error(format!(
                        "invalid deployment status for {} {}",
                        mod_config.id, version.version
                    )));
                }
                if let Some(files) = &version.files {
                    let mut names = std::collections::HashSet::new();
                    let mut destinations = std::collections::HashSet::new();
                    for file in files {
                        let path = paths::relative(&file.path)?;
                        if !names.insert(paths::key(&path)) {
                            return Err(config_error(format!(
                                "duplicate staged file: {}",
                                file.path
                            )));
                        }
                        if let Some(destination) = &file.destination {
                            let destination = paths::relative(destination)?;
                            if !destinations.insert(paths::key(&destination)) {
                                return Err(config_error(format!(
                                    "multiple files map to {}",
                                    destination.display()
                                )));
                            }
                            if file.config_override == Some(true)
                                && paths::is_manifest(&destination.to_string_lossy())
                            {
                                return Err(config_error(format!(
                                    "{} is a manifest, not a configuration file",
                                    file.path
                                )));
                            }
                        }
                        if file.config_override == Some(true) && paths::is_manifest(&file.path) {
                            return Err(config_error(format!(
                                "{} is a manifest, not a configuration file",
                                file.path
                            )));
                        }
                    }
                }
            }
        }
        if let Some(rules) = &config.ownership {
            let mut seen = std::collections::HashSet::new();
            for rule in rules {
                let path = paths::relative(&rule.destination)?;
                paths::id(&rule.owner)?;
                paths::id(&rule.winner)?;
                if !seen.insert((paths::key(&path), rule.owner.to_ascii_lowercase())) {
                    return Err(config_error(format!(
                        "duplicate ownership rule: {}",
                        rule.destination
                    )));
                }
            }
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        transaction.execute("INSERT INTO settings (key,value) VALUES ('deployment_strategy',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [&config.strategy])?;
        transaction.execute(
            "DELETE FROM profile_exclusions WHERE profile_id=(SELECT id FROM active_profile)",
            [],
        )?;
        for pattern in &config.global_exclusions {
            transaction.execute(
                "INSERT INTO profile_exclusions (profile_id,pattern) VALUES ((SELECT id FROM active_profile),?1)",
                [pattern],
            )?;
        }
        let mut applied = 0;
        let mut missing = Vec::new();
        let mut deployment_pending = Vec::new();
        let mut available = std::collections::HashSet::new();
        for mod_config in &config.mods {
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM mods WHERE id=?1)",
                [&mod_config.id],
                |row| row.get(0),
            )?;
            if !exists {
                missing.push(format!(
                    "{} (mod not found; import it manually{})",
                    mod_config.id,
                    mod_config
                        .repository
                        .as_ref()
                        .or(mod_config.source_url.as_ref())
                        .map(|source| format!(" from {source}"))
                        .unwrap_or_default()
                ));
                continue;
            }
            available.insert(mod_config.id.clone());
            if config.schema_version >= 2 {
                let (current_source, current_loader): (String, Option<String>) = transaction.query_row("SELECT source_type,(SELECT id FROM mods WHERE loader=1 AND id<>?1 LIMIT 1) FROM mods WHERE id=?1", [&mod_config.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
                if mod_config
                    .source_type
                    .as_ref()
                    .is_some_and(|source| source != &current_source)
                {
                    missing.push(format!(
                        "{}: source type differs (backup {}, current {}); reconcile it manually",
                        mod_config.id,
                        mod_config.source_type.as_ref().unwrap(),
                        current_source
                    ));
                }
                if mod_config.loader
                    && let Some(current_loader) = current_loader
                {
                    return Err(config_error(format!(
                        "{current_loader} is already marked as the loader; resolve it before importing"
                    )));
                }
                transaction.execute(
                    "UPDATE mods SET name=?1,loader=?2 WHERE id=?3",
                    params![mod_config.name, mod_config.loader, mod_config.id],
                )?;
            }
            let current_status = mod_status(&transaction, &mod_config.id)?;
            if mod_config.status.as_deref() == Some("enabled") && current_status != "enabled" {
                let versions = mod_config
                    .versions
                    .iter()
                    .filter(|version| version.status.as_deref() == Some("enabled"))
                    .map(|version| version.version.clone())
                    .collect::<Vec<_>>();
                deployment_pending.push(format!(
                    "{}: deploy {}manually",
                    mod_config.id,
                    if versions.is_empty() {
                        String::new()
                    } else {
                        format!("{} ", versions.join(", "))
                    }
                ));
            } else if mod_config.status.as_deref() == Some("enabled") {
                let versions = mod_config
                    .versions
                    .iter()
                    .filter(|version| version.status.as_deref() == Some("enabled"))
                    .map(|version| version.version.clone())
                    .collect::<Vec<_>>();
                let mut query = transaction.prepare("SELECT v.version FROM mod_versions v JOIN deployments d ON d.version_id=v.id WHERE v.mod_id=?1 AND d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled'")?;
                let current = query
                    .query_map([&mod_config.id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                if !versions.is_empty() && !versions.iter().any(|version| current.contains(version))
                {
                    deployment_pending.push(format!(
                        "{}: deploy {} manually to match the backup",
                        mod_config.id,
                        versions.join(", ")
                    ));
                }
            } else if matches!(mod_config.status.as_deref(), Some("disabled" | "staged"))
                && current_status == "enabled"
            {
                deployment_pending.push(format!("{}: disable manually", mod_config.id));
            }
            let previous: Option<String> = transaction.query_row(
                "SELECT repository FROM mods WHERE id=?1",
                [&mod_config.id],
                |row| row.get(0),
            )?;
            let previous_source: Option<String> = transaction.query_row(
                "SELECT source_url FROM mods WHERE id=?1",
                [&mod_config.id],
                |row| row.get(0),
            )?;
            if previous != mod_config.repository
                || (config.schema_version >= 2 && previous_source != mod_config.source_url)
            {
                transaction
                    .execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_config.id])?;
                transaction.execute(
                    "DELETE FROM update_checks WHERE mod_id=?1",
                    [&mod_config.id],
                )?;
            }
            if config.schema_version >= 2 {
                transaction.execute(
                    "UPDATE mods SET repository=?1,source_url=?2 WHERE id=?3",
                    params![mod_config.repository, mod_config.source_url, mod_config.id],
                )?;
            } else {
                transaction.execute("UPDATE mods SET repository=?1, source_url=CASE WHEN ?1 IS NULL THEN source_url END WHERE id=?2", params![mod_config.repository, mod_config.id])?;
            }
            if let Some(strategy) = &mod_config.strategy {
                transaction.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![format!("mod_strategy:{}", mod_config.id), strategy])?;
            } else {
                transaction.execute(
                    "DELETE FROM settings WHERE key=?1",
                    [format!("mod_strategy:{}", mod_config.id)],
                )?;
            }
            transaction.execute(
                "DELETE FROM mod_exclusions WHERE mod_id=?1",
                [&mod_config.id],
            )?;
            for pattern in &mod_config.exclusions {
                transaction.execute(
                    "INSERT INTO mod_exclusions (mod_id,pattern) VALUES (?1,?2)",
                    params![mod_config.id, pattern],
                )?;
            }
            for version in &mod_config.versions {
                let id: Option<i64> = transaction
                    .query_row(
                        "SELECT id FROM mod_versions WHERE mod_id=?1 AND version=?2",
                        params![mod_config.id, version.version],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(id) = id else {
                    missing.push(format!(
                        "{} {} (staged version not found; import it manually)",
                        mod_config.id, version.version
                    ));
                    continue;
                };
                if let Some(files) = &version.files {
                    let mut destinations = std::collections::HashSet::new();
                    for file in files {
                        if let Some(destination) = &file.destination {
                            let key = paths::key(&paths::relative(destination)?);
                            if !destinations.insert(key.clone()) {
                                return Err(config_error(format!(
                                    "multiple files map to {destination}"
                                )));
                            }
                            let existing: Option<String> = transaction.query_row("SELECT relative_path FROM version_files WHERE version_id=?1 AND destination=?2 COLLATE NOCASE AND relative_path<>?3", params![id, destination, file.path], |row| row.get(0)).optional()?;
                            if let Some(existing) = existing
                                && !files.iter().any(|item| item.path == existing)
                            {
                                return Err(config_error(format!(
                                    "{destination} is already used by {existing}"
                                )));
                            }
                        }
                    }
                    let mut changes = Vec::new();
                    for file in files {
                        let exists = transaction.query_row("SELECT EXISTS(SELECT 1 FROM version_files WHERE version_id=?1 AND relative_path=?2)", params![id, file.path], |row| row.get::<_, bool>(0))?;
                        if !exists {
                            missing.push(format!(
                                "{} {}: {} (staged file not found; re-import the version)",
                                mod_config.id, version.version, file.path
                            ));
                            continue;
                        }
                        changes.push(file);
                    }
                    for file in &changes {
                        transaction.execute("UPDATE version_files SET destination=NULL WHERE version_id=?1 AND relative_path=?2", params![id, file.path])?;
                    }
                    for file in changes {
                        transaction.execute("UPDATE version_files SET destination=?1,explicit_destination=?2,explicit_exclusion=?3,exclusion_override=?4,config_override=?5 WHERE version_id=?6 AND relative_path=?7", params![file.destination, file.explicit_destination, file.explicit_exclusion, file.exclusion_override, file.config_override, id, file.path])?;
                    }
                }
                transaction
                    .execute("DELETE FROM version_dependencies WHERE version_id=?1", [id])?;
                for dependency in &version.dependencies {
                    transaction.execute("INSERT INTO version_dependencies (version_id,dependency_id,range,optional) VALUES (?1,?2,?3,?4)", params![id, dependency.id, dependency.range,dependency.optional])?;
                }
            }
            applied += 1;
        }
        if let Some(rules) = &config.ownership {
            let mut query = transaction.prepare("SELECT destination,mod_id,overrider_mod_id FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile)")?;
            let existing = query
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(query);
            for (destination, owner, winner) in existing {
                if available.contains(&owner) && available.contains(&winner) {
                    transaction.execute("DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 AND mod_id=?2", params![destination, owner])?;
                }
            }
            for rule in rules {
                if !available.contains(&rule.owner) || !available.contains(&rule.winner) {
                    missing.push(format!(
                        "{}: ownership rule needs {} and {} (import the missing mods manually)",
                        rule.destination, rule.owner, rule.winner
                    ));
                    continue;
                }
                let file: Option<i64> = transaction.query_row("SELECT f.id FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1 AND f.destination=?2 COLLATE NOCASE ORDER BY v.imported_at DESC,v.id DESC LIMIT 1", params![rule.owner, rule.destination], |row| row.get(0)).optional()?;
                let Some(file) = file else {
                    missing.push(format!(
                        "{}: {} (staged file for ownership rule not found)",
                        rule.owner, rule.destination
                    ));
                    continue;
                };
                transaction.execute("INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id,restore) VALUES ((SELECT id FROM active_profile),?1,?2,?3,?4,?5) ON CONFLICT(profile_id,destination,mod_id) DO UPDATE SET overrider_mod_id=excluded.overrider_mod_id,version_file_id=excluded.version_file_id,backup_id=NULL,restore=excluded.restore", params![rule.destination, rule.owner, rule.winner, file, rule.restore])?;
            }
        }
        transaction.execute("INSERT INTO history (profile_id,action,detail) VALUES ((SELECT id FROM active_profile),'configuration_imported','Imported portable mod configuration')", [])?;
        transaction.commit()?;
        Ok(ImportConfigurationResult {
            applied,
            missing,
            deployment_pending,
        })
    }
}

fn mod_status(connection: &Connection, id: &str) -> Result<String, CoreError> {
    let status: String = connection.query_row("SELECT COALESCE((SELECT d.status FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1 ORDER BY CASE d.status WHEN 'enabled' THEN 0 WHEN 'disabled' THEN 1 ELSE 2 END,v.imported_at DESC,v.id DESC LIMIT 1),'staged')", [id], |row| row.get(0))?;
    Ok(status)
}

fn patterns(connection: &Connection, mod_id: &str) -> Result<Vec<String>, CoreError> {
    if mod_id.is_empty() {
        let mut query = connection.prepare(
            "SELECT pattern FROM profile_exclusions WHERE profile_id=(SELECT id FROM active_profile) ORDER BY pattern",
        )?;
        query
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(CoreError::from)
    } else {
        let mut query = connection
            .prepare("SELECT pattern FROM mod_exclusions WHERE mod_id=?1 ORDER BY pattern")?;
        query
            .query_map([mod_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(CoreError::from)
    }
}

fn config_error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    fn configured_catalog(root: &Path, name: &str) -> Catalog {
        let catalog = Catalog::new(catalog_path(&root.join(name)));
        let connection = catalog.connect().unwrap();
        for (id, name) in [("sample", "Sample"), ("other", "Other")] {
            connection
                .execute(
                    "INSERT INTO mods (id,name,source_type) VALUES (?1,?2,'archive')",
                    params![id, name],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO mod_versions (mod_id,version,payload_path) VALUES (?1,'1',?2)",
                    params![id, format!("{id}/1/payload")],
                )
                .unwrap();
        }

        catalog
    }

    #[test]
    fn shareable_lists_export_public_sources_and_compare_without_mutating() {
        let root = tempfile::tempdir().unwrap();
        let source = configured_catalog(root.path(), "source");
        let target = configured_catalog(root.path(), "target");
        let connection = source.connect().unwrap();
        connection
            .execute(
                "UPDATE mods SET repository='owner/sample' WHERE id='sample'",
                [],
            )
            .unwrap();
        let path = root.path().join("mods.json");
        source
            .export_mod_list(path.to_string_lossy().into())
            .unwrap();
        let items = target
            .import_mod_list(path.to_string_lossy().into())
            .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].status.as_deref(), Some("installed"));
        assert_eq!(items[1].source.as_deref(), Some("owner/sample"));
        assert_eq!(target.list_mods().unwrap().len(), 2);
    }

    fn file(connection: &Connection, id: &str, path: &str, destination: Option<&str>) -> i64 {
        connection.execute("INSERT INTO version_files (version_id,relative_path,destination,sha256,size_bytes) VALUES ((SELECT id FROM mod_versions WHERE mod_id=?1 AND version='1'),?2,?3,?4,1)", params![id, path, destination, "a".repeat(64)]).unwrap();
        connection.last_insert_rowid()
    }

    #[test]
    fn exports_and_imports_portable_settings_for_matching_versions() {
        let root = tempfile::tempdir().unwrap();
        let source = Catalog::new(catalog_path(&root.path().join("source")));
        let target = Catalog::new(catalog_path(&root.path().join("target")));
        for catalog in [&source, &target] {
            let connection = catalog.connect().unwrap();
            connection
                .execute(
                    "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                    [],
                )
                .unwrap();
            connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','sample/1/payload')", []).unwrap();
        }
        source.set_strategy("copy".into()).unwrap();
        source
            .set_exclusions(None, vec!["**/*.bak".into()])
            .unwrap();
        source
            .set_exclusions(Some("sample".into()), vec!["plugins/locales/**".into()])
            .unwrap();
        source
            .set_repository("sample".into(), Some("owner/repo".into()))
            .unwrap();
        source
            .set_dependencies(
                "sample".into(),
                "1".into(),
                vec![Dependency {
                    id: "vise".into(),
                    range: Some(">=1".into()),
                    optional: false,
                }],
            )
            .unwrap();
        let path = root.path().join("config.json");
        source
            .export_configuration(path.to_string_lossy().into())
            .unwrap();
        let result = target
            .import_configuration(path.to_string_lossy().into(), true)
            .unwrap();
        assert_eq!(result.applied, 1);
        assert!(result.missing.is_empty());
        assert_eq!(target.strategy().unwrap(), "copy");
        assert_eq!(
            target
                .exclusions(Some("sample".into()))
                .unwrap()
                .mod_patterns,
            ["plugins/locales/**"]
        );
        assert_eq!(
            target.dependencies("sample".into(), "1".into()).unwrap()[0].id,
            "vise"
        );
        assert!(
            target
                .import_configuration(path.to_string_lossy().into(), false)
                .is_err()
        );
    }

    #[test]
    fn restores_sources_file_decisions_and_conflicts_without_deploying() {
        let root = tempfile::tempdir().unwrap();
        let source = configured_catalog(root.path(), "source");
        let target = configured_catalog(root.path(), "target");
        let game = root.path().join("game");
        fs::create_dir(&game).unwrap();
        fs::write(game.join("custom.ini"), "untouched").unwrap();
        let source_connection = source.connect().unwrap();
        let target_connection = target.connect().unwrap();
        source_connection
            .execute(
                "UPDATE mods SET source_url='https://example.com/sample' WHERE id='sample'",
                [],
            )
            .unwrap();
        let owner = file(
            &source_connection,
            "sample",
            "runtime.ini",
            Some("plugins/custom.ini"),
        );
        file(&source_connection, "sample", "absent.txt", None);
        file(
            &target_connection,
            "sample",
            "runtime.ini",
            Some("plugins/original.ini"),
        );
        file(
            &target_connection,
            "other",
            "other.asi",
            Some("plugins/other.asi"),
        );
        source_connection.execute("UPDATE version_files SET explicit_destination=1,exclusion_override=1,config_override=1 WHERE id=?1", [owner]).unwrap();
        source_connection
            .execute(
                "UPDATE version_files SET explicit_exclusion=1 WHERE relative_path='absent.txt'",
                [],
            )
            .unwrap();
        source_connection.execute("INSERT INTO deployments (profile_id,version_id,status) VALUES (1,(SELECT id FROM mod_versions WHERE mod_id='sample' AND version='1'),'enabled')", []).unwrap();
        source_connection.execute("INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id,restore) VALUES (1,'plugins/custom.ini','sample','other',?1,0)", [owner]).unwrap();
        let path = root.path().join("config.json");
        source
            .export_configuration(path.to_string_lossy().into())
            .unwrap();
        let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(data["schemaVersion"], 2);
        assert_eq!(data["catalogVersion"], 27);
        assert_eq!(data["mods"][1]["sourceUrl"], "https://example.com/sample");
        assert_eq!(data["mods"][1]["status"], "enabled");
        assert_eq!(data["mods"][1]["versions"][0]["status"], "enabled");
        let result = target
            .import_configuration(path.to_string_lossy().into(), true)
            .unwrap();
        assert_eq!(result.applied, 2);
        assert!(
            result
                .missing
                .iter()
                .any(|item| item.contains("absent.txt"))
        );
        assert_eq!(result.deployment_pending, ["sample: deploy 1 manually"]);
        let (destination, explicit, exclusion, override_value, config): (String, bool, bool, bool, bool) = target_connection.query_row("SELECT destination,explicit_destination,explicit_exclusion,exclusion_override,config_override FROM version_files WHERE relative_path='runtime.ini'", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).unwrap();
        assert_eq!(destination, "plugins/custom.ini");
        assert!(explicit && !exclusion && override_value && config);
        assert_eq!(
            target_connection
                .query_row("SELECT source_url FROM mods WHERE id='sample'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "https://example.com/sample"
        );
        assert!(
            !target_connection
                .query_row(
                    "SELECT restore FROM ownership_priority WHERE destination='plugins/custom.ini'",
                    [],
                    |row| row.get::<_, bool>(0)
                )
                .unwrap()
        );
        assert_eq!(
            target_connection
                .query_row("SELECT COUNT(*) FROM deployments", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            fs::read_to_string(game.join("custom.ini")).unwrap(),
            "untouched"
        );
    }

    #[test]
    fn validates_backup_paths_before_applying_and_accepts_legacy_schema() {
        let root = tempfile::tempdir().unwrap();
        let source = configured_catalog(root.path(), "source");
        let target = configured_catalog(root.path(), "target");
        let source_connection = source.connect().unwrap();
        let target_connection = target.connect().unwrap();
        target_connection
            .execute(
                "UPDATE mods SET source_url='https://example.com/keep' WHERE id='sample'",
                [],
            )
            .unwrap();
        file(
            &source_connection,
            "sample",
            "runtime.ini",
            Some("../escape.ini"),
        );
        let path = root.path().join("config.json");
        source
            .export_configuration(path.to_string_lossy().into())
            .unwrap();
        assert!(
            target
                .import_configuration(path.to_string_lossy().into(), true)
                .is_err()
        );
        assert_eq!(
            target_connection
                .query_row("SELECT source_url FROM mods WHERE id='sample'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "https://example.com/keep"
        );
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        data["schemaVersion"] = serde_json::json!(1);
        data["mods"][1]["versions"][0]["files"] = serde_json::json!([]);
        data["mods"][1].as_object_mut().unwrap().remove("sourceUrl");
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        target
            .import_configuration(path.to_string_lossy().into(), true)
            .unwrap();
        assert_eq!(
            target_connection
                .query_row("SELECT source_url FROM mods WHERE id='sample'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "https://example.com/keep"
        );
    }
}
