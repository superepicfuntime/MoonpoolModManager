use rusqlite::{Connection, OptionalExtension, params};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog::Catalog;
use super::error::CoreError;
use super::paths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub id: String,
    pub range: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyWarning {
    pub id: String,
    pub range: Option<String>,
    pub status: String,
    pub detail: String,
}

impl Catalog {
    pub fn dependencies(
        &self,
        mod_id: String,
        version: String,
    ) -> Result<Vec<Dependency>, CoreError> {
        let connection = self.connect()?;
        let version_id = version_id(&connection, &mod_id, &version)?;
        dependencies(&connection, version_id)
    }

    pub fn dependency_issues(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<DependencyWarning>>, CoreError> {
        let connection = self.connect()?;
        let mut issues = std::collections::HashMap::new();
        for entry in Self::list_mods_connection(&connection)? {
            if entry.status == "disabled" {
                continue;
            }
            let version_id = version_id(&connection, &entry.id, &entry.version)?;
            let warnings = warnings(&connection, version_id)?;
            if !warnings.is_empty() {
                issues.insert(entry.id, warnings);
            }
        }
        Ok(issues)
    }

    pub fn set_dependencies(
        &self,
        mod_id: String,
        version: String,
        dependencies: Vec<Dependency>,
    ) -> Result<(), CoreError> {
        validate(&dependencies)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let version_id = version_id(&transaction, &mod_id, &version)?;
        transaction.execute(
            "DELETE FROM version_dependencies WHERE version_id=?1",
            [version_id],
        )?;
        for dependency in &dependencies {
            transaction.execute("INSERT INTO version_dependencies (version_id, dependency_id, range) VALUES (?1, ?2, ?3)", params![version_id, dependency.id, dependency.range])?;
        }
        transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES (1, ?1, 'dependencies_saved', ?2)", params![mod_id, format!("Updated dependencies for {version}")])?;
        transaction.commit()?;
        Ok(())
    }
}

pub(super) fn version_id(
    connection: &Connection,
    mod_id: &str,
    version: &str,
) -> Result<i64, CoreError> {
    connection
        .query_row(
            "SELECT id FROM mod_versions WHERE mod_id=?1 AND version=?2",
            params![mod_id, version],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::InvalidImport("mod version not found".into()))
}

pub(super) fn dependencies(
    connection: &Connection,
    version_id: i64,
) -> Result<Vec<Dependency>, CoreError> {
    let mut query = connection.prepare("SELECT dependency_id, range FROM version_dependencies WHERE version_id=?1 ORDER BY dependency_id")?;
    let rows = query.query_map([version_id], |row| {
        Ok(Dependency {
            id: row.get(0)?,
            range: row.get(1)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

pub(super) fn warnings(
    connection: &Connection,
    version_id: i64,
) -> Result<Vec<DependencyWarning>, CoreError> {
    let mut warnings = Vec::new();
    for dependency in dependencies(connection, version_id)? {
        let active = connection.query_row("SELECT v.version FROM mod_versions v JOIN deployments d ON d.version_id=v.id WHERE v.mod_id=?1 AND d.profile_id=1 AND d.status='enabled' LIMIT 1", [&dependency.id], |row| row.get::<_, String>(0)).optional()?;
        let exists = connection
            .query_row("SELECT 1 FROM mods WHERE id=?1", [&dependency.id], |_| {
                Ok(())
            })
            .optional()?
            .is_some();
        let latest_status = connection.query_row("SELECT d.status FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=1 WHERE v.mod_id=?1 ORDER BY v.imported_at DESC, v.id DESC LIMIT 1", [&dependency.id], |row| row.get::<_, Option<String>>(0)).optional()?.flatten();
        let (status, detail) = match active {
            Some(version) => match dependency.range.as_deref() {
                None => continue,
                Some(range) => match (parse_version(&version), requirement(range)) {
                    (Some(version), Ok(requirement)) if requirement.matches(&version) => continue,
                    (Some(_), Ok(_)) => (
                        "incompatible",
                        format!("Enabled version {version} does not satisfy {range}."),
                    ),
                    _ => (
                        "manual",
                        format!(
                            "Review {version} against {range} manually; versions or ranges are not semantic."
                        ),
                    ),
                },
            },
            None if latest_status.as_deref() == Some("failed") => (
                "unavailable",
                "The dependency has no enabled version; its deployment failed.".into(),
            ),
            None if latest_status.as_deref() == Some("disabled") => (
                "disabled",
                "The dependency is installed but disabled.".into(),
            ),
            None if exists => (
                "unavailable",
                "The dependency is installed but has not been deployed.".into(),
            ),
            None => ("missing", "The dependency is not installed.".into()),
        };
        warnings.push(DependencyWarning {
            id: dependency.id,
            range: dependency.range,
            status: status.into(),
            detail,
        });
    }
    Ok(warnings)
}

pub(super) fn validate(dependencies: &[Dependency]) -> Result<(), CoreError> {
    let mut ids = std::collections::HashSet::new();
    for dependency in dependencies {
        paths::id(&dependency.id)?;
        if !ids.insert(dependency.id.to_lowercase()) {
            return Err(CoreError::InvalidImport(format!(
                "duplicate dependency: {}",
                dependency.id
            )));
        }
        if let Some(range) = &dependency.range {
            requirement(range).map_err(|_| {
                CoreError::InvalidImport(format!(
                    "invalid dependency range for {}: {range}",
                    dependency.id
                ))
            })?;
        }
    }
    Ok(())
}

pub(super) fn parse_metadata(value: &Value) -> Result<Vec<Dependency>, CoreError> {
    let mut dependencies = Vec::new();
    match value {
        Value::Object(object) => {
            if let Some(id) = object.get("id").and_then(Value::as_str) {
                dependencies.push(Dependency {
                    id: id.into(),
                    range: object
                        .get("range")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| {
                            bounds(
                                object
                                    .get("min")
                                    .or_else(|| object.get("minimum"))
                                    .and_then(Value::as_str),
                                object
                                    .get("max")
                                    .or_else(|| object.get("maximum"))
                                    .and_then(Value::as_str),
                            )
                        }),
                });
            } else {
                for (id, value) in object {
                    let range = if let Some(range) = value.as_str() {
                        Some(range.to_owned())
                    } else if let Some(object) = value.as_object() {
                        object
                            .get("range")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .or_else(|| {
                                bounds(
                                    object
                                        .get("min")
                                        .or_else(|| object.get("minimum"))
                                        .and_then(Value::as_str),
                                    object
                                        .get("max")
                                        .or_else(|| object.get("maximum"))
                                        .and_then(Value::as_str),
                                )
                            })
                    } else {
                        None
                    };
                    dependencies.push(Dependency {
                        id: id.clone(),
                        range,
                    });
                }
            }
        }
        Value::Array(array) => {
            for item in array {
                match item {
                    Value::String(id) => dependencies.push(Dependency {
                        id: id.clone(),
                        range: None,
                    }),
                    Value::Object(_) => dependencies.extend(parse_metadata(item)?),
                    _ => return Err(CoreError::InvalidImport("invalid dependency entry".into())),
                }
            }
        }
        _ => {
            return Err(CoreError::InvalidImport(
                "invalid dependency metadata".into(),
            ));
        }
    }
    validate(&dependencies)?;
    Ok(dependencies)
}

fn bounds(min: Option<&str>, max: Option<&str>) -> Option<String> {
    match (min, max) {
        (Some(min), Some(max)) => Some(format!(">={min}, <={max}")),
        (Some(min), None) => Some(format!(">={min}")),
        (None, Some(max)) => Some(format!("<={max}")),
        (None, None) => None,
    }
}

fn parse_version(value: &str) -> Option<Version> {
    Version::parse(
        value
            .trim()
            .strip_prefix('v')
            .or_else(|| value.trim().strip_prefix('V'))
            .unwrap_or(value.trim()),
    )
    .ok()
}

fn requirement(value: &str) -> Result<VersionReq, semver::Error> {
    if let Ok(requirement) = VersionReq::parse(value) {
        return Ok(requirement);
    }
    let mut normalized = Vec::new();
    let mut parts = value.split_whitespace().peekable();
    while let Some(part) = parts.next() {
        if matches!(part, ">=" | ">" | "<=" | "<" | "=" | "^" | "~") {
            if let Some(next) = parts.next() {
                normalized.push(format!("{part}{next}"));
            } else {
                normalized.push(part.into());
            }
        } else {
            normalized.push(part.into());
        }
    }
    VersionReq::parse(&normalized.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    #[test]
    fn parses_metadata_and_validates_ranges() {
        let value = serde_json::json!({"base": ">=1.2.0 <2.0.0", "optional": {"min": "1.0.0", "max": "2.0.0"}});
        let parsed = parse_metadata(&value).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(parsed.iter().any(|dependency| dependency.id == "base"
            && dependency.range.as_deref() == Some(">=1.2.0 <2.0.0")));
        assert!(requirement(">=1.2.0 <2.0.0").is_ok());
        assert!(
            validate(&[Dependency {
                id: "base".into(),
                range: Some("not-a-range".into())
            }])
            .is_err()
        );
    }

    #[test]
    fn reports_missing_disabled_incompatible_and_manual_without_blocking() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder'), ('base','Base','folder')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample'), (2,'base','1.0.0','base')", []).unwrap();
        connection.execute("INSERT INTO version_dependencies (version_id,dependency_id,range) VALUES (1,'base','>=2.0.0'), (1,'missing',NULL)", []).unwrap();
        let found = warnings(&connection, 1).unwrap();
        assert!(
            found
                .iter()
                .any(|warning| warning.id == "base" && warning.status == "unavailable")
        );
        assert!(
            found
                .iter()
                .any(|warning| warning.id == "missing" && warning.status == "missing")
        );
        connection
            .execute(
                "INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'disabled')",
                [],
            )
            .unwrap();
        assert!(
            warnings(&connection, 1)
                .unwrap()
                .iter()
                .any(|warning| warning.id == "base" && warning.status == "disabled")
        );
        connection
            .execute(
                "UPDATE deployments SET status='enabled' WHERE version_id=2",
                [],
            )
            .unwrap();
        assert!(
            warnings(&connection, 1)
                .unwrap()
                .iter()
                .any(|warning| warning.id == "base" && warning.status == "incompatible")
        );
        connection
            .execute(
                "UPDATE mod_versions SET version='release-one' WHERE id=2",
                [],
            )
            .unwrap();
        assert!(
            warnings(&connection, 1)
                .unwrap()
                .iter()
                .any(|warning| warning.id == "base" && warning.status == "manual")
        );
    }

    #[test]
    fn dependency_issues_include_staged_and_enabled_mods_but_not_disabled_mods() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder'), ('active','Active','folder'), ('disabled','Disabled','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample'), (2,'active','1','active'), (3,'disabled','1','disabled');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'enabled'), (1,3,'disabled');
            INSERT INTO version_dependencies (version_id,dependency_id) VALUES (1,'missing'), (2,'missing'), (3,'missing');").unwrap();
        let issues = catalog.dependency_issues().unwrap();
        assert_eq!(issues.len(), 2);
        assert!(issues.contains_key("sample"));
        assert!(issues.contains_key("active"));
        assert!(!issues.contains_key("disabled"));
    }

    #[test]
    fn failed_dependency_is_unavailable_but_an_enabled_version_is_not() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder'), ('base','Base','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample'), (2,'base','1','base');
            INSERT INTO version_dependencies (version_id,dependency_id) VALUES (1,'base');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'failed');").unwrap();
        assert_eq!(warnings(&connection, 1).unwrap()[0].status, "unavailable");
        connection
            .execute(
                "UPDATE deployments SET status='enabled' WHERE version_id=2",
                [],
            )
            .unwrap();
        assert!(warnings(&connection, 1).unwrap().is_empty());
    }
}
