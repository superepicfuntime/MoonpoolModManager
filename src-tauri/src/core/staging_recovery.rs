use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::dependencies::{self, Dependency};
use super::error::CoreError;
use super::import;
use super::{exclusions, paths};

const RECORD: &str = "moonpool.json";

#[derive(Default)]
pub(super) struct RecoveryCache(HashMap<PathBuf, CachedDirectory>);

struct CachedDirectory {
    modified: Option<SystemTime>,
    checked: Instant,
    versions: Vec<(String, PathBuf)>,
}

fn directory_versions(
    path: &Path,
    cache: &mut RecoveryCache,
    force: bool,
) -> Result<Option<Vec<(String, PathBuf)>>, CoreError> {
    let modified = fs::metadata(path)?.modified().ok();
    if !force
        && let Some(cached) = cache.0.get(path)
        && cached.modified.is_some()
        && cached.modified == modified
        && cached.checked.elapsed() < Duration::from_secs(5)
    {
        return Ok((!cached.versions.is_empty()).then(|| cached.versions.clone()));
    }
    let versions = version_dirs(path)?.unwrap_or_default();
    cache.0.insert(
        path.to_path_buf(),
        CachedDirectory {
            modified,
            checked: Instant::now(),
            versions: versions.clone(),
        },
    );
    Ok((!versions.is_empty()).then_some(versions))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StagedVersion {
    format: String,
    schema: u32,
    id: String,
    name: String,
    source: String,
    source_reference: Option<String>,
    repository: Option<String>,
    source_url: Option<String>,
    loader: bool,
    exclusions: Vec<String>,
    strategy: Option<String>,
    #[serde(default)]
    preferred_config: Option<String>,
    #[serde(default)]
    auto_merge: bool,
    version: String,
    imported_at: Option<String>,
    original_archive: Option<String>,
    dependencies: Vec<Dependency>,
    files: Vec<StagedFile>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StagedFile {
    path: String,
    destination: Option<String>,
    sha256: String,
    size: i64,
    explicit_destination: bool,
    exclusion_override: bool,
    explicit_exclusion: bool,
    config_override: Option<bool>,
}

fn error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(format!("staging recovery: {}", message.into()))
}

fn regular(path: &Path) -> Result<bool, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Ok(false),
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_mod(connection: &Connection, id: &str) -> Result<(), CoreError> {
    write_mod_versions(connection, id, None)
}

pub(super) fn write_mod_version(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<(), CoreError> {
    write_mod_versions(connection, id, Some(version))
}

fn write_mod_versions(
    connection: &Connection,
    id: &str,
    only: Option<&str>,
) -> Result<(), CoreError> {
    let staging: Option<String> = connection.query_row(
        "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| row.get(0),
    )?;
    let Some(staging) = staging else {
        return Ok(());
    };
    let staging = Path::new(&staging);
    if !staging.is_dir() {
        return Ok(());
    }
    let mod_data = connection.query_row("SELECT name,source_type,source_reference,repository,source_url,loader FROM mods WHERE id=?1", [id], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,Option<String>>(2)?,row.get::<_,Option<String>>(3)?,row.get::<_,Option<String>>(4)?,row.get::<_,bool>(5)?))).optional()?;
    let Some((name, source, source_reference, repository, source_url, loader)) = mod_data else {
        return Ok(());
    };
    let mod_exclusions = exclusions::patterns(connection, Some(id))?;
    let strategy = connection
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("mod_strategy:{id}")],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let preferred_config = connection
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("mod_primary_config:{id}")],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let auto_merge = connection
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("mod_auto_merge:{id}")],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .as_deref()
        == Some("true");
    let mut versions = connection.prepare("SELECT id,version,imported_at,original_archive_path,payload_path FROM mod_versions WHERE mod_id=?1 ORDER BY imported_at,id")?;
    let versions = versions
        .query_map([id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (version_id, version, imported_at, archive, payload) in versions {
        if only.is_some_and(|only| only != version) {
            continue;
        }
        let mut query = connection.prepare("SELECT relative_path,destination,sha256,size_bytes,explicit_destination,exclusion_override,explicit_exclusion,config_override FROM version_files WHERE version_id=?1 ORDER BY relative_path")?;
        let files = query
            .query_map([version_id], |row| {
                Ok(StagedFile {
                    path: row.get(0)?,
                    destination: row.get(1)?,
                    sha256: row.get(2)?,
                    size: row.get(3)?,
                    explicit_destination: row.get(4)?,
                    exclusion_override: row.get(5)?,
                    explicit_exclusion: row.get(6)?,
                    config_override: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let record = StagedVersion {
            format: "moonpool-staged-mod".into(),
            schema: 1,
            id: id.into(),
            name: name.clone(),
            source: source.clone(),
            source_reference: source_reference.clone(),
            repository: repository.clone(),
            source_url: source_url.clone(),
            loader,
            exclusions: mod_exclusions.clone(),
            strategy: strategy.clone(),
            preferred_config: preferred_config.clone(),
            auto_merge,
            version: version.clone(),
            imported_at: Some(imported_at),
            original_archive: archive,
            dependencies: dependencies::dependencies(connection, version_id)?,
            files,
        };
        let path = staging
            .join(paths::relative(&payload)?)
            .parent()
            .ok_or_else(|| error("invalid staged version path"))?
            .to_path_buf();
        if regular(&path.join("payload"))? {
            write(&path, &record)?;
        }
    }
    Ok(())
}

fn write(path: &Path, record: &StagedVersion) -> Result<(), CoreError> {
    let data = serde_json::to_vec_pretty(record).map_err(error_msg)?;
    let target = path.join(RECORD);
    match fs::symlink_metadata(&target) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(error(format!(
                "refusing to replace symbolic link {}",
                target.display()
            )));
        }
        Ok(_) if fs::read(&target)? == data => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut temporary = tempfile::NamedTempFile::new_in(path)?;
    temporary.write_all(&data)?;
    temporary.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

fn error_msg(value: impl std::fmt::Display) -> CoreError {
    error(value.to_string())
}

pub(super) fn sync(
    connection: &mut Connection,
    cache: &Mutex<RecoveryCache>,
    force: bool,
) -> Result<(), CoreError> {
    let staging: Option<String> = connection.query_row(
        "SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| row.get(0),
    )?;
    let Some(staging) = staging else {
        return Ok(());
    };
    let staging = Path::new(&staging);
    if !regular(staging)? {
        return Ok(());
    }
    let mut cache = cache
        .lock()
        .map_err(|_| error("staging recovery cache is unavailable"))?;
    let mut known = HashMap::<String, HashSet<String>>::new();
    let mut aliases = HashMap::<PathBuf, String>::new();
    let mut mod_roots = HashMap::<String, HashSet<PathBuf>>::new();
    let mut query = connection.prepare(
        "SELECT m.id,v.version,v.payload_path FROM mods m JOIN mod_versions v ON v.mod_id=m.id",
    )?;
    for row in query.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })? {
        let (id, version, payload) = row?;
        if let Some(root) = paths::staged_root(staging, &payload)? {
            mod_roots
                .entry(id.clone())
                .or_default()
                .insert(root.clone());
            aliases.insert(root, id.clone());
        }
        known.entry(id).or_default().insert(version);
    }
    drop(query);
    let known_ids = known
        .keys()
        .map(|id| (id.to_ascii_lowercase(), id.clone()))
        .collect::<HashMap<_, _>>();
    for (id, versions) in &known {
        let mut roots = mod_roots.get(id).cloned().unwrap_or_default();
        roots.insert(staging.join(id));
        for root in roots {
            for version in versions {
                let path = root.join(version);
                if !path.join(RECORD).exists() && regular(&path.join("payload"))? {
                    write_mod_version(connection, id, version)?;
                }
            }
        }
    }
    let mut roots = vec![staging.to_path_buf()];
    if regular(&staging.join("mods"))? {
        roots.push(staging.join("mods"));
    }
    let mut recovered = Vec::new();
    for root in roots {
        for mod_dir in fs::read_dir(&root)? {
            let mod_dir = mod_dir?;
            let Some(id) = mod_dir.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let canonical = aliases
                .get(&mod_dir.path())
                .cloned()
                .or_else(|| known_ids.get(&id.to_ascii_lowercase()).cloned())
                .unwrap_or_else(|| id.clone());
            if matches!(id.as_str(), ".modmanager" | "backups" | "mods")
                || paths::id(&id).is_err()
                || !regular(&mod_dir.path())?
            {
                continue;
            }
            let known_versions = known.get(&canonical);
            let cached = cache.0.get(&mod_dir.path());
            let incomplete = known_versions.is_some_and(|known| {
                cached.is_none_or(|cached| {
                    let cached = cached
                        .versions
                        .iter()
                        .map(|(version, _)| version)
                        .collect::<HashSet<_>>();
                    known.iter().any(|version| !cached.contains(version))
                })
            });
            let Some(versions) =
                directory_versions(&mod_dir.path(), &mut cache, force || incomplete)?
            else {
                continue;
            };
            for (version, path) in versions {
                if known
                    .get(&canonical)
                    .is_some_and(|known| known.contains(&version))
                {
                    continue;
                }
                let record = match read(&path, &canonical, &version) {
                    Ok(record) => record,
                    Err(error) => {
                        log::warn!("could not recover {} {}: {error}", id, version);
                        continue;
                    }
                };
                let mut record = record;
                record.id = canonical.clone();
                recovered.push((path, record));
            }
        }
    }
    recovered.sort_by(|a, b| {
        a.1.id
            .cmp(&b.1.id)
            .then_with(|| a.1.imported_at.cmp(&b.1.imported_at))
            .then_with(|| a.1.version.cmp(&b.1.version))
    });
    let mut seen = HashSet::new();
    for (path, record) in recovered {
        if !seen.insert((record.id.to_ascii_lowercase(), record.version.clone())) {
            continue;
        }
        let path = if path.starts_with(staging.join("mods")) {
            let target = staging.join(&record.id);
            let legacy = staging.join("mods").join(&record.id);
            if !target.exists() && legacy.exists() {
                fs::rename(&legacy, &target)?;
            }
            if regular(&target)?
                && !target.join(&record.version).exists()
                && regular(&legacy.join(&record.version))?
            {
                fs::rename(legacy.join(&record.version), target.join(&record.version))?;
            }
            if target.exists() {
                target.join(&record.version)
            } else {
                path
            }
        } else {
            path
        };
        insert(connection, &record)?;
        write(&path, &record)?;
    }
    Ok(())
}

fn version_dirs(path: &Path) -> Result<Option<Vec<(String, PathBuf)>>, CoreError> {
    let mut result = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let Some(version) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if paths::version(&version).is_err() || !regular(&entry.path().join("payload"))? {
            continue;
        }
        result.push((version, entry.path()));
    }
    Ok((!result.is_empty()).then_some(result))
}

fn read(path: &Path, id: &str, version: &str) -> Result<StagedVersion, CoreError> {
    let sidecar = path.join(RECORD);
    match fs::symlink_metadata(&sidecar) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(error("refusing a symbolic-link staging record"));
        }
        Ok(_) => {
            if let Ok(record) = serde_json::from_slice::<StagedVersion>(&fs::read(&sidecar)?)
                && record.format == "moonpool-staged-mod"
                && record.schema == 1
                && record.id.eq_ignore_ascii_case(id)
                && record.version == version
            {
                let record = validate(record)?;
                for file in &record.files {
                    let target = path.join("payload").join(paths::relative(&file.path)?);
                    let metadata = fs::symlink_metadata(&target)?;
                    if metadata.file_type().is_symlink()
                        || !metadata.is_file()
                        || import::hash(&target)? != file.sha256
                    {
                        return Err(error(format!(
                            "staged file changed or missing: {}",
                            file.path
                        )));
                    }
                }
                return Ok(record);
            }
            log::warn!(
                "invalid staging record {}; inferring from payload",
                sidecar.display()
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let payload = path.join("payload");
    let files = import::collect(&payload, &payload)?;
    if files.is_empty() {
        return Err(error("payload has no files"));
    }
    let metadata = import::read_metadata(&payload, &files)?;
    let archive = if regular(&path.join("source"))? {
        fs::read_dir(path.join("source"))?
            .filter_map(Result::ok)
            .find(|entry| {
                entry.path().is_file()
                    && entry
                        .path()
                        .extension()
                        .and_then(|v| v.to_str())
                        .is_some_and(|v| {
                            matches!(
                                v.to_ascii_lowercase().as_str(),
                                "zip" | "vmod" | "7z" | "rar"
                            )
                        })
            })
            .map(|entry| format!("source/{}", entry.file_name().to_string_lossy()))
    } else {
        None
    };
    let source = if archive.is_some() {
        "archive"
    } else if files.len() == 1
        && !files[0].path.contains('/')
        && Path::new(&files[0].path)
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "asi" | "dll"))
    {
        "standalone"
    } else {
        "folder"
    };
    let asi = !files
        .iter()
        .any(|file| file.path.to_ascii_lowercase().ends_with(".dll"))
        && files.iter().any(|file| {
            file.path.to_ascii_lowercase().ends_with(".asi")
                && paths::asi_mod_destination(&file.path).is_some()
        });
    let file_paths = files
        .iter()
        .map(|file| file.path.as_str())
        .collect::<Vec<_>>();
    let companion_root = paths::companion_root(&file_paths);
    let mut destinations = HashSet::new();
    let mut records = Vec::new();
    for file in &files {
        let destination = metadata
            .destinations
            .as_ref()
            .and_then(|items| items.get(&file.path))
            .cloned()
            .or_else(|| {
                if asi {
                    paths::asi_mod_destination(&file.path)
                } else {
                    None
                }
            })
            .or_else(|| paths::known_destination(&file.path));
        let destination = destination.or_else(|| {
            if file.metadata {
                None
            } else {
                companion_root
                    .as_ref()
                    .and_then(|root| paths::companion_destination(&file.path, root))
            }
        });
        if let Some(destination) = &destination
            && !destinations.insert(paths::key(&PathBuf::from(destination)))
        {
            return Err(error(format!("duplicate destination {destination}")));
        }
        let explicit = metadata
            .destinations
            .as_ref()
            .is_some_and(|items| items.contains_key(&file.path));
        let config = metadata.config_files.as_ref().is_some_and(|items| {
            items
                .iter()
                .any(|pattern| pattern == &file.path || destination.as_ref() == Some(pattern))
        });
        records.push(StagedFile {
            path: file.path.clone(),
            destination,
            sha256: file.sha256.clone(),
            size: i64::try_from(file.size).map_err(error_msg)?,
            explicit_destination: explicit,
            exclusion_override: false,
            explicit_exclusion: false,
            config_override: config.then_some(true),
        });
    }
    let name = metadata
        .name
        .filter(|name| !name.trim().is_empty() && name.len() <= 120)
        .unwrap_or_else(|| {
            id.split(['-', '_'])
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    let mut value = chars.next().unwrap().to_uppercase().to_string();
                    value.extend(chars);
                    value
                })
                .collect::<Vec<_>>()
                .join(" ")
        });
    validate(StagedVersion {
        format: "moonpool-staged-mod".into(),
        schema: 1,
        id: id.into(),
        name,
        source: source.into(),
        source_reference: None,
        repository: None,
        source_url: None,
        loader: id.eq_ignore_ascii_case("vise"),
        exclusions: metadata.exclusions.unwrap_or_default(),
        strategy: None,
        preferred_config: None,
        auto_merge: false,
        version: version.into(),
        imported_at: None,
        original_archive: archive,
        dependencies: metadata.dependencies,
        files: records,
    })
}

fn validate(record: StagedVersion) -> Result<StagedVersion, CoreError> {
    paths::id(&record.id)?;
    paths::version(&record.version)?;
    if record.name.trim().is_empty()
        || record.name.len() > 120
        || !matches!(
            record.source.as_str(),
            "archive" | "folder" | "standalone" | "github"
        )
    {
        return Err(error("invalid mod identity or source"));
    }
    if let Some(strategy) = &record.strategy
        && !matches!(strategy.as_str(), "auto" | "hard_link" | "copy" | "symlink")
    {
        return Err(error("invalid deployment strategy"));
    }
    if let Some(preferred) = &record.preferred_config {
        paths::relative(preferred)?;
    }
    if let Some(repository) = &record.repository {
        super::git_sources::normalize_repository(repository)?;
    }
    if let Some(url) = &record.source_url {
        import::manual_source_url(Some(url.clone()))?;
    }
    dependencies::validate(&record.dependencies)?;
    let mut files = HashSet::new();
    let mut destinations = HashSet::new();
    for file in &record.files {
        paths::relative(&file.path)?;
        if !files.insert(paths::key(&paths::relative(&file.path)?)) {
            return Err(error("duplicate staged file"));
        }
        if let Some(destination) = &file.destination
            && !destinations.insert(paths::key(&paths::relative(destination)?))
        {
            return Err(error("duplicate destination"));
        }
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(error("invalid file hash"));
        }
    }
    if let Some(archive) = &record.original_archive {
        paths::relative(archive)?;
    }
    Ok(record)
}

fn insert(connection: &Connection, record: &StagedVersion) -> Result<(), CoreError> {
    let exists = connection
        .query_row(
            "SELECT 1 FROM mod_versions WHERE mod_id=?1 COLLATE NOCASE AND version=?2",
            params![record.id, record.version],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if exists {
        return Ok(());
    }
    let transaction = connection.unchecked_transaction()?;
    let mod_exists = transaction
        .query_row(
            "SELECT 1 FROM mods WHERE id=?1 COLLATE NOCASE",
            [&record.id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !mod_exists {
        transaction.execute("INSERT INTO mods (id,name,source_type,source_reference,repository,source_url,loader) VALUES (?1,?2,?3,?4,?5,?6,?7)",params![record.id,record.name,record.source,record.source_reference,record.repository,record.source_url,record.loader])?;
        for pattern in &record.exclusions {
            transaction.execute(
                "INSERT INTO mod_exclusions (mod_id,pattern) VALUES (?1,?2)",
                params![record.id, pattern],
            )?;
        }
        if let Some(strategy) = &record.strategy {
            transaction.execute(
                "INSERT INTO settings (key,value) VALUES (?1,?2)",
                params![format!("mod_strategy:{}", record.id), strategy],
            )?;
        }
        if let Some(preferred) = &record.preferred_config {
            transaction.execute(
                "INSERT INTO settings (key,value) VALUES (?1,?2)",
                params![format!("mod_primary_config:{}", record.id), preferred],
            )?;
        }
        if record.auto_merge {
            transaction.execute(
                "INSERT INTO settings (key,value) VALUES (?1,'true')",
                [format!("mod_auto_merge:{}", record.id)],
            )?;
        }
    }
    let version_id=transaction.query_row("INSERT INTO mod_versions (mod_id,version,payload_path,original_archive_path,imported_at) VALUES (?1,?2,?3,?4,COALESCE(?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))) RETURNING id",params![record.id,record.version,format!("{}/{}/payload",record.id,record.version),record.original_archive,record.imported_at],|row|row.get::<_,i64>(0))?;
    for dependency in &record.dependencies {
        transaction.execute(
            "INSERT INTO version_dependencies (version_id,dependency_id,range,optional) VALUES (?1,?2,?3,?4)",
            params![version_id, dependency.id, dependency.range,dependency.optional],
        )?;
    }
    for file in &record.files {
        transaction.execute("INSERT INTO version_files (version_id,relative_path,destination,sha256,size_bytes,explicit_destination,exclusion_override,explicit_exclusion,config_override) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![version_id,file.path,file.destination,file.sha256,file.size,file.explicit_destination,file.exclusion_override,file.explicit_exclusion,file.config_override])?;
    }
    transaction.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'mod_staged',?2)",params![record.id,format!("Recovered staged version {}",record.version)])?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::{Catalog, catalog_path};
    use crate::core::import::{Destination, SourceKind, StageRequest};
    use crate::core::settings::Settings;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, Catalog) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let game = root.path().join("game");
        fs::create_dir(&staging).unwrap();
        fs::create_dir(&game).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_str().unwrap().into()),
                game_path: Some(game.to_str().unwrap().into()),
            })
            .unwrap();
        (root, staging, game, catalog)
    }

    fn stage(root: &Path, catalog: &Catalog, id: &str, version: &str) {
        let source = root.join(format!("{id}-{version}"));
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/sample.asi"), b"mod").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: id.into(),
                name: "Custom Name".into(),
                version: version.into(),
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
                dependencies: vec![],
                exclusions: None,
                source_url: None,
            })
            .unwrap();
    }

    #[test]
    fn single_version_sidecar_updates_leave_other_versions_untouched() {
        let (root, staging, _, catalog) = setup();
        stage(root.path(), &catalog, "sample", "1");
        stage(root.path(), &catalog, "sample", "2");
        stage(root.path(), &catalog, "sample", "3");
        let other = staging.join("sample/1/moonpool.json");
        let third = staging.join("sample/3/moonpool.json");
        fs::remove_file(&other).unwrap();
        fs::remove_file(&third).unwrap();
        catalog
            .set_dependencies(
                "sample".into(),
                "2".into(),
                vec![Dependency {
                    id: "base".into(),
                    range: None,
                    optional: false,
                }],
            )
            .unwrap();
        assert!(!other.exists());
        assert!(!third.exists());
        let changed: serde_json::Value =
            serde_json::from_slice(&fs::read(staging.join("sample/2/moonpool.json")).unwrap())
                .unwrap();
        assert_eq!(changed["dependencies"][0]["id"], "base");
        catalog.list_mods().unwrap();
        assert!(other.exists());
        assert!(third.exists());
        for (version, path) in [("1", &other), ("3", &third)] {
            let record: StagedVersion = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert_eq!(record.version, version);
        }
    }

    #[test]
    fn cached_recovery_still_backfills_missing_records_and_forced_refresh_finds_new_versions() {
        let (root, staging, _, catalog) = setup();
        stage(root.path(), &catalog, "sample", "1");
        catalog.list_mods().unwrap();
        let mod_dir = staging.join("sample");
        let cached = |cache: &RecoveryCache| {
            cache
                .0
                .values()
                .find(|entry| {
                    entry
                        .versions
                        .iter()
                        .any(|(version, path)| version == "1" && path.ends_with("sample/1"))
                })
                .unwrap()
                .versions
                .len()
        };
        assert_eq!(cached(&catalog.recovery.lock().unwrap()), 1);
        let checked = catalog
            .recovery
            .lock()
            .unwrap()
            .0
            .values()
            .next()
            .unwrap()
            .checked;
        catalog.list_mods().unwrap();
        assert_eq!(
            catalog
                .recovery
                .lock()
                .unwrap()
                .0
                .values()
                .next()
                .unwrap()
                .checked,
            checked
        );
        fs::remove_file(mod_dir.join("1/moonpool.json")).unwrap();
        catalog.list_mods().unwrap();
        assert!(mod_dir.join("1/moonpool.json").is_file());
        fs::create_dir_all(mod_dir.join("2/payload/plugins")).unwrap();
        fs::write(mod_dir.join("2/payload/plugins/sample.asi"), b"mod").unwrap();
        let record = fs::read_to_string(mod_dir.join("1/moonpool.json")).unwrap();
        let mut record: serde_json::Value = serde_json::from_str(&record).unwrap();
        record["version"] = "2".into();
        fs::write(
            mod_dir.join("2/moonpool.json"),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        assert_eq!(catalog.list_mods_refreshed(true).unwrap()[0].version, "2");
        assert!(
            catalog
                .recovery
                .lock()
                .unwrap()
                .0
                .values()
                .any(|entry| entry.versions.iter().any(|(version, _)| version == "2"))
        );
    }

    #[test]
    fn staging_records_restore_mods_and_choices_after_catalog_loss() {
        let (root, staging, game, catalog) = setup();
        stage(root.path(), &catalog, "sample", "1");
        stage(root.path(), &catalog, "sample", "2");
        catalog
            .set_repository("sample".into(), Some("owner/sample".into()))
            .unwrap();
        catalog
            .set_dependencies(
                "sample".into(),
                "2".into(),
                vec![Dependency {
                    id: "base".into(),
                    range: Some(">=1".into()),
                    optional: false,
                }],
            )
            .unwrap();
        catalog
            .set_exclusions(Some("sample".into()), vec!["docs/**".into()])
            .unwrap();
        let restored = Catalog::new(catalog_path(&root.path().join("new-data")));
        restored
            .save_settings(Settings {
                staging_path: Some(staging.to_str().unwrap().into()),
                game_path: Some(game.to_str().unwrap().into()),
            })
            .unwrap();
        let mods = restored.list_mods().unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "sample");
        assert_eq!(mods[0].name, "Custom Name");
        assert_eq!(mods[0].repository.as_deref(), Some("owner/sample"));
        assert_eq!(mods[0].status, "staged");
        assert_eq!(
            restored.dependencies("sample".into(), "2".into()).unwrap()[0].id,
            "base"
        );
        assert_eq!(
            restored
                .exclusions(Some("sample".into()))
                .unwrap()
                .mod_patterns,
            ["docs/**"]
        );
        assert!(!game.join("plugins/sample.asi").exists());
        assert!(staging.join("sample/1/moonpool.json").is_file());
        assert!(staging.join("sample/2/moonpool.json").is_file());
        fs::remove_file(staging.join("sample/1/moonpool.json")).unwrap();
        catalog.list_mods().unwrap();
        assert!(staging.join("sample/1/moonpool.json").is_file());
    }

    #[test]
    fn legacy_payloads_are_inferred_once_and_unrelated_folders_are_ignored() {
        let (root, staging, game, catalog) = setup();
        let payload = staging.join("legacy/1.2/payload");
        fs::create_dir_all(payload.join("plugins")).unwrap();
        fs::write(payload.join("plugins/sample.asi"), b"mod").unwrap();
        fs::write(
            payload.join("vmod.json"),
            br#"{"name":"Legacy Mod","version":"1.2","dependencies":{"base":">=1"}}"#,
        )
        .unwrap();
        fs::create_dir(staging.join("notes")).unwrap();
        fs::write(staging.join("notes/readme.txt"), b"not a mod").unwrap();
        catalog.list_mods().unwrap();
        let mods = catalog.list_mods().unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "legacy");
        assert_eq!(mods[0].name, "Legacy Mod");
        assert_eq!(mods[0].version, "1.2");
        assert_eq!(
            catalog.dependencies("legacy".into(), "1.2".into()).unwrap()[0].id,
            "base"
        );
        assert!(staging.join("legacy/1.2/moonpool.json").is_file());
        assert!(!game.join("plugins/sample.asi").exists());
        assert!(root.path().exists());
    }

    #[test]
    fn legacy_mods_root_is_moved_safely_and_invalid_records_fall_back_to_payload() {
        let (_root, staging, _, catalog) = setup();
        let payload = staging.join("mods/legacy/1/payload");
        fs::create_dir_all(payload.join("plugins")).unwrap();
        fs::write(payload.join("plugins/sample.asi"), b"mod").unwrap();
        fs::write(staging.join("mods/legacy/1/moonpool.json"), b"not json").unwrap();
        assert!(regular(&staging.join("mods")).unwrap());
        assert_eq!(
            version_dirs(&staging.join("mods/legacy"))
                .unwrap()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            read(&staging.join("mods/legacy/1"), "legacy", "1")
                .unwrap()
                .id,
            "legacy"
        );
        let first = catalog.list_mods().unwrap();
        assert_eq!(
            first.len(),
            1,
            "first={first:?}, direct={}, legacy={}",
            staging.join("legacy").exists(),
            staging.join("mods/legacy").exists()
        );
        assert_eq!(catalog.list_mods().unwrap()[0].id, "legacy");
        assert!(
            staging
                .join("legacy/1/payload/plugins/sample.asi")
                .is_file()
        );
        assert!(staging.join("legacy/1/moonpool.json").is_file());
    }
}
