use rusqlite::{Connection, OptionalExtension, params};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

static REQUIREMENT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(vise|vicehook|vice hook)\b[^0-9\n]{0,30}v?(\d+\.\d+(?:\.\d+)?)")
        .unwrap()
});

use super::catalog::Catalog;
use super::error::CoreError;
use super::paths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub id: String,
    pub range: Option<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyWarning {
    pub id: String,
    pub range: Option<String>,
    pub status: String,
    pub detail: String,
    #[serde(default)]
    pub suggestions: Vec<DependencySuggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencySuggestion {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub status: String,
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
        let mut candidates = None;
        for entry in Self::basic_mods_connection(&connection)? {
            if entry.status == "disabled" {
                continue;
            }
            let version_id = version_id(&connection, &entry.id, &entry.version)?;
            let warnings = warnings_with_candidates(&connection, version_id, &mut candidates)?;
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
            transaction.execute("INSERT INTO version_dependencies (version_id, dependency_id, range, optional) VALUES (?1, ?2, ?3, ?4)", params![version_id, dependency.id, dependency.range, dependency.optional])?;
        }
        transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'dependencies_saved', ?2)", params![mod_id, format!("Updated dependencies for {version}")])?;
        super::staging_recovery::write_mod_version(&transaction, &mod_id, &version)?;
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
            "SELECT id FROM mod_versions WHERE mod_id=?1 COLLATE NOCASE AND version=?2",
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
    let mut query = connection.prepare("SELECT dependency_id, range, optional FROM version_dependencies WHERE version_id=?1 ORDER BY dependency_id")?;
    let rows = query.query_map([version_id], |row| {
        Ok(Dependency {
            id: row.get(0)?,
            range: row.get(1)?,
            optional: row.get(2)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

pub(super) fn warnings(
    connection: &Connection,
    version_id: i64,
) -> Result<Vec<DependencyWarning>, CoreError> {
    warnings_with_candidates(connection, version_id, &mut None)
}

type Candidates = Vec<(String, String, bool, String, String)>;

fn warnings_with_candidates(
    connection: &Connection,
    version_id: i64,
    candidates: &mut Option<Candidates>,
) -> Result<Vec<DependencyWarning>, CoreError> {
    let mut warnings = Vec::new();
    for dependency in dependencies(connection, version_id)? {
        if dependency.optional {
            continue;
        }
        let active = connection.query_row("SELECT v.version FROM mod_versions v JOIN deployments d ON d.version_id=v.id WHERE v.mod_id=?1 COLLATE NOCASE AND d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' LIMIT 1", [&dependency.id], |row| row.get::<_, String>(0)).optional()?;
        let vicehook = matches!(
            dependency.id.to_ascii_lowercase().as_str(),
            "vicehook" | "vice-hook"
        );
        let vise_active = if vicehook || dependency.id.eq_ignore_ascii_case("vise") {
            connection.query_row("SELECT v.version FROM mods m JOIN mod_versions v ON v.mod_id=m.id JOIN deployments d ON d.version_id=v.id WHERE (m.loader=1 OR lower(m.id)='vise') AND d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' LIMIT 1", [], |row| row.get::<_, String>(0)).optional()?
        } else {
            None
        };
        // VISE bundles ViceHook compatibility; its own version does not identify the ViceHook version.
        if let Some(vise) = vise_active
            && (active.is_none()
                || dependency.range.as_deref().is_some_and(|range| {
                    !active
                        .as_deref()
                        .and_then(parse_version)
                        .zip(requirement(range).ok())
                        .is_some_and(|(version, requirement)| requirement.matches(&version))
                }))
            && (vicehook
                || dependency.range.as_deref().is_none_or(|range| {
                    parse_version(&vise)
                        .zip(requirement(range).ok())
                        .is_some_and(|(version, requirement)| requirement.matches(&version))
                }))
        {
            continue;
        }
        let exists = connection
            .query_row(
                "SELECT 1 FROM mods WHERE id=?1 COLLATE NOCASE",
                [&dependency.id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let latest_status = connection.query_row("SELECT d.status FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 COLLATE NOCASE ORDER BY v.imported_at DESC, v.id DESC LIMIT 1", [&dependency.id], |row| row.get::<_, Option<String>>(0)).optional()?.flatten();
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
        let suggestions = suggestions(
            connection,
            &dependency.id,
            dependency.range.as_deref(),
            candidates,
        )?;
        warnings.push(DependencyWarning {
            id: dependency.id,
            range: dependency.range,
            status: status.into(),
            detail,
            suggestions,
        });
    }
    Ok(warnings)
}

fn suggestions(
    connection: &Connection,
    id: &str,
    range: Option<&str>,
    candidates: &mut Option<Candidates>,
) -> Result<Vec<DependencySuggestion>, CoreError> {
    let requirement = range.map(requirement).transpose().ok().flatten();
    if range.is_some() && requirement.is_none() {
        return Ok(Vec::new());
    }
    if candidates.is_none() {
        let mut query = connection.prepare("SELECT m.id,m.name,m.loader,v.version,COALESCE(d.status,'staged') FROM mods m JOIN mod_versions v ON v.mod_id=m.id LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) ORDER BY m.id,v.id DESC")?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?;
        *candidates = Some(rows.collect::<Result<Vec<_>, _>>()?);
    }
    let mut result = Vec::new();
    for (mod_id, name, loader, version, status) in candidates.as_ref().unwrap() {
        let exact = mod_id.eq_ignore_ascii_case(id);
        if !exact
            && !((id.eq_ignore_ascii_case("vise")
                || id.eq_ignore_ascii_case("vicehook")
                || id.eq_ignore_ascii_case("vice-hook"))
                && *loader)
            && normalized(name) != normalized(id)
        {
            continue;
        }
        if let Some(requirement) = &requirement
            && !(*loader
                && (id.eq_ignore_ascii_case("vicehook") || id.eq_ignore_ascii_case("vice-hook")))
        {
            let Some(version_value) = parse_version(version) else {
                continue;
            };
            if !requirement.matches(&version_value) {
                continue;
            }
        }
        result.push((
            exact,
            DependencySuggestion {
                mod_id: mod_id.clone(),
                name: name.clone(),
                version: version.clone(),
                status: status.clone(),
            },
        ));
    }
    result.sort_by(|(a_exact, a), (b_exact, b)| {
        b_exact
            .cmp(a_exact)
            .then_with(|| status_rank(&a.status).cmp(&status_rank(&b.status)))
            .then_with(
                || match (parse_version(&a.version), parse_version(&b.version)) {
                    (Some(a), Some(b)) => b.cmp(&a),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    _ => b.version.cmp(&a.version),
                },
            )
            .then_with(|| a.mod_id.cmp(&b.mod_id))
    });
    result.dedup_by(|a, b| a.1.mod_id == b.1.mod_id && a.1.version == b.1.version);
    Ok(result
        .into_iter()
        .take(4)
        .map(|(_, suggestion)| suggestion)
        .collect())
}

fn normalized(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

fn status_rank(status: &str) -> u8 {
    match status {
        "enabled" => 0,
        "staged" => 1,
        "disabled" => 2,
        _ => 3,
    }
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
                    optional: object
                        .get("optional")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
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
                        optional: value
                            .get("optional")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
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
                        optional: false,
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

pub(super) fn bounds(min: Option<&str>, max: Option<&str>) -> Option<String> {
    match (min, max) {
        (Some(min), Some(max)) => Some(format!(">={min}, <={max}")),
        (Some(min), None) => Some(format!(">={min}")),
        (None, Some(max)) => Some(format!("<={max}")),
        (None, None) => None,
    }
}

pub(super) fn abi_version(value: &str) -> Option<String> {
    let value = value.trim().trim_start_matches(['v', 'V']);
    let parts = value.split('.').collect::<Vec<_>>();
    if parts.len() >= 2
        && parts[0] == "1"
        && let Ok(minor) = parts[1].parse::<u32>()
    {
        if minor == 10 {
            return Some("1.1.0".into());
        }
        if minor == 11 {
            return Some("1.2.0".into());
        }
        return None;
    }
    if parts.len() == 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    {
        Some(format!("{value}.0"))
    } else if parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    {
        Some(value.into())
    } else {
        None
    }
}

#[test]
fn parses_optional_dependencies_and_abi_requirements() {
    let deps = parse_metadata(
        &serde_json::json!([{"id":"base","optional":true},{"id":"vise","range":">=1.2.0"}]),
    )
    .unwrap();
    assert!(deps[0].optional);
    assert!(!deps[1].optional);
    assert_eq!(abi_version("1.11").as_deref(), Some("1.2.0"));
    assert_eq!(abi_version("1.10").as_deref(), Some("1.1.0"));
    assert!(abi_version("invalid").is_none());
}

pub(super) fn requirements(text: &str) -> Vec<Dependency> {
    let mut result = Vec::new();
    let pattern = &*REQUIREMENT;
    for line in text.lines() {
        if line.to_ascii_lowercase().contains("optional") {
            continue;
        }
        for found in pattern.captures_iter(line) {
            let id = if found[1].to_ascii_lowercase().starts_with("vice") {
                "vicehook"
            } else {
                "vise"
            };
            if !result.iter().any(|item: &Dependency| item.id == id) {
                result.push(Dependency {
                    id: id.into(),
                    range: Some(format!(">={}", found[2].to_owned())),
                    optional: false,
                });
            }
        }
    }
    result
}

fn parse_version(value: &str) -> Option<Version> {
    let value = value
        .trim()
        .strip_prefix(['v', 'V'])
        .unwrap_or(value.trim());
    Version::parse(paths::without_package_suffix(value)).ok()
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
                range: Some("not-a-range".into()),
                optional: false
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

    #[test]
    fn enabled_vise_satisfies_vicehook_including_unverified_versions() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type,loader) VALUES ('sample','Sample','folder',0), ('custom-vise','VISE','folder',1);
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample'), (2,'custom-vise','1.3.0','vise');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'disabled');
            INSERT INTO version_dependencies (version_id,dependency_id,range) VALUES (1,'vicehook','>=99.0.0'), (1,'vise','>=1.2.0');").unwrap();
        assert_eq!(warnings(&connection, 1).unwrap().len(), 2);
        connection
            .execute(
                "UPDATE deployments SET status='enabled' WHERE version_id=2",
                [],
            )
            .unwrap();
        assert!(warnings(&connection, 1).unwrap().is_empty());
        connection.execute("UPDATE version_dependencies SET dependency_id='vice-hook' WHERE dependency_id='vicehook'", []).unwrap();
        assert!(warnings(&connection, 1).unwrap().is_empty());
        connection
            .execute(
                "UPDATE version_dependencies SET range='>=2.0.0' WHERE dependency_id='vise'",
                [],
            )
            .unwrap();
        assert_eq!(warnings(&connection, 1).unwrap()[0].id, "vise");
    }

    #[test]
    fn suggests_compatible_staged_versions_and_name_matches_without_suggesting_incompatible_versions()
     {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder'), ('base','Base','folder'), ('shared-core','Shared Core','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample'),(2,'base','1.0.0','base1'),(3,'base','2.0.0-VISE','base2'),(4,'shared-core','3.0.0','shared');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,2,'enabled');
            INSERT INTO version_dependencies (version_id,dependency_id,range) VALUES (1,'base','>=2.0.0'),(1,'sharedcore','>=3.0.0'),(1,'missing','>=1.0.0');").unwrap();
        let result = warnings(&connection, 1).unwrap();
        assert_eq!(result[0].id, "base");
        assert_eq!(
            result[0].suggestions,
            vec![DependencySuggestion {
                mod_id: "base".into(),
                name: "Base".into(),
                version: "2.0.0-VISE".into(),
                status: "staged".into()
            }]
        );
        assert_eq!(result[1].id, "missing");
        assert!(result[1].suggestions.is_empty());
        assert_eq!(result[2].id, "sharedcore");
        assert_eq!(result[2].suggestions[0].mod_id, "shared-core");
    }
}
