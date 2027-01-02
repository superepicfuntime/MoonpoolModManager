use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;
use super::{exclusions, import, paths};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderUpdate {
    pub path: String,
    #[serde(default)]
    pub version: Option<String>,
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub suggested_version: Option<String>,
    pub error: Option<String>,
}

impl Catalog {
    pub fn folder_updates(&self) -> Result<HashMap<String, FolderUpdate>, CoreError> {
        let connection = self.connect()?;
        let mods = Catalog::folder_mods_connection(&connection)?;
        let mut updates = HashMap::new();
        for (id, version, version_id, path) in mods {
            let path_value = PathBuf::from(&path);
            let mut existing =
                connection.prepare("SELECT version FROM mod_versions WHERE mod_id=?1")?;
            let versions = existing
                .query_map([&id], |row| row.get::<_, String>(0))?
                .collect::<Result<HashSet<_>, _>>()?;
            drop(existing);
            let mut update = FolderUpdate {
                path,
                version: Some(version.clone()),
                changed: Vec::new(),
                added: Vec::new(),
                removed: Vec::new(),
                suggested_version: suggested_version(&version, &versions),
                error: None,
            };
            match compare(&connection, &id, version_id, &path_value) {
                Ok(changes) => {
                    update.changed = changes.changed;
                    update.added = changes.added;
                    update.removed = changes.removed;
                }
                Err(error) => update.error = Some(error.to_string()),
            }
            if update.error.is_some()
                || !update.changed.is_empty()
                || !update.added.is_empty()
                || !update.removed.is_empty()
            {
                updates.insert(id, update);
            }
        }
        Ok(updates)
    }
}

struct Changes {
    changed: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
}

fn compare(
    connection: &Connection,
    mod_id: &str,
    version_id: i64,
    path: &Path,
) -> Result<Changes, CoreError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            CoreError::InvalidImport(format!("folder source is unavailable: {}", path.display()))
        } else {
            error.into()
        }
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(CoreError::InvalidImport(
            "folder source is not a regular directory".into(),
        ));
    }
    let staging: Option<String> = connection.query_row(
        "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| row.get(0),
    )?;
    if let Some(staging) = staging {
        let staging = Path::new(&staging);
        if path.starts_with(staging) || staging.starts_with(path) {
            return Err(CoreError::InvalidImport(
                "folder source cannot overlap the staging folder".into(),
            ));
        }
    }
    let mut query = connection.prepare("SELECT relative_path,destination,sha256,explicit_exclusion FROM version_files WHERE version_id=?1")?;
    let rows = query
        .query_map([version_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    let mut baseline = HashMap::new();
    let mut ignored = HashSet::new();
    for (name, destination, hash, explicitly_excluded) in rows {
        let key = paths::key(&paths::relative(&name)?);
        if explicitly_excluded {
            ignored.insert(key);
            continue;
        }
        if destination.is_some() || paths::is_metadata(&name) {
            baseline.insert(key, (name, hash));
        }
    }
    let matcher = exclusions::matcher(connection, mod_id)?;
    let mut current = HashMap::new();
    let mut queue = vec![path.to_path_buf()];
    let mut entries = 0;
    let mut bytes = 0u64;
    while let Some(directory) = queue.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file = entry.path();
            let metadata = fs::symlink_metadata(&file)?;
            if metadata.file_type().is_symlink() {
                return Err(CoreError::InvalidImport(format!(
                    "symbolic links are not accepted: {}",
                    file.display()
                )));
            }
            let relative = file
                .strip_prefix(path)
                .map_err(|error| CoreError::InvalidImport(error.to_string()))?;
            let relative = paths::relative(&relative.to_string_lossy())?;
            let name = relative.to_string_lossy().replace('\\', "/");
            let key = paths::key(&relative);
            entries += 1;
            if entries > 10_000 {
                return Err(CoreError::InvalidImport(
                    "import exceeds 10,000 entries".into(),
                ));
            }
            if metadata.is_dir() {
                queue.push(file);
                continue;
            }
            if !metadata.is_file() {
                return Err(CoreError::InvalidImport(format!(
                    "special files are not accepted: {}",
                    file.display()
                )));
            }
            bytes = bytes
                .checked_add(metadata.len())
                .ok_or_else(|| CoreError::InvalidImport("archive exceeds the 2 GB limit".into()))?;
            if bytes > 2 * 1024 * 1024 * 1024 {
                return Err(CoreError::InvalidImport(
                    "import exceeds 2 GB uncompressed".into(),
                ));
            }
            if ignored.contains(&key)
                || (!baseline.contains_key(&key)
                    && (exclusions::automatic(&name).is_some() || matcher.is_match(&name)))
            {
                continue;
            }
            let hash = if baseline.contains_key(&key) {
                Some(import::hash(&file)?)
            } else {
                None
            };
            if current.insert(key.clone(), (name, hash)).is_some() {
                return Err(CoreError::InvalidImport("duplicate folder path".into()));
            }
        }
    }
    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (key, (name, hash)) in &baseline {
        if let Some((_, current_hash)) = current.get(key) {
            if current_hash.as_ref() != Some(hash) {
                changed.push(name.clone());
            }
        } else {
            removed.push(name.clone());
        }
    }
    for (key, (name, _)) in current {
        if !baseline.contains_key(&key) {
            added.push(name);
        }
    }
    changed.sort();
    added.sort();
    removed.sort();
    Ok(Changes {
        changed,
        added,
        removed,
    })
}

fn suggested_version(version: &str, existing: &HashSet<String>) -> Option<String> {
    if let Ok(mut parsed) = semver::Version::parse(version.trim_start_matches(['v', 'V'])) {
        let pre = parsed.pre.as_str().to_owned();
        let (prefix, iterator) = if let Some((prefix, iterator)) = pre
            .rsplit_once('-')
            .filter(|(_, iterator)| iterator.bytes().all(|byte| byte.is_ascii_digit()))
        {
            (prefix.to_owned(), iterator.parse::<u64>().ok()?)
        } else if !pre.is_empty() && pre.bytes().all(|byte| byte.is_ascii_digit()) {
            (String::new(), pre.parse::<u64>().ok()?)
        } else {
            (pre, 0)
        };
        let mut iterator = iterator;
        loop {
            iterator = iterator.checked_add(1)?;
            parsed.pre = semver::Prerelease::new(&if prefix.is_empty() {
                iterator.to_string()
            } else {
                format!("{prefix}-{iterator}")
            })
            .ok()?;
            let candidate = parsed.to_string();
            if !existing
                .iter()
                .any(|version| version_key(version) == version_key(&candidate))
            {
                return Some(candidate);
            }
        }
    }
    if version.bytes().all(|byte| byte.is_ascii_digit()) {
        let mut value = version.parse::<u64>().ok()?;
        loop {
            value = value.checked_add(1)?;
            let candidate = value.to_string();
            if !existing.contains(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn version_key(version: &str) -> String {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let version = version
        .get(version.len().saturating_sub(5)..)
        .filter(|suffix| suffix.eq_ignore_ascii_case("-vise"))
        .map(|_| &version[..version.len() - 5])
        .unwrap_or(version);
    version.to_ascii_lowercase()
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
        let source = root.path().join("source");
        fs::create_dir(&staging).unwrap();
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"original").unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_string_lossy().into()),
                game_path: None,
            })
            .unwrap();
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "Sample".into(),
                version: "1.0.0".into(),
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
        (root, catalog, staging, source)
    }

    #[test]
    fn detects_changed_added_and_removed_files_against_latest_staged_snapshot() {
        let (_root, catalog, _, source) = setup();
        assert!(catalog.folder_updates().unwrap().is_empty());
        fs::write(source.join("plugins/a.asi"), b"changed").unwrap();
        fs::write(source.join("plugins/new.asi"), b"new").unwrap();
        let updates = catalog.folder_updates().unwrap();
        assert_eq!(updates["sample"].changed, ["plugins/a.asi"]);
        assert_eq!(updates["sample"].added, ["plugins/new.asi"]);
        fs::write(source.join("plugins/a.asi"), b"altered").unwrap();
        assert_eq!(
            catalog.folder_updates().unwrap()["sample"].changed,
            ["plugins/a.asi"]
        );
        assert_eq!(updates["sample"].version.as_deref(), Some("1.0.0"));
        assert_eq!(
            updates["sample"].suggested_version.as_deref(),
            Some("1.0.0-1")
        );
        fs::remove_file(source.join("plugins/a.asi")).unwrap();
        assert_eq!(
            catalog.folder_updates().unwrap()["sample"].removed,
            ["plugins/a.asi"]
        );
    }

    #[test]
    fn suggests_the_next_unused_iterator_without_changing_the_base() {
        let versions = HashSet::from(["1.0.0".into(), "1.0.0-1".into(), "v1.0.0-2".into()]);
        assert_eq!(
            suggested_version("1.0.0", &versions).as_deref(),
            Some("1.0.0-3")
        );
        assert_eq!(
            suggested_version("1.0.0-rc1", &HashSet::new()).as_deref(),
            Some("1.0.0-rc1-1")
        );
        assert_eq!(
            suggested_version("1.0.0-rc1-1", &HashSet::new()).as_deref(),
            Some("1.0.0-rc1-2")
        );
        assert_eq!(
            suggested_version("1.0.0+build", &HashSet::new()).as_deref(),
            Some("1.0.0-1+build")
        );
    }

    #[test]
    fn ignores_excluded_files_and_reports_missing_sources() {
        let (_root, catalog, _, source) = setup();
        fs::create_dir(source.join("docs")).unwrap();
        fs::write(source.join("docs/readme.md"), b"ignored").unwrap();
        assert!(catalog.folder_updates().unwrap().is_empty());
        fs::remove_dir_all(source).unwrap();
        assert!(
            catalog.folder_updates().unwrap()["sample"]
                .error
                .as_ref()
                .unwrap()
                .contains("unavailable")
        );
    }

    #[test]
    fn disabled_folder_mods_still_report_source_changes() {
        let (_root, catalog, _, source) = setup();
        catalog.disable_mod("sample".into(), false).unwrap();
        fs::write(source.join("plugins/a.asi"), b"changed").unwrap();
        let updates = catalog.folder_updates().unwrap();
        assert_eq!(updates["sample"].changed, ["plugins/a.asi"]);
    }

    #[test]
    fn folder_queries_only_select_folder_mods_and_keep_the_active_version() {
        let (_root, catalog, _, source) = setup();
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('archive','Archive','archive');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (2,'sample','2.0.0','sample/2/payload');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,1,'enabled'),(1,2,'disabled');").unwrap();
        let folders = Catalog::folder_mods_connection(&connection).unwrap();
        assert_eq!(
            folders,
            vec![(
                "sample".into(),
                "1.0.0".into(),
                1,
                source.to_string_lossy().into()
            )]
        );
        assert!(catalog.folder_updates().unwrap().is_empty());
    }
}
