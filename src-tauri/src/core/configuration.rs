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
    strategy: String,
    global_exclusions: Vec<String>,
    mods: Vec<ModConfiguration>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModConfiguration {
    id: String,
    name: String,
    repository: Option<String>,
    exclusions: Vec<String>,
    versions: Vec<VersionConfiguration>,
    #[serde(default)]
    strategy: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct VersionConfiguration {
    version: String,
    dependencies: Vec<Dependency>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportConfigurationResult {
    pub applied: usize,
    pub missing: Vec<String>,
}

impl Catalog {
    pub fn export_configuration(&self, path: String) -> Result<(), CoreError> {
        let path = Path::new(&path);
        if !path.is_absolute() || path.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(config_error(
                "choose an absolute file path in an existing folder",
            ));
        }
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT id,name,repository FROM mods ORDER BY id")?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        let mut mods = Vec::new();
        for (id, name, repository) in rows {
            let exclusions = patterns(&connection, &id)?;
            let mut query = connection
                .prepare("SELECT id,version FROM mod_versions WHERE mod_id=?1 ORDER BY id")?;
            let versions = query
                .query_map([&id], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(query);
            let mut configs = Vec::new();
            for (version_id, version) in versions {
                configs.push(VersionConfiguration {
                    version,
                    dependencies: dependencies::dependencies(&connection, version_id)?,
                });
            }
            let strategy = connection
                .query_row(
                    "SELECT value FROM settings WHERE key=?1",
                    [format!("mod_strategy:{id}")],
                    |row| row.get(0),
                )
                .optional()?;
            mods.push(ModConfiguration {
                id,
                name,
                repository,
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
        let config = Configuration {
            format: "modmanager-configuration".into(),
            schema_version: 1,
            manager_version: env!("CARGO_PKG_VERSION").into(),
            strategy,
            global_exclusions: patterns(&connection, "")?,
            mods,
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
        if config.format != "modmanager-configuration" || config.schema_version != 1 {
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
        for mod_config in &mut config.mods {
            paths::id(&mod_config.id)?;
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
            }
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        transaction.execute("INSERT INTO settings (key,value) VALUES ('deployment_strategy',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [&config.strategy])?;
        transaction.execute("DELETE FROM profile_exclusions WHERE profile_id=1", [])?;
        for pattern in &config.global_exclusions {
            transaction.execute(
                "INSERT INTO profile_exclusions (profile_id,pattern) VALUES (1,?1)",
                [pattern],
            )?;
        }
        let mut applied = 0;
        let mut missing = Vec::new();
        for mod_config in &config.mods {
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM mods WHERE id=?1)",
                [&mod_config.id],
                |row| row.get(0),
            )?;
            if !exists {
                missing.push(mod_config.id.clone());
                continue;
            }
            let previous: Option<String> = transaction.query_row(
                "SELECT repository FROM mods WHERE id=?1",
                [&mod_config.id],
                |row| row.get(0),
            )?;
            if previous != mod_config.repository {
                transaction
                    .execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_config.id])?;
            }
            transaction.execute(
                "UPDATE mods SET repository=?1, source_url=CASE WHEN ?1 IS NULL THEN source_url END WHERE id=?2",
                params![mod_config.repository, mod_config.id],
            )?;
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
                    missing.push(format!("{} {}", mod_config.id, version.version));
                    continue;
                };
                transaction
                    .execute("DELETE FROM version_dependencies WHERE version_id=?1", [id])?;
                for dependency in &version.dependencies {
                    transaction.execute("INSERT INTO version_dependencies (version_id,dependency_id,range) VALUES (?1,?2,?3)", params![id, dependency.id, dependency.range])?;
                }
            }
            applied += 1;
        }
        transaction.execute("INSERT INTO history (profile_id,action,detail) VALUES (1,'configuration_imported','Imported portable mod configuration')", [])?;
        transaction.commit()?;
        Ok(ImportConfigurationResult { applied, missing })
    }
}

fn patterns(connection: &Connection, mod_id: &str) -> Result<Vec<String>, CoreError> {
    if mod_id.is_empty() {
        let mut query = connection.prepare(
            "SELECT pattern FROM profile_exclusions WHERE profile_id=1 ORDER BY pattern",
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
}
